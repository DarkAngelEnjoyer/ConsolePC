//! Timestamped logging.
//!
//! Debug builds (`cargo run`) print to the console. Release builds have no
//! console, so they write to %LOCALAPPDATA%\ConsolePC\daemon.log; the log from
//! the previous run is kept as daemon.previous.log.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use windows::Win32::System::SystemInformation::GetLocalTime;

static LOG_FILE: Mutex<Option<File>> = Mutex::new(None);

/// Log a line: `log!("[pad] connected {name}")`.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {
        $crate::logging::write_line(&format!($($arg)*))
    };
}

/// The folder for logs (and anything else per-user the daemon keeps).
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("ConsolePC"))
}

/// Open the log file. Call once at startup; safe to skip in tests.
pub fn init() {
    if cfg!(debug_assertions) {
        return;
    }
    let Some(dir) = data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let current = dir.join("daemon.log");
    let previous = dir.join("daemon.previous.log");
    let _ = std::fs::remove_file(&previous);
    let _ = std::fs::rename(&current, &previous);
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&current) {
        if let Ok(mut slot) = LOG_FILE.lock() {
            *slot = Some(file);
        }
    }
}

pub fn write_line(message: &str) {
    let t = unsafe { GetLocalTime() };
    let line = format!(
        "{:02}:{:02}:{:02}.{:03} {message}",
        t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    );
    if cfg!(debug_assertions) {
        eprintln!("{line}");
        return;
    }
    if let Ok(mut slot) = LOG_FILE.lock() {
        if let Some(file) = slot.as_mut() {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
    }
}
