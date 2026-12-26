//! Linux input injection via `/dev/uinput` virtual mouse and keyboard devices.
//!
//! Virtual devices created through uinput are ordinary kernel input devices, so they
//! work system-wide under both Wayland compositors (including KDE Wayland) and X11,
//! unlike XTest which is limited to X11 clients. No root is required when the user
//! has write access to `/dev/uinput` (for example via a udev ACL or the `input` group).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use deck_protocol::{Modifier, MouseButton};
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode};

use super::numlock::{NumLock, NumLockReader};
use super::{InputError, InputSink, validate_key, validate_text};

const UINPUT_ACCESS_ERROR: &str = "Linux input requires write access to /dev/uinput (grant the user write access via a udev ACL or the input group)";
const BACKEND_WRITE_ERROR: &str = "Linux uinput write failed";
const BACKEND_WORKER_ERROR: &str = "Linux uinput text worker unavailable";
const TEXT_UNSUPPORTED: &str =
    "Linux uinput text input supports printable ASCII, newline, and tab only.";

/// Per-character hold/release timing in the background text worker. The hold keeps
/// presses visible to apps; the gap gives compositors/apps time to process fast typing.
const TEXT_KEY_HOLD: Duration = Duration::from_millis(2);
const TEXT_KEY_GAP: Duration = Duration::from_millis(5);

const MOUSE_DEVICE_NAME: &str = "Deck Virtual Mouse";
const KEYBOARD_DEVICE_NAME: &str = "Deck Virtual Keyboard";

/// Keys advertised by the virtual keyboard: everything needed for `KeyChord`
/// (`validate_key`'s logical key set) and ASCII text encoding.
const KEYBOARD_KEYS: &[KeyCode] = &[
    // Modifiers used by chords and shifted text.
    KeyCode::KEY_LEFTCTRL,
    KeyCode::KEY_LEFTALT,
    KeyCode::KEY_LEFTSHIFT,
    KeyCode::KEY_LEFTMETA,
    // Letters.
    KeyCode::KEY_A,
    KeyCode::KEY_B,
    KeyCode::KEY_C,
    KeyCode::KEY_D,
    KeyCode::KEY_E,
    KeyCode::KEY_F,
    KeyCode::KEY_G,
    KeyCode::KEY_H,
    KeyCode::KEY_I,
    KeyCode::KEY_J,
    KeyCode::KEY_K,
    KeyCode::KEY_L,
    KeyCode::KEY_M,
    KeyCode::KEY_N,
    KeyCode::KEY_O,
    KeyCode::KEY_P,
    KeyCode::KEY_Q,
    KeyCode::KEY_R,
    KeyCode::KEY_S,
    KeyCode::KEY_T,
    KeyCode::KEY_U,
    KeyCode::KEY_V,
    KeyCode::KEY_W,
    KeyCode::KEY_X,
    KeyCode::KEY_Y,
    KeyCode::KEY_Z,
    // Digits.
    KeyCode::KEY_0,
    KeyCode::KEY_1,
    KeyCode::KEY_2,
    KeyCode::KEY_3,
    KeyCode::KEY_4,
    KeyCode::KEY_5,
    KeyCode::KEY_6,
    KeyCode::KEY_7,
    KeyCode::KEY_8,
    KeyCode::KEY_9,
    // US-layout punctuation/symbol keys.
    KeyCode::KEY_MINUS,
    KeyCode::KEY_EQUAL,
    KeyCode::KEY_LEFTBRACE,
    KeyCode::KEY_RIGHTBRACE,
    KeyCode::KEY_BACKSLASH,
    KeyCode::KEY_SEMICOLON,
    KeyCode::KEY_APOSTROPHE,
    KeyCode::KEY_GRAVE,
    KeyCode::KEY_COMMA,
    KeyCode::KEY_DOT,
    KeyCode::KEY_SLASH,
    // Named keys in the logical key set.
    KeyCode::KEY_ENTER,
    KeyCode::KEY_TAB,
    KeyCode::KEY_ESC,
    KeyCode::KEY_BACKSPACE,
    KeyCode::KEY_DELETE,
    KeyCode::KEY_INSERT,
    KeyCode::KEY_HOME,
    KeyCode::KEY_END,
    KeyCode::KEY_PAGEUP,
    KeyCode::KEY_PAGEDOWN,
    KeyCode::KEY_UP,
    KeyCode::KEY_DOWN,
    KeyCode::KEY_LEFT,
    KeyCode::KEY_RIGHT,
    KeyCode::KEY_SPACE,
    // Function keys.
    KeyCode::KEY_F1,
    KeyCode::KEY_F2,
    KeyCode::KEY_F3,
    KeyCode::KEY_F4,
    KeyCode::KEY_F5,
    KeyCode::KEY_F6,
    KeyCode::KEY_F7,
    KeyCode::KEY_F8,
    KeyCode::KEY_F9,
    KeyCode::KEY_F10,
    KeyCode::KEY_F11,
    KeyCode::KEY_F12,
    KeyCode::KEY_VOLUMEUP,
    KeyCode::KEY_VOLUMEDOWN,
    KeyCode::KEY_MUTE,
    KeyCode::KEY_PLAYPAUSE,
    KeyCode::KEY_NEXTSONG,
    KeyCode::KEY_PREVIOUSSONG,
    KeyCode::KEY_STOPCD,
    KeyCode::KEY_SYSRQ,
    // The numpad: its own keys, which a numpad key sends while Num Lock is on.
    KeyCode::KEY_KP0,
    KeyCode::KEY_KP1,
    KeyCode::KEY_KP2,
    KeyCode::KEY_KP3,
    KeyCode::KEY_KP4,
    KeyCode::KEY_KP5,
    KeyCode::KEY_KP6,
    KeyCode::KEY_KP7,
    KeyCode::KEY_KP8,
    KeyCode::KEY_KP9,
    KeyCode::KEY_KPDOT,
    KeyCode::KEY_KPSLASH,
    KeyCode::KEY_KPASTERISK,
    KeyCode::KEY_KPMINUS,
    KeyCode::KEY_KPPLUS,
    KeyCode::KEY_KPENTER,
];

