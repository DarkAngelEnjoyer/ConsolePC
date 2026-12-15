//! consolepc-daemon: always-on controller input daemon.
//!
//! One thread, one blocking SDL3 event loop. The loop blocks indefinitely
//! unless something time-based is pending:
//!   - the force-close chord is being held → wake at the chord deadline
//!   - a menu direction is held            → wake for the next repeat
//!   - a stick is deflected in desktop mode → wake every POINTER_TICK
//! Otherwise the process does nothing until a controller, the shell (via the
//! IPC thread) or a game exit (via a watcher thread) wakes it.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod focus;
mod input_mapper;
mod ipc;
#[macro_use]
mod logging;
mod power;
mod process_manager;
mod sendinput;
mod state;

use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use sdl3::event::Event;
use sdl3::gamepad::{Axis, Button, Gamepad};

use input_mapper::{
    ChordEvent, ChordTracker, Key, NavEvent, NavRepeat, POINTER_TICK, PadAxis, PadButton,
    PointerEmulator, button_to_nav,
};
use ipc::{DaemonToShell, IpcHandle, IpcIn, PROTOCOL_VERSION, ShellToDaemon};
use state::{GameSession, InputRoute, SystemState, Transition};

/// Payload-less marker pushed from other threads to wake the loop.
struct Wake;

/// Messages from the daemon's own background threads.
enum Internal {
    /// A tracked game's process ended (after the grace period).
    GameProcessEnded { pid: u32 },
}

type Waker = Arc<dyn Fn() + Send + Sync>;

struct Daemon {
    state: SystemState,
    chord: ChordTracker,
    repeat: NavRepeat,
    pointer: PointerEmulator,
    ipc: IpcHandle,
    shell_pid: Option<u32>,
    controllers: BTreeMap<u32, String>,
    internal_tx: Sender<Internal>,
    internal_rx: Receiver<Internal>,
    wake: Waker,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    logging::init();
    log!("[daemon] ConsolePC daemon {}", env!("CARGO_PKG_VERSION"));

    // The daemon has no window, so it's never "focused". Without this hint
    // SDL drops gamepad events whenever another app is in front.
    sdl3::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");

    let sdl = sdl3::init()?;
    let gamepads = sdl.gamepad()?;
    let events = sdl.event()?;
    events.register_custom_event::<Wake>()?;

    let sender = Mutex::new(events.event_sender());
    let wake: Waker = Arc::new(move || {
        if let Ok(sender) = sender.lock() {
            let _ = sender.push_custom_event(Wake);
        }
    });

    let ipc = {
        let wake = wake.clone();
        ipc::start(move || wake())?
    };

    let mut pump = sdl.event_pump()?;
    // Opened pads must stay alive or SDL stops reporting them.
    let mut open_pads: BTreeMap<u32, Gamepad> = BTreeMap::new();
    let (internal_tx, internal_rx) = mpsc::channel();

    let mut d = Daemon {
        state: SystemState::default(),
        chord: ChordTracker::new(),
        repeat: NavRepeat::new(),
        pointer: PointerEmulator::new(),
        ipc,
        shell_pid: None,
        controllers: BTreeMap::new(),
        internal_tx,
        internal_rx,
        wake,
    };
    log!("[daemon] started, waiting for controllers and the shell");

