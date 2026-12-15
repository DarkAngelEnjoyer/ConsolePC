//! Sleep, restart and shut down, requested from ConsolePC's power menu.
//!
//! All three need the shutdown privilege, which the (elevated) daemon holds
//! but has switched off by default; it's switched on just before use.

use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    EWX_POWEROFF, EWX_REBOOT, ExitWindowsEx, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::PCWSTR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Sleep,
    Restart,
    ShutDown,
}

impl PowerAction {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "sleep" => PowerAction::Sleep,
            "restart" => PowerAction::Restart,
            "shutdown" => PowerAction::ShutDown,
            _ => return None,
        })
    }
}

pub fn execute(action: PowerAction) {
    crate::log!("[power] {action:?} requested");
    if let Err(e) = enable_shutdown_privilege() {
        crate::log!("[power] can't enable the shutdown privilege: {e}");
        return;
    }
    let result = unsafe {
        match action {
            // Not hibernate, don't force apps closed, allow wake timers.
            PowerAction::Sleep => {
                if SetSuspendState(false, false, false) {
                    Ok(())
                } else {
                    Err(windows::core::Error::from_win32())
                }
            }
            PowerAction::Restart => ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED),
            PowerAction::ShutDown => {
                ExitWindowsEx(EWX_POWEROFF, SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED)
            }
        }
    };
    if let Err(e) = result {
        crate::log!("[power] {action:?} failed: {e}");
    }
}

fn enable_shutdown_privilege() -> windows::core::Result<()> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
        let mut luid = LUID::default();
        let looked_up = LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut luid);
        let result = looked_up.and_then(|_| {
            let privileges = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None)
        });
        let _ = CloseHandle(token);
        result
    }
}
