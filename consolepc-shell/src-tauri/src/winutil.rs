//! Small Win32 helpers: registry, processes, opening URLs, pipe client.
//! Kept free of Tauri so they can be checked and reused on their own.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING,
    ReadFile, WriteFile,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::Registry::{
    HKEY, KEY_READ, REG_SAM_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
    RegOpenKeyExW,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

pub use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

pub fn reg_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let path = HSTRING::from(path);
    let name = HSTRING::from(name);
    let mut size = 0u32;
    unsafe {
        let r = RegGetValueW(root, &path, &name, RRF_RT_REG_SZ, None, None, Some(&mut size));
        if r != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        let r = RegGetValueW(
            root,
            &path,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        );
        if r != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

pub fn reg_dword(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(path),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    (r == ERROR_SUCCESS).then_some(value)
}

/// Names of the sub-keys of `path`.
pub fn reg_subkeys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut key = HKEY::default();
    unsafe {
        let r = RegOpenKeyExW(root, &HSTRING::from(path), None, REG_SAM_FLAGS(KEY_READ.0), &mut key);
        if r != ERROR_SUCCESS {
            return out;
        }
        for index in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let r = RegEnumKeyExW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None);
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        let _ = RegCloseKey(key);
    }
    out
}

// ---------------------------------------------------------------------------
// Processes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent: u32,
    /// Full exe path, when Windows lets us read it.
    pub path: Option<PathBuf>,
}

pub fn processes() -> Vec<ProcessInfo> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                out.push(ProcessInfo {
                    pid: entry.th32ProcessID,
                    parent: entry.th32ParentProcessID,
                    path: None,
                });
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    for p in &mut out {
        p.path = image_path(p.pid);
    }
    out
}

pub fn image_path(pid: u32) -> Option<PathBuf> {
    if pid <= 4 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

pub fn is_alive(pid: u32) -> bool {
    const STILL_ACTIVE: u32 = 259;
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0u32;
        let alive = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE;
        let _ = CloseHandle(h);
        alive
    }
}

/// Case-insensitive "is `path` inside folder `dir`".
pub fn is_inside(path: &Path, dir: &Path) -> bool {
    let p = path.to_string_lossy().to_lowercase().replace('/', "\\");
    let mut d = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    if !d.ends_with('\\') {
        d.push('\\');
    }
    p.starts_with(&d)
}

// ---------------------------------------------------------------------------
// Launching
// ---------------------------------------------------------------------------

/// Open a URL such as steam://rungameid/620 with its registered handler.
pub fn open_url(url: &str) -> Result<(), String> {
    let result = unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
    };
    // ShellExecute returns a value > 32 on success.
    if result.0 as usize > 32 {
        Ok(())
    } else {
        Err(format!("Windows couldn't open {url} (code {})", result.0 as usize))
    }
}

// ---------------------------------------------------------------------------
// Pipe client
// ---------------------------------------------------------------------------

pub struct PipeClient {
    handle: HANDLE,
}

// One thread uses each pipe end at a time.
unsafe impl Send for PipeClient {}
unsafe impl Sync for PipeClient {}

impl PipeClient {
    pub fn open(name: &str, write: bool) -> Result<Self, String> {
        let access = if write { FILE_GENERIC_WRITE.0 } else { FILE_GENERIC_READ.0 };
        let handle = unsafe {
            CreateFileW(
                &HSTRING::from(name),
                access,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .map_err(|e| e.message())?;
        Ok(Self { handle })
    }

    pub fn server_pid(&self) -> Option<u32> {
        let mut pid = 0u32;
        unsafe { GetNamedPipeServerProcessId(self.handle, &mut pid).ok()? };
        Some(pid)
    }

    pub fn read(&self, buf: &mut [u8]) -> Result<usize, String> {
        let mut read = 0u32;
        unsafe { ReadFile(self.handle, Some(buf), Some(&mut read), None) }.map_err(|e| e.message())?;
        Ok(read as usize)
    }

    pub fn write_all(&self, mut data: &[u8]) -> Result<(), String> {
        while !data.is_empty() {
            let mut written = 0u32;
            unsafe { WriteFile(self.handle, Some(data), Some(&mut written), None) }.map_err(|e| e.message())?;
            if written == 0 {
                return Err("pipe closed".into());
            }
            data = &data[written as usize..];
        }
        Ok(())
    }
}

impl Drop for PipeClient {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}