    loop {
        // ---- 1. Block until there's something to do -------------------------
        let event = match d.next_wake_in(Instant::now()) {
            None => Some(pump.wait_event()),
            Some(t) => pump.wait_event_timeout(t.as_millis().clamp(1, u32::MAX as u128) as u32),
        };

        // ---- 2. Time-based work (runs on timeouts and on real events) -------
        let now = Instant::now();
        if let Some(ce) = d.chord.poll(now) {
            d.on_chord(ce);
        }
        if d.state.input_route() == InputRoute::ShellNav {
            if let Some(nav) = d.repeat.poll(now) {
                d.send_nav(nav);
            }
        }
        if d.state.input_route() == InputRoute::PointerEmulation && d.pointer.wants_tick() {
            sendinput::send(&d.pointer.tick(now));
        }

        let Some(event) = event else { continue }; // timeout only

        // ---- 3. Event dispatch ---------------------------------------------
        match event {
            Event::Quit { .. } => break,

            Event::ControllerDeviceAdded { which, .. } => {
                if let Ok(pad) = gamepads.open(which) {
                    let name = pad.name().unwrap_or_else(|| "Controller".into());
                    log!("[pad] connected #{which}: {name}");
                    d.ipc.send(DaemonToShell::ControllerConnected { id: which, name: name.clone() });
                    d.controllers.insert(which, name);
                    open_pads.insert(which, pad);
                }
            }
            Event::ControllerDeviceRemoved { which, .. } => {
                open_pads.remove(&which);
                d.controllers.remove(&which);
                log!("[pad] disconnected #{which}");
                d.ipc.send(DaemonToShell::ControllerDisconnected { id: which });
            }

            Event::ControllerButtonDown { button, .. } => d.on_button(button, true, now),
            Event::ControllerButtonUp { button, .. } => d.on_button(button, false, now),
            Event::ControllerAxisMotion { axis, value, .. } => d.on_axis(axis, value, now),

            e if e.is_user_event() => {
                if e.as_user_event_type::<Wake>().is_some() {
                    d.drain_messages();
                }
            }

            _ => {}
        }
    }

    Ok(())
}

impl Daemon {
    /// How long the loop may block. `None` = forever.
    fn next_wake_in(&self, now: Instant) -> Option<Duration> {
        let route = self.state.input_route();
        let candidates = [
            self.chord.time_until_deadline(now),
            (route == InputRoute::ShellNav).then(|| self.repeat.time_until_next(now)).flatten(),
            (route == InputRoute::PointerEmulation && self.pointer.wants_tick()).then_some(POINTER_TICK),
        ];
        candidates.into_iter().flatten().min()
    }

    fn game_title(&self) -> Option<String> {
        self.state.active_game().map(|g| g.title.clone())
    }

    /// Apply a transition and do everything that follows from it: tell the
    /// shell, release held input, move window focus.
    fn transition(&mut self, t: Transition) {
        let old = self.state.clone();
        self.state = std::mem::take(&mut self.state).apply(t);
        if self.state == old {
            return;
        }
        log!("[state] {} -> {}", describe(&old), describe(&self.state));

        if old.input_route() != self.state.input_route() {
            self.repeat.reset();
            if old.input_route() == InputRoute::PointerEmulation {
                sendinput::send(&self.pointer.reset());
            }
        }
        if old.mode_name() != self.state.mode_name()
            || old.active_game() != self.state.active_game()
        {
            self.ipc.send(DaemonToShell::State {
                mode: self.state.mode_name(),
                game: self.game_title(),
            });
        }
        if old.keyboard_open() != self.state.keyboard_open() {
            self.ipc.send(DaemonToShell::Keyboard { open: self.state.keyboard_open() });
        }
        if old.mode_name() != "shell" && self.state.mode_name() == "shell" {
            self.focus_shell();
        }
    }

    fn focus_shell(&self) {
        if let Some(pid) = self.shell_pid {
            focus::focus_shell(pid);
        }
    }

    fn send_nav(&self, nav: NavEvent) {
        self.ipc.send(DaemonToShell::Nav { action: nav.name() });
    }

    fn on_button(&mut self, button: Button, pressed: bool, now: Instant) {
        let Some(b) = map_button(button) else { return };

        // Guide and its chords are handled in every state, first.
        let (chord_event, swallowed) = self.chord.on_button(b, pressed, now);
        if let Some(ce) = chord_event {
            self.on_chord(ce);
        }
        if swallowed {
            return;
        }

        // Triangle / Y opens and closes the keyboard on the desktop.
        if b == PadButton::North && matches!(self.state, SystemState::Desktop { .. }) {
            if pressed {
                self.transition(Transition::ToggleKeyboard);
            }
            return;
        }

        match self.state.input_route() {
            InputRoute::ShellNav => {
                if let Some(nav) = button_to_nav(b) {
                    let is_dpad = matches!(
                        b,
                        PadButton::DPadUp | PadButton::DPadDown | PadButton::DPadLeft | PadButton::DPadRight
                    );
                    if is_dpad {
                        if let Some(nav) = self.repeat.on_dpad(nav, pressed, now) {
                            self.send_nav(nav);
                        }
                    } else if pressed {
                        self.send_nav(nav);
                    }
                }
            }
            InputRoute::PointerEmulation => sendinput::send(&self.pointer.on_button(b, pressed)),
            InputRoute::Passthrough => {} // the game reads the pad itself
        }
    }