/// The numpad's digit keys, by digit.
const NUMPAD_DIGITS: [KeyCode; 10] = [
    KeyCode::KEY_KP0,
    KeyCode::KEY_KP1,
    KeyCode::KEY_KP2,
    KeyCode::KEY_KP3,
    KeyCode::KEY_KP4,
    KeyCode::KEY_KP5,
    KeyCode::KEY_KP6,
    KeyCode::KEY_KP7,
    KeyCode::KEY_KP8,
    KeyCode::KEY_KP9,
];

/// The number row's digit keys, by digit.
const DIGIT_ROW: [KeyCode; 10] = [
    KeyCode::KEY_0,
    KeyCode::KEY_1,
    KeyCode::KEY_2,
    KeyCode::KEY_3,
    KeyCode::KEY_4,
    KeyCode::KEY_5,
    KeyCode::KEY_6,
    KeyCode::KEY_7,
    KeyCode::KEY_8,
    KeyCode::KEY_9,
];

/// Evdev letter codes are not contiguous in alphabetical order, so map by index.
const LETTER_KEYS: [KeyCode; 26] = [
    KeyCode::KEY_A,
    KeyCode::KEY_B,
    KeyCode::KEY_C,
    KeyCode::KEY_D,
    KeyCode::KEY_E,
    KeyCode::KEY_F,
    KeyCode::KEY_G,
    KeyCode::KEY_H,
    KeyCode::KEY_I,
    KeyCode::KEY_J,
    KeyCode::KEY_K,
    KeyCode::KEY_L,
    KeyCode::KEY_M,
    KeyCode::KEY_N,
    KeyCode::KEY_O,
    KeyCode::KEY_P,
    KeyCode::KEY_Q,
    KeyCode::KEY_R,
    KeyCode::KEY_S,
    KeyCode::KEY_T,
    KeyCode::KEY_U,
    KeyCode::KEY_V,
    KeyCode::KEY_W,
    KeyCode::KEY_X,
    KeyCode::KEY_Y,
    KeyCode::KEY_Z,
];

/// Linux uinput input sink backed by a virtual relative mouse and virtual keyboard.
pub struct LinuxUinputSink {
    mouse: Arc<Mutex<VirtualDevice>>,
    keyboard: Arc<Mutex<VirtualDevice>>,
    text_tx: Mutex<Option<Sender<Vec<TextAction>>>>,
    worker: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    codes: KeyCodes,
}

/// Turns the names of keys into key codes. Which key a numpad key is depends on Num Lock at
/// its press, and the release lifts the code the press went down with.
struct KeyCodes {
    numlock: NumLockReader,
    down: Mutex<HashMap<String, KeyCode>>,
}

impl KeyCodes {
    fn new(numlock: NumLockReader) -> Self {
        Self {
            numlock,
            down: Mutex::new(HashMap::new()),
        }
    }

    /// The code of a key that is tapped: resolved now, not remembered.
    fn tapped(&self, key: &str) -> Result<KeyCode, InputError> {
        resolve_key(key, self.numlock.state())
    }

    /// The code of a key that goes down; remembered until it comes up.
    fn pressed(&self, key: &str) -> Result<KeyCode, InputError> {
        let code = self.tapped(key)?;
        self.lock_down().insert(key.to_string(), code);
        Ok(code)
    }

    /// The code of a key that comes up: the one it went down with.
    fn released(&self, key: &str) -> Result<KeyCode, InputError> {
        match self.lock_down().remove(key) {
            Some(code) => Ok(code),
            None => self.tapped(key),
        }
    }

