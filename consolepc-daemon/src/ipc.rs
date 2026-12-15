//! Named-pipe IPC with the shell. See docs/PROTOCOL.md.
//!
//! Two one-way pipes, JSON lines:
//!   \\.\pipe\consolepc-daemon.events    daemon → shell
//!   \\.\pipe\consolepc-daemon.commands  shell → daemon
//!
//! Threading: a server thread owns the pipes. Commands from the shell go into
//! an mpsc channel and the thread calls `wake()`, which pushes an SDL user
//! event so the main loop's blocking wait returns. The main loop stays
//! single-threaded and idle at 0% CPU.
//!
//! Security: the daemon runs elevated, so the pipes get an explicit DACL
//! (SYSTEM, Administrators and this user only) and a medium integrity label,
//! so the non-elevated shell can open them but other users can't. Release
//! builds also check that the client is ConsolePC's own exe from the
//! daemon's folder.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND, ReadFile,
    WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PWSTR};

use crate::log;

pub const EVENTS_PIPE: &str = r"\\.\pipe\consolepc-daemon.events";
pub const COMMANDS_PIPE: &str = r"\\.\pipe\consolepc-daemon.commands";
pub const PROTOCOL_VERSION: u32 = 1;
/// Longest command line accepted from the shell.
const MAX_LINE: usize = 16 * 1024;

/// Daemon → shell.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonToShell {
    Hello { protocol: u32, mode: &'static str, game: Option<String> },
    State { mode: &'static str, game: Option<String> },
    Nav { action: &'static str },
    /// Bring the shell to the front (Guide tapped).
    ShowHome { suspended_game: Option<String> },
    /// The game ended or was force-closed; the shell drops its "Playing" tile.
    GameEnded { pid: u32, killed: bool },
    ControllerConnected { id: u32, name: String },
    ControllerDisconnected { id: u32 },
    /// Desktop mode's on-screen keyboard opened or closed.
    Keyboard { open: bool },
}

/// Shell → daemon.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ShellToDaemon {
    /// The shell launched a game (the shell launches, not the daemon, so the
    /// game runs without admin rights).
    GameLaunched { pid: u32, title: String },
    GameExited { pid: u32 },
    ResumeGame,
    QuitGame,
    EnterDesktop,
    Sleep,
    /// "sleep", "restart" or "shutdown".
    Power { action: String },
    SetPowerPlan { guid: String },
    /// From desktop mode's on-screen keyboard: type text, press a key, close.
    TypeText { text: String },
    KeyPress { key: String },
    KeyboardClose,
}

/// What the server thread tells the main loop.
#[derive(Debug)]
pub enum IpcIn {
    Connected { pid: u32 },
    Disconnected,
    Command(ShellToDaemon),
}

pub struct IpcHandle {
    pub inbound: Receiver<IpcIn>,
    outbound: Sender<DaemonToShell>,
}

impl IpcHandle {
    /// Fire-and-forget send; a disconnected shell must never stall input.
    pub fn send(&self, msg: DaemonToShell) {
        let _ = self.outbound.send(msg);
    }
}

/// Start the pipe server thread. `wake` must be cheap and thread-safe.
pub fn start<W>(wake: W) -> std::io::Result<IpcHandle>
where
    W: Fn() + Send + Sync + 'static,
{
    let (in_tx, in_rx) = mpsc::channel::<IpcIn>();
    let (out_tx, out_rx) = mpsc::channel::<DaemonToShell>();
    let security = PipeSecurity::new().map_err(std::io::Error::other)?;
    let wake = Arc::new(wake);

    thread::Builder::new().name("ipc-server".into()).spawn(move || {
        loop {
            if let Err(e) = serve_one(&security, &in_tx, &out_rx, wake.clone()) {
                log!("[ipc] {e}");
                thread::sleep(Duration::from_secs(1));
            }
        }
    })?;

    Ok(IpcHandle { inbound: in_rx, outbound: out_tx })
}

/// Accept one shell, run it until it disconnects.
fn serve_one<W>(
    security: &PipeSecurity,
    in_tx: &Sender<IpcIn>,
    out_rx: &Receiver<DaemonToShell>,
    wake: Arc<W>,
) -> Result<(), String>
where
    W: Fn() + Send + Sync + 'static,
{
    let events = Pipe::create(EVENTS_PIPE, true, security)?;
    let commands = Pipe::create(COMMANDS_PIPE, false, security)?;

    events.accept()?;
    let pid = events.client_pid().ok_or("can't identify the client")?;
    if let Err(why) = check_client(pid) {
        return Err(format!("refused client pid {pid}: {why}"));
    }
    commands.accept()?;
    if commands.client_pid() != Some(pid) {
        return Err("events and commands pipes were opened by different processes".into());
    }
    log!("[ipc] shell connected (pid {pid})");

    // Drop anything queued while no shell was listening.
    while out_rx.try_recv().is_ok() {}
    let _ = in_tx.send(IpcIn::Connected { pid });
    wake();

    let closed = Arc::new(AtomicBool::new(false));
    let reader = {
        let closed = closed.clone();
        let in_tx = in_tx.clone();
        let wake = wake.clone();
        thread::Builder::new()
            .name("ipc-reader".into())
            .spawn(move || {
                read_commands(&commands, &in_tx, &*wake);
                closed.store(true, Ordering::SeqCst);
                commands
            })
            .map_err(|e| e.to_string())?
    };

    while !closed.load(Ordering::SeqCst) {
        match out_rx.recv_timeout(Duration::from_millis(250)) {
            Ok(msg) => {
                let Ok(mut line) = serde_json::to_string(&msg) else { continue };
                line.push('\n');
                if events.write_all(line.as_bytes()).is_err() {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    // Closing the events pipe makes the shell close its end of both, which
    // ends the reader.
    drop(events);
    if let Ok(commands) = reader.join() {
        drop(commands);
    }
    log!("[ipc] shell disconnected");
    let _ = in_tx.send(IpcIn::Disconnected);
    wake();
    Ok(())
}

fn read_commands<W: Fn() + ?Sized>(commands: &Pipe, in_tx: &Sender<IpcIn>, wake: &W) {
    let mut pending: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = match commands.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        pending.extend_from_slice(&buf[..n]);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            let text = String::from_utf8_lossy(&line[..line.len() - 1]);
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            match serde_json::from_str::<ShellToDaemon>(text) {
                Ok(cmd) => {
                    let _ = in_tx.send(IpcIn::Command(cmd));
                    wake();
                }
                Err(e) => log!("[ipc] ignored command {text:?}: {e}"),
            }
        }
        if pending.len() > MAX_LINE {
            log!("[ipc] command too long, dropping the shell");
            return;
        }
    }
}

/// Release builds only accept ConsolePC's own exe from the daemon's folder.
fn check_client(pid: u32) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Ok(());
    }
    let client = crate::process_manager::image_path(pid).ok_or("can't read its exe path")?;
    let ours = std::env::current_exe().map_err(|e| e.to_string())?;
    let same_folder = match (client.parent(), ours.parent()) {
        (Some(a), Some(b)) => eq_ignore_case(a, b),
        _ => false,
    };
    let name = client
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if same_folder && (name == "consolepc.exe" || name == "consolepc-shell.exe") {
        Ok(())
    } else {
        Err(format!("{} isn't ConsolePC from {}", client.display(), ours.display()))
    }
}

fn eq_ignore_case(a: &std::path::Path, b: &std::path::Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

// ---------------------------------------------------------------------------
// Win32 plumbing
// ---------------------------------------------------------------------------

/// A security descriptor for the pipes: full access for SYSTEM and
/// Administrators, read/write for this user, medium integrity label so the
/// non-elevated shell may write.
struct PipeSecurity {
    descriptor: PSECURITY_DESCRIPTOR,
}

// The descriptor is created once and only read afterwards.
unsafe impl Send for PipeSecurity {}

impl PipeSecurity {
    fn new() -> Result<Self, String> {
        let sid = current_user_sid()?;
        let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})S:(ML;;NW;;;ME)");
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .map_err(|e| format!("can't build the pipe security descriptor: {e}"))?;
        }
        Ok(Self { descriptor })
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.descriptor.0,
            bInheritHandle: false.into(),
        }
    }
}

