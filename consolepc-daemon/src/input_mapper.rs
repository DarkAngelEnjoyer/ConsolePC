//! Controller → intent mapping.
//!
//! This module never touches SDL or Win32: `main.rs` converts SDL buttons to
//! `PadButton`, and `sendinput.rs` turns `InputAction`s into real input. That
//! keeps everything here testable.

use std::time::{Duration, Instant};

/// How long Guide + Start must be held to force-close the game.
pub const KILL_CHORD_HOLD: Duration = Duration::from_millis(2000);
/// Mouse emulation tick while a stick is deflected (~120 Hz).
pub const POINTER_TICK: Duration = Duration::from_millis(8);
/// Held direction: first repeat after this long, then every `REPEAT_EVERY`.
pub const REPEAT_DELAY: Duration = Duration::from_millis(400);
pub const REPEAT_EVERY: Duration = Duration::from_millis(110);

/// Layout-neutral button names (South = A on Xbox, Cross on PlayStation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadButton {
    South,
    East,
    West,
    North,
    Back,
    Guide,
    Start,
    LeftStick,
    RightStick,
    LeftShoulder,
    RightShoulder,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}

/// Navigation events sent to the shell. The shell never sees raw buttons,
/// so remapping lives in one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavEvent {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Secondary,
    Options,
    Menu,
    TabLeft,
    TabRight,
}

impl NavEvent {
    pub fn name(self) -> &'static str {
        match self {
            NavEvent::Up => "up",
            NavEvent::Down => "down",
            NavEvent::Left => "left",
            NavEvent::Right => "right",
            NavEvent::Confirm => "confirm",
            NavEvent::Back => "back",
            NavEvent::Secondary => "secondary",
            NavEvent::Options => "options",
            NavEvent::Menu => "menu",
            NavEvent::TabLeft => "tab_left",
            NavEvent::TabRight => "tab_right",
        }
    }

    fn is_direction(self) -> bool {
        matches!(self, NavEvent::Up | NavEvent::Down | NavEvent::Left | NavEvent::Right)
    }
}

