//! Windows input injection via `SendInput`.

use std::sync::Mutex;

use deck_protocol::{Modifier, MouseButton};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_0, VK_9, VK_A, VK_ADD, VK_BACK,
    VK_CONTROL, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F2, VK_F3,
    VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_F11, VK_F12, VK_HOME, VK_INSERT, VK_LEFT,
    VK_LWIN, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_MENU,
    VK_MULTIPLY, VK_NEXT, VK_NUMPAD0, VK_OEM_2, VK_OEM_6, VK_OEM_MINUS, VK_OEM_PLUS, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
    VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP, VK_Z,
};

use super::{InputError, InputSink, validate_key, validate_text};

const WHEEL_STEP: i64 = 120;

#[derive(Debug)]
pub struct WindowsInputSink {
    send_lock: Mutex<()>,
}

impl Default for WindowsInputSink {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsInputSink {
    pub fn new() -> Self {
        Self {
            send_lock: Mutex::new(()),
        }
    }

    fn send(&self, inputs: &[INPUT]) -> Result<(), InputError> {
        if inputs.is_empty() {
            return Ok(());
        }
        let _guard = self
            .send_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // SAFETY: `inputs` is a valid, fully initialized slice of `INPUT`
        // structures and `cbSize` is the size of `INPUT` for this target.
        let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent == inputs.len() as u32 {
            Ok(())
        } else {
            Err(InputError::Backend("SendInput failed".to_string()))
        }
    }
}

impl InputSink for WindowsInputSink {
    fn pointer_move(&self, dx: i32, dy: i32) -> Result<(), InputError> {
        self.send(&[mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE)])
    }

