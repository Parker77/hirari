//! GTK4 + WebKitGTK 6.0 multi-tab browser host for Linux.
//! Reuses 100% of `core/` and `apps/windows/chrome/` via a lightweight WebKitGTK JS bridge shim.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;
use webkit6::prelude::*;
use webkit6::{
    NetworkSession, PolicyDecisionType, UserContentInjectedFrames, UserContentManager, UserScript,
    UserScriptInjectionTime, UserStyleLevel, UserStyleSheet, WebView,
};

use hirari_dict::{DictLangMode, LookupRequest};
use hirari_reader::{ReaderOptions, WritingMode, extract_article, render_reader_html};

use crate::engine::{HirariCore, cache_dir, data_dir, profile_dir};
use crate::ipc::{ChromeMessage, ContentMessage, TabSummary, parse_omnibox_url};
use crate::settings::{Theme, UserSettings};

const CHROME_HTML: &str = include_str!("../../windows/chrome/index.html");
const PANEL_HTML: &str = include_str!("../../windows/chrome/panel.html");
const START_HTML: &str = include_str!("../../windows/chrome/start.html");
const SETTINGS_HTML: &str = include_str!("../../windows/chrome/settings.html");
const CONTENT_INJECT_JS: &str = include_str!("../../windows/chrome/content_inject.js");

/// Maps WebView2's `window.chrome.webview` messaging API onto WebKitGTK's `webkit.messageHandlers.hirari`
/// so 100% of `apps/windows/chrome/` runs unmodified on Linux.
const WEBKIT_BRIDGE_SHIM_JS: &str = r#"
(() => {
  if (window.__hirariWebkitBridge) return;
  window.__hirariWebkitBridge = true;
  const listeners = [];
  window.chrome = window.chrome || {};
  window.chrome.webview = {
    postMessage(msg) {
      const payload = typeof msg === "string" ? msg : JSON.stringify(msg);
      if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.hirari) {
        window.webkit.messageHandlers.hirari.postMessage(payload);
      }
    },
    addEventListener(type, fn) {
      if (type === "message" && typeof fn === "function") listeners.push(fn);
    }
  };
  window.__hirariReceive = (msg) => {
    for (const fn of listeners) {
      try { fn({ data: msg }); } catch {}
    }
  };
})();
"#;

/// Hide Windows-specific frameless min/max/close buttons on Linux so the native WM/DE handles them.
const LINUX_CHROME_CSS: &str = "#win-controls { display: none !important; }";

struct Tab {
    id: u32,
    stack_name: String,
    webview: WebView,
    title: String,
    url: String,
    js_enabled: bool,
    reader_mode: Option<WritingMode>,
    last_live_html: Option<String>,
}

pub struct BrowserApp {
    window: gtk4::ApplicationWindow,
    core: Rc<HirariCore>,
    session: NetworkSession,
    chrome_view: WebView,
    panel_view: WebView,
    tab_stack: gtk4::Stack,
    tabs: Vec<Tab>,
    active_tab_id: u32,
    next_tab_id: u32,
    panel_open: bool,
    settings: UserSettings,
}

fn post_json(wv: &WebView, payload: &serde_json::Value) {
    let script = format!("window.__hirariReceive && window.__hirariReceive({payload});");
    wv.evaluate_javascript(&script, None, None, None::<&gio::Cancellable>, |_| {});
}

fn themed_html(raw: &str, theme: Theme) -> String {
    let attr = match theme {
        Theme::Kinari => "data-theme=\"kinari\"",
        Theme::Yodoku => "data-theme=\"yodoku\"",
    };
    raw.replacen("data-theme=\"kinari\"", attr, 1)
}

fn make_trusted_webview(
    session: &NetworkSession,
    extra_css: Option<&str>,
    on_message: impl Fn(String) + 'static,
) -> WebView {
    let ucm = UserContentManager::new();
    let shim = UserScript::new(
        WEBKIT_BRIDGE_SHIM_JS,
        UserContentInjectedFrames::TopFrame,
        UserScriptInjectionTime::Start,
        &[],
        &[],
    );
    ucm.add_script(&shim);
    if let Some(css) = extra_css {
        let sheet = UserStyleSheet::new(
            css,
            UserContentInjectedFrames::TopFrame,
            UserStyleLevel::User,
            &[],
            &[],
        );
        ucm.add_style_sheet(&sheet);
    }
    ucm.register_script_message_handler("hirari", None);
    ucm.connect_script_message_received(Some("hirari"), move |_, val| {
        on_message(val.to_str().to_string());
    });

    WebView::builder()
        .network_session(session)
        .user_content_manager(&ucm)
        .build()
}

