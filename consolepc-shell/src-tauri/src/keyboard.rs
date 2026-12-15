//! Desktop mode's on-screen keyboard: a small always-on-top window along the
//! bottom of the screen that never takes focus, so typing goes to the app
//! underneath. The controller drives it (the daemon sends navigation events
//! while it's open) and the daemon types each key with SendInput.

use tauri::{AppHandle, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

pub const LABEL: &str = "keyboard";

pub fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("keyboard.html".into()))
        .title("ConsolePC Keyboard")
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .resizable(false)
        .shadow(false)
        .inner_size(1100.0, 400.0)
        .build()?;
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let extra = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | extra);
        }
    }
    Ok(window)
}

/// Show it along the bottom of the primary screen without stealing focus.
pub fn show(window: &WebviewWindow) {
    if let Ok(Some(monitor)) = window.primary_monitor() {
        let size = monitor.size();
        let origin = monitor.position();
        let width = ((size.width as f64) * 0.72).min(1600.0) as u32;
        let height = ((width as f64) * 0.34) as u32;
        let x = origin.x + ((size.width - width) / 2) as i32;
        let y = origin.y + (size.height as i32) - (height as i32) - ((size.height as f64) * 0.04) as i32;
        let _ = window.set_size(PhysicalSize::new(width, height));
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    if let Ok(hwnd) = window.hwnd() {
        show_no_activate(hwnd);
    }
}

fn show_no_activate(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

pub fn hide(window: &WebviewWindow) {
    let _ = window.hide();
}
