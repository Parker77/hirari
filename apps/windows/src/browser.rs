//! Pure Rust + Win32 + WebView2 multi-tab browser host (no desktop framework).

use std::cell::RefCell;
use std::rc::Rc;

use hirari_dict::{DictLangMode, LookupRequest};
use hirari_reader::{ReaderOptions, WritingMode, extract_article, render_reader_html};
use serde_json::json;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2_13,
    ICoreWebView2Controller, ICoreWebView2Environment, ICoreWebView2EnvironmentOptions,
    ICoreWebView2Profile3,
};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DocumentTitleChangedEventHandler,
    ExecuteScriptCompletedHandler, NewWindowRequestedEventHandler, SourceChangedEventHandler,
    WebMessageReceivedEventHandler, WebResourceRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_core::{HSTRING, Interface, PCWSTR, PWSTR};

use crate::engine::{HirariCore, profile_dir};
use crate::ipc::{ChromeMessage, ContentMessage, TabSummary, parse_omnibox_url};

const CHROME_HTML: &str = include_str!("../chrome/index.html");
const PANEL_HTML: &str = include_str!("../chrome/panel.html");
const START_HTML: &str = include_str!("../chrome/start.html");
const CONTENT_INJECT_JS: &str = include_str!("../chrome/content_inject.js");

const CHROME_HEIGHT_DIP: i32 = 76;
const PANEL_WIDTH_DIP: i32 = 360;

pub struct Tab {
    pub id: u32,
    pub title: String,
    pub url: String,
    pub js_enabled: bool,
    pub controller: ICoreWebView2Controller,
    pub webview: ICoreWebView2,
}

pub struct BrowserApp {
    pub hwnd: HWND,
    pub core: Rc<HirariCore>,
    pub env: Option<ICoreWebView2Environment>,
    pub chrome_ctrl: Option<ICoreWebView2Controller>,
    pub chrome_wv: Option<ICoreWebView2>,
    pub panel_ctrl: Option<ICoreWebView2Controller>,
    pub panel_wv: Option<ICoreWebView2>,
    pub tabs: Vec<Tab>,
    pub active_tab_id: u32,
    pub next_tab_id: u32,
    pub panel_open: bool,
    pub dict_mode: DictLangMode,
}