    fn on_axis(&mut self, axis: Axis, value: i16, now: Instant) {
        let a = map_axis(axis);
        match self.state.input_route() {
            InputRoute::ShellNav => {
                if let Some(nav) = self.repeat.on_stick(a, value, now) {
                    self.send_nav(nav);
                }
            }
            InputRoute::PointerEmulation => self.pointer.on_axis(a, value),
            InputRoute::Passthrough => {}
        }
    }

    fn on_chord(&mut self, ce: ChordEvent) {
        match ce {
            ChordEvent::GuideTap => {
                let was_shell = self.state.mode_name() == "shell";
                self.transition(Transition::GuidePressed);
                self.ipc.send(DaemonToShell::ShowHome { suspended_game: self.game_title() });
                if was_shell {
                    // Already home, but something else may have taken focus.
                    self.focus_shell();
                }
            }
            ChordEvent::DesktopToggle => match self.state {
                SystemState::Desktop { .. } => self.transition(Transition::LeaveDesktop),
                SystemState::Shell { suspended_game: None } => self.transition(Transition::EnterDesktop),
                _ => log!("[state] desktop mode is only available with no game running"),
            },
            ChordEvent::KillChord => self.kill_active_game(),
        }
    }

    fn kill_active_game(&mut self) {
        let Some(game) = self.state.active_game().cloned() else {
            log!("[kill] nothing to close");
            return;
        };
        match process_manager::kill_game(game.pid, self.shell_pid) {
            Ok(pid) => {
                log!("[kill] closed {} (pid {pid})", game.title);
                self.transition(Transition::GameKilled);
                self.ipc.send(DaemonToShell::GameEnded { pid, killed: true });
                self.ipc.send(DaemonToShell::ShowHome { suspended_game: None });
                self.focus_shell();
            }
            Err(e) => log!("[kill] couldn't close {} (pid {}): {e}", game.title, game.pid),
        }
    }

    fn game_ended(&mut self, pid: u32) {
        if self.state.active_game().map(|g| g.pid) != Some(pid) {
            return; // a pid we've already moved on from (launcher handover)
        }
        log!("[game] pid {pid} ended");
        self.transition(Transition::GameExited);
        self.ipc.send(DaemonToShell::GameEnded { pid, killed: false });
    }

    fn drain_messages(&mut self) {
        while let Ok(msg) = self.internal_rx.try_recv() {
            match msg {
                Internal::GameProcessEnded { pid } => {
                    if !process_manager::is_alive(pid) {
                        self.game_ended(pid);
                    }
                }
            }
        }
        while let Ok(msg) = self.ipc.inbound.try_recv() {
            match msg {
                IpcIn::Connected { pid } => {
                    self.shell_pid = Some(pid);
                    self.ipc.send(DaemonToShell::Hello {
                        protocol: PROTOCOL_VERSION,
                        mode: self.state.mode_name(),
                        game: self.game_title(),
                    });
                    for (&id, name) in &self.controllers {
                        self.ipc.send(DaemonToShell::ControllerConnected { id, name: name.clone() });
                    }
                    if self.state.keyboard_open() {
                        self.ipc.send(DaemonToShell::Keyboard { open: true });
                    }
                }
                IpcIn::Disconnected => {
                    self.shell_pid = None;
                    // Nobody to draw the keyboard any more.
                    self.transition(Transition::CloseKeyboard);
                }
                IpcIn::Command(cmd) => self.on_command(cmd),
            }
        }
    }