pub fn button_to_nav(b: PadButton) -> Option<NavEvent> {
    use NavEvent::*;
    Some(match b {
        PadButton::DPadUp => Up,
        PadButton::DPadDown => Down,
        PadButton::DPadLeft => Left,
        PadButton::DPadRight => Right,
        PadButton::South => Confirm,
        PadButton::East => Back,
        PadButton::West => Secondary,
        PadButton::North => Options,
        PadButton::Start => Menu,
        PadButton::LeftShoulder => TabLeft,
        PadButton::RightShoulder => TabRight,
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Guide button and chords
// ---------------------------------------------------------------------------

/// What the chord tracker decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordEvent {
    /// Guide pressed and released with nothing else in between.
    GuideTap,
    /// Guide + Start held for `KILL_CHORD_HOLD`.
    KillChord,
    /// Guide + Back (Create / View) pressed: desktop mode on or off.
    DesktopToggle,
}

/// Tracks the Guide button and its chords across all connected pads.
///
/// - Guide down, Guide up with no other button in between → `GuideTap`
/// - Guide held, Start pressed, both held ≥ hold time      → `KillChord`
/// - Guide held, Back pressed                             → `DesktopToggle`
/// - Any other button while Guide is held "consumes" Guide, so releasing
///   it afterwards doesn't also open the shell.
#[derive(Debug, Default)]
pub struct ChordTracker {
    guide_down: bool,
    start_down: bool,
    guide_consumed: bool,
    chord_started: Option<Instant>,
    chord_fired: bool,
}

impl ChordTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a button edge. Returns `(event, swallow)`: `swallow` is true when
    /// the press belongs to Guide/chord handling and must not be routed on.
    pub fn on_button(
        &mut self,
        b: PadButton,
        pressed: bool,
        now: Instant,
    ) -> (Option<ChordEvent>, bool) {
        match (b, pressed) {
            (PadButton::Guide, true) => {
                self.guide_down = true;
                self.guide_consumed = false;
                self.chord_fired = false;
                self.arm_if_ready(now);
                (None, true)
            }
            (PadButton::Guide, false) => {
                let tap = self.guide_down && !self.guide_consumed;
                self.guide_down = false;
                self.chord_started = None;
                (tap.then_some(ChordEvent::GuideTap), true)
            }
            (PadButton::Start, down) => {
                self.start_down = down;
                if !down {
                    self.chord_started = None;
                }
                if self.guide_down {
                    self.guide_consumed = true;
                    self.arm_if_ready(now);
                    (None, true)
                } else {
                    (None, false)
                }
            }
            (PadButton::Back, true) if self.guide_down => {
                self.guide_consumed = true;
                (Some(ChordEvent::DesktopToggle), true)
            }
            (_, true) if self.guide_down => {
                // Guide + any other button: reserved. Swallow it.
                self.guide_consumed = true;
                (None, true)
            }
            // A release of something pressed while Guide was held.
            (_, false) if self.guide_down => (None, true),
            _ => (None, false),
        }
    }

    /// Call after every wake-up. Fires the kill chord once the hold elapses.
    pub fn poll(&mut self, now: Instant) -> Option<ChordEvent> {
        let started = self.chord_started?;
        if !self.chord_fired && now.duration_since(started) >= KILL_CHORD_HOLD {
            self.chord_fired = true;
            self.chord_started = None;
            return Some(ChordEvent::KillChord);
        }
        None
    }

    /// Time until the chord could fire, so the loop knows how long it may
    /// block. `None` means no chord in progress.
    pub fn time_until_deadline(&self, now: Instant) -> Option<Duration> {
        self.chord_started
            .map(|s| (s + KILL_CHORD_HOLD).saturating_duration_since(now))
    }

    fn arm_if_ready(&mut self, now: Instant) {
        if self.guide_down && self.start_down && self.chord_started.is_none() {
            self.chord_started = Some(now);
        }
    }
}

// ---------------------------------------------------------------------------
// Held-direction repeat (D-pad and left stick, for menus)
// ---------------------------------------------------------------------------

/// Turns a held D-pad direction or a deflected left stick into repeated
/// navigation events, like holding an arrow key.
#[derive(Debug, Default)]
pub struct NavRepeat {
    dpad: Option<NavEvent>,
    stick: (i16, i16),
    stick_dir: Option<NavEvent>,
    held: Option<NavEvent>,
    next_fire: Option<Instant>,
}

const STICK_NAV_ON: i32 = 20000;
const STICK_NAV_OFF: i32 = 12000;

impl NavRepeat {
    pub fn new() -> Self {
        Self::default()
    }

    /// D-pad edge. Returns an event to send right away (the first press).
    pub fn on_dpad(&mut self, nav: NavEvent, pressed: bool, now: Instant) -> Option<NavEvent> {
        if !nav.is_direction() {
            return None;
        }
        if pressed {
            self.dpad = Some(nav);
        } else if self.dpad == Some(nav) {
            self.dpad = None;
        }
        self.update(now)
    }

    /// Left stick movement. Returns an event when the stick tips into a new
    /// direction.
    pub fn on_stick(&mut self, axis: PadAxis, value: i16, now: Instant) -> Option<NavEvent> {
        match axis {
            PadAxis::LeftX => self.stick.0 = value,
            PadAxis::LeftY => self.stick.1 = value,
            _ => return None,
        }
        let (x, y) = (self.stick.0 as i32, self.stick.1 as i32);
        let threshold = if self.stick_dir.is_some() { STICK_NAV_OFF } else { STICK_NAV_ON };
        self.stick_dir = if x.abs().max(y.abs()) < threshold {
            None
        } else if x.abs() > y.abs() {
            Some(if x > 0 { NavEvent::Right } else { NavEvent::Left })
        } else {
            // SDL: negative Y is up.
            Some(if y > 0 { NavEvent::Down } else { NavEvent::Up })
        };
        self.update(now)
    }

    fn update(&mut self, now: Instant) -> Option<NavEvent> {
        let want = self.dpad.or(self.stick_dir);
        if want == self.held {
            return None;
        }
        self.held = want;
        self.next_fire = want.map(|_| now + REPEAT_DELAY);
        want
    }

    /// Call after every wake-up; returns a repeat when one is due.
    pub fn poll(&mut self, now: Instant) -> Option<NavEvent> {
        let due = self.next_fire?;
        if now < due {
            return None;
        }
        self.next_fire = Some(now + REPEAT_EVERY);
        self.held
    }

    pub fn time_until_next(&self, now: Instant) -> Option<Duration> {
        self.next_fire.map(|t| t.saturating_duration_since(now))
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

// ---------------------------------------------------------------------------
// Desktop mode: controller as mouse and keyboard
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
    Up,
    Down,
    Left,
    Right,
    LeftWindows,
    BrowserBack,
    BrowserForward,
    Backspace,
    Delete,
    Space,
    Tab,
    Home,
    End,
}

impl Key {
    /// Names the shell's keyboard uses in `key_press`.
    pub fn from_name(name: &str) -> Option<Key> {
        Some(match name {
            "escape" => Key::Escape,
            "enter" => Key::Enter,
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "backspace" => Key::Backspace,
            "delete" => Key::Delete,
            "space" => Key::Space,
            "tab" => Key::Tab,
            "home" => Key::Home,
            "end" => Key::End,
            _ => return None,
        })
    }
}

/// One piece of real input for `sendinput.rs` to inject.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputAction {
    MouseMove { dx: i32, dy: i32 },
    Mouse { button: MouseButton, down: bool },
    /// Wheel movement in Windows units (120 = one notch). Positive = up / right.
    Wheel { vertical: i32, horizontal: i32 },
    Key { key: Key, down: bool },
}

/// Left stick moves the pointer, right stick scrolls, buttons click and press
/// keys. Triangle / Y (keyboard) and the Guide chords are handled in main.rs.
#[derive(Debug)]
pub struct PointerEmulator {
    left: (i16, i16),
    right: (i16, i16),
    slow_trigger: i16,
    last_tick: Option<Instant>,
    /// Sub-pixel / sub-notch remainders so slow movement still moves.
    carry_move: (f32, f32),
    carry_wheel: (f32, f32),
    /// Things currently held down, released on reset.
    held_mouse: Vec<MouseButton>,
    held_keys: Vec<Key>,
}

impl Default for PointerEmulator {
    fn default() -> Self {
        Self {
            left: (0, 0),
            right: (0, 0),
            slow_trigger: 0,
            last_tick: None,
            carry_move: (0.0, 0.0),
            carry_wheel: (0.0, 0.0),
            held_mouse: Vec::new(),
            held_keys: Vec::new(),
        }
    }
}

const DEADZONE: f32 = 0.16;
/// Full-tilt pointer speed in pixels per second.
const MAX_POINTER_SPEED: f32 = 1800.0;
/// Speed multiplier while L2 / LT is held.
const SLOW_FACTOR: f32 = 0.3;
/// Full-tilt scroll speed in notches per second.
const MAX_SCROLL_NOTCHES: f32 = 14.0;

fn stick_vector((x, y): (i16, i16)) -> (f32, f32) {
    let (x, y) = (x as f32 / 32767.0, y as f32 / 32767.0);
    let mag = (x * x + y * y).sqrt().min(1.0);
    if mag < DEADZONE {
        return (0.0, 0.0);
    }
    // Rescale past the dead zone and curve it, so small tilts are precise.
    let scaled = ((mag - DEADZONE) / (1.0 - DEADZONE)).powf(2.2);
    (x / mag * scaled, y / mag * scaled)
}

impl PointerEmulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_axis(&mut self, axis: PadAxis, value: i16) {
        match axis {
            PadAxis::LeftX => self.left.0 = value,
            PadAxis::LeftY => self.left.1 = value,
            PadAxis::RightX => self.right.0 = value,
            PadAxis::RightY => self.right.1 = value,
            PadAxis::LeftTrigger => self.slow_trigger = value,
            PadAxis::RightTrigger => {}
        }
        if !self.wants_tick() {
            self.last_tick = None;
        }
    }

    /// Buttons in desktop mode. North (keyboard) never reaches here.
    pub fn on_button(&mut self, b: PadButton, pressed: bool) -> Vec<InputAction> {
        let (mouse_button, key, tap) = match b {
            PadButton::South => (Some(MouseButton::Left), None, false),
            PadButton::East => (Some(MouseButton::Right), None, false),
            PadButton::RightStick => (Some(MouseButton::Middle), None, false),
            PadButton::West => (None, Some(Key::Escape), false),
            PadButton::Start => (None, Some(Key::Enter), false),
            PadButton::DPadUp => (None, Some(Key::Up), false),
            PadButton::DPadDown => (None, Some(Key::Down), false),
            PadButton::DPadLeft => (None, Some(Key::Left), false),
            PadButton::DPadRight => (None, Some(Key::Right), false),
            // Windows key on release would race with Guide + Back; tap on press.
            PadButton::Back => (None, Some(Key::LeftWindows), true),
            PadButton::LeftShoulder => (None, Some(Key::BrowserBack), true),
            PadButton::RightShoulder => (None, Some(Key::BrowserForward), true),
            _ => (None, None, false),
        };

        let mut out = Vec::new();
        if let Some(button) = mouse_button {
            let is_held = self.held_mouse.contains(&button);
            if pressed && !is_held {
                self.held_mouse.push(button);
                out.push(InputAction::Mouse { button, down: true });
            } else if !pressed && is_held {
                self.held_mouse.retain(|h| *h != button);
                out.push(InputAction::Mouse { button, down: false });
            }
        } else if let Some(key) = key {
            if tap {
                if pressed {
                    out.push(InputAction::Key { key, down: true });
                    out.push(InputAction::Key { key, down: false });
                }
            } else {
                let is_held = self.held_keys.contains(&key);
                if pressed && !is_held {
                    self.held_keys.push(key);
                    out.push(InputAction::Key { key, down: true });
                } else if !pressed && is_held {
                    self.held_keys.retain(|h| *h != key);
                    out.push(InputAction::Key { key, down: false });
                }
            }
        }
        out
    }

    /// True while a stick is outside the dead zone, so the main loop must
    /// keep ticking instead of blocking forever.
    pub fn wants_tick(&self) -> bool {
        stick_vector(self.left) != (0.0, 0.0) || stick_vector(self.right) != (0.0, 0.0)
    }

    /// Called every `POINTER_TICK` while `wants_tick()` is true.
    pub fn tick(&mut self, now: Instant) -> Vec<InputAction> {
        let dt = match self.last_tick.replace(now) {
            // Cap dt so a long stall doesn't fling the pointer.
            Some(prev) => now.duration_since(prev).as_secs_f32().min(0.05),
            None => POINTER_TICK.as_secs_f32(),
        };
        let mut out = Vec::new();

        let (lx, ly) = stick_vector(self.left);
        if (lx, ly) != (0.0, 0.0) {
            let slow = if self.slow_trigger > 16000 { SLOW_FACTOR } else { 1.0 };
            let speed = MAX_POINTER_SPEED * slow * dt;
            self.carry_move.0 += lx * speed;
            self.carry_move.1 += ly * speed;
            let (dx, dy) = (self.carry_move.0.trunc(), self.carry_move.1.trunc());
            self.carry_move.0 -= dx;
            self.carry_move.1 -= dy;
            if dx != 0.0 || dy != 0.0 {
                out.push(InputAction::MouseMove { dx: dx as i32, dy: dy as i32 });
            }
        }

        let (rx, ry) = stick_vector(self.right);
        if (rx, ry) != (0.0, 0.0) {
            let units = MAX_SCROLL_NOTCHES * 120.0 * dt;
            // Stick up (negative Y) scrolls up (positive wheel).
            self.carry_wheel.0 += -ry * units;
            self.carry_wheel.1 += rx * units;
            let (v, h) = (self.carry_wheel.0.trunc(), self.carry_wheel.1.trunc());
            self.carry_wheel.0 -= v;
            self.carry_wheel.1 -= h;
            if v != 0.0 || h != 0.0 {
                out.push(InputAction::Wheel { vertical: v as i32, horizontal: h as i32 });
            }
        }
        out
    }

    /// Drop all held state, e.g. when leaving desktop mode, so nothing stays
    /// pressed and the cursor doesn't drift. Returns the releases to send.
    pub fn reset(&mut self) -> Vec<InputAction> {
        let mut out: Vec<InputAction> = self
            .held_mouse
            .iter()
            .map(|&button| InputAction::Mouse { button, down: false })
            .collect();
        out.extend(self.held_keys.iter().map(|&key| InputAction::Key { key, down: false }));
        *self = Self::default();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_guide_is_a_tap() {
        let mut c = ChordTracker::new();
        let t = Instant::now();
        assert_eq!(c.on_button(PadButton::Guide, true, t), (None, true));
        assert_eq!(
            c.on_button(PadButton::Guide, false, t),
            (Some(ChordEvent::GuideTap), true)
        );
    }

    #[test]
    fn chord_fires_after_hold_and_suppresses_tap() {
        let mut c = ChordTracker::new();
        let t = Instant::now();
        c.on_button(PadButton::Guide, true, t);
        c.on_button(PadButton::Start, true, t);
        assert_eq!(c.poll(t + Duration::from_millis(500)), None);
        assert_eq!(c.poll(t + KILL_CHORD_HOLD), Some(ChordEvent::KillChord));
        assert_eq!(c.poll(t + KILL_CHORD_HOLD * 2), None, "fires once");
        assert_eq!(c.on_button(PadButton::Guide, false, t).0, None);
    }

    #[test]
    fn early_release_cancels_chord() {
        let mut c = ChordTracker::new();
        let t = Instant::now();
        c.on_button(PadButton::Guide, true, t);
        c.on_button(PadButton::Start, true, t);
        c.on_button(PadButton::Start, false, t + Duration::from_millis(300));
        assert_eq!(c.poll(t + KILL_CHORD_HOLD), None);
        assert!(c.time_until_deadline(t).is_none());
    }

    #[test]
    fn guide_back_toggles_desktop_without_tap() {
        let mut c = ChordTracker::new();
        let t = Instant::now();
        c.on_button(PadButton::Guide, true, t);
        assert_eq!(
            c.on_button(PadButton::Back, true, t),
            (Some(ChordEvent::DesktopToggle), true)
        );
        assert_eq!(c.on_button(PadButton::Back, false, t), (None, true));
        assert_eq!(c.on_button(PadButton::Guide, false, t), (None, true));
    }

    #[test]
    fn start_alone_is_not_swallowed() {
        let mut c = ChordTracker::new();
        assert_eq!(c.on_button(PadButton::Start, true, Instant::now()), (None, false));
    }

    #[test]
    fn dpad_repeats_while_held() {
        let mut r = NavRepeat::new();
        let t = Instant::now();
        assert_eq!(r.on_dpad(NavEvent::Down, true, t), Some(NavEvent::Down));
        assert_eq!(r.poll(t + Duration::from_millis(100)), None);
        assert_eq!(r.poll(t + REPEAT_DELAY), Some(NavEvent::Down));
        assert_eq!(r.on_dpad(NavEvent::Down, false, t + REPEAT_DELAY), None);
        assert_eq!(r.poll(t + REPEAT_DELAY * 3), None);
    }

    #[test]
    fn stick_tips_into_direction_once() {
        let mut r = NavRepeat::new();
        let t = Instant::now();
        assert_eq!(r.on_stick(PadAxis::LeftX, 30000, t), Some(NavEvent::Right));
        assert_eq!(r.on_stick(PadAxis::LeftX, 31000, t), None);
        assert_eq!(r.on_stick(PadAxis::LeftX, 0, t), None);
        assert_eq!(r.on_stick(PadAxis::LeftY, -30000, t), Some(NavEvent::Up));
    }

    #[test]
    fn click_and_release() {
        let mut p = PointerEmulator::new();
        assert_eq!(
            p.on_button(PadButton::South, true),
            vec![InputAction::Mouse { button: MouseButton::Left, down: true }]
        );
        // Reset releases what's held.
        assert_eq!(
            p.reset(),
            vec![InputAction::Mouse { button: MouseButton::Left, down: false }]
        );
    }

    #[test]
    fn stick_moves_pointer() {
        let mut p = PointerEmulator::new();
        p.on_axis(PadAxis::LeftX, 32767);
        assert!(p.wants_tick());
        let t = Instant::now();
        let actions = p.tick(t);
        assert!(matches!(actions[0], InputAction::MouseMove { dx, dy: 0 } if dx > 0));
        p.on_axis(PadAxis::LeftX, 1000);
        assert!(!p.wants_tick());
    }
}