impl BrowserApp {
    pub fn new(hwnd: HWND, core: Rc<HirariCore>) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            hwnd,
            core,
            env: None,
            chrome_ctrl: None,
            chrome_wv: None,
            panel_ctrl: None,
            panel_wv: None,
            tabs: Vec::new(),
            active_tab_id: 0,
            next_tab_id: 1,
            panel_open: false,
            dict_mode: DictLangMode::En,
        }))
    }

    /// Initializes the shared WebView2 environment with strict privacy defaults.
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

        let app_cb = Rc::clone(&app);
        let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, env_opt| {
                result?;
                let Some(env) = env_opt else {
                    return Ok(());
                };
                app_cb.borrow_mut().env = Some(env.clone());
                Self::create_chrome_webview(Rc::clone(&app_cb), env.clone(), hwnd);
                Self::create_panel_webview(Rc::clone(&app_cb), env.clone(), hwnd);
                Self::create_tab(Rc::clone(&app_cb), None);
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

    /// Resizes Chrome (top), Side-Panel (right), and Active Tab (remaining area).
    pub fn layout_all(&self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let scale = self.dpi_scale();
        let chrome_h = (CHROME_HEIGHT_DIP as f32 * scale).round() as i32;
        let panel_w = if self.panel_open {
            (PANEL_WIDTH_DIP as f32 * scale).round() as i32
        } else {
            0
        };

        let chrome_rect = RECT {
            left: 0,
            top: 0,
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
                let _ = ctrl.SetBounds(panel_rect);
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
                let _ = tab.controller.SetBounds(tab_rect);
                let _ = tab.controller.SetIsVisible(visible);
            }
        }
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
                url: t.url.clone(),
            })
            .collect();
        let js_enabled = self
            .tabs
            .iter()
            .find(|t| t.id == self.active_tab_id)
            .map(|t| t.js_enabled)
            .unwrap_or(true);

        let payload = json!({
            "type": "chrome_state",
            "tabs": tabs,
            "activeId": self.active_tab_id,
            "jsEnabled": js_enabled,
            "panelOpen": self.panel_open,
        })
        .to_string();
        let h = HSTRING::from(payload);
        unsafe {
            let _ = chrome_wv.PostWebMessageAsJson(PCWSTR(h.as_ptr()));
        }
    }

    fn create_chrome_webview(
        app: Rc<RefCell<Self>>,
        env: ICoreWebView2Environment,
        hwnd: HWND,
    ) {
        let app_cb = Rc::clone(&app);
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, ctrl_opt| {
                result?;
                let Some(ctrl) = ctrl_opt else {
                    return Ok(());
                };
                let wv = unsafe { ctrl.CoreWebView2()? };

                // Trusted Channel B handler
                let app_msg = Rc::clone(&app_cb);
                let msg_handler = WebMessageReceivedEventHandler::create(Box::new(
                    move |_wv, args_opt| {
                        let Some(args) = args_opt else {
                            return Ok(());
                        };
                        let mut raw = PWSTR::null();
                        unsafe {
                            args.WebMessageAsJson(&mut raw)?;
                        }
                        let json_str = take_pwstr(raw);
                        if let Ok(msg) = serde_json::from_str::<ChromeMessage>(&json_str) {
                            Self::handle_chrome_message(Rc::clone(&app_msg), msg);
                        }
                        Ok(())
                    },
                ));
                let mut token = 0i64;
                unsafe {
                    wv.add_WebMessageReceived(&msg_handler, &mut token)?;
                    let html = HSTRING::from(CHROME_HTML);
                    wv.NavigateToString(PCWSTR(html.as_ptr()))?;
                }

                {
                    let mut st = app_cb.borrow_mut();
                    st.chrome_ctrl = Some(ctrl);
                    st.chrome_wv = Some(wv);
                    st.layout_all();
                }
                Ok(())
            },
        ));
        unsafe {
            let _ = env.CreateCoreWebView2Controller(hwnd, &handler);
        }
    }

    fn create_panel_webview(app: Rc<RefCell<Self>>, env: ICoreWebView2Environment, hwnd: HWND) {
        let app_cb = Rc::clone(&app);
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, ctrl_opt| {
                result?;
                let Some(ctrl) = ctrl_opt else {
                    return Ok(());
                };
                let wv = unsafe { ctrl.CoreWebView2()? };

                let app_msg = Rc::clone(&app_cb);
                let msg_handler = WebMessageReceivedEventHandler::create(Box::new(
                    move |_wv, args_opt| {
                        let Some(args) = args_opt else {
                            return Ok(());
                        };
                        let mut raw = PWSTR::null();
                        unsafe {
                            args.WebMessageAsJson(&mut raw)?;
                        }
                        let json_str = take_pwstr(raw);
                        if let Ok(msg) = serde_json::from_str::<ChromeMessage>(&json_str) {
                            Self::handle_chrome_message(Rc::clone(&app_msg), msg);
                        }
                        Ok(())
                    },
                ));
                let mut token = 0i64;
                unsafe {
                    wv.add_WebMessageReceived(&msg_handler, &mut token)?;
                    let html = HSTRING::from(PANEL_HTML);
                    wv.NavigateToString(PCWSTR(html.as_ptr()))?;
                }

                {
                    let mut st = app_cb.borrow_mut();
                    st.panel_ctrl = Some(ctrl);
                    st.panel_wv = Some(wv);
                    st.layout_all();
                }
                Ok(())
            },
        ));
        unsafe {
            let _ = env.CreateCoreWebView2Controller(hwnd, &handler);
        }
    }

    pub fn create_tab(app: Rc<RefCell<Self>>, initial_url: Option<String>) {
        let (env, hwnd, tab_id) = {
            let mut st = app.borrow_mut();
            let Some(env) = st.env.clone() else {
                return;
            };
            let id = st.next_tab_id;
            st.next_tab_id += 1;
            (env, st.hwnd, id)
        };

        let app_cb = Rc::clone(&app);
        let env_for_req = env.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, ctrl_opt| {
                result?;
                let Some(ctrl) = ctrl_opt else {
                    return Ok(());
                };
                let wv = unsafe { ctrl.CoreWebView2()? };

                // 1. Strict tracking prevention & privacy settings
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

                // 2. Network-level adblock + JS-OFF blocker (WebResourceRequested)
                let star = HSTRING::from("*");
                unsafe {
                    let _ = wv.AddWebResourceRequestedFilter(
                        PCWSTR(star.as_ptr()),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    );
                }
                let app_net = Rc::clone(&app_cb);
                let env_net = env_for_req.clone();
                let net_handler = WebResourceRequestedEventHandler::create(Box::new(
                    move |_wv, args_opt| {
                        let Some(args) = args_opt else {
                            return Ok(());
                        };
                        let req = unsafe { args.Request()? };
                        let mut uri_pw = PWSTR::null();
                        unsafe { req.Uri(&mut uri_pw)? };
                        let uri = take_pwstr(uri_pw);

                        let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                        unsafe { args.ResourceContext(&mut ctx)? };

                        let st = app_net.borrow();
                        let js_enabled = st
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| t.js_enabled)
                            .unwrap_or(true);
                        let source_url = st
                            .tabs
                            .iter()
                            .find(|t| t.id == tab_id)
                            .map(|t| t.url.clone())
                            .unwrap_or_default();

                        let mut should_block = false;
                        if !js_enabled && ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
                            should_block = true;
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
                            should_block = ab.check_request(&uri, &source_url, res_type);
                        }
                        drop(st);

                        if should_block {
                            let reason = HSTRING::from("Blocked");
                            let headers = HSTRING::from("");
                            if let Ok(resp) = unsafe {
                                env_net.CreateWebResourceResponse(
                                    None,
                                    403,
                                    PCWSTR(reason.as_ptr()),
                                    PCWSTR(headers.as_ptr()),
                                )
                            } {
                                unsafe {
                                    let _ = args.SetResponse(&resp);
                                }
                            }
                        }
                        Ok(())
                    },
                ));
                let mut net_token = 0i64;
                unsafe {
                    wv.add_WebResourceRequested(&net_handler, &mut net_token)?;
                }

                // 3. NewWindowRequested -> open in new Hirari tab instead of Edge popup
                let app_nw = Rc::clone(&app_cb);
                let nw_handler = NewWindowRequestedEventHandler::create(Box::new(
                    move |_wv, args_opt| {
                        let Some(args) = args_opt else {
                            return Ok(());
                        };
                        let mut uri_pw = PWSTR::null();
                        unsafe {
                            args.Uri(&mut uri_pw)?;
                            args.SetHandled(true)?;
                        }
                        let uri = take_pwstr(uri_pw);
                        if !uri.is_empty() {
                            Self::create_tab(Rc::clone(&app_nw), Some(uri));
                        }
                        Ok(())
                    },
                ));
                let mut nw_token = 0i64;
                unsafe {
                    wv.add_NewWindowRequested(&nw_handler, &mut nw_token)?;
                }

                // 4. Title & URL sync
                let app_title = Rc::clone(&app_cb);
                let title_handler = DocumentTitleChangedEventHandler::create(Box::new(
                    move |wv_opt, _args| {
                        if let Some(w) = wv_opt {
                            let mut t_pw = PWSTR::null();
                            if unsafe { w.DocumentTitle(&mut t_pw) }.is_ok() {
                                let title = take_pwstr(t_pw);
                                let mut st = app_title.borrow_mut();
                                if let Some(tab) = st.tabs.iter_mut().find(|t| t.id == tab_id) {
                                    tab.title = title;
                                }
                                st.sync_chrome_state();
                            }
                        }
                        Ok(())
                    },
                ));
                let mut title_token = 0i64;
                unsafe {
                    wv.add_DocumentTitleChanged(&title_handler, &mut title_token)?;
                }

                let app_src = Rc::clone(&app_cb);
                let src_handler = SourceChangedEventHandler::create(Box::new(
                    move |wv_opt, _args| {
                        if let Some(w) = wv_opt {
                            let mut s_pw = PWSTR::null();
                            if unsafe { w.Source(&mut s_pw) }.is_ok() {
                                let url = take_pwstr(s_pw);
                                let mut st = app_src.borrow_mut();
                                if let Some(tab) = st.tabs.iter_mut().find(|t| t.id == tab_id) {
                                    tab.url = url;
                                }
                                st.sync_chrome_state();
                            }
                        }
                        Ok(())
                    },
                ));
                let mut src_token = 0i64;
                unsafe {
                    wv.add_SourceChanged(&src_handler, &mut src_token)?;
                }

                // 5. Channel A (Untrusted webpage): STRICTLY read-only linguistic lookup
                let app_msg = Rc::clone(&app_cb);
                let msg_handler = WebMessageReceivedEventHandler::create(Box::new(
                    move |wv_opt, args_opt| {
                        let (Some(w), Some(args)) = (wv_opt, args_opt) else {
                            return Ok(());
                        };
                        let mut raw = PWSTR::null();
                        unsafe {
                            args.WebMessageAsJson(&mut raw)?;
                        }
                        let json_str = take_pwstr(raw);
                        if let Ok(ContentMessage::Lookup {
                            req_id,
                            sentence,
                            char_offset,
                            pin_to_panel,
                        }) = serde_json::from_str::<ContentMessage>(&json_str)
                        {
                            let (core, mode) = {
                                let st = app_msg.borrow();
                                (Rc::clone(&st.core), st.dict_mode)
                            };
                            let data = if let (Some(tok), Some(dict)) =
                                (&core.tokenizer, &core.dict)
                            {
                                dict.lookup_in_context(
                                    tok,
                                    &LookupRequest {
                                        sentence,
                                        char_offset,
                                        mode,
                                        max_examples: 3,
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
                                let mut st = app_msg.borrow_mut();
                                st.panel_open = true;
                                st.layout_all();
                                st.sync_chrome_state();
                                if let Some(panel_wv) = &st.panel_wv {
                                    let p_msg = json!({
                                        "type": "panel_lookup",
                                        "data": data,
                                    })
                                    .to_string();
                                    let ph = HSTRING::from(p_msg);
                                    unsafe {
                                        let _ = panel_wv.PostWebMessageAsJson(PCWSTR(ph.as_ptr()));
                                    }
                                }
                            }
                        }
                        Ok(())
                    },
                ));
                let mut msg_token = 0i64;
                unsafe {
                    wv.add_WebMessageReceived(&msg_handler, &mut msg_token)?;
                }

                // 6. Inject immersion overlay before every document is created
                let inject = HSTRING::from(CONTENT_INJECT_JS);
                unsafe {
                    let _ = wv.AddScriptToExecuteOnDocumentCreated(PCWSTR(inject.as_ptr()), None);
                }

                // 7. Navigate to initial URL or 100% offline Start Page (zero dial-home!)
                let url_display = match &initial_url {
                    Some(u) if !u.is_empty() => {
                        let hu = HSTRING::from(u.as_str());
                        unsafe {
                            let _ = wv.Navigate(PCWSTR(hu.as_ptr()));
                        }
                        u.clone()
                    }
                    _ => {
                        let hs = HSTRING::from(START_HTML);
                        unsafe {
                            let _ = wv.NavigateToString(PCWSTR(hs.as_ptr()));
                        }
                        "about:blank".to_string()
                    }
                };

                {
                    let mut st = app_cb.borrow_mut();
                    st.tabs.push(Tab {
                        id: tab_id,
                        title: "ひらり".to_string(),
                        url: url_display,
                        js_enabled: true,
                        controller: ctrl,
                        webview: wv,
                    });
                    st.active_tab_id = tab_id;
                    st.layout_all();
                    st.sync_chrome_state();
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
            ChromeMessage::TabNew { url } => {
                let opt = if url.is_empty() { None } else { Some(url) };
                Self::create_tab(app, opt);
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
                let should_spawn_new = {
                    let mut st = app.borrow_mut();
                    if let Some(pos) = st.tabs.iter().position(|t| t.id == tab_id) {
                        let tab = st.tabs.remove(pos);
                        unsafe {
                            let _ = tab.controller.Close();
                        }
                        if st.active_tab_id == tab_id {
                            st.active_tab_id = st.tabs.last().map(|t| t.id).unwrap_or(0);
                        }
                        st.layout_all();
                        st.sync_chrome_state();
                    }
                    st.tabs.is_empty()
                };
                if should_spawn_new {
                    Self::create_tab(app, None);
                }
            }
            ChromeMessage::Navigate { input } => {
                if let Some(url) = parse_omnibox_url(&input) {
                    let st = app.borrow();
                    if let Some(tab) = st.tabs.iter().find(|t| t.id == st.active_tab_id) {
                        let h = HSTRING::from(url);
                        unsafe {
                            let _ = tab.webview.Navigate(PCWSTR(h.as_ptr()));
                        }
                    }
                } else {
                    // Offline Japanese dictionary search!
                    Self::run_dict_search(app, input);
                }
            }
            ChromeMessage::NavBack => {
                let st = app.borrow();
                if let Some(tab) = st.tabs.iter().find(|t| t.id == st.active_tab_id) {
                    unsafe {
                        let _ = tab.webview.GoBack();
                    }
                }
            }
            ChromeMessage::NavForward => {
                let st = app.borrow();
                if let Some(tab) = st.tabs.iter().find(|t| t.id == st.active_tab_id) {
                    unsafe {
                        let _ = tab.webview.GoForward();
                    }
                }
            }
            ChromeMessage::NavReload => {
                let st = app.borrow();
                if let Some(tab) = st.tabs.iter().find(|t| t.id == st.active_tab_id) {
                    unsafe {
                        let _ = tab.webview.Reload();
                    }
                }
            }
            ChromeMessage::ToggleJs { enabled } => {
                let mut st = app.borrow_mut();
                let active_id = st.active_tab_id;
                if let Some(tab) = st.tabs.iter_mut().find(|t| t.id == active_id) {
                    tab.js_enabled = enabled;
                    unsafe {
                        let _ = tab.webview.Reload();
                    }
                }
                st.sync_chrome_state();
            }
            ChromeMessage::ToggleReader { writing_mode } => {
                Self::activate_reader_mode(app, writing_mode);
            }
            ChromeMessage::TogglePanel => {
                let mut st = app.borrow_mut();
                st.panel_open = !st.panel_open;
                st.layout_all();
                st.sync_chrome_state();
            }
            ChromeMessage::SetDictMode { mode } => {
                app.borrow_mut().dict_mode = mode;
            }
            ChromeMessage::DictSearch { query } => {
                Self::run_dict_search(app, query);
            }
        }
    }

    fn run_dict_search(app: Rc<RefCell<Self>>, query: String) {
        let mut st = app.borrow_mut();
        st.panel_open = true;
        st.layout_all();
        st.sync_chrome_state();

        let entries = if let Some(dict) = &st.core.dict {
            dict.search(&query, st.dict_mode, 25).unwrap_or_default()
        } else {
            Vec::new()
        };

        if let Some(panel_wv) = &st.panel_wv {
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

    fn activate_reader_mode(app: Rc<RefCell<Self>>, writing_mode: WritingMode) {
        let (wv, source_url) = {
            let st = app.borrow();
            let Some(tab) = st.tabs.iter().find(|t| t.id == st.active_tab_id) else {
                return;
            };
            (tab.webview.clone(), tab.url.clone())
        };

        let wv_cb = wv.clone();
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |res, json_str| {
            res?;
            if let Ok(raw_html) = serde_json::from_str::<String>(&json_str)
                && let Ok(doc) = extract_article(&raw_html, &source_url)
            {
                let html = render_reader_html(
                    &doc,
                    &ReaderOptions {
                        writing_mode,
                        ..Default::default()
                    },
                );
                let h = HSTRING::from(html);
                unsafe {
                    let _ = wv_cb.NavigateToString(PCWSTR(h.as_ptr()));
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
