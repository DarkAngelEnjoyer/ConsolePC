//! Game processes: checking what the shell reports, watching for exit, and
//! force-closing.
//!
//! The daemon runs as admin, so it is careful about which processes it will
//! treat as a game (and so ever force-close): only processes in the user's
//! own sign-in session, outside the Windows folder, and not ConsolePC itself.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, MAX_PATH, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows::Win32::System::Threading::{
    GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
    WaitForSingleObject,
};
use windows::core::PWSTR;

/// Exit code a force-closed game gets, so logs can tell it apart.
const KILLED_EXIT_CODE: u32 = 0xC0DE_0001;
/// GetExitCodeProcess value while a process is still running.
const STILL_ACTIVE: u32 = 259;

struct OwnedHandle(HANDLE);

// A process handle is just a kernel object reference; it's fine to wait on it
// from another thread.
unsafe impl Send for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn open(pid: u32, access: windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    unsafe { OpenProcess(access, false, pid).ok().map(OwnedHandle) }
}

/// Full path of a process's exe.
pub fn image_path(pid: u32) -> Option<PathBuf> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).ok()?;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

pub fn is_alive(pid: u32) -> bool {
    let Some(h) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return false };
    let mut code = 0u32;
    unsafe { GetExitCodeProcess(h.0, &mut code).is_ok() && code == STILL_ACTIVE }
}

fn session_of(pid: u32) -> Option<u32> {
    let mut session = 0u32;
    unsafe { ProcessIdToSessionId(pid, &mut session).ok()? };
    Some(session)
}

fn windows_dir() -> Option<PathBuf> {
    let mut buf = [0u16; MAX_PATH as usize];
    let len = unsafe { GetWindowsDirectoryW(Some(&mut buf)) } as usize;
    (len > 0 && len < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

fn starts_with_ignore_case(path: &Path, prefix: &Path) -> bool {
    let p = path.to_string_lossy().to_lowercase();
    let mut pre = prefix.to_string_lossy().to_lowercase();
    if !pre.ends_with('\\') {
        pre.push('\\');
    }
    p.starts_with(&pre)
}

/// Decide whether `pid` may be treated as a game. Returns its exe path, or
/// why not.
pub fn check_game_process(pid: u32, shell_pid: Option<u32>) -> Result<PathBuf, String> {
    if pid <= 4 || pid == std::process::id() || Some(pid) == shell_pid {
        return Err("it's a system process or ConsolePC itself".into());
    }
    let mine = session_of(std::process::id()).ok_or("can't read our own session")?;
    match session_of(pid) {
        Some(s) if s == mine => {}
        Some(_) => return Err("it runs in another sign-in session".into()),
        None => return Err("it isn't running".into()),
    }
    let path = image_path(pid).ok_or("can't read its exe path")?;
    if let Some(win) = windows_dir() {
        if starts_with_ignore_case(&path, &win) {
            return Err(format!("it's part of Windows ({})", path.display()));
        }
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.starts_with("consolepc") {
        return Err("it's ConsolePC itself".into());
    }
    Ok(path)
}

/// Every process with its parent: (pid, parent pid).
fn process_list() -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let snap = OwnedHandle(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap.0, &mut entry).is_ok() {
            loop {
                out.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32NextW(snap.0, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    out
}

/// Force-close a game and the processes it started (crash handlers, helper
/// processes). Never touches ConsolePC, the daemon or system processes.
pub fn kill_game(pid: u32, shell_pid: Option<u32>) -> Result<u32, String> {
    check_game_process(pid, shell_pid)?;

    // Collect descendants, children before parents.
    let all = process_list();
    let mut tree = vec![pid];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for &(child, ppid) in &all {
            if ppid == parent && !tree.contains(&child) {
                tree.push(child);
            }
        }
        i += 1;
    }

    let mut killed_root = false;
    for &target in tree.iter().rev() {
        if target != pid && check_game_process(target, shell_pid).is_err() {
            continue;
        }
        if let Some(h) = open(target, PROCESS_TERMINATE) {
            let ok = unsafe { TerminateProcess(h.0, KILLED_EXIT_CODE).is_ok() };
            if target == pid {
                killed_root = ok;
            }
        }
    }
    if killed_root || !is_alive(pid) {
        Ok(pid)
    } else {
        Err("Windows refused to close it".into())
    }
}

/// Call `on_exit` (from a background thread) when the process ends.
pub fn watch_exit<F>(pid: u32, on_exit: F) -> Result<(), String>
where
    F: FnOnce() + Send + 'static,
{
    let h = open(pid, PROCESS_SYNCHRONIZE).ok_or("can't watch the process")?;
    thread::Builder::new()
        .name(format!("watch-{pid}"))
        .spawn(move || {
            let h = h;
            let result = unsafe { WaitForSingleObject(h.0, INFINITE) };
            if result == WAIT_OBJECT_0 {
                on_exit();
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Grace period after a game's process ends before the daemon decides the
/// game is over: launchers often hand over to the real game exe, and the
/// shell reports the new pid in that time.
pub const EXIT_GRACE: Duration = Duration::from_secs(2);
