//! Hirari—ひらり Lightweight Japanese-Immersion Web Browser (Windows MVP).

#![windows_subsystem = "windows"]

mod browser;
mod engine;
mod ipc;
mod settings;

use std::cell::RefCell;
use std::rc::Rc;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetMessageW, IDC_ARROW, IsZoomed, LoadCursorW, LoadIconW, MSG,
    NCCALCSIZE_PARAMS, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOW, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow,
    TranslateMessage, WM_CLOSE, WM_DESTROY, WM_NCCALCSIZE, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows_core::{PCWSTR, w};

use crate::browser::BrowserApp;
use crate::engine::HirariCore;
use crate::settings::UserSettings;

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
        // Remove the standard Windows title bar while keeping crisp resize borders & Snap layouts.
        WM_NCCALCSIZE if wparam.0 != 0 => {
            if unsafe { IsZoomed(hwnd).as_bool() } {
                let params = unsafe { &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS) };
                let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if unsafe { GetMonitorInfoW(monitor, &mut mi).as_bool() } {
                    params.rgrc[0] = mi.rcWork;
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow().as_ref() {
                    app.borrow().layout_all();
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            APP_STATE.with(|slot| {
                if let Some(app) = slot.borrow().as_ref() {
                    app.borrow_mut().close_webviews();
                }
            });
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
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

    // Fast startup (<200ms): SQLite & Adblock open immediately; UniDic loads on background thread.
    let settings = UserSettings::load();
    let core = HirariCore::load_fast();

    // Match Win32 window background brush to active theme (COLORREF is 0x00BBGGRR) for zero flash.
    let bg_colorref = if settings.theme.is_dark() {
        COLORREF(0x001C1816) // #16181C (Yodoku)
    } else {
        COLORREF(0x00E6EFF4) // #F4EFE6 (Kinari)
    };
    let hbr_bg = unsafe { CreateSolidBrush(bg_colorref) };

    let hinstance = unsafe { GetModuleHandleW(None).expect("GetModuleHandleW") };
    let hicon = unsafe {
        LoadIconW(
            Some(hinstance.into()),
            PCWSTR(std::ptr::without_provenance::<u16>(1)),
        )
        .unwrap_or_default()
    };
    let class_name = w!("HirariBrowserWindow");
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: hinstance.into(),
        hIcon: hicon,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: hbr_bg,
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe { RegisterClassW(&wc) };

    let title = w!("Hirari—ひらり");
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

    let app = BrowserApp::new(hwnd, core, settings);
    APP_STATE.with(|slot| {
        *slot.borrow_mut() = Some(Rc::clone(&app));
    });
    BrowserApp::init_webview2(app);

    unsafe {
        // Trigger WM_NCCALCSIZE immediately before showing so the default Windows title bar never flashes.
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(app_rc) = APP_STATE.with(|slot| slot.borrow_mut().take()) {
            std::mem::forget(app_rc);
        }
        CoUninitialize();
    }
}
