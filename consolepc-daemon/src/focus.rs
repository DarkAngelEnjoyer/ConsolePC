//! Bringing windows to the front.
//!
//! Windows won't let a background process pull its own window in front of a
//! full-screen game, so the daemon does it for the shell (and for the game on
//! "Resume"). Attaching to the foreground window's input queue is the
//! documented-enough way to be allowed to call SetForegroundWindow.

use windows::Win32::Foundation::{HWND, LPARAM, TRUE};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GW_OWNER, GetForegroundWindow, GetWindow, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, ShowWindow,
};
use windows::core::BOOL;

struct Search {
    pid: u32,
    found: Vec<(HWND, String, bool)>,
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let search = &mut *(lparam.0 as *mut Search);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != search.pid {
            return TRUE;
        }
        // Owned windows are dialogs/tooltips; we want main windows.
        if GetWindow(hwnd, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false) {
            return TRUE;
        }
        let len = GetWindowTextLengthW(hwnd);
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n as usize]);
        search.found.push((hwnd, title, IsWindowVisible(hwnd).as_bool()));
        TRUE
    }
}

fn windows_of(pid: u32) -> Vec<(HWND, String, bool)> {
    let mut search = Search { pid, found: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut search as *mut Search as isize));
    }
    search.found
}

/// Bring the shell's main window (titled exactly "ConsolePC") to the front,
/// showing it if the shell hid it while sleeping.
pub fn focus_shell(pid: u32) -> bool {
    let windows = windows_of(pid);
    let target = windows
        .iter()
        .find(|(_, title, _)| title == "ConsolePC")
        .or_else(|| windows.iter().find(|(_, title, visible)| *visible && !title.is_empty()));
    match target {
        Some(&(hwnd, _, visible)) => {
            if !visible {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
            }
            force_foreground(hwnd)
        }
        None => {
            crate::log!("[focus] no ConsolePC window found for pid {pid}");
            false
        }
    }
}

/// Bring a game's window to the front: its visible titled window, if any.
pub fn focus_game(pid: u32) -> bool {
    let windows = windows_of(pid);
    let target = windows
        .iter()
        .find(|(_, title, visible)| *visible && !title.is_empty())
        .or_else(|| windows.iter().find(|(_, _, visible)| *visible));
    match target {
        Some(&(hwnd, _, _)) => force_foreground(hwnd),
        None => {
            crate::log!("[focus] game pid {pid} has no visible window");
            false
        }
    }
}

fn force_foreground(hwnd: HWND) -> bool {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let current = GetForegroundWindow();
        let ours = GetCurrentThreadId();
        let theirs = if current.0.is_null() { 0 } else { GetWindowThreadProcessId(current, None) };
        let attached = theirs != 0 && theirs != ours && AttachThreadInput(ours, theirs, true).as_bool();
        let ok = SetForegroundWindow(hwnd).as_bool();
        let _ = BringWindowToTop(hwnd);
        if attached {
            let _ = AttachThreadInput(ours, theirs, false);
        }
        ok
    }
}
