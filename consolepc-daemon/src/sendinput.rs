//! Injects mouse and keyboard input with SendInput.
//!
//! The daemon runs elevated, so its input also reaches windows that run as
//! admin (a normal process would be blocked by UIPI).

use std::mem::size_of;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
    VIRTUAL_KEY, VK_BACK, VK_BROWSER_BACK, VK_BROWSER_FORWARD, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_HOME, VK_LEFT, VK_LWIN, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};

use crate::input_mapper::{InputAction, Key, MouseButton};

/// The longest text the shell's keyboard may type in one message.
pub const MAX_TEXT: usize = 256;

pub fn send(actions: &[InputAction]) {
    let inputs: Vec<INPUT> = actions.iter().map(to_input).collect();
    submit(&inputs);
}

/// Tap a key (down and up).
pub fn tap(key: Key) {
    send(&[InputAction::Key { key, down: true }, InputAction::Key { key, down: false }]);
}

/// Type text into whatever has keyboard focus, as Unicode characters (so it
/// doesn't depend on the keyboard layout).
pub fn type_text(text: &str) {
    let mut inputs = Vec::new();
    for unit in text.chars().take(MAX_TEXT).flat_map(|c| {
        let mut buf = [0u16; 2];
        c.encode_utf16(&mut buf).to_vec()
    }) {
        for up in [false, true] {
            let mut flags = KEYEVENTF_UNICODE;
            if up {
                flags |= KEYEVENTF_KEYUP;
            }
            inputs.push(keyboard_input(VIRTUAL_KEY(0), unit, flags));
        }
    }
    submit(&inputs);
}

fn submit(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        crate::log!("[input] SendInput sent {sent} of {} events", inputs.len());
    }
}

fn to_input(action: &InputAction) -> INPUT {
    match *action {
        InputAction::MouseMove { dx, dy } => mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE),
        InputAction::Mouse { button, down } => {
            let flags = match (button, down) {
                (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
                (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
                (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
                (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
                (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
                (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
            };
            mouse_input(0, 0, 0, flags)
        }
        InputAction::Wheel { vertical, horizontal } => {
            // One INPUT can't carry both; vertical wins, horizontal is rare.
            if vertical != 0 {
                mouse_input(0, 0, vertical, MOUSEEVENTF_WHEEL)
            } else {
                mouse_input(0, 0, horizontal, MOUSEEVENTF_HWHEEL)
            }
        }
        InputAction::Key { key, down } => {
            let (vk, extended) = virtual_key(key);
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if !down {
                flags |= KEYEVENTF_KEYUP;
            }
            keyboard_input(vk, 0, flags)
        }
    }
}

fn virtual_key(key: Key) -> (VIRTUAL_KEY, bool) {
    match key {
        Key::Escape => (VK_ESCAPE, false),
        Key::Enter => (VK_RETURN, false),
        Key::Up => (VK_UP, true),
        Key::Down => (VK_DOWN, true),
        Key::Left => (VK_LEFT, true),
        Key::Right => (VK_RIGHT, true),
        Key::LeftWindows => (VK_LWIN, true),
        Key::BrowserBack => (VK_BROWSER_BACK, true),
        Key::BrowserForward => (VK_BROWSER_FORWARD, true),
        Key::Backspace => (VK_BACK, false),
        Key::Delete => (VK_DELETE, true),
        Key::Space => (VK_SPACE, false),
        Key::Tab => (VK_TAB, false),
        Key::Home => (VK_HOME, true),
        Key::End => (VK_END, true),
    }
}

fn mouse_input(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn keyboard_input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}