pub fn run_gtk_app() {
    let app = gtk4::Application::builder()
        .application_id("org.hirari.Browser")
        .build();

    app.connect_activate(|app| {
        let core = HirariCore::load_fast();
        let settings = UserSettings::load();

        let prof = profile_dir();
        let cache = cache_dir();
        let _ = std::fs::create_dir_all(&prof);
        let _ = std::fs::create_dir_all(&cache);
        let session = NetworkSession::new(prof.to_str(), cache.to_str());

        let window = gtk4::ApplicationWindow::builder()
            .application(app)
            .title("Hirari—ひらり")
            .default_width(1280)
            .default_height(840)
            .build();

        let root_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let body_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        body_box.set_hexpand(true);
        body_box.set_vexpand(true);

        let tab_stack = gtk4::Stack::new();
        tab_stack.set_hexpand(true);
        tab_stack.set_vexpand(true);

        let state_slot: Rc<RefCell<Option<Rc<RefCell<BrowserApp>>>>> = Rc::new(RefCell::new(None));

        let slot_chrome = Rc::clone(&state_slot);
        let chrome_view = make_trusted_webview(&session, Some(LINUX_CHROME_CSS), move |raw| {
            if let Some(app_rc) = slot_chrome.borrow().as_ref() {
                BrowserApp::handle_chrome_message(app_rc, &raw);
            }
        });
        chrome_view.set_hexpand(true);
        chrome_view.set_height_request(76);

        let slot_panel = Rc::clone(&state_slot);
        let panel_view = make_trusted_webview(&session, None, move |raw| {
            if let Some(app_rc) = slot_panel.borrow().as_ref() {
                BrowserApp::handle_chrome_message(app_rc, &raw);
            }
        });
        panel_view.set_width_request(360);
        panel_view.set_vexpand(true);
        panel_view.set_visible(false);

        body_box.append(&tab_stack);
        body_box.append(&panel_view);
        root_box.append(&chrome_view);
        root_box.append(&body_box);
        window.set_child(Some(&root_box));

        chrome_view.load_html(&themed_html(CHROME_HTML, settings.theme), None);
        panel_view.load_html(&themed_html(PANEL_HTML, settings.theme), None);

        let browser = Rc::new(RefCell::new(BrowserApp {
            window: window.clone(),
            core,
            session,
            chrome_view,
            panel_view,
            tab_stack,
            tabs: Vec::new(),
            active_tab_id: 0,
            next_tab_id: 1,
            panel_open: false,
            settings,
        }));
        *state_slot.borrow_mut() = Some(Rc::clone(&browser));

        // Keyboard shortcuts: Ctrl+T, Ctrl+W, Ctrl+L, Ctrl+R/F5, Alt+Left/Right
        let key_ctrl = gtk4::EventControllerKey::new();
        let browser_keys = Rc::clone(&browser);
        key_ctrl.connect_key_pressed(move |_, key, _, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            let alt = mods.contains(gdk::ModifierType::ALT_MASK);
            if ctrl && key == gdk::Key::t {
                BrowserApp::create_tab(&browser_keys, "", true);
                return gtk4::glib::Propagation::Stop;
            }
            if ctrl && key == gdk::Key::w {
                let active_id = browser_keys.borrow().active_tab_id;
                BrowserApp::close_tab(&browser_keys, active_id);
                return gtk4::glib::Propagation::Stop;
            }
            if ctrl && key == gdk::Key::l {
                let b = browser_keys.borrow();
                b.chrome_view.grab_focus();
                post_json(&b.chrome_view, &serde_json::json!({ "type": "focus_omnibox" }));
                return gtk4::glib::Propagation::Stop;
            }
            if (ctrl && key == gdk::Key::r) || key == gdk::Key::F5 {
                if let Some(wv) = browser_keys.borrow().active_webview() {
                    wv.reload();
                }
                return gtk4::glib::Propagation::Stop;
            }
            if alt && key == gdk::Key::Left {
                if let Some(wv) = browser_keys.borrow().active_webview() {
                    wv.go_back();
                }
                return gtk4::glib::Propagation::Stop;
            }
            if alt && key == gdk::Key::Right {
                if let Some(wv) = browser_keys.borrow().active_webview() {
                    wv.go_forward();
                }
                return gtk4::glib::Propagation::Stop;
            }
            gtk4::glib::Propagation::Proceed
        });
        window.add_controller(key_ctrl);

        BrowserApp::create_tab(&browser, "", true);
        window.present();
    });

    app.run();
}