    fn lock_down(&self) -> std::sync::MutexGuard<'_, HashMap<String, KeyCode>> {
        self.down
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl LinuxUinputSink {
    /// Creates both virtual uinput devices and starts the background text worker.
    ///
    /// Any failure (including missing `/dev/uinput` write access) is reported as
    /// [`InputError::Unsupported`] with a static, non-secret message.
    pub fn new() -> Result<Self, InputError> {
        let mouse = build_mouse_device().map_err(|_| uinput_unsupported())?;
        let keyboard = build_keyboard_device().map_err(|_| uinput_unsupported())?;

        let mouse = Arc::new(Mutex::new(mouse));
        let keyboard = Arc::new(Mutex::new(keyboard));
        let (text_tx, text_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_keyboard = Arc::clone(&keyboard);
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("deck-linux-text".to_string())
            .spawn(move || text_worker(text_rx, worker_keyboard, worker_stop))
            .map_err(|_| uinput_unsupported())?;

        Ok(Self {
            mouse,
            keyboard,
            text_tx: Mutex::new(Some(text_tx)),
            worker: Some(worker),
            stop,
            codes: KeyCodes::new(NumLockReader::system()),
        })
    }
}

impl Drop for LinuxUinputSink {
    fn drop(&mut self) {
        // Signal the worker to stop, close the channel, and wait for it to exit.
        // All worker sleeps are short (at most TEXT_KEY_GAP), so join is prompt.
        self.stop.store(true, Ordering::SeqCst);
        let sender = self
            .text_tx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        drop(sender);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl InputSink for LinuxUinputSink {
    fn pointer_move(&self, dx: i32, dy: i32) -> Result<(), InputError> {
        let events = pointer_move_events(dx, dy);
        if events.is_empty() {
            return Ok(());
        }
        emit_to(&self.mouse, &events)
    }

    fn pointer_button(&self, button: MouseButton, pressed: bool) -> Result<(), InputError> {
        let code = button_code(button).ok_or_else(|| {
            InputError::InvalidEvent("mouse button must be specified".to_string())
        })?;
        emit_to(&self.mouse, &[key_event(code, pressed)])
    }

    fn pointer_scroll(&self, dx: i32, dy: i32) -> Result<(), InputError> {
        let events = pointer_scroll_events(dx, dy);
        if events.is_empty() {
            return Ok(());
        }
        emit_to(&self.mouse, &events)
    }

    fn key_chord(&self, modifiers: &[Modifier], key: &str) -> Result<(), InputError> {
        let code = self.codes.tapped(key)?;
        let (down, up) = chord_events(modifiers, code)?;
        let mut keyboard = self
            .keyboard
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        keyboard.emit(&down).map_err(|_| backend_write_error())?;
        keyboard.emit(&up).map_err(|_| backend_write_error())?;
        Ok(())
    }

    fn keys(
        &self,
        modifiers: &[Modifier],
        key: Option<&str>,
        pressed: bool,
    ) -> Result<(), InputError> {
        let code = match (key, pressed) {
            (None, _) => None,
            (Some(key), true) => Some(self.codes.pressed(key)?),
            (Some(key), false) => Some(self.codes.released(key)?),
        };
        let events = key_events(modifiers, code, pressed)?;
        if events.is_empty() {
            return Ok(());
        }
        emit_to(&self.keyboard, &events)
    }

    fn text(&self, text: &str) -> Result<(), InputError> {
        validate_text(text)?;
        let actions = encode_ascii_text(text)?;
        let sender = self
            .text_tx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(sender) = sender.as_ref() else {
            return Err(InputError::Backend(BACKEND_WORKER_ERROR.to_string()));
        };
        sender
            .send(actions)
            .map_err(|_| InputError::Backend(BACKEND_WORKER_ERROR.to_string()))
    }
}

/// One character stroke for the US layout: the physical key plus whether Shift is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TextAction {
    key: KeyCode,
    shift: bool,
}

fn uinput_unsupported() -> InputError {
    InputError::Unsupported(UINPUT_ACCESS_ERROR.to_string())
}

fn backend_write_error() -> InputError {
    InputError::Backend(BACKEND_WRITE_ERROR.to_string())
}

fn text_unsupported() -> InputError {
    InputError::InvalidText(TEXT_UNSUPPORTED.to_string())
}

fn build_mouse_device() -> std::io::Result<VirtualDevice> {
    let axes = AttributeSet::from_iter([
        RelativeAxisCode::REL_X,
        RelativeAxisCode::REL_Y,
        RelativeAxisCode::REL_WHEEL,
        RelativeAxisCode::REL_HWHEEL,
    ]);
    let buttons =
        AttributeSet::from_iter([KeyCode::BTN_LEFT, KeyCode::BTN_RIGHT, KeyCode::BTN_MIDDLE]);
    VirtualDevice::builder()?
        .name(MOUSE_DEVICE_NAME)
        .with_relative_axes(&axes)?
        .with_keys(&buttons)?
        .build()
}

fn build_keyboard_device() -> std::io::Result<VirtualDevice> {
    let mut keys = AttributeSet::<KeyCode>::new();
    for &key in KEYBOARD_KEYS {
        keys.insert(key);
    }
    VirtualDevice::builder()?
        .name(KEYBOARD_DEVICE_NAME)
        .with_keys(&keys)?
        .build()
}

fn key_event(code: KeyCode, pressed: bool) -> InputEvent {
    InputEvent::new(EventType::KEY.0, code.0, if pressed { 1 } else { 0 })
}

fn relative_event(code: RelativeAxisCode, value: i32) -> InputEvent {
    InputEvent::new(EventType::RELATIVE.0, code.0, value)
}

/// The key code a validated key name sends: a numpad key sends its numpad key only while
/// Num Lock is on, and its number above the letters otherwise.
fn key_code(key: &str, numlock: NumLock) -> Option<KeyCode> {
    numpad_key_code(key, numlock).or_else(|| logical_key_code(key))
}

/// The numpad's key codes. A digit or the dot is the number above the letters unless Num
/// Lock is on; `/ * - +` and Enter are always the numpad's own keys.
fn numpad_key_code(key: &str, numlock: NumLock) -> Option<KeyCode> {
    let on = numlock == NumLock::On;
    let code = match key {
        "kp_dot" if on => KeyCode::KEY_KPDOT,
        "kp_dot" => KeyCode::KEY_DOT,
        "kp_divide" => KeyCode::KEY_KPSLASH,
        "kp_multiply" => KeyCode::KEY_KPASTERISK,
        "kp_minus" => KeyCode::KEY_KPMINUS,
        "kp_plus" => KeyCode::KEY_KPPLUS,
        "kp_enter" => KeyCode::KEY_KPENTER,
        other => {
            let [byte] = other.strip_prefix("kp")?.as_bytes() else {
                return None;
            };
            if !byte.is_ascii_digit() {
                return None;
            }
            let digit = usize::from(byte - b'0');
            if on {
                NUMPAD_DIGITS[digit]
            } else {
                DIGIT_ROW[digit]
            }
        }
    };
    Some(code)
}

/// The key code of a key name from `KeyChord`, validated first.
fn resolve_key(key: &str, numlock: NumLock) -> Result<KeyCode, InputError> {
    if !validate_key(key) {
        return Err(InputError::InvalidKey(key.to_string()));
    }
    key_code(key, numlock).ok_or_else(|| InputError::InvalidKey(key.to_string()))
}

/// Maps a logical key name without the numpad to its evdev key code.
fn logical_key_code(key: &str) -> Option<KeyCode> {
    if key.len() == 1 {
        let byte = key.as_bytes()[0];
        if byte.is_ascii_lowercase() {
            return Some(LETTER_KEYS[usize::from(byte - b'a')]);
        }
        if byte.is_ascii_digit() {
            return Some(match byte {
                b'0' => KeyCode::KEY_0,
                b'1' => KeyCode::KEY_1,
                b'2' => KeyCode::KEY_2,
                b'3' => KeyCode::KEY_3,
                b'4' => KeyCode::KEY_4,
                b'5' => KeyCode::KEY_5,
                b'6' => KeyCode::KEY_6,
                b'7' => KeyCode::KEY_7,
                b'8' => KeyCode::KEY_8,
                b'9' => KeyCode::KEY_9,
                _ => return None,
            });
        }
        return None;
    }

    let code = match key {
        "enter" => KeyCode::KEY_ENTER,
        "escape" => KeyCode::KEY_ESC,
        "tab" => KeyCode::KEY_TAB,
        "backspace" => KeyCode::KEY_BACKSPACE,
        "delete" => KeyCode::KEY_DELETE,
        "insert" => KeyCode::KEY_INSERT,
        "home" => KeyCode::KEY_HOME,
        "end" => KeyCode::KEY_END,
        "page_up" => KeyCode::KEY_PAGEUP,
        "page_down" => KeyCode::KEY_PAGEDOWN,
        "equal" => KeyCode::KEY_EQUAL,
        "minus" => KeyCode::KEY_MINUS,
        "bracket_right" => KeyCode::KEY_RIGHTBRACE,
        "slash" => KeyCode::KEY_SLASH,
        "up" => KeyCode::KEY_UP,
        "down" => KeyCode::KEY_DOWN,
        "left" => KeyCode::KEY_LEFT,
        "right" => KeyCode::KEY_RIGHT,
        "space" => KeyCode::KEY_SPACE,
        "f1" => KeyCode::KEY_F1,
        "f2" => KeyCode::KEY_F2,
        "f3" => KeyCode::KEY_F3,
        "f4" => KeyCode::KEY_F4,
        "f5" => KeyCode::KEY_F5,
        "f6" => KeyCode::KEY_F6,
        "f7" => KeyCode::KEY_F7,
        "f8" => KeyCode::KEY_F8,
        "f9" => KeyCode::KEY_F9,
        "f10" => KeyCode::KEY_F10,
        "f11" => KeyCode::KEY_F11,
        "f12" => KeyCode::KEY_F12,
        "volume_up" => KeyCode::KEY_VOLUMEUP,
        "volume_down" => KeyCode::KEY_VOLUMEDOWN,
        "mute" => KeyCode::KEY_MUTE,
        "play_pause" => KeyCode::KEY_PLAYPAUSE,
        "next_track" => KeyCode::KEY_NEXTSONG,
        "prev_track" => KeyCode::KEY_PREVIOUSSONG,
        "stop_media" => KeyCode::KEY_STOPCD,
        "print_screen" => KeyCode::KEY_SYSRQ,
        _ => return None,
    };
    Some(code)
}

/// Maps a protocol mouse button to its evdev key code.
fn button_code(button: MouseButton) -> Option<KeyCode> {
    match button {
        MouseButton::Left => Some(KeyCode::BTN_LEFT),
        MouseButton::Right => Some(KeyCode::BTN_RIGHT),
        MouseButton::Middle => Some(KeyCode::BTN_MIDDLE),
        MouseButton::Unspecified => None,
    }
}

/// Maps a protocol modifier to its left-hand evdev key code.
fn modifier_code(modifier: Modifier) -> Option<KeyCode> {
    match modifier {
        Modifier::Ctrl => Some(KeyCode::KEY_LEFTCTRL),
        Modifier::Alt => Some(KeyCode::KEY_LEFTALT),
        Modifier::Shift => Some(KeyCode::KEY_LEFTSHIFT),
        Modifier::Meta => Some(KeyCode::KEY_LEFTMETA),
        Modifier::Unspecified => None,
    }
}

fn pointer_move_events(dx: i32, dy: i32) -> Vec<InputEvent> {
    let mut events = Vec::with_capacity(2);
    if dx != 0 {
        events.push(relative_event(RelativeAxisCode::REL_X, dx));
    }
    if dy != 0 {
        events.push(relative_event(RelativeAxisCode::REL_Y, dy));
    }
    events
}

/// Maps logical scroll deltas to kernel relative wheel events.
///
/// Protocol semantics: positive `dy` scrolls down and positive `dx` scrolls right.
/// The kernel's `REL_WHEEL` is positive when scrolling up, so `REL_WHEEL = -dy`;
/// `REL_HWHEEL` is positive when scrolling right, so `REL_HWHEEL = dx`.
fn pointer_scroll_events(dx: i32, dy: i32) -> Vec<InputEvent> {
    let mut events = Vec::with_capacity(2);
    if dy != 0 {
        events.push(relative_event(
            RelativeAxisCode::REL_WHEEL,
            dy.saturating_neg(),
        ));
    }
    if dx != 0 {
        events.push(relative_event(RelativeAxisCode::REL_HWHEEL, dx));
    }
    events
}

/// Builds the press and release batches of a chord.
///
/// Modifiers are pressed in canonical order (Ctrl, Alt, Shift, Meta) and released
/// in reverse order; every batch is terminated with `SYN_REPORT` by `emit`.
fn chord_events(
    modifiers: &[Modifier],
    key: KeyCode,
) -> Result<(Vec<InputEvent>, Vec<InputEvent>), InputError> {
    Ok((
        key_events(modifiers, Some(key), true)?,
        key_events(modifiers, Some(key), false)?,
    ))
}

/// The events that put these keys of a chord down, modifiers first and then the
/// key, or that lift them the other way round.
fn key_events(
    modifiers: &[Modifier],
    key: Option<KeyCode>,
    pressed: bool,
) -> Result<Vec<InputEvent>, InputError> {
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

    let mut codes = Vec::with_capacity(5);
    for (on, modifier) in [
        (active[0], Modifier::Ctrl),
        (active[1], Modifier::Alt),
        (active[2], Modifier::Shift),
        (active[3], Modifier::Meta),
    ] {
        if on && let Some(code) = modifier_code(modifier) {
            codes.push(code);
        }
    }
    if let Some(key) = key {
        codes.push(key);
    }
    if !pressed {
        codes.reverse();
    }
    Ok(codes
        .into_iter()
        .map(|code| key_event(code, pressed))
        .collect())
}

/// Pure US-layout ASCII encoder for uinput text input.
///
/// Accepts printable ASCII (`0x20..=0x7E`), `'\n'` (Enter), and `'\t'` (Tab).
/// Any other character (non-ASCII, `'\r'`, other control characters) is rejected
/// before any events are emitted.
fn encode_ascii_text(text: &str) -> Result<Vec<TextAction>, InputError> {
    let mut actions = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let action = match ch {
            ' ' => TextAction {
                key: KeyCode::KEY_SPACE,
                shift: false,
            },
            '\n' => TextAction {
                key: KeyCode::KEY_ENTER,
                shift: false,
            },
            '\t' => TextAction {
                key: KeyCode::KEY_TAB,
                shift: false,
            },
            'a'..='z' => TextAction {
                key: LETTER_KEYS[usize::from(ch as u8 - b'a')],
                shift: false,
            },
            'A'..='Z' => TextAction {
                key: LETTER_KEYS[usize::from(ch as u8 - b'A')],
                shift: true,
            },
            '1'..='9' => TextAction {
                key: KeyCode::new(KeyCode::KEY_1.0 + u16::from(ch as u8 - b'1')),
                shift: false,
            },
            '0' => TextAction {
                key: KeyCode::KEY_0,
                shift: false,
            },
            '!' => TextAction {
                key: KeyCode::KEY_1,
                shift: true,
            },
            '@' => TextAction {
                key: KeyCode::KEY_2,
                shift: true,
            },
            '#' => TextAction {
                key: KeyCode::KEY_3,
                shift: true,
            },
            '$' => TextAction {
                key: KeyCode::KEY_4,
                shift: true,
            },
            '%' => TextAction {
                key: KeyCode::KEY_5,
                shift: true,
            },
            '^' => TextAction {
                key: KeyCode::KEY_6,
                shift: true,
            },
            '&' => TextAction {
                key: KeyCode::KEY_7,
                shift: true,
            },
            '*' => TextAction {
                key: KeyCode::KEY_8,
                shift: true,
            },
            '(' => TextAction {
                key: KeyCode::KEY_9,
                shift: true,
            },
            ')' => TextAction {
                key: KeyCode::KEY_0,
                shift: true,
            },
            '-' => TextAction {
                key: KeyCode::KEY_MINUS,
                shift: false,
            },
            '_' => TextAction {
                key: KeyCode::KEY_MINUS,
                shift: true,
            },
            '=' => TextAction {
                key: KeyCode::KEY_EQUAL,
                shift: false,
            },
            '+' => TextAction {
                key: KeyCode::KEY_EQUAL,
                shift: true,
            },
            '[' => TextAction {
                key: KeyCode::KEY_LEFTBRACE,
                shift: false,
            },
            '{' => TextAction {
                key: KeyCode::KEY_LEFTBRACE,
                shift: true,
            },
            ']' => TextAction {
                key: KeyCode::KEY_RIGHTBRACE,
                shift: false,
            },
            '}' => TextAction {
                key: KeyCode::KEY_RIGHTBRACE,
                shift: true,
            },
            '\\' => TextAction {
                key: KeyCode::KEY_BACKSLASH,
                shift: false,
            },
            '|' => TextAction {
                key: KeyCode::KEY_BACKSLASH,
                shift: true,
            },
            ';' => TextAction {
                key: KeyCode::KEY_SEMICOLON,
                shift: false,
            },
            ':' => TextAction {
                key: KeyCode::KEY_SEMICOLON,
                shift: true,
            },
            '\'' => TextAction {
                key: KeyCode::KEY_APOSTROPHE,
                shift: false,
            },
            '"' => TextAction {
                key: KeyCode::KEY_APOSTROPHE,
                shift: true,
            },
            '`' => TextAction {
                key: KeyCode::KEY_GRAVE,
                shift: false,
            },
            '~' => TextAction {
                key: KeyCode::KEY_GRAVE,
                shift: true,
            },
            ',' => TextAction {
                key: KeyCode::KEY_COMMA,
                shift: false,
            },
            '<' => TextAction {
                key: KeyCode::KEY_COMMA,
                shift: true,
            },
            '.' => TextAction {
                key: KeyCode::KEY_DOT,
                shift: false,
            },
            '>' => TextAction {
                key: KeyCode::KEY_DOT,
                shift: true,
            },
            '/' => TextAction {
                key: KeyCode::KEY_SLASH,
                shift: false,
            },
            '?' => TextAction {
                key: KeyCode::KEY_SLASH,
                shift: true,
            },
            _ => return Err(text_unsupported()),
        };
        actions.push(action);
    }
    Ok(actions)
}

/// Builds the press and release event batches for one encoded character.
fn text_stroke_events(action: TextAction) -> (Vec<InputEvent>, Vec<InputEvent>) {
    let mut down = Vec::with_capacity(2);
    if action.shift {
        down.push(key_event(KeyCode::KEY_LEFTSHIFT, true));
    }
    down.push(key_event(action.key, true));

    let mut up = Vec::with_capacity(2);
    up.push(key_event(action.key, false));
    if action.shift {
        up.push(key_event(KeyCode::KEY_LEFTSHIFT, false));
    }
    (down, up)
}

fn emit_to(device: &Mutex<VirtualDevice>, events: &[InputEvent]) -> Result<(), InputError> {
    let mut device = device
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // `VirtualDevice::emit` appends the terminating SYN_REPORT event.
    device.emit(events).map_err(|_| backend_write_error())
}

fn text_worker(
    receiver: Receiver<Vec<TextAction>>,
    keyboard: Arc<Mutex<VirtualDevice>>,
    stop: Arc<AtomicBool>,
) {
    while let Ok(actions) = receiver.recv() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        for action in actions {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let (down, up) = text_stroke_events(action);
            if emit_to(&keyboard, &down).is_err() {
                return;
            }
            if !stop.load(Ordering::Relaxed) {
                thread::sleep(TEXT_KEY_HOLD);
            }
            if stop.load(Ordering::Relaxed) {
                return;
            }
            if emit_to(&keyboard, &up).is_err() {
                return;
            }
            if !stop.load(Ordering::Relaxed) {
                thread::sleep(TEXT_KEY_GAP);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn logical_key_code_maps_every_allowed_key() {
        let letters = [
            ('a', KeyCode::KEY_A),
            ('b', KeyCode::KEY_B),
            ('c', KeyCode::KEY_C),
            ('d', KeyCode::KEY_D),
            ('e', KeyCode::KEY_E),
            ('f', KeyCode::KEY_F),
            ('g', KeyCode::KEY_G),
            ('h', KeyCode::KEY_H),
            ('i', KeyCode::KEY_I),
            ('j', KeyCode::KEY_J),
            ('k', KeyCode::KEY_K),
            ('l', KeyCode::KEY_L),
            ('m', KeyCode::KEY_M),
            ('n', KeyCode::KEY_N),
            ('o', KeyCode::KEY_O),
            ('p', KeyCode::KEY_P),
            ('q', KeyCode::KEY_Q),
            ('r', KeyCode::KEY_R),
            ('s', KeyCode::KEY_S),
            ('t', KeyCode::KEY_T),
            ('u', KeyCode::KEY_U),
            ('v', KeyCode::KEY_V),
            ('w', KeyCode::KEY_W),
            ('x', KeyCode::KEY_X),
            ('y', KeyCode::KEY_Y),
            ('z', KeyCode::KEY_Z),
        ];
        for (name, code) in letters {
            let name = name.to_string();
            assert_eq!(logical_key_code(&name), Some(code), "key {name:?}");
        }

        let digits = [
            ("0", KeyCode::KEY_0),
            ("1", KeyCode::KEY_1),
            ("2", KeyCode::KEY_2),
            ("3", KeyCode::KEY_3),
            ("4", KeyCode::KEY_4),
            ("5", KeyCode::KEY_5),
            ("6", KeyCode::KEY_6),
            ("7", KeyCode::KEY_7),
            ("8", KeyCode::KEY_8),
            ("9", KeyCode::KEY_9),
        ];
        let named = [
            ("enter", KeyCode::KEY_ENTER),
            ("escape", KeyCode::KEY_ESC),
            ("tab", KeyCode::KEY_TAB),
            ("backspace", KeyCode::KEY_BACKSPACE),
            ("delete", KeyCode::KEY_DELETE),
            ("insert", KeyCode::KEY_INSERT),
            ("home", KeyCode::KEY_HOME),
            ("end", KeyCode::KEY_END),
            ("page_up", KeyCode::KEY_PAGEUP),
            ("page_down", KeyCode::KEY_PAGEDOWN),
            ("up", KeyCode::KEY_UP),
            ("down", KeyCode::KEY_DOWN),
            ("left", KeyCode::KEY_LEFT),
            ("right", KeyCode::KEY_RIGHT),
            ("space", KeyCode::KEY_SPACE),
            ("f1", KeyCode::KEY_F1),
            ("f2", KeyCode::KEY_F2),
            ("f3", KeyCode::KEY_F3),
            ("f4", KeyCode::KEY_F4),
            ("f5", KeyCode::KEY_F5),
            ("f6", KeyCode::KEY_F6),
            ("f7", KeyCode::KEY_F7),
            ("f8", KeyCode::KEY_F8),
            ("f9", KeyCode::KEY_F9),
            ("f10", KeyCode::KEY_F10),
            ("f11", KeyCode::KEY_F11),
            ("f12", KeyCode::KEY_F12),
            ("volume_up", KeyCode::KEY_VOLUMEUP),
            ("volume_down", KeyCode::KEY_VOLUMEDOWN),
            ("mute", KeyCode::KEY_MUTE),
            ("play_pause", KeyCode::KEY_PLAYPAUSE),
            ("next_track", KeyCode::KEY_NEXTSONG),
            ("prev_track", KeyCode::KEY_PREVIOUSSONG),
            ("stop_media", KeyCode::KEY_STOPCD),
            ("print_screen", KeyCode::KEY_SYSRQ),
        ];
        for (name, code) in digits.into_iter().chain(named) {
            assert_eq!(logical_key_code(name), Some(code), "key {name:?}");
            assert!(validate_key(name));
        }
    }

    #[test]
    fn logical_key_code_rejects_invalid_keys() {
        for key in ["", "A", "Z", "ab", "f0", "f13", "F1", "!", "page up", "é"] {
            assert_eq!(logical_key_code(key), None, "key {key:?}");
        }
    }

    #[test]
    fn media_keys_and_print_are_advertised_by_the_virtual_keyboard() {
        let media = [
            "volume_up",
            "volume_down",
            "mute",
            "play_pause",
            "next_track",
            "prev_track",
            "stop_media",
            "print_screen",
        ];
        for name in media {
            assert!(validate_key(name), "key {name:?} should be valid");
            let code = logical_key_code(name)
                .unwrap_or_else(|| panic!("key {name:?} should map to an evdev code"));
            assert!(
                KEYBOARD_KEYS.contains(&code),
                "key {name:?} maps to {code:?}, which the virtual keyboard does not advertise"
            );
        }
    }

    #[test]
    fn modifier_code_maps_canonical_modifiers() {
        assert_eq!(modifier_code(Modifier::Ctrl), Some(KeyCode::KEY_LEFTCTRL));
        assert_eq!(modifier_code(Modifier::Alt), Some(KeyCode::KEY_LEFTALT));
        assert_eq!(modifier_code(Modifier::Shift), Some(KeyCode::KEY_LEFTSHIFT));
        assert_eq!(modifier_code(Modifier::Meta), Some(KeyCode::KEY_LEFTMETA));
        assert_eq!(modifier_code(Modifier::Unspecified), None);
    }

    #[test]
    fn held_keys_go_down_and_come_up_on_their_own() {
        let codes = |events: &[InputEvent]| -> Vec<(u16, i32)> {
            events.iter().map(|e| (e.code(), e.value())).collect()
        };
        let down = key_events(
            &[Modifier::Shift, Modifier::Ctrl],
            Some(KeyCode::KEY_A),
            true,
        )
        .unwrap();
        assert_eq!(
            codes(&down),
            [
                (KeyCode::KEY_LEFTCTRL.0, 1),
                (KeyCode::KEY_LEFTSHIFT.0, 1),
                (KeyCode::KEY_A.0, 1)
            ]
        );
        let up = key_events(&[Modifier::Ctrl], None, false).unwrap();
        assert_eq!(codes(&up), [(KeyCode::KEY_LEFTCTRL.0, 0)]);
    }

    #[test]
    fn scroll_events_follow_logical_direction() {
        let down = pointer_scroll_events(0, 1);
        assert_eq!(down.len(), 1);
        assert_eq!(down[0].event_type(), EventType::RELATIVE);
        assert_eq!(down[0].code(), RelativeAxisCode::REL_WHEEL.0);
        assert_eq!(down[0].value(), -1);

        let up = pointer_scroll_events(0, -2);
        assert_eq!(up.len(), 1);
        assert_eq!(up[0].code(), RelativeAxisCode::REL_WHEEL.0);
        assert_eq!(up[0].value(), 2);

        let right = pointer_scroll_events(1, 0);
        assert_eq!(right.len(), 1);
        assert_eq!(right[0].code(), RelativeAxisCode::REL_HWHEEL.0);
        assert_eq!(right[0].value(), 1);

        let left = pointer_scroll_events(-3, 0);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].code(), RelativeAxisCode::REL_HWHEEL.0);
        assert_eq!(left[0].value(), -3);

        let both = pointer_scroll_events(2, 1);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].code(), RelativeAxisCode::REL_WHEEL.0);
        assert_eq!(both[0].value(), -1);
        assert_eq!(both[1].code(), RelativeAxisCode::REL_HWHEEL.0);
        assert_eq!(both[1].value(), 2);

        assert!(pointer_scroll_events(0, 0).is_empty());
        // i32::MIN is saturated rather than panicking on negation.
        assert_eq!(pointer_scroll_events(0, i32::MIN)[0].value(), i32::MAX);
    }