fn current_user_sid() -> Result<String, String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .map_err(|e| format!("can't open our token: {e}"))?;
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        let mut buf = vec![0u8; needed as usize];
        let result = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut _),
            needed,
            &mut needed,
        );
        let _ = CloseHandle(token);
        result.map_err(|e| format!("can't read our user: {e}"))?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_string = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut sid_string)
            .map_err(|e| format!("can't format our user SID: {e}"))?;
        let sid = sid_string.to_string().map_err(|e| e.to_string());
        let _ = LocalFree(Some(HLOCAL(sid_string.0 as *mut _)));
        sid
    }
}

struct Pipe {
    handle: HANDLE,
}

// Each pipe end is used by one thread at a time.
unsafe impl Send for Pipe {}

impl Pipe {
    fn create(name: &str, outbound: bool, security: &PipeSecurity) -> Result<Self, String> {
        let attributes = security.attributes();
        let access = if outbound { PIPE_ACCESS_OUTBOUND } else { PIPE_ACCESS_INBOUND };
        let handle = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(name),
                access | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64 * 1024,
                64 * 1024,
                0,
                Some(&attributes),
            )
        };
        if handle.is_invalid() || handle == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            return Err(format!("can't create {name} ({err:?}); is another daemon running?"));
        }
        Ok(Self { handle })
    }

    /// Block until a client opens the pipe.
    fn accept(&self) -> Result<(), String> {
        match unsafe { ConnectNamedPipe(self.handle, None) } {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
            Err(e) => Err(format!("waiting for the shell failed: {e}")),
        }
    }

    fn client_pid(&self) -> Option<u32> {
        let mut pid = 0u32;
        unsafe { GetNamedPipeClientProcessId(self.handle, &mut pid).ok()? };
        Some(pid)
    }

    fn read(&self, buf: &mut [u8]) -> Result<usize, ()> {
        let mut read = 0u32;
        unsafe { ReadFile(self.handle, Some(buf), Some(&mut read), None).map_err(|_| ())? };
        Ok(read as usize)
    }

    fn write_all(&self, mut data: &[u8]) -> Result<(), ()> {
        while !data.is_empty() {
            let mut written = 0u32;
            unsafe { WriteFile(self.handle, Some(data), Some(&mut written), None).map_err(|_| ())? };
            if written == 0 {
                return Err(());
            }
            data = &data[written as usize..];
        }
        Ok(())
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            let _ = DisconnectNamedPipe(self.handle);
            let _ = CloseHandle(self.handle);
        }
    }
}