impl BrowserApp {
    fn active_webview(&self) -> Option<WebView> {
        self.tabs
            .iter()
            .find(|t| t.id == self.active_tab_id)
            .map(|t| t.webview.clone())
    }

    fn sync_chrome(&self) {
        let summaries: Vec<TabSummary> = self
            .tabs
            .iter()
            .map(|t| TabSummary {
                id: t.id,
                title: t.title.clone(),
                url: t.url.clone(),
            })
            .collect();
        let active = self.tabs.iter().find(|t| t.id == self.active_tab_id);
        let payload = serde_json::json!({
            "type": "chrome_state",
            "tabs": summaries,
            "activeId": self.active_tab_id,
            "jsEnabled": active.map(|t| t.js_enabled).unwrap_or(self.settings.default_js_enabled),
            "panelOpen": self.panel_open,
            "readerMode": active.and_then(|t| t.reader_mode),
            "theme": self.settings.theme,
        });
        post_json(&self.chrome_view, &payload);
        post_json(
            &self.panel_view,
            &serde_json::json!({ "type": "set_theme", "theme": self.settings.theme }),
        );
    }

    fn push_content_prefs(&self, wv: &WebView) {
        post_json(
            wv,
            &serde_json::json!({
                "type": "hirari_prefs",
                "theme": self.settings.theme,
                "hoverHighlight": self.settings.hover_highlight,
            }),
        );
    }

    fn create_tab(app_rc: &Rc<RefCell<Self>>, initial_url: &str, activate: bool) {
        let (tab_id, session, js_enabled, theme, core) = {
            let mut app = app_rc.borrow_mut();
            let id = app.next_tab_id;
            app.next_tab_id += 1;
            (
                id,
                app.session.clone(),
                app.settings.default_js_enabled,
                app.settings.theme,
                Rc::clone(&app.core),
            )
        };

        let ucm = UserContentManager::new();
        ucm.add_script(&UserScript::new(
            WEBKIT_BRIDGE_SHIM_JS,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        ));
        ucm.add_script(&UserScript::new(
            CONTENT_INJECT_JS,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::End,
            &[],
            &[],
        ));
        ucm.register_script_message_handler("hirari", None);

        let app_msg = Rc::clone(app_rc);
        ucm.connect_script_message_received(Some("hirari"), move |_, val| {
            let raw = val.to_str().to_string();
            Self::handle_tab_message(&app_msg, tab_id, &raw);
        });

        let wv = WebView::builder()
            .network_session(&session)
            .user_content_manager(&ucm)
            .build();

        if let Some(ws) = WebViewExt::settings(&wv) {
            ws.set_enable_javascript(true);
            ws.set_enable_javascript_markup(js_enabled);
            ws.set_enable_developer_extras(false);
        }

        // Adblock navigation policy check (strictly offline adblock-rust)
        let core_policy = Rc::clone(&core);
        wv.connect_decide_policy(move |view, decision, decision_type| {
            if matches!(
                decision_type,
                PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction
            ) && let Some(nav_dec) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                && let Some(mut action) = nav_dec.navigation_action()
                && let Some(req) = action.request()
                && let Some(uri) = req.uri()
            {
                let url_str = uri.as_str();
                if (url_str.starts_with("http://") || url_str.starts_with("https://"))
                    && let Some(adblock) = &core_policy.adblock
                {
                    let source = view.uri().map(|u| u.to_string()).unwrap_or_default();
                    if adblock.check_request(url_str, &source, "document") {
                        decision.ignore();
                        return true;
                    }
                }
            }
            false
        });

        // Track title & URL updates
        let app_title = Rc::clone(app_rc);
        wv.connect_title_notify(move |view| {
            if let Some(title) = view.title() {
                let mut app = app_title.borrow_mut();
                if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == tab_id)
                    && !title.is_empty()
                {
                    tab.title = title.to_string();
                }
                app.sync_chrome();
            }
        });

