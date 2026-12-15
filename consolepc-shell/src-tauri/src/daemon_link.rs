//! Connection to the controller daemon. See docs/PROTOCOL.md.
//!
//! A background thread keeps trying to connect; once connected it reads
//! events (one JSON object per line) and hands them to a callback. Commands
//! go out through `send`.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::winutil::{PipeClient, image_path};

pub const EVENTS_PIPE: &str = r"\\.\pipe\consolepc-daemon.events";
pub const COMMANDS_PIPE: &str = r"\\.\pipe\consolepc-daemon.commands";
const MAX_LINE: usize = 64 * 1024;

pub enum LinkEvent {
    Connected,
    Message(Value),
    Disconnected,
}

#[derive(Default)]
pub struct DaemonLink {
    commands: Mutex<Option<Arc<PipeClient>>>,
}

impl DaemonLink {
    pub fn connected(&self) -> bool {
        self.commands.lock().map(|c| c.is_some()).unwrap_or(false)
    }

    /// Send one command. Fails quietly-ish when the daemon isn't there.
    pub fn send(&self, command: &Value) -> Result<(), String> {
        let pipe = self
            .commands
            .lock()
            .map_err(|_| "lock poisoned".to_string())?
            .clone()
            .ok_or("the controller service isn't running")?;
        let mut line = command.to_string();
        line.push('\n');
        pipe.write_all(line.as_bytes())
    }

    /// Start the connect/read loop.
    pub fn start<F>(self: &Arc<Self>, on_event: F)
    where
        F: Fn(LinkEvent) + Send + 'static,
    {
        let link = self.clone();
        let _ = thread::Builder::new().name("daemon-link".into()).spawn(move || {
            let mut logged_wait = false;
            loop {
                match connect() {
                    Ok((events, commands)) => {
                        logged_wait = false;
                        *link.commands.lock().unwrap() = Some(Arc::new(commands));
                        on_event(LinkEvent::Connected);
                        read_events(&events, &on_event);
                        *link.commands.lock().unwrap() = None;
                        on_event(LinkEvent::Disconnected);
                    }
                    Err(e) => {
                        if !logged_wait {
                            eprintln!("[daemon-link] waiting for the controller service: {e}");
                            logged_wait = true;
                        }
                    }
                }
                thread::sleep(Duration::from_secs(1));
            }
        });
    }
}

fn connect() -> Result<(PipeClient, PipeClient), String> {
    // Events first, then commands: the daemon accepts them in that order.
    let events = PipeClient::open(EVENTS_PIPE, false)?;
    if !server_trusted(&events) {
        return Err("the pipe isn't served by ConsolePC's controller service".into());
    }
    let commands = PipeClient::open(COMMANDS_PIPE, true)?;
    if commands.server_pid() != events.server_pid() {
        return Err("the two pipes belong to different processes".into());
    }
    Ok((events, commands))
}

/// Release builds only talk to consolepc-daemon.exe from our own folder.
fn server_trusted(pipe: &PipeClient) -> bool {
    if cfg!(debug_assertions) {
        return true;
    }
    let Some(pid) = pipe.server_pid() else { return false };
    let Some(server) = image_path(pid) else { return false };
    let Ok(ours) = std::env::current_exe() else { return false };
    let expected = ours.with_file_name("consolepc-daemon.exe");
    server.to_string_lossy().to_lowercase() == expected.to_string_lossy().to_lowercase()
}

fn read_events<F: Fn(LinkEvent)>(events: &PipeClient, on_event: &F) {
    let mut pending: Vec<u8> = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = match events.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        pending.extend_from_slice(&buf[..n]);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            if let Ok(value) = serde_json::from_slice::<Value>(&line[..line.len() - 1]) {
                on_event(LinkEvent::Message(value));
            }
        }
        if pending.len() > MAX_LINE {
            return;
        }
    }
}
