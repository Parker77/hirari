//! Hirari (ひらり) — Lightweight Japanese-Immersion Web Browser (Windows MVP).

#![windows_subsystem = "windows"]

mod browser;
mod engine;
mod ipc;

use std::cell::RefCell;
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW,
    GetMessageW, IDC_ARROW, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOW, ShowWindow,
    TranslateMessage, WM_DESTROY, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows_core::w;

use crate::browser::BrowserApp;
use crate::engine::HirariCore;

thread_local! {
    static APP_STATE: RefCell<Option<Rc<RefCell<BrowserApp>>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SIZE => {
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow().as_ref() {
                    app.borrow().layout_all();
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let core = HirariCore::load();

    let hinstance = unsafe { GetModuleHandleW(None).expect("GetModuleHandleW") };
    let class_name = w!("HirariBrowserWindow");
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: hinstance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe { RegisterClassW(&wc) };

    let title = w!("Hirari — ひらり");
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            class_name,
            title,
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1280,
            840,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .expect("CreateWindowExW")
    };

    let app = BrowserApp::new(hwnd, core);
    APP_STATE.with(|slot| {
        *slot.borrow_mut() = Some(Rc::clone(&app));
    });
    BrowserApp::init_webview2(app);

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        APP_STATE.with(|slot| {
            *slot.borrow_mut() = None;
        });
        CoUninitialize();
    }
}