        let app_uri = Rc::clone(app_rc);
        wv.connect_uri_notify(move |view| {
            if let Some(uri) = view.uri() {
                let url_str = uri.to_string();
                let mut app = app_uri.borrow_mut();
                if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == tab_id)
                    && tab.reader_mode.is_none()
                    && url_str != "about:blank"
                {
                    tab.url = url_str;
                    tab.last_live_html = None;
                }
                app.sync_chrome();
            }
        });

        let app_load = Rc::clone(app_rc);
        wv.connect_load_changed(move |view, ev| {
            if ev == webkit6::LoadEvent::Finished {
                let app = app_load.borrow();
                app.push_content_prefs(view);
            }
        });

        let stack_name = format!("tab-{tab_id}");
        let is_settings = initial_url == "hirari://settings" || initial_url == "hirari://about";
        let display_title = if is_settings {
            "設定・情報".to_string()
        } else {
            "新しいタブ".to_string()
        };

        {
            let mut app = app_rc.borrow_mut();
            app.tab_stack.add_named(&wv, Some(&stack_name));
            app.tabs.push(Tab {
                id: tab_id,
                stack_name: stack_name.clone(),
                webview: wv.clone(),
                title: display_title,
                url: initial_url.to_string(),
                js_enabled,
                reader_mode: None,
                last_live_html: None,
            });
            if activate || app.active_tab_id == 0 {
                app.active_tab_id = tab_id;
                app.tab_stack.set_visible_child_name(&stack_name);
            }
            app.sync_chrome();
        }

        if is_settings {
            wv.load_html(&themed_html(SETTINGS_HTML, theme), None);
            let app = app_rc.borrow();
            Self::push_settings_state(&app, &wv);
        } else if initial_url.is_empty() {
            wv.load_html(&themed_html(START_HTML, theme), None);
        } else {
            wv.load_uri(initial_url);
        }
    }

    fn close_tab(app_rc: &Rc<RefCell<Self>>, tab_id: u32) {
        let should_quit = {
            let mut app = app_rc.borrow_mut();
            if let Some(pos) = app.tabs.iter().position(|t| t.id == tab_id) {
                let removed = app.tabs.remove(pos);
                app.tab_stack.remove(&removed.webview);
                if app.tabs.is_empty() {
                    true
                } else {
                    if app.active_tab_id == tab_id {
                        let next_idx = pos.min(app.tabs.len() - 1);
                        app.active_tab_id = app.tabs[next_idx].id;
                        let name = app.tabs[next_idx].stack_name.clone();
                        app.tab_stack.set_visible_child_name(&name);
                    }
                    app.sync_chrome();
                    false
                }
            } else {
                false
            }
        };
        if should_quit {
            app_rc.borrow().window.close();
        }
    }

    fn push_settings_state(&self, wv: &WebView) {
        post_json(
            wv,
            &serde_json::json!({
                "type": "settings_state",
                "settings": self.settings,
                "status": {
                    "tokenizer": self.core.tokenizer().is_some(),
                    "dict": self.core.dict.is_some(),
                    "adblock": self.core.adblock.is_some(),
                    "dataDir": data_dir().display().to_string(),
                }
            }),
        );
    }

    fn handle_tab_message(app_rc: &Rc<RefCell<Self>>, tab_id: u32, raw: &str) {
        // Settings tab can send UpdateSettings; normal webpages only get Channel A (ContentMessage).
        let is_settings_tab = {
            let app = app_rc.borrow();
            app.tabs
                .iter()
                .find(|t| t.id == tab_id)
                .map(|t| t.url == "hirari://settings" || t.url == "hirari://about")
                .unwrap_or(false)
        };
        if is_settings_tab
            && let Ok(ChromeMessage::UpdateSettings { settings }) = serde_json::from_str(raw)
        {
            Self::apply_settings(app_rc, settings);
            return;
        }

        let Ok(msg) = serde_json::from_str::<ContentMessage>(raw) else {
            return;
        };

        match msg {
            ContentMessage::OpenLinkBg { url } => {
                if url.starts_with("http://") || url.starts_with("https://") {
                    Self::create_tab(app_rc, &url, false);
                }
            }
            ContentMessage::Lookup {
                req_id,
                sentence,
                char_offset,
                pin_to_panel,
            } => {
                let app = app_rc.borrow();
                let Some(tab) = app.tabs.iter().find(|t| t.id == tab_id) else {
                    return;
                };
                let (Some(tok), Some(dict)) = (app.core.tokenizer(), app.core.dict.as_ref()) else {
                    return;
                };
                if let Ok(Some(res)) = dict.lookup_in_context(
                    tok,
                    &LookupRequest {
                        sentence,
                        char_offset,
                        mode: DictLangMode::Both,
                        max_examples: 3,
                        include_kanji: true,
                    },
                ) {
                    let content_payload = serde_json::json!({
                        "type": "lookup_result",
                        "reqId": req_id,
                        "data": res,
                    });
                    post_json(&tab.webview, &content_payload);
                    if pin_to_panel {
                        let panel_payload = serde_json::json!({
                            "type": "panel_lookup",
                            "data": res,
                        });
                        post_json(&app.panel_view, &panel_payload);
                    }
                }
                if pin_to_panel {
                    drop(app);
                    let mut app_mut = app_rc.borrow_mut();
                    app_mut.panel_open = true;
                    app_mut.panel_view.set_visible(true);
                    app_mut.sync_chrome();
                }
            }
        }
    }

    fn apply_settings(app_rc: &Rc<RefCell<Self>>, new_settings: UserSettings) {
        new_settings.save();
        let mut app = app_rc.borrow_mut();
        app.settings = new_settings;
        app.sync_chrome();
        for tab in &app.tabs {
            app.push_content_prefs(&tab.webview);
            if tab.url == "hirari://settings" || tab.url == "hirari://about" {
                app.push_settings_state(&tab.webview);
            }
        }
    }

    fn handle_chrome_message(app_rc: &Rc<RefCell<Self>>, raw: &str) {
        let Ok(msg) = serde_json::from_str::<ChromeMessage>(raw) else {
            return;
        };

        match msg {
            ChromeMessage::ChromeReady | ChromeMessage::PanelReady => {
                app_rc.borrow().sync_chrome();
            }
            ChromeMessage::TabNew { url } => {
                Self::create_tab(app_rc, &url, true);
            }
            ChromeMessage::TabSwitch { tab_id } => {
                let mut app = app_rc.borrow_mut();
                if let Some(tab) = app.tabs.iter().find(|t| t.id == tab_id) {
                    let name = tab.stack_name.clone();
                    app.active_tab_id = tab_id;
                    app.tab_stack.set_visible_child_name(&name);
                    app.sync_chrome();
                }
            }
            ChromeMessage::TabClose { tab_id } => {
                Self::close_tab(app_rc, tab_id);
            }
            ChromeMessage::TabReorder { from_id, to_id } => {
                let mut app = app_rc.borrow_mut();
                if let (Some(from_i), Some(to_i)) = (
                    app.tabs.iter().position(|t| t.id == from_id),
                    app.tabs.iter().position(|t| t.id == to_id),
                ) {
                    let item = app.tabs.remove(from_i);
                    app.tabs.insert(to_i, item);
                    app.sync_chrome();
                }
            }
            ChromeMessage::Navigate { input } => {
                if let Some(url) = parse_omnibox_url(&input) {
                    if url == "hirari://settings" || url == "hirari://about" {
                        Self::create_tab(app_rc, "hirari://settings", true);
                    } else {
                        let mut app = app_rc.borrow_mut();
                        let active_id = app.active_tab_id;
                        if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == active_id) {
                            tab.reader_mode = None;
                            tab.last_live_html = None;
                            tab.url = url.clone();
                            tab.webview.load_uri(&url);
                        }
                        app.sync_chrome();
                    }
                } else {
                    // Offline Japanese dictionary search
                    let mut app = app_rc.borrow_mut();
                    app.panel_open = true;
                    app.panel_view.set_visible(true);
                    if let Some(dict) = app.core.dict.as_ref()
                        && let Ok(entries) = dict.search(&input, DictLangMode::Both, 50)
                    {
                        post_json(
                            &app.panel_view,
                            &serde_json::json!({
                                "type": "panel_search",
                                "query": input,
                                "entries": entries,
                            }),
                        );
                    }
                    app.sync_chrome();
                }
            }
            ChromeMessage::NavBack => {
                if let Some(wv) = app_rc.borrow().active_webview() {
                    wv.go_back();
                }
            }
            ChromeMessage::NavForward => {
                if let Some(wv) = app_rc.borrow().active_webview() {
                    wv.go_forward();
                }
            }
            ChromeMessage::NavReload => {
                if let Some(wv) = app_rc.borrow().active_webview() {
                    wv.reload();
                }
            }
            ChromeMessage::ToggleJs { enabled } => {
                let mut app = app_rc.borrow_mut();
                let active_id = app.active_tab_id;
                if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == active_id) {
                    tab.js_enabled = enabled;
                    if let Some(ws) = WebViewExt::settings(&tab.webview) {
                        ws.set_enable_javascript_markup(enabled);
                    }
                    tab.webview.reload();
                }
                app.sync_chrome();
            }
            ChromeMessage::ToggleReader { writing_mode } => {
                Self::toggle_reader(app_rc, writing_mode);
            }
            ChromeMessage::TogglePanel => {
                let mut app = app_rc.borrow_mut();
                app.panel_open = !app.panel_open;
                app.panel_view.set_visible(app.panel_open);
                app.sync_chrome();
            }
            ChromeMessage::OpenSettings => {
                Self::create_tab(app_rc, "hirari://settings", true);
            }
            ChromeMessage::UpdateSettings { settings } => {
                Self::apply_settings(app_rc, settings);
            }
            ChromeMessage::DictSearch { query } => {
                let app = app_rc.borrow();
                if let Some(dict) = app.core.dict.as_ref()
                    && let Ok(entries) = dict.search(&query, DictLangMode::Both, 50)
                {
                    post_json(
                        &app.panel_view,
                        &serde_json::json!({
                            "type": "panel_search",
                            "query": query,
                            "entries": entries,
                        }),
                    );
                }
            }
            ChromeMessage::WindowMinimize => app_rc.borrow().window.minimize(),
            ChromeMessage::WindowToggleMaximize => {
                let win = &app_rc.borrow().window;
                if win.is_maximized() {
                    win.unmaximize();
                } else {
                    win.maximize();
                }
            }
            ChromeMessage::WindowClose => app_rc.borrow().window.close(),
            ChromeMessage::WindowDrag => {}
        }
    }

    fn toggle_reader(app_rc: &Rc<RefCell<Self>>, mode: WritingMode) {
        let (tab_id, wv, current_mode, cached_html, source_url, opts) = {
            let app = app_rc.borrow();
            let Some(tab) = app.tabs.iter().find(|t| t.id == app.active_tab_id) else {
                return;
            };
            (
                tab.id,
                tab.webview.clone(),
                tab.reader_mode,
                tab.last_live_html.clone(),
                tab.url.clone(),
                ReaderOptions {
                    writing_mode: mode,
                    font: app.settings.reader_font,
                    font_size_px: app.settings.reader_font_size,
                    dark_theme: app.settings.theme.is_dark(),
                },
            )
        };

        // Turning off the currently active reader mode
        if current_mode == Some(mode) {
            let mut app = app_rc.borrow_mut();
            let theme = app.settings.theme;
            if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == tab_id) {
                tab.reader_mode = None;
                if tab.url.is_empty() {
                    tab.webview.load_html(&themed_html(START_HTML, theme), None);
                } else {
                    tab.webview.load_uri(&tab.url);
                }
            }
            app.sync_chrome();
            return;
        }

        // Switching between Horizontal <-> Vertical from cached original HTML
        if current_mode.is_some()
            && let Some(raw_html) = cached_html
            && let Ok(doc) = extract_article(&raw_html, &source_url)
        {
            let html = render_reader_html(&doc, &opts);
            let mut app = app_rc.borrow_mut();
            if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == tab_id) {
                tab.reader_mode = Some(mode);
                tab.webview.load_html(&html, None);
            }
            app.sync_chrome();
            return;
        }

        // Entering Reader Mode from live page: extract outerHTML asynchronously
        let app_cb = Rc::clone(app_rc);
        wv.evaluate_javascript(
            "document.documentElement.outerHTML",
            None,
            None,
            None::<&gio::Cancellable>,
            move |res| {
                let Ok(js_val) = res else { return };
                let raw_html = js_val.to_str().to_string();
                let Ok(doc) = extract_article(&raw_html, &source_url) else {
                    return;
                };
                let html = render_reader_html(&doc, &opts);
                let mut app = app_cb.borrow_mut();
                if let Some(tab) = app.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.last_live_html = Some(raw_html);
                    tab.reader_mode = Some(mode);
                    tab.webview.load_html(&html, None);
                }
                app.sync_chrome();
            },
        );
    }
}