    fn on_command(&mut self, cmd: ShellToDaemon) {
        match cmd {
            ShellToDaemon::GameLaunched { pid, title } => {
                match process_manager::check_game_process(pid, self.shell_pid) {
                    Ok(path) => {
                        log!("[game] tracking {title} (pid {pid}, {})", path.display());
                        self.transition(Transition::GameLaunched(GameSession { pid, title }));
                        let tx = self.internal_tx.clone();
                        let wake = self.wake.clone();
                        let watched = process_manager::watch_exit(pid, move || {
                            thread::sleep(process_manager::EXIT_GRACE);
                            let _ = tx.send(Internal::GameProcessEnded { pid });
                            wake();
                        });
                        if let Err(e) = watched {
                            log!("[game] can't watch pid {pid} for exit: {e}");
                        }
                    }
                    Err(why) => log!("[game] ignored game_launched for pid {pid}: {why}"),
                }
            }
            ShellToDaemon::GameExited { pid } => self.game_ended(pid),
            ShellToDaemon::ResumeGame => {
                self.transition(Transition::ResumeGame);
                if let SystemState::InGame(game) = &self.state {
                    focus::focus_game(game.pid);
                }
            }
            ShellToDaemon::QuitGame => self.kill_active_game(),
            ShellToDaemon::EnterDesktop => self.transition(Transition::EnterDesktop),
            ShellToDaemon::Sleep => power::execute(power::PowerAction::Sleep),
            ShellToDaemon::Power { action } => match power::PowerAction::from_name(&action) {
                Some(a) => power::execute(a),
                None => log!("[power] unknown action {action:?}"),
            },
            ShellToDaemon::SetPowerPlan { guid } => log!("[power] set plan {guid} requested (not implemented)"),
            ShellToDaemon::TypeText { text } => {
                if self.state.keyboard_open() {
                    sendinput::type_text(&text);
                }
            }
            ShellToDaemon::KeyPress { key } => {
                if self.state.keyboard_open() {
                    match Key::from_name(&key) {
                        Some(k) => sendinput::tap(k),
                        None => log!("[input] unknown key {key:?}"),
                    }
                }
            }
            ShellToDaemon::KeyboardClose => self.transition(Transition::CloseKeyboard),
        }
    }
}

fn describe(s: &SystemState) -> String {
    match s {
        SystemState::Shell { suspended_game: Some(g) } => format!("shell (suspended {})", g.title),
        SystemState::Shell { suspended_game: None } => "shell".into(),
        SystemState::Desktop { keyboard: true } => "desktop (keyboard)".into(),
        SystemState::Desktop { keyboard: false } => "desktop".into(),
        SystemState::InGame(g) => format!("in game ({})", g.title),
    }
}

/// The only place that knows SDL's button names.
fn map_button(b: Button) -> Option<PadButton> {
    Some(match b {
        Button::South => PadButton::South,
        Button::East => PadButton::East,
        Button::West => PadButton::West,
        Button::North => PadButton::North,
        Button::Back => PadButton::Back,
        Button::Guide => PadButton::Guide,
        Button::Start => PadButton::Start,
        Button::LeftStick => PadButton::LeftStick,
        Button::RightStick => PadButton::RightStick,
        Button::LeftShoulder => PadButton::LeftShoulder,
        Button::RightShoulder => PadButton::RightShoulder,
        Button::DPadUp => PadButton::DPadUp,
        Button::DPadDown => PadButton::DPadDown,
        Button::DPadLeft => PadButton::DPadLeft,
        Button::DPadRight => PadButton::DPadRight,
        _ => return None, // paddles, touchpad click, misc
    })
}

fn map_axis(a: Axis) -> PadAxis {
    match a {
        Axis::LeftX => PadAxis::LeftX,
        Axis::LeftY => PadAxis::LeftY,
        Axis::RightX => PadAxis::RightX,
        Axis::RightY => PadAxis::RightY,
        Axis::TriggerLeft => PadAxis::LeftTrigger,
        Axis::TriggerRight => PadAxis::RightTrigger,
    }
}