    fn pointer_button(&self, button: MouseButton, pressed: bool) -> Result<(), InputError> {
        let flags = match (button, pressed) {
            (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
            (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
            (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
            (MouseButton::Unspecified, _) => {
                return Err(InputError::InvalidEvent(
                    "mouse button must be specified".to_string(),
                ));
            }
        };
        self.send(&[mouse_input(0, 0, 0, flags)])
    }

    fn pointer_scroll(&self, dx: i32, dy: i32) -> Result<(), InputError> {
        let mut inputs = Vec::with_capacity(2);
        if dy != 0 {
            let delta = (-WHEEL_STEP * i64::from(dy)) as u32;
            inputs.push(mouse_input(0, 0, delta, MOUSEEVENTF_WHEEL));
        }
        if dx != 0 {
            let delta = (WHEEL_STEP * i64::from(dx)) as u32;
            inputs.push(mouse_input(0, 0, delta, MOUSEEVENTF_HWHEEL));
        }
        self.send(&inputs)
    }

    fn key_chord(&self, modifiers: &[Modifier], key: &str) -> Result<(), InputError> {
        // One call, so that nothing else comes between the press and the lift.
        let mut inputs = key_inputs(modifiers, Some(key), true)?;
        inputs.extend(key_inputs(modifiers, Some(key), false)?);
        self.send(&inputs)
    }

    fn keys(
        &self,
        modifiers: &[Modifier],
        key: Option<&str>,
        pressed: bool,
    ) -> Result<(), InputError> {
        self.send(&key_inputs(modifiers, key, pressed)?)
    }

    fn text(&self, text: &str) -> Result<(), InputError> {
        validate_text(text)?;
        let mut inputs = Vec::with_capacity(text.len().saturating_mul(2));
        for unit in text.encode_utf16() {
            inputs.push(unicode_input(unit, false));
            inputs.push(unicode_input(unit, true));
        }
        self.send(&inputs)
    }
}

/// The inputs that put these keys of a chord down, modifiers first and then the
/// key, or that lift them the other way round.
fn key_inputs(
    modifiers: &[Modifier],
    key: Option<&str>,
    pressed: bool,
) -> Result<Vec<INPUT>, InputError> {
    let mut active = [false; 4];
    for &modifier in modifiers {
        match modifier {
            Modifier::Ctrl => active[0] = true,
            Modifier::Alt => active[1] = true,
            Modifier::Shift => active[2] = true,
            Modifier::Meta => active[3] = true,
            Modifier::Unspecified => {
                return Err(InputError::InvalidKey(
                    "modifier must be specified".to_string(),
                ));
            }
        }
    }

    let mut inputs: Vec<INPUT> = [
        (active[0], VK_CONTROL),
        (active[1], VK_MENU),
        (active[2], VK_SHIFT),
        (active[3], VK_LWIN),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, virtual_key)| key_input(virtual_key, false, !pressed))
    .collect();

    if let Some(key) = key {
        if !validate_key(key) {
            return Err(InputError::InvalidKey(key.to_string()));
        }
        let (virtual_key, extended) =
            key_to_virtual_key(key).ok_or_else(|| InputError::InvalidKey(key.to_string()))?;
        inputs.push(key_input(virtual_key, extended, !pressed));
    }
    if !pressed {
        inputs.reverse();
    }
    Ok(inputs)
}

fn mouse_input(dx: i32, dy: i32, mouse_data: u32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key_input(virtual_key: VIRTUAL_KEY, extended: bool, key_up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: virtual_key,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode_input(unit: u16, key_up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Maps a validated logical key name to a virtual key and whether it is extended.
fn key_to_virtual_key(key: &str) -> Option<(VIRTUAL_KEY, bool)> {
    let mapped = match key {
        "enter" => (VK_RETURN, false),
        "escape" => (VK_ESCAPE, false),
        "tab" => (VK_TAB, false),
        "backspace" => (VK_BACK, false),
        "delete" => (VK_DELETE, true),
        "insert" => (VK_INSERT, true),
        "home" => (VK_HOME, true),
        "end" => (VK_END, true),
        "page_up" => (VK_PRIOR, true),
        "page_down" => (VK_NEXT, true),
        "equal" => (VK_OEM_PLUS, false),
        "minus" => (VK_OEM_MINUS, false),
        "bracket_right" => (VK_OEM_6, false),
        "slash" => (VK_OEM_2, false),
        "up" => (VK_UP, true),
        "down" => (VK_DOWN, true),
        "left" => (VK_LEFT, true),
        "right" => (VK_RIGHT, true),
        "space" => (VK_SPACE, false),
        "f1" => (VK_F1, false),
        "f2" => (VK_F2, false),
        "f3" => (VK_F3, false),
        "f4" => (VK_F4, false),
        "f5" => (VK_F5, false),
        "f6" => (VK_F6, false),
        "f7" => (VK_F7, false),
        "f8" => (VK_F8, false),
        "f9" => (VK_F9, false),
        "f10" => (VK_F10, false),
        "f11" => (VK_F11, false),
        "f12" => (VK_F12, false),
        "volume_up" => (VK_VOLUME_UP, true),
        "volume_down" => (VK_VOLUME_DOWN, true),
        "mute" => (VK_VOLUME_MUTE, true),
        "play_pause" => (VK_MEDIA_PLAY_PAUSE, true),
        "next_track" => (VK_MEDIA_NEXT_TRACK, true),
        "prev_track" => (VK_MEDIA_PREV_TRACK, true),
        "stop_media" => (VK_MEDIA_STOP, true),
        "print_screen" => (VK_SNAPSHOT, true),
        // The numpad's own keys. SendInput with these types the digits and the dot whatever
        // Num Lock says; the number row would type symbols on some layouts.
        "kp_divide" => (VK_DIVIDE, true),
        "kp_multiply" => (VK_MULTIPLY, false),
        "kp_minus" => (VK_SUBTRACT, false),
        "kp_plus" => (VK_ADD, false),
        "kp_enter" => (VK_RETURN, true),
        "kp_dot" => (VK_DECIMAL, false),
        "a" => (VK_A, false),
        "z" => (VK_Z, false),
        "0" => (VK_0, false),
        "9" => (VK_9, false),
        other => return letter_or_digit_key(other).or_else(|| numpad_digit_key(other)),
    };
    Some(mapped)
}

/// The numpad's digit names (`kp0` to `kp9`) as the numpad's own digit keys.
fn numpad_digit_key(key: &str) -> Option<(VIRTUAL_KEY, bool)> {
    let [byte] = key.strip_prefix("kp")?.as_bytes() else {
        return None;
    };
    byte.is_ascii_digit()
        .then(|| (VIRTUAL_KEY(VK_NUMPAD0.0 + u16::from(*byte - b'0')), false))
}

fn letter_or_digit_key(key: &str) -> Option<(VIRTUAL_KEY, bool)> {
    let byte = key.as_bytes().first().copied()?;
    if key.len() == 1 && byte.is_ascii_lowercase() {
        // ASCII uppercase letter virtual-key codes are VK_A (0x41)..VK_Z (0x5A).
        return Some((VIRTUAL_KEY(u16::from(byte.to_ascii_uppercase())), false));
    }
    if key.len() == 1 && byte.is_ascii_digit() {
        // ASCII digit virtual-key codes are VK_0 (0x30)..VK_9 (0x39).
        return Some((VIRTUAL_KEY(u16::from(byte)), false));
    }
    None
}

#[cfg(test)]
mod numpad_tests {
    use super::*;

    #[test]
    fn numpad_digits_and_dot_are_the_numpad_keys() {
        // VK_NUMPAD0 is 0x60, VK_NUMPAD7 0x67, VK_NUMPAD9 0x69.
        assert_eq!(key_to_virtual_key("kp0"), Some((VK_NUMPAD0, false)));
        assert_eq!(key_to_virtual_key("kp7"), Some((VIRTUAL_KEY(0x67), false)));
        assert_eq!(key_to_virtual_key("kp9"), Some((VIRTUAL_KEY(0x69), false)));
        assert_eq!(key_to_virtual_key("kp_dot"), Some((VK_DECIMAL, false)));
    }

    #[test]
    fn numpad_operators_and_enter_are_the_numpad_keys() {
        assert_eq!(key_to_virtual_key("kp_divide"), Some((VK_DIVIDE, true)));
        assert_eq!(
            key_to_virtual_key("kp_multiply"),
            Some((VK_MULTIPLY, false))
        );
        assert_eq!(key_to_virtual_key("kp_minus"), Some((VK_SUBTRACT, false)));
        assert_eq!(key_to_virtual_key("kp_plus"), Some((VK_ADD, false)));
        assert_eq!(key_to_virtual_key("kp_enter"), Some((VK_RETURN, true)));
    }
}
