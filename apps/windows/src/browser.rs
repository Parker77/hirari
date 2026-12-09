//! Pure Rust + Win32 + WebView2 multi-tab browser host (no desktop framework).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use hirari_dict::{DictLangMode, LookupRequest};
use hirari_reader::{
    ReaderDocument, ReaderOptions, WritingMode, extract_article, render_reader_html,
};
use serde_json::json;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_COLOR, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST, CreateCoreWebView2EnvironmentWithOptions,
    ICoreWebView2, ICoreWebView2_11, ICoreWebView2_13, ICoreWebView2Controller,
    ICoreWebView2Controller2, ICoreWebView2Environment, ICoreWebView2EnvironmentOptions,
    ICoreWebView2Profile3,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ContextMenuRequestedEventHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DocumentTitleChangedEventHandler,
    ExecuteScriptCompletedHandler, NavigationCompletedEventHandler, NewWindowRequestedEventHandler,
    SourceChangedEventHandler, WebMessageReceivedEventHandler, WebResourceRequestedEventHandler,
    take_pwstr,
};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, VK_CONTROL, VK_F5, VK_F6, VK_L, VK_LEFT, VK_MENU, VK_R, VK_RIGHT,
    VK_SHIFT, VK_T, VK_TAB, VK_W,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, HTCAPTION, IsZoomed, PostMessageW, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    SendMessageW, ShowWindow, WM_CLOSE, WM_NCLBUTTONDOWN,
};
use windows_core::{HSTRING, Interface, PCWSTR, PWSTR, w};

use crate::engine::{HirariCore, profile_dir};
use crate::ipc::{ChromeMessage, ContentMessage, TabSummary, parse_omnibox_url};
use crate::settings::{Theme, UserSettings};

const CHROME_HTML: &str = include_str!("../chrome/index.html");
const PANEL_HTML: &str = include_str!("../chrome/panel.html");
const START_HTML: &str = include_str!("../chrome/start.html");
const SETTINGS_HTML: &str = include_str!("../chrome/settings.html");
const CONTENT_INJECT_JS: &str = include_str!("../chrome/content_inject.js");

const CHROME_HEIGHT_DIP: i32 = 78;
const PANEL_WIDTH_DIP: i32 = 360;

pub struct Tab {
    pub id: u32,
    pub title: String,
    pub original_url: String,
    pub js_enabled: bool,
    pub is_settings_tab: bool,
    pub nav_seq: u64,
    pub reader_mode: Option<WritingMode>,
    pub cached_reader_doc: Option<ReaderDocument>,
    pub controller: ICoreWebView2Controller,
    pub webview: ICoreWebView2,
}

pub struct BrowserApp {
    pub hwnd: HWND,
    pub core: Rc<HirariCore>,
    pub settings: UserSettings,
    pub env: Option<ICoreWebView2Environment>,
    pub chrome_ctrl: Option<ICoreWebView2Controller>,
    pub chrome_wv: Option<ICoreWebView2>,
    pub panel_ctrl: Option<ICoreWebView2Controller>,
    pub panel_wv: Option<ICoreWebView2>,
    pub tabs: Vec<Tab>,
    pub active_tab_id: u32,
    pub next_tab_id: u32,
    pub panel_open: bool,
    pub focus_ring_idx: u8,
}

fn theme_str(t: Theme) -> &'static str {
    match t {
        Theme::Kinari => "kinari",
        Theme::Yodoku => "yodoku",
    }
}

fn themed_html(raw: &str, theme: Theme) -> String {
    if theme.is_dark() {
        raw.replace("data-theme=\"kinari\"", "data-theme=\"yodoku\"")
    } else {
        raw.to_string()
    }
}

fn apply_webview_bg(ctrl: &ICoreWebView2Controller, theme: Theme) {
    let color = if theme.is_dark() {
        COREWEBVIEW2_COLOR {
            A: 255,
            R: 0x16,
            G: 0x18,
            B: 0x1C,
        }
    } else {
        COREWEBVIEW2_COLOR {
            A: 255,
            R: 0xF4,
            G: 0xEF,
            B: 0xE6,
        }
    };
    if let Ok(ctrl2) = ctrl.cast::<ICoreWebView2Controller2>() {
        unsafe {
            let _ = ctrl2.SetDefaultBackgroundColor(color);
        }
    }
}