    #[test]
    fn pointer_move_events_emit_only_nonzero_axes() {
        assert!(pointer_move_events(0, 0).is_empty());
        let x = pointer_move_events(12, 0);
        assert_eq!(x.len(), 1);
        assert_eq!(x[0].event_type(), EventType::RELATIVE);
        assert_eq!(x[0].code(), RelativeAxisCode::REL_X.0);
        assert_eq!(x[0].value(), 12);

        let both = pointer_move_events(-5, 7);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].code(), RelativeAxisCode::REL_X.0);
        assert_eq!(both[0].value(), -5);
        assert_eq!(both[1].code(), RelativeAxisCode::REL_Y.0);
        assert_eq!(both[1].value(), 7);
    }

    #[test]
    fn chord_events_validate_and_order_modifiers() {
        let (down, up) = chord_events(
            &[Modifier::Meta, Modifier::Ctrl, Modifier::Meta],
            KeyCode::KEY_C,
        )
        .unwrap();
        let down_codes: Vec<u16> = down.iter().map(|e| e.code()).collect();
        assert_eq!(
            down_codes,
            vec![
                KeyCode::KEY_LEFTCTRL.0,
                KeyCode::KEY_LEFTMETA.0,
                KeyCode::KEY_C.0
            ]
        );
        assert!(down.iter().all(|e| e.value() == 1));
        let up_codes: Vec<u16> = up.iter().map(|e| e.code()).collect();
        assert_eq!(
            up_codes,
            vec![
                KeyCode::KEY_C.0,
                KeyCode::KEY_LEFTMETA.0,
                KeyCode::KEY_LEFTCTRL.0
            ]
        );
        assert!(up.iter().all(|e| e.value() == 0));

        let (down, up) = chord_events(&[], KeyCode::KEY_F12).unwrap();
        assert_eq!(down.len(), 1);
        assert_eq!(down[0].code(), KeyCode::KEY_F12.0);
        assert_eq!(up.len(), 1);
        assert_eq!(up[0].code(), KeyCode::KEY_F12.0);

        assert!(matches!(
            chord_events(&[Modifier::Unspecified], KeyCode::KEY_A),
            Err(InputError::InvalidKey(_))
        ));
    }

    #[test]
    fn numpad_digits_are_numpad_keys_only_while_num_lock_is_on() {
        let digits = [
            KeyCode::KEY_KP0,
            KeyCode::KEY_KP1,
            KeyCode::KEY_KP2,
            KeyCode::KEY_KP3,
            KeyCode::KEY_KP4,
            KeyCode::KEY_KP5,
            KeyCode::KEY_KP6,
            KeyCode::KEY_KP7,
            KeyCode::KEY_KP8,
            KeyCode::KEY_KP9,
        ];
        let number_row = [
            KeyCode::KEY_0,
            KeyCode::KEY_1,
            KeyCode::KEY_2,
            KeyCode::KEY_3,
            KeyCode::KEY_4,
            KeyCode::KEY_5,
            KeyCode::KEY_6,
            KeyCode::KEY_7,
            KeyCode::KEY_8,
            KeyCode::KEY_9,
        ];
        for digit in 0..10 {
            let name = format!("kp{digit}");
            assert_eq!(
                numpad_key_code(&name, NumLock::On),
                Some(digits[digit]),
                "{name} with Num Lock on"
            );
            for state in [NumLock::Off, NumLock::Unknown] {
                assert_eq!(
                    numpad_key_code(&name, state),
                    Some(number_row[digit]),
                    "{name} with {state:?}"
                );
            }
        }
    }

    #[test]
    fn the_numpad_dot_follows_num_lock_and_the_other_numpad_keys_never_do() {
        assert_eq!(
            numpad_key_code("kp_dot", NumLock::On),
            Some(KeyCode::KEY_KPDOT)
        );
        assert_eq!(
            numpad_key_code("kp_dot", NumLock::Off),
            Some(KeyCode::KEY_DOT)
        );
        assert_eq!(
            numpad_key_code("kp_dot", NumLock::Unknown),
            Some(KeyCode::KEY_DOT)
        );
        let own = [
            ("kp_divide", KeyCode::KEY_KPSLASH),
            ("kp_multiply", KeyCode::KEY_KPASTERISK),
            ("kp_minus", KeyCode::KEY_KPMINUS),
            ("kp_plus", KeyCode::KEY_KPPLUS),
            ("kp_enter", KeyCode::KEY_KPENTER),
        ];
        for (name, code) in own {
            for state in [NumLock::On, NumLock::Off, NumLock::Unknown] {
                assert_eq!(numpad_key_code(name, state), Some(code), "{name} {state:?}");
            }
        }
    }

    #[test]
    fn every_numpad_key_name_is_advertised_by_the_virtual_keyboard() {
        let names: Vec<String> = super::super::accepted_key_names()
            .into_iter()
            .filter(|name| name.starts_with("kp"))
            .collect();
        assert_eq!(names.len(), 16);
        for name in &names {
            for state in [NumLock::On, NumLock::Off] {
                let code = key_code(name, state)
                    .unwrap_or_else(|| panic!("{name} should map to an evdev code"));
                assert!(
                    KEYBOARD_KEYS.contains(&code),
                    "{name} maps to {code:?}, which the virtual keyboard does not advertise"
                );
            }
        }
    }

    #[test]
    fn names_that_only_look_like_numpad_keys_are_rejected() {
        for name in ["kp", "kp10", "kp_equal", "kp_decimal", "kp_", "kpa"] {
            assert_eq!(numpad_key_code(name, NumLock::On), None, "{name}");
            assert!(
                matches!(
                    resolve_key(name, NumLock::On),
                    Err(InputError::InvalidKey(_))
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn a_numpad_key_that_goes_down_comes_up_with_the_same_code() {
        let dir = tempfile::tempdir().expect("temp dir");
        let led = dir.path().join("input3::numlock");
        std::fs::create_dir_all(&led).expect("led folder");
        std::fs::write(led.join("brightness"), "1").expect("on");

        let codes = KeyCodes::new(NumLockReader::new(dir.path()));
        assert_eq!(codes.pressed("kp5").unwrap(), KeyCode::KEY_KP5);
        std::fs::write(led.join("brightness"), "0").expect("off");
        assert_eq!(codes.released("kp5").unwrap(), KeyCode::KEY_KP5);
    }

    #[test]
    fn a_numpad_key_that_was_never_pressed_is_resolved_when_it_comes_up() {
        let dir = tempfile::tempdir().expect("temp dir");
        let led = dir.path().join("input3::numlock");
        std::fs::create_dir_all(&led).expect("led folder");
        std::fs::write(led.join("brightness"), "0").expect("off");

        let codes = KeyCodes::new(NumLockReader::new(dir.path()));
        assert_eq!(codes.released("kp5").unwrap(), KeyCode::KEY_5);
        assert_eq!(codes.tapped("kp_dot").unwrap(), KeyCode::KEY_DOT);
    }

    #[test]
    fn ascii_text_encodes_hello_world_with_shift() {
        let actions = encode_ascii_text("Hello, World!\n").unwrap();
        let expected = vec![
            TextAction {
                key: KeyCode::KEY_H,
                shift: true,
            },
            TextAction {
                key: KeyCode::KEY_E,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_L,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_L,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_O,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_COMMA,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_SPACE,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_W,
                shift: true,
            },
            TextAction {
                key: KeyCode::KEY_O,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_R,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_L,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_D,
                shift: false,
            },
            TextAction {
                key: KeyCode::KEY_1,
                shift: true,
            },
            TextAction {
                key: KeyCode::KEY_ENTER,
                shift: false,
            },
        ];
        assert_eq!(actions, expected);
    }

    #[test]
    fn ascii_text_encodes_digits_and_shift_symbols() {
        let digits = encode_ascii_text("0123456789").unwrap();
        let digit_codes: Vec<KeyCode> = digits.iter().map(|a| a.key).collect();
        assert_eq!(
            digit_codes,
            vec![
                KeyCode::KEY_0,
                KeyCode::KEY_1,
                KeyCode::KEY_2,
                KeyCode::KEY_3,
                KeyCode::KEY_4,
                KeyCode::KEY_5,
                KeyCode::KEY_6,
                KeyCode::KEY_7,
                KeyCode::KEY_8,
                KeyCode::KEY_9,
            ]
        );
        assert!(digits.iter().all(|a| !a.shift));

        let pairs = [
            ('!', '1'),
            ('@', '2'),
            ('#', '3'),
            ('$', '4'),
            ('%', '5'),
            ('^', '6'),
            ('&', '7'),
            ('*', '8'),
            ('(', '9'),
            (')', '0'),
            ('_', '-'),
            ('+', '='),
            ('{', '['),
            ('}', ']'),
            ('|', '\\'),
            (':', ';'),
            ('"', '\''),
            ('~', '`'),
            ('<', ','),
            ('>', '.'),
            ('?', '/'),
        ];
        for (shifted, plain) in pairs {
            let shifted_actions = encode_ascii_text(&shifted.to_string()).unwrap();
            let plain_actions = encode_ascii_text(&plain.to_string()).unwrap();
            assert_eq!(shifted_actions.len(), 1, "char {shifted:?}");
            assert!(shifted_actions[0].shift, "expected shift for {shifted:?}");
            assert_eq!(
                shifted_actions[0].key, plain_actions[0].key,
                "key mismatch for {shifted:?}/{plain:?}"
            );
            assert!(!plain_actions[0].shift, "unexpected shift for {plain:?}");
        }
    }

    #[test]
    fn ascii_text_encodes_space_newline_tab_and_full_printable_range() {
        let controls = encode_ascii_text(" \n\t").unwrap();
        assert_eq!(
            controls,
            vec![
                TextAction {
                    key: KeyCode::KEY_SPACE,
                    shift: false,
                },
                TextAction {
                    key: KeyCode::KEY_ENTER,
                    shift: false,
                },
                TextAction {
                    key: KeyCode::KEY_TAB,
                    shift: false,
                },
            ]
        );

        let printable: String = (0x20u8..=0x7E).map(char::from).collect();
        let encoded = encode_ascii_text(&printable).unwrap();
        assert_eq!(encoded.len(), printable.len());
        assert!(encode_ascii_text("").unwrap().is_empty());
    }

    #[test]
    fn ascii_text_rejects_non_ascii_and_other_controls() {
        for text in ["café", "emoji 🙂", "line\r\n", "\r", "\0", "\u{7f}", "é"] {
            match encode_ascii_text(text) {
                Err(InputError::InvalidText(message)) => assert_eq!(
                    message,
                    "Linux uinput text input supports printable ASCII, newline, and tab only."
                ),
                other => panic!("expected InvalidText for {text:?}, got {other:?}"),
            }
        }
    }

    #[test]
    fn text_stroke_events_wrap_shifted_keys_with_shift() {
        let (down, up) = text_stroke_events(TextAction {
            key: KeyCode::KEY_H,
            shift: true,
        });
        let down_codes: Vec<u16> = down.iter().map(|e| e.code()).collect();
        assert_eq!(down_codes, vec![KeyCode::KEY_LEFTSHIFT.0, KeyCode::KEY_H.0]);
        assert!(down.iter().all(|e| e.value() == 1));
        let up_codes: Vec<u16> = up.iter().map(|e| e.code()).collect();
        assert_eq!(up_codes, vec![KeyCode::KEY_H.0, KeyCode::KEY_LEFTSHIFT.0]);
        assert!(up.iter().all(|e| e.value() == 0));

        let (down, up) = text_stroke_events(TextAction {
            key: KeyCode::KEY_A,
            shift: false,
        });
        assert_eq!(down.len(), 1);
        assert_eq!(down[0].code(), KeyCode::KEY_A.0);
        assert_eq!(up.len(), 1);
        assert_eq!(up[0].code(), KeyCode::KEY_A.0);
    }

    #[test]
    fn button_code_maps_mouse_buttons_and_rejects_unspecified() {
        assert_eq!(button_code(MouseButton::Left), Some(KeyCode::BTN_LEFT));
        assert_eq!(button_code(MouseButton::Right), Some(KeyCode::BTN_RIGHT));
        assert_eq!(button_code(MouseButton::Middle), Some(KeyCode::BTN_MIDDLE));
        assert_eq!(button_code(MouseButton::Unspecified), None);
    }
}