fn is_key_down(vk: u16) -> bool {
    unsafe { (GetKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

impl BrowserApp {
    pub fn new(hwnd: HWND, core: Rc<HirariCore>, settings: UserSettings) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            hwnd,
            core,
            settings,
            env: None,
            chrome_ctrl: None,
            chrome_wv: None,
            panel_ctrl: None,
            panel_wv: None,
            tabs: Vec::new(),
            active_tab_id: 0,
            next_tab_id: 1,
            panel_open: false,
            focus_ring_idx: 0,
        }))
    }

    pub fn close_webviews(&mut self) {
        for tab in self.tabs.drain(..) {
            unsafe {
                let _ = tab.controller.Close();
            }
        }
        if let Some(c) = self.panel_ctrl.take() {
            unsafe {
                let _ = c.Close();
            }
        }
        if let Some(c) = self.chrome_ctrl.take() {
            unsafe {
                let _ = c.Close();
            }
        }
    }

    pub fn init_webview2(app: Rc<RefCell<Self>>) {
        let hwnd = app.borrow().hwnd;
        let user_data = HSTRING::from(profile_dir().as_os_str());

        let options_impl = CoreWebView2EnvironmentOptions::default();
        unsafe {
            options_impl.set_additional_browser_arguments(
                "--disable-features=msEdgeAccountConsistency,msSmartScreenProtection".to_string(),
            );
        }
        let options: ICoreWebView2EnvironmentOptions = options_impl.into();

        let app_weak = Rc::downgrade(&app);
        let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, env_opt| {
                result?;
                let (Some(env), Some(app_rc)) = (env_opt, app_weak.upgrade()) else {
                    return Ok(());
                };
                app_rc.borrow_mut().env = Some(env.clone());
                Self::create_chrome_webview(Rc::clone(&app_rc), env.clone(), hwnd);
                Self::create_panel_webview(Rc::clone(&app_rc), env.clone(), hwnd);
                Self::create_tab(Rc::clone(&app_rc), None, true, false);
                Ok(())
            },
        ));

        unsafe {
            let _ = CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                PCWSTR(user_data.as_ptr()),
                &options,
                &env_handler,
            );
        }
    }

    fn dpi_scale(&self) -> f32 {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
    }

    /// Resizes Chrome, Side-Panel, and ONLY the active tab (background tabs resize lazily on switch).
    pub fn layout_all(&self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let scale = self.dpi_scale();
        let top_grip = if unsafe { IsZoomed(self.hwnd).as_bool() } {
            0
        } else {
            3
        };
        let chrome_h = top_grip + (CHROME_HEIGHT_DIP as f32 * scale).round() as i32;
        let panel_w = if self.panel_open {
            (PANEL_WIDTH_DIP as f32 * scale).round() as i32
        } else {
            0
        };

        let chrome_rect = RECT {
            left: 0,
            top: top_grip,
            right: rc.right,
            bottom: chrome_h.min(rc.bottom),
        };
        if let Some(ctrl) = &self.chrome_ctrl {
            unsafe {
                let _ = ctrl.SetBounds(chrome_rect);
                let _ = ctrl.SetIsVisible(true);
            }
        }

        let content_right = (rc.right - panel_w).max(0);
        let panel_rect = RECT {
            left: content_right,
            top: chrome_h,
            right: rc.right,
            bottom: rc.bottom,
        };
        if let Some(ctrl) = &self.panel_ctrl {
            unsafe {
                if self.panel_open {
                    let _ = ctrl.SetBounds(panel_rect);
                }
                let _ = ctrl.SetIsVisible(self.panel_open);
            }
        }

        let tab_rect = RECT {
            left: 0,
            top: chrome_h,
            right: content_right,
            bottom: rc.bottom,
        };
        for tab in &self.tabs {
            let visible = tab.id == self.active_tab_id;
            unsafe {
                if visible {
                    let _ = tab.controller.SetBounds(tab_rect);
                }
                let _ = tab.controller.SetIsVisible(visible);
            }
        }
    }

    fn post_prefs_to_webview(&self, wv: &ICoreWebView2, is_settings: bool) {
        let t = theme_str(self.settings.theme);
        let prefs = json!({
            "type": "hirari_prefs",
            "theme": t,
            "hoverHighlight": self.settings.hover_highlight,
        })
        .to_string();
        let h = HSTRING::from(prefs);
        unsafe {
            let _ = wv.PostWebMessageAsJson(PCWSTR(h.as_ptr()));
        }
        if is_settings {
            let smsg = json!({
                "type": "settings_state",
                "settings": self.settings,
            })
            .to_string();
            let sh = HSTRING::from(smsg);
            unsafe {
                let _ = wv.PostWebMessageAsJson(PCWSTR(sh.as_ptr()));
            }
        }
    }

    pub fn sync_theme_everywhere(&self) {
        let t = theme_str(self.settings.theme);
        if let Some(c) = &self.chrome_ctrl {
            apply_webview_bg(c, self.settings.theme);
        }
        if let Some(c) = &self.panel_ctrl {
            apply_webview_bg(c, self.settings.theme);
        }
        if let Some(panel) = &self.panel_wv {
            let msg = json!({ "type": "set_theme", "theme": t }).to_string();
            let h = HSTRING::from(msg);
            unsafe {
                let _ = panel.PostWebMessageAsJson(PCWSTR(h.as_ptr()));
            }
        }
        for tab in &self.tabs {
            apply_webview_bg(&tab.controller, self.settings.theme);
            self.post_prefs_to_webview(&tab.webview, tab.is_settings_tab);
            if let (Some(wm), Some(doc)) = (tab.reader_mode, &tab.cached_reader_doc) {
                let html = render_reader_html(
                    doc,
                    &ReaderOptions {
                        writing_mode: wm,
                        font: self.settings.reader_font,
                        font_size_px: self.settings.reader_font_size,
                        dark_theme: self.settings.theme.is_dark(),
                    },
                );
                let h = HSTRING::from(html);
                unsafe {
                    let _ = tab.webview.NavigateToString(PCWSTR(h.as_ptr()));
                }
            }
        }
        self.sync_chrome_state();
    }

    pub fn sync_chrome_state(&self) {
        let Some(chrome_wv) = &self.chrome_wv else {
            return;
        };
        let tabs: Vec<TabSummary> = self
            .tabs
            .iter()
            .map(|t| TabSummary {
                id: t.id,
                title: t.title.clone(),
                url: t.original_url.clone(),
            })
            .collect();
        let active = self.tabs.iter().find(|t| t.id == self.active_tab_id);
        let js_enabled = active.map(|t| t.js_enabled).unwrap_or(true);
        let reader_mode = active.and_then(|t| t.reader_mode);

        let payload = json!({
            "type": "chrome_state",
            "tabs": tabs,
            "activeId": self.active_tab_id,
            "jsEnabled": js_enabled,
            "panelOpen": self.panel_open,
            "readerMode": reader_mode,
            "theme": theme_str(self.settings.theme),
        })
        .to_string();
        let h = HSTRING::from(payload);
        unsafe {
            let _ = chrome_wv.PostWebMessageAsJson(PCWSTR(h.as_ptr()));
        }
    }

    /// Attaches global browser keyboard shortcuts using a Weak reference (no Rc cycles).
    fn attach_accelerators(app_weak: Weak<RefCell<Self>>, ctrl: &ICoreWebView2Controller) {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_ctrl, args_opt| {
            let (Some(args), Some(app)) = (args_opt, app_weak.upgrade()) else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
            let mut vkey = 0u32;
            unsafe {
                args.KeyEventKind(&mut kind)?;
                args.VirtualKey(&mut vkey)?;
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }

            let ctrl_down = is_key_down(VK_CONTROL.0);
            let shift_down = is_key_down(VK_SHIFT.0);
            let alt_down = is_key_down(VK_MENU.0);
            let vk = vkey as u16;
            let mut handled = true;

            if ctrl_down && vk == VK_T.0 {
                Self::create_tab(Rc::clone(&app), None, true, false);
            } else if ctrl_down && vk == VK_W.0 {
                let id = app.borrow().active_tab_id;
                Self::handle_chrome_message(Rc::clone(&app), ChromeMessage::TabClose { tab_id: id });
            } else if ctrl_down && vk == VK_TAB.0 {
                Self::cycle_tab(Rc::clone(&app), if shift_down { -1 } else { 1 });
            } else if ctrl_down && vk == VK_L.0 {
                Self::focus_omnibox(Rc::clone(&app));
            } else if (ctrl_down && vk == VK_R.0) || vk == VK_F5.0 {
                Self::handle_chrome_message(Rc::clone(&app), ChromeMessage::NavReload);
            } else if alt_down && vk == VK_LEFT.0 {
                Self::handle_chrome_message(Rc::clone(&app), ChromeMessage::NavBack);
            } else if alt_down && vk == VK_RIGHT.0 {
                Self::handle_chrome_message(Rc::clone(&app), ChromeMessage::NavForward);
            } else if vk == VK_F6.0 {
                Self::cycle_pane_focus(Rc::clone(&app));
            } else {
                handled = false;
            }

            if handled {
                unsafe {
                    let _ = args.SetHandled(true);
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            let _ = ctrl.add_AcceleratorKeyPressed(&handler, &mut token);
        }
    }

    /// Moves keyboard focus into the active tab's WebView2 (falling back to chrome)
    /// when the top-level Win32 window gains focus (e.g., via Alt+Tab).
    pub fn focus_active(&self) {
        let target = self
            .tabs
            .iter()
            .find(|t| t.id == self.active_tab_id)
            .map(|t| t.controller.clone())
            .or_else(|| self.chrome_ctrl.clone());
        if let Some(ctrl) = target {
            unsafe {
                let _ = ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
    }

    fn focus_omnibox(app: Rc<RefCell<Self>>) {
        let (ctrl, wv) = {
            let st = app.borrow();
            (st.chrome_ctrl.clone(), st.chrome_wv.clone())
        };
        if let Some(ctrl) = ctrl {
            unsafe {
                let _ = ctrl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
        if let Some(wv) = wv {
            let h = HSTRING::from(r#"{"type":"focus_omnibox"}"#);
            unsafe {
                let _ = wv.PostWebMessageAsJson(PCWSTR(h.as_ptr()));
            }
        }
    }

    fn cycle_pane_focus(app: Rc<RefCell<Self>>) {
        let target_ctrl = {
            let mut st = app.borrow_mut();
            let slots = if st.panel_open { 3 } else { 2 };
            st.focus_ring_idx = (st.focus_ring_idx + 1) % slots;
            match st.focus_ring_idx {
                0 => st.chrome_ctrl.clone(),
                1 => st
                    .tabs
                    .iter()
                    .find(|t| t.id == st.active_tab_id)
                    .map(|t| t.controller.clone()),
                _ => st.panel_ctrl.clone(),
            }
        };
        if let Some(c) = target_ctrl {
            unsafe {
                let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
    }

    fn cycle_tab(app: Rc<RefCell<Self>>, delta: isize) {
        let mut st = app.borrow_mut();
        if st.tabs.len() <= 1 {
            return;
        }
        if let Some(pos) = st.tabs.iter().position(|t| t.id == st.active_tab_id) {
            let len = st.tabs.len() as isize;
            let next = ((pos as isize + delta).rem_euclid(len)) as usize;
            st.active_tab_id = st.tabs[next].id;
            st.layout_all();
            st.sync_chrome_state();
        }
    }

    /// Prunes Edge-specific bloat/disabled items (Share, Web Capture, Read Aloud, etc.) from right-click menu.
    fn attach_context_menu_pruner(wv: &ICoreWebView2) {
        let Ok(wv11) = wv.cast::<ICoreWebView2_11>() else {
            return;
        };
        let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_wv, args_opt| {
            let Some(args) = args_opt else {
                return Ok(());
            };
            let Ok(items) = (unsafe { args.MenuItems() }) else {
                return Ok(());
            };
            let mut count = 0u32;
            if unsafe { items.Count(&mut count) }.is_err() {
                return Ok(());
            }
            for idx in (0..count).rev() {
                let Ok(item) = (unsafe { items.GetValueAtIndex(idx) }) else {
                    continue;
                };
                let mut name_pw = PWSTR::null();
                if unsafe { item.Name(&mut name_pw) }.is_ok() {
                    let name = take_pwstr(name_pw);
                    if matches!(
                        name.as_str(),
                        "share"
                            | "webCapture"
                            | "webSelect"
                            | "readAloud"
                            | "createQrCode"
                            | "moreTools"
                            | "other"
                            | "emoji"
                            | "saveAs"
                    ) {
                        unsafe {
                            let _ = items.RemoveValueAtIndex(idx);
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            let _ = wv11.add_ContextMenuRequested(&handler, &mut token);
        }
    }

    fn create_chrome_webview(app: Rc<RefCell<Self>>, env: ICoreWebView2Environment, hwnd: HWND) {
        let app_weak = Rc::downgrade(&app);
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, ctrl_opt| {
                result?;
                let (Some(ctrl), Some(app_cb)) = (ctrl_opt, app_weak.upgrade()) else {
                    return Ok(());
                };
                let theme = app_cb.borrow().settings.theme;
                apply_webview_bg(&ctrl, theme);
                Self::attach_accelerators(Rc::downgrade(&app_cb), &ctrl);
                let wv = unsafe { ctrl.CoreWebView2()? };

                let msg_weak = Rc::downgrade(&app_cb);
                let msg_handler = WebMessageReceivedEventHandler::create(Box::new(
                    move |_wv, args_opt| {
                        let (Some(args), Some(app_msg)) = (args_opt, msg_weak.upgrade()) else {
                            return Ok(());
                        };
                        let mut raw = PWSTR::null();
                        unsafe { args.WebMessageAsJson(&mut raw)? };
                        let json_str = take_pwstr(raw);
                        if let Ok(msg) = serde_json::from_str::<ChromeMessage>(&json_str) {
                            Self::handle_chrome_message(app_msg, msg);
                        }
                        Ok(())
                    },
                ));
                let mut token = 0i64;
                let html_str = themed_html(CHROME_HTML, theme);
                unsafe {
                    wv.add_WebMessageReceived(&msg_handler, &mut token)?;
                }

                {
                    let mut st = app_cb.borrow_mut();
                    st.chrome_ctrl = Some(ctrl);
                    st.chrome_wv = Some(wv.clone());
                    st.layout_all();
                }

                let html = HSTRING::from(html_str);
                unsafe {
                    wv.NavigateToString(PCWSTR(html.as_ptr()))?;
                }
                Ok(())
            },
        ));
        unsafe {
            let _ = env.CreateCoreWebView2Controller(hwnd, &handler);
        }
    }

    fn create_panel_webview(app: Rc<RefCell<Self>>, env: ICoreWebView2Environment, hwnd: HWND) {
        let app_weak = Rc::downgrade(&app);
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, ctrl_opt| {
                result?;
                let (Some(ctrl), Some(app_cb)) = (ctrl_opt, app_weak.upgrade()) else {
                    return Ok(());
                };
                let theme = app_cb.borrow().settings.theme;
                apply_webview_bg(&ctrl, theme);
                Self::attach_accelerators(Rc::downgrade(&app_cb), &ctrl);
                let wv = unsafe { ctrl.CoreWebView2()? };

                let msg_weak = Rc::downgrade(&app_cb);
                let msg_handler = WebMessageReceivedEventHandler::create(Box::new(
                    move |_wv, args_opt| {
                        let (Some(args), Some(app_msg)) = (args_opt, msg_weak.upgrade()) else {
                            return Ok(());
                        };
                        let mut raw = PWSTR::null();
                        unsafe { args.WebMessageAsJson(&mut raw)? };
                        let json_str = take_pwstr(raw);
                        if let Ok(msg) = serde_json::from_str::<ChromeMessage>(&json_str) {
                            Self::handle_chrome_message(app_msg, msg);
                        }
                        Ok(())
                    },
                ));
                let mut token = 0i64;
                let html_str = themed_html(PANEL_HTML, theme);
                unsafe {
                    wv.add_WebMessageReceived(&msg_handler, &mut token)?;
                }

                {
                    let mut st = app_cb.borrow_mut();
                    st.panel_ctrl = Some(ctrl);
                    st.panel_wv = Some(wv.clone());
                    st.layout_all();
                }

                let html = HSTRING::from(html_str);
                unsafe {
                    wv.NavigateToString(PCWSTR(html.as_ptr()))?;
                }
                Ok(())
            },
        ));
        unsafe {
            let _ = env.CreateCoreWebView2Controller(hwnd, &handler);
        }
    }

    pub fn create_tab(
        app: Rc<RefCell<Self>>,
        initial_url: Option<String>,
        activate: bool,
        is_settings: bool,
    ) {
        let (env, hwnd, tab_id) = {
            let mut st = app.borrow_mut();
            let Some(env) = st.env.clone() else {
                return;
            };
            let id = st.next_tab_id;
            st.next_tab_id += 1;
            (env, st.hwnd, id)
        };

        let app_weak = Rc::downgrade(&app);
        let env_for_req = env.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, ctrl_opt| {
                result?;
                let (Some(ctrl), Some(app_cb)) = (ctrl_opt, app_weak.upgrade()) else {
                    return Ok(());
                };
                let (theme, default_js) = {
                    let st = app_cb.borrow();
                    (st.settings.theme, st.settings.default_js_enabled)
                };
                apply_webview_bg(&ctrl, theme);
                Self::attach_accelerators(Rc::downgrade(&app_cb), &ctrl);
                let wv = unsafe { ctrl.CoreWebView2()? };

                // 1. Strict tracking prevention & clean context menu
                if let Ok(wv13) = wv.cast::<ICoreWebView2_13>()
                    && let Ok(profile) = unsafe { wv13.Profile() }
                    && let Ok(profile3) = profile.cast::<ICoreWebView2Profile3>()
                {
                    unsafe {
                        let _ = profile3.SetPreferredTrackingPreventionLevel(
                            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
                        );
                    }
                }
                if let Ok(settings) = unsafe { wv.Settings() } {
                    unsafe {
                        let _ = settings.SetIsStatusBarEnabled(false);
                        let _ = settings.SetAreDefaultContextMenusEnabled(true);
                    }
                }
                Self::attach_context_menu_pruner(&wv);

                // 2. Network-level adblock + JS-OFF blocker (short-circuits non-http(s), zero-alloc strings)
                unsafe {
                    let _ = wv.AddWebResourceRequestedFilter(
                        w!("*"),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    );
                }
                let net_weak = Rc::downgrade(&app_cb);
                let env_net = env_for_req.clone();
                let net_handler = WebResourceRequestedEventHandler::create(Box::new(
                    move |_wv, args_opt| {
                        let (Some(args), Some(app_net)) = (args_opt, net_weak.upgrade()) else {
                            return Ok(());
                        };
                        let req = unsafe { args.Request()? };
                        let mut uri_pw = PWSTR::null();
                        unsafe { req.Uri(&mut uri_pw)? };
                        let uri = take_pwstr(uri_pw);

                        // Fast path: skip data:, blob:, about:, etc.
                        if !uri.starts_with("http://") && !uri.starts_with("https://") {
                            return Ok(());
                        }

                        let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                        unsafe { args.ResourceContext(&mut ctx)? };

                        let should_block = {
                            let st = app_net.borrow();
                            let tab_opt = st.tabs.iter().find(|t| t.id == tab_id);
                            let js_enabled = tab_opt.map(|t| t.js_enabled).unwrap_or(true);
                            let source_url = tab_opt
                                .map(|t| t.original_url.as_str())
                                .unwrap_or("");

                            if !js_enabled && ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
                                true
                            } else if let Some(ab) = &st.core.adblock {
                                let res_type = match ctx {
                                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "document",
                                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST => "xhr",
                                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "fetch",
                                    _ => "other",
                                };
                                ab.check_request(&uri, source_url, res_type)
                            } else {
                                false
                            }
                        };

                        if should_block
                            && let Ok(resp) = unsafe {
                                env_net.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))
                            }
                        {
                            unsafe {
                                let _ = args.SetResponse(&resp);
                            }
                        }
                        Ok(())
                    },
                ));
                let mut net_token = 0i64;
                unsafe {
                    wv.add_WebResourceRequested(&net_handler, &mut net_token)?;
                }

                // 3. NewWindowRequested -> open in new Hirari tab
                let nw_weak = Rc::downgrade(&app_cb);
                let nw_handler = NewWindowRequestedEventHandler::create(Box::new(
                    move |_wv, args_opt| {
                        let (Some(args), Some(app_nw)) = (args_opt, nw_weak.upgrade()) else {
                            return Ok(());
                        };
                        let mut uri_pw = PWSTR::null();
                        unsafe {
                            args.Uri(&mut uri_pw)?;
                            args.SetHandled(true)?;
                        }
                        let uri = take_pwstr(uri_pw);
                        if !uri.is_empty() {
                            Self::create_tab(app_nw, Some(uri), true, false);
                        }
                        Ok(())
                    },
                ));
                let mut nw_token = 0i64;
                unsafe {
                    wv.add_NewWindowRequested(&nw_handler, &mut nw_token)?;
                }

                // 4. Title & URL sync (preserve original_url while in Reader Mode!)
                let title_weak = Rc::downgrade(&app_cb);
                let title_handler = DocumentTitleChangedEventHandler::create(Box::new(
                    move |wv_opt, _args| {
                        let (Some(w), Some(app_title)) = (wv_opt, title_weak.upgrade()) else {
                            return Ok(());
                        };
                        let mut t_pw = PWSTR::null();
                        if unsafe { w.DocumentTitle(&mut t_pw) }.is_ok() {
                            let title = take_pwstr(t_pw);
                            let mut st = app_title.borrow_mut();
                            if let Some(tab) = st.tabs.iter_mut().find(|t| t.id == tab_id) {
                                tab.title = title;
                            }
                            st.sync_chrome_state();
                        }
                        Ok(())
                    },
                ));
                let mut title_token = 0i64;
                unsafe {
                    wv.add_DocumentTitleChanged(&title_handler, &mut title_token)?;
                }

                let src_weak = Rc::downgrade(&app_cb);
                let src_handler = SourceChangedEventHandler::create(Box::new(
                    move |wv_opt, _args| {
                        let (Some(w), Some(app_src)) = (wv_opt, src_weak.upgrade()) else {
                            return Ok(());
                        };
                        let mut s_pw = PWSTR::null();
                        if unsafe { w.Source(&mut s_pw) }.is_ok() {
                            let url = take_pwstr(s_pw);
                            let mut st = app_src.borrow_mut();
                            if let Some(tab) = st.tabs.iter_mut().find(|t| t.id == tab_id)
                                && !tab.is_settings_tab
                                && tab.reader_mode.is_none()
                            {
                                tab.original_url = url;
                                tab.cached_reader_doc = None;
                                tab.nav_seq = tab.nav_seq.wrapping_add(1);
                            }
                            st.sync_chrome_state();
                        }
                        Ok(())
                    },
                ));
                let mut src_token = 0i64;
                unsafe {
                    wv.add_SourceChanged(&src_handler, &mut src_token)?;
                }

                // 5. Sync theme/prefs after every navigation completes
                let nav_weak = Rc::downgrade(&app_cb);
                let nav_done = NavigationCompletedEventHandler::create(Box::new(
                    move |wv_opt, _args| {
                        let (Some(w), Some(app_nav)) = (wv_opt, nav_weak.upgrade()) else {
                            return Ok(());
                        };
                        let st = app_nav.borrow();
                        let is_set = st
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| t.is_settings_tab)
                            .unwrap_or(false);
                        st.post_prefs_to_webview(&w, is_set);
                        Ok(())
                    },
                ));
                let mut nav_token = 0i64;
                unsafe {
                    wv.add_NavigationCompleted(&nav_done, &mut nav_token)?;
                }

                // 6. Channel A (Untrusted webpage): STRICTLY read-only lookup & middle-click bg link
                let msg_weak = Rc::downgrade(&app_cb);
                let msg_handler = WebMessageReceivedEventHandler::create(Box::new(
                    move |wv_opt, args_opt| {
                        let (Some(w), Some(args), Some(app_msg)) =
                            (wv_opt, args_opt, msg_weak.upgrade())
                        else {
                            return Ok(());
                        };
                        let mut raw = PWSTR::null();
                        unsafe { args.WebMessageAsJson(&mut raw)? };
                        let json_str = take_pwstr(raw);

                        let is_set_tab = app_msg
                            .borrow()
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| t.is_settings_tab)
                            .unwrap_or(false);
                        if is_set_tab
                            && let Ok(ChromeMessage::UpdateSettings { settings }) =
                                serde_json::from_str::<ChromeMessage>(&json_str)
                        {
                            Self::handle_chrome_message(
                                app_msg,
                                ChromeMessage::UpdateSettings { settings },
                            );
                            return Ok(());
                        }

                        match serde_json::from_str::<ContentMessage>(&json_str) {
                            Ok(ContentMessage::Lookup {
                                req_id,
                                sentence,
                                char_offset,
                                pin_to_panel,
                            }) => {
                                let core = Rc::clone(&app_msg.borrow().core);
                                let data = if let (Some(tok), Some(dict)) =
                                    (core.tokenizer(), &core.dict)
                                {
                                    dict.lookup_in_context(
                                        tok,
                                        &LookupRequest {
                                            sentence,
                                            char_offset,
                                            mode: if pin_to_panel {
                                                DictLangMode::Both
                                            } else {
                                                DictLangMode::En
                                            },
                                            max_examples: if pin_to_panel { 3 } else { 0 },
                                            include_kanji: pin_to_panel,
                                        },
                                    )
                                    .ok()
                                    .flatten()
                                } else {
                                    None
                                };

                                let resp = json!({
                                    "type": "lookup_result",
                                    "reqId": req_id,
                                    "data": data,
                                })
                                .to_string();
                                let h = HSTRING::from(resp);
                                unsafe {
                                    let _ = w.PostWebMessageAsJson(PCWSTR(h.as_ptr()));
                                }

                                if pin_to_panel && data.is_some() {
                                    let panel_wv = {
                                        let mut st = app_msg.borrow_mut();
                                        st.panel_open = true;
                                        st.layout_all();
                                        st.sync_chrome_state();
                                        st.panel_wv.clone()
                                    };
                                    if let Some(panel_wv) = panel_wv {
                                        let p_msg = json!({
                                            "type": "panel_lookup",
                                            "data": data,
                                        })
                                        .to_string();
                                        let ph = HSTRING::from(p_msg);
                                        unsafe {
                                            let _ =
                                                panel_wv.PostWebMessageAsJson(PCWSTR(ph.as_ptr()));
                                        }
                                    }
                                }
                            }
                            Ok(ContentMessage::OpenLinkBg { url }) => {
                                if url.starts_with("http://") || url.starts_with("https://") {
                                    Self::create_tab(app_msg, Some(url), false, false);
                                }
                            }
                            Err(_) => {}
                        }
                        Ok(())
                    },
                ));
                let mut msg_token = 0i64;
                unsafe {
                    wv.add_WebMessageReceived(&msg_handler, &mut msg_token)?;
                }

                // 7. Inject immersion overlay before every document is created
                let inject = HSTRING::from(CONTENT_INJECT_JS);
                unsafe {
                    let _ = wv.AddScriptToExecuteOnDocumentCreated(PCWSTR(inject.as_ptr()), None);
                }

                // 8. Register Tab in `st.tabs` STRICTLY BEFORE calling Navigate so the very first
                //    WebResourceRequested sees `js_enabled` and `original_url` (no startup race!).
                let (title, url_display) = if is_settings {
                    ("設定・情報".to_string(), "hirari://settings".to_string())
                } else {
                    match &initial_url {
                        Some(u) if !u.is_empty() => ("読み込み中…".to_string(), u.clone()),
                        _ => ("ひらり".to_string(), "about:blank".to_string()),
                    }
                };

                {
                    let mut st = app_cb.borrow_mut();
                    st.tabs.push(Tab {
                        id: tab_id,
                        title,
                        original_url: url_display,
                        js_enabled: default_js,
                        is_settings_tab: is_settings,
                        nav_seq: 1,
                        reader_mode: None,
                        cached_reader_doc: None,
                        controller: ctrl,
                        webview: wv.clone(),
                    });
                    if activate || st.active_tab_id == 0 {
                        st.active_tab_id = tab_id;
                    }
                    st.layout_all();
                    st.sync_chrome_state();
                }

                // 9. Now navigate (outside any RefCell borrow!)
                if is_settings {
                    let hs = HSTRING::from(themed_html(SETTINGS_HTML, theme));
                    unsafe {
                        let _ = wv.NavigateToString(PCWSTR(hs.as_ptr()));
                    }
                } else if let Some(u) = initial_url.filter(|s| !s.is_empty()) {
                    let hu = HSTRING::from(u.as_str());
                    unsafe {
                        let _ = wv.Navigate(PCWSTR(hu.as_ptr()));
                    }
                } else {
                    let hs = HSTRING::from(themed_html(START_HTML, theme));
                    unsafe {
                        let _ = wv.NavigateToString(PCWSTR(hs.as_ptr()));
                    }
                }
                Ok(())
            },
        ));

        unsafe {
            let _ = env.CreateCoreWebView2Controller(hwnd, &handler);
        }
    }

    fn handle_chrome_message(app: Rc<RefCell<Self>>, msg: ChromeMessage) {
        match msg {
            ChromeMessage::ChromeReady => {
                app.borrow().sync_chrome_state();
            }
            ChromeMessage::PanelReady => {
                app.borrow().sync_theme_everywhere();
            }
            ChromeMessage::TabNew { url } => {
                let opt = if url.is_empty() { None } else { Some(url) };
                Self::create_tab(app, opt, true, false);
            }
            ChromeMessage::TabSwitch { tab_id } => {
                let mut st = app.borrow_mut();
                if st.tabs.iter().any(|t| t.id == tab_id) {
                    st.active_tab_id = tab_id;
                    st.layout_all();
                    st.sync_chrome_state();
                }
            }
            ChromeMessage::TabClose { tab_id } => {
                let (removed_ctrl, should_spawn_new) = {
                    let mut st = app.borrow_mut();
                    let ctrl = if let Some(pos) = st.tabs.iter().position(|t| t.id == tab_id) {
                        let tab = st.tabs.remove(pos);
                        if st.active_tab_id == tab_id {
                            let next_idx = pos.min(st.tabs.len().saturating_sub(1));
                            st.active_tab_id = st.tabs.get(next_idx).map(|t| t.id).unwrap_or(0);
                        }
                        st.layout_all();
                        st.sync_chrome_state();
                        Some(tab.controller)
                    } else {
                        None
                    };
                    (ctrl, st.tabs.is_empty())
                };
                // Close COM controller strictly AFTER dropping RefCell borrow.
                if let Some(ctrl) = removed_ctrl {
                    unsafe {
                        let _ = ctrl.Close();
                    }
                }
                if should_spawn_new {
                    Self::create_tab(app, None, true, false);
                }
            }
            ChromeMessage::TabReorder { from_id, to_id } => {
                let mut st = app.borrow_mut();
                if let (Some(from_idx), Some(to_idx)) = (
                    st.tabs.iter().position(|t| t.id == from_id),
                    st.tabs.iter().position(|t| t.id == to_id),
                ) {
                    let tab = st.tabs.remove(from_idx);
                    st.tabs.insert(to_idx, tab);
                    st.sync_chrome_state();
                }
            }
            ChromeMessage::Navigate { input } => {
                if let Some(url) = parse_omnibox_url(&input) {
                    if url == "hirari://settings" || url == "hirari://about" {
                        Self::open_or_focus_settings(app);
                        return;
                    }
                    let wv_opt = {
                        let mut st = app.borrow_mut();
                        let active_id = st.active_tab_id;
                        let wv = st.tabs.iter_mut().find(|t| t.id == active_id).map(|tab| {
                            tab.is_settings_tab = false;
                            tab.reader_mode = None;
                            tab.cached_reader_doc = None;
                            tab.original_url = url.clone();
                            tab.nav_seq = tab.nav_seq.wrapping_add(1);
                            tab.webview.clone()
                        });
                        st.sync_chrome_state();
                        wv
                    };
                    if let Some(wv) = wv_opt {
                        let h = HSTRING::from(url);
                        unsafe {
                            let _ = wv.Navigate(PCWSTR(h.as_ptr()));
                        }
                    }
                } else {
                    Self::run_dict_search(app, input);
                }
            }
            ChromeMessage::NavBack => {
                let wv = {
                    let st = app.borrow();
                    st.tabs
                        .iter()
                        .find(|t| t.id == st.active_tab_id)
                        .map(|t| t.webview.clone())
                };
                if let Some(wv) = wv {
                    unsafe {
                        let _ = wv.GoBack();
                    }
                }
            }
            ChromeMessage::NavForward => {
                let wv = {
                    let st = app.borrow();
                    st.tabs
                        .iter()
                        .find(|t| t.id == st.active_tab_id)
                        .map(|t| t.webview.clone())
                };
                if let Some(wv) = wv {
                    unsafe {
                        let _ = wv.GoForward();
                    }
                }
            }
            ChromeMessage::NavReload => {
                let action = {
                    let mut st = app.borrow_mut();
                    let active_id = st.active_tab_id;
                    let theme = st.settings.theme;
                    let res = st.tabs.iter_mut().find(|t| t.id == active_id).map(|tab| {
                        tab.nav_seq = tab.nav_seq.wrapping_add(1);
                        if tab.reader_mode.is_some() {
                            tab.reader_mode = None;
                            tab.cached_reader_doc = None;
                            (tab.webview.clone(), Some((tab.original_url.clone(), theme)))
                        } else {
                            (tab.webview.clone(), None)
                        }
                    });
                    st.sync_chrome_state();
                    res
                };
                if let Some((wv, restore)) = action {
                    if let Some((orig_url, theme)) = restore {
                        Self::navigate_webview_to_original(&wv, &orig_url, theme);
                    } else {
                        unsafe {
                            let _ = wv.Reload();
                        }
                    }
                }
            }
            ChromeMessage::ToggleJs { enabled } => {
                let wv = {
                    let mut st = app.borrow_mut();
                    let active_id = st.active_tab_id;
                    let wv = st.tabs.iter_mut().find(|t| t.id == active_id).map(|tab| {
                        tab.js_enabled = enabled;
                        tab.webview.clone()
                    });
                    st.sync_chrome_state();
                    wv
                };
                if let Some(wv) = wv {
                    unsafe {
                        let _ = wv.Reload();
                    }
                }
            }
            ChromeMessage::ToggleReader { writing_mode } => {
                Self::toggle_reader_mode(app, writing_mode);
            }
            ChromeMessage::TogglePanel => {
                let mut st = app.borrow_mut();
                st.panel_open = !st.panel_open;
                st.layout_all();
                st.sync_chrome_state();
            }
            ChromeMessage::OpenSettings => {
                Self::open_or_focus_settings(app);
            }
            ChromeMessage::UpdateSettings { settings } => {
                settings.save();
                let mut st = app.borrow_mut();
                st.settings = settings;
                st.sync_theme_everywhere();
            }
            ChromeMessage::DictSearch { query } => {
                Self::run_dict_search(app, query);
            }
            ChromeMessage::WindowMinimize => {
                let hwnd = app.borrow().hwnd;
                unsafe {
                    let _ = ShowWindow(hwnd, SW_MINIMIZE);
                }
            }
            ChromeMessage::WindowToggleMaximize => {
                let hwnd = app.borrow().hwnd;
                unsafe {
                    if IsZoomed(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    } else {
                        let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                    }
                }
            }
            ChromeMessage::WindowClose => {
                let hwnd = app.borrow().hwnd;
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            ChromeMessage::WindowDrag => {
                let hwnd = app.borrow().hwnd;
                unsafe {
                    let _ = ReleaseCapture();
                    let _ = SendMessageW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        Some(WPARAM(HTCAPTION as usize)),
                        Some(LPARAM(0)),
                    );
                }
            }
        }
    }

    fn open_or_focus_settings(app: Rc<RefCell<Self>>) {
        let existing_id = app
            .borrow()
            .tabs
            .iter()
            .find(|t| t.is_settings_tab)
            .map(|t| t.id);
        if let Some(id) = existing_id {
            let mut st = app.borrow_mut();
            st.active_tab_id = id;
            st.layout_all();
            st.sync_chrome_state();
            if let Some(t) = st.tabs.iter().find(|t| t.id == id) {
                st.post_prefs_to_webview(&t.webview, true);
            }
        } else {
            Self::create_tab(app, None, true, true);
        }
    }

    fn navigate_webview_to_original(wv: &ICoreWebView2, original_url: &str, theme: Theme) {
        if original_url.is_empty() || original_url == "about:blank" {
            let hs = HSTRING::from(themed_html(START_HTML, theme));
            unsafe {
                let _ = wv.NavigateToString(PCWSTR(hs.as_ptr()));
            }
        } else {
            let hu = HSTRING::from(original_url);
            unsafe {
                let _ = wv.Navigate(PCWSTR(hu.as_ptr()));
            }
        }
    }

    fn run_dict_search(app: Rc<RefCell<Self>>, query: String) {
        let (core, panel_wv) = {
            let mut st = app.borrow_mut();
            st.panel_open = true;
            st.layout_all();
            st.sync_chrome_state();
            (Rc::clone(&st.core), st.panel_wv.clone())
        };

        let entries = if let Some(dict) = &core.dict {
            dict.search(&query, DictLangMode::Both, 50)
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        if let Some(panel_wv) = panel_wv {
            let msg = json!({
                "type": "panel_search",
                "query": query,
                "entries": entries,
            })
            .to_string();
            let h = HSTRING::from(msg);
            unsafe {
                let _ = panel_wv.PostWebMessageAsJson(PCWSTR(h.as_ptr()));
            }
        }
    }

    fn toggle_reader_mode(app: Rc<RefCell<Self>>, requested_mode: WritingMode) {
        let (tab_id, wv, source_url, expected_nav_seq, current_mode, cached_doc, opts, theme) = {
            let st = app.borrow();
            let Some(tab) = st.tabs.iter().find(|t| t.id == st.active_tab_id) else {
                return;
            };
            if tab.is_settings_tab {
                return;
            }
            let opts = ReaderOptions {
                writing_mode: requested_mode,
                font: st.settings.reader_font,
                font_size_px: st.settings.reader_font_size,
                dark_theme: st.settings.theme.is_dark(),
            };
            (
                tab.id,
                tab.webview.clone(),
                tab.original_url.clone(),
                tab.nav_seq,
                tab.reader_mode,
                tab.cached_reader_doc.clone(),
                opts,
                st.settings.theme,
            )
        };

        // Case 1: Clicking the currently active Reader button -> EXIT Reader mode cleanly!
        if current_mode == Some(requested_mode) {
            {
                let mut st = app.borrow_mut();
                if let Some(tab) = st.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.reader_mode = None;
                }
                st.sync_chrome_state();
            }
            Self::navigate_webview_to_original(&wv, &source_url, theme);
            return;
        }

        // Case 2: Switching Horizontal <-> Vertical -> re-render CACHED ReaderDocument
        if let Some(doc) = cached_doc {
            let html = render_reader_html(&doc, &opts);
            {
                let mut st = app.borrow_mut();
                if let Some(tab) = st.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.reader_mode = Some(requested_mode);
                }
                st.sync_chrome_state();
            }
            let h = HSTRING::from(html);
            unsafe {
                let _ = wv.NavigateToString(PCWSTR(h.as_ptr()));
            }
            return;
        }

        // Case 3: Entering Reader mode from a live webpage -> extract once and cache!
        // Verify `nav_seq` still matches when async ExecuteScript returns (prevents stale overwrites).
        let app_weak = Rc::downgrade(&app);
        let wv_cb = wv.clone();
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |res, json_str| {
            res?;
            let Some(app_cb) = app_weak.upgrade() else {
                return Ok(());
            };
            if let Ok(raw_html) = serde_json::from_str::<String>(&json_str)
                && let Ok(doc) = extract_article(&raw_html, &source_url)
            {
                let html = render_reader_html(&doc, &opts);
                let still_valid = {
                    let mut st = app_cb.borrow_mut();
                    if let Some(tab) = st.tabs.iter_mut().find(|t| t.id == tab_id)
                        && tab.nav_seq == expected_nav_seq
                    {
                        tab.reader_mode = Some(requested_mode);
                        tab.cached_reader_doc = Some(doc);
                        st.sync_chrome_state();
                        true
                    } else {
                        false
                    }
                };
                if still_valid {
                    let h = HSTRING::from(html);
                    unsafe {
                        let _ = wv_cb.NavigateToString(PCWSTR(h.as_ptr()));
                    }
                }
            }
            Ok(())
        }));

        let script = HSTRING::from("document.documentElement.outerHTML");
        unsafe {
            let _ = wv.ExecuteScript(PCWSTR(script.as_ptr()), &handler);
        }
    }
}
