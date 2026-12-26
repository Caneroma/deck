//! Input event validation, dispatch, and platform input injection.

mod desktop;
mod holds;
#[cfg(target_os = "linux")]
mod kde;
#[cfg(target_os = "linux")]
mod linux;
mod mock;
mod numlock;
#[cfg(windows)]
mod windows;

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use desktop::{ChordDesktop, Desktop, PretendDesktop, UnsupportedDesktop, platform_desktop};
pub use holds::{HoldTimes, Holding, KeyHold};
#[cfg(target_os = "linux")]
pub use linux::LinuxUinputSink;
pub use mock::{InputCall, MockInputSink};
#[cfg(windows)]
pub use windows::WindowsInputSink;

use deck_protocol::{DesktopActionKind, InputEvent, Modifier, MouseButton, input_event};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InputError {
    #[error("invalid key: {0}")]
    InvalidKey(String),

    #[error("invalid text: {0}")]
    InvalidText(String),

    #[error("invalid input event: {0}")]
    InvalidEvent(String),

    #[error("input unsupported: {0}")]
    Unsupported(String),

    #[error("input backend error: {0}")]
    Backend(String),
}

/// Destination for validated input calls.
pub trait InputSink: Send + Sync {
    fn pointer_move(&self, dx: i32, dy: i32) -> Result<(), InputError>;
    fn pointer_button(&self, button: MouseButton, pressed: bool) -> Result<(), InputError>;
    fn pointer_scroll(&self, dx: i32, dy: i32) -> Result<(), InputError>;
    fn key_chord(&self, modifiers: &[Modifier], key: &str) -> Result<(), InputError>;
    fn text(&self, text: &str) -> Result<(), InputError>;
    /// Puts the keys of a chord down and leaves them there (the modifiers first,
    /// then the key), or lifts them (the key first).
    fn keys(
        &self,
        _modifiers: &[Modifier],
        _key: Option<&str>,
        _pressed: bool,
    ) -> Result<(), InputError> {
        Err(InputError::Unsupported(
            "keys cannot be held here".to_string(),
        ))
    }
}

const MAX_TEXT_BYTES: usize = 4096;

/// Named logical keys accepted by `KeyChord`, besides single lowercase letters
/// and digits (`a`-`z`, `0`-`9`).
const NAMED_KEYS: &[&str] = &[
    "enter",
    "escape",
    "tab",
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "page_up",
    "page_down",
    "up",
    "down",
    "left",
    "right",
    "space",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "volume_up",
    "volume_down",
    "mute",
    "play_pause",
    "next_track",
    "prev_track",
    "stop_media",
    // The keys whose character changes with the layout: named by where they stand, as the
    // desktop stores `+` and `-` (the `=` key, the `-` key, and the key beside Enter on German keyboards).
    "equal",
    "minus",
    "bracket_right",
    "slash",
    // The key labelled Print: what it does is set on the PC.
    "print_screen",
    // The numpad. A digit sends the number, whatever Num Lock says on Linux: the numpad key
    // when Num Lock is on, the number above the letters otherwise. `/ * - +` and Enter are
    // always the numpad's own keys.
    "kp0",
    "kp1",
    "kp2",
    "kp3",
    "kp4",
    "kp5",
    "kp6",
    "kp7",
    "kp8",
    "kp9",
    "kp_dot",
    "kp_divide",
    "kp_multiply",
    "kp_minus",
    "kp_plus",
    "kp_enter",
];

/// Logical key names accepted by `KeyChord`.
pub fn validate_key(key: &str) -> bool {
    if key.len() == 1 {
        let byte = key.as_bytes()[0];
        return byte.is_ascii_lowercase() || byte.is_ascii_digit();
    }

    NAMED_KEYS.contains(&key)
}

/// Every key name `validate_key` accepts: `a`-`z`, `0`-`9`, then the named keys.
pub fn accepted_key_names() -> Vec<String> {
    ('a'..='z')
        .chain('0'..='9')
        .map(String::from)
        .chain(NAMED_KEYS.iter().map(|name| (*name).to_string()))
        .collect()
}

/// Validates UTF-8 text length (1..=4096 bytes) without echoing its contents.
pub fn validate_text(text: &str) -> Result<(), InputError> {
    if text.is_empty() {
        return Err(InputError::InvalidText(
            "text must not be empty".to_string(),
        ));
    }
    if text.len() > MAX_TEXT_BYTES {
        return Err(InputError::InvalidText(format!(
            "text exceeds {MAX_TEXT_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Validates an incoming input event and dispatches it to an `InputSink`.
#[derive(Clone)]
pub struct InputController {
    sink: Arc<dyn InputSink>,
    /// How many connections hold each mouse button. The lock is kept across the sink call, so a
    /// release for a lost connection cannot undo another connection's new press.
    holders: Arc<Mutex<HashMap<i32, usize>>>,
    /// The keys that are held down (`holds.rs`).
    keys: Arc<Mutex<holds::Keys>>,
    /// What the desktop actions do on this PC. Refused until one is set (`with_desktop`).
    desktop: Arc<dyn Desktop>,
}

impl InputController {
    pub fn new(sink: Arc<dyn InputSink>) -> Self {
        Self {
            sink,
            holders: Arc::default(),
            keys: Arc::default(),
            desktop: Arc::new(UnsupportedDesktop),
        }
    }

    /// The controller with `desktop` for the desktop actions.
    pub fn with_desktop(mut self, desktop: Arc<dyn Desktop>) -> Self {
        self.desktop = desktop;
        self
    }

    /// `handle` for an event from one connection; `held` is the buttons that connection holds.
    pub fn handle_from(
        &self,
        held: &mut BTreeSet<i32>,
        event: &InputEvent,
    ) -> Result<(), InputError> {
        let Some(input_event::Body::PointerButton(button)) = &event.body else {
            return self.handle(event);
        };
        let mut holders = self.lock_holders();
        self.handle(event)?;
        if button.pressed {
            if held.insert(button.button) {
                *holders.entry(button.button).or_default() += 1;
            }
        } else if held.remove(&button.button) {
            drop_holder(&mut holders, button.button);
        }
        Ok(())
    }

    /// Ends one connection's holds. A button is released only when no other connection holds it.
    pub fn release_held(&self, held: &mut BTreeSet<i32>) {
        let mut holders = self.lock_holders();
        for button in std::mem::take(held) {
            if drop_holder(&mut holders, button) {
                let release = deck_protocol::PointerButton {
                    button,
                    pressed: false,
                };
                // The connection is gone, so there is nobody to tell if this fails.
                let _ = self.handle(&InputEvent {
                    body: Some(input_event::Body::PointerButton(release)),
                });
            }
        }
    }

    fn lock_holders(&self) -> MutexGuard<'_, HashMap<i32, usize>> {
        self.holders.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Presses one chord without a protocol event. Used by hotkey macros.
    pub fn press_chord(&self, modifiers: &[Modifier], key: &str) -> Result<(), InputError> {
        if !validate_key(key) {
            return Err(InputError::InvalidKey(key.to_string()));
        }
        self.tap(modifiers, key)
    }

    /// Presses one modifier alone and lets it go again. Used by the desktop actions.
    pub fn press_modifier(&self, modifier: Modifier) -> Result<(), InputError> {
        if modifier == Modifier::Unspecified {
            return Err(InputError::InvalidKey(
                "modifier must be specified".to_string(),
            ));
        }
        self.tap_modifier(modifier)
    }

    pub fn handle(&self, event: &InputEvent) -> Result<(), InputError> {
        let Some(body) = &event.body else {
            return Err(InputError::InvalidEvent(
                "missing input event body".to_string(),
            ));
        };

        match body {
            // A still move is the page saying it is still holding a button; nothing may move.
            input_event::Body::PointerMove(m) if m.dx == 0 && m.dy == 0 => Ok(()),
            input_event::Body::PointerMove(m) => self.sink.pointer_move(m.dx, m.dy),
            input_event::Body::PointerButton(button) => {
                let parsed = MouseButton::try_from(button.button).map_err(|_| {
                    InputError::InvalidEvent(format!("invalid mouse button: {}", button.button))
                })?;
                if parsed == MouseButton::Unspecified {
                    return Err(InputError::InvalidEvent(
                        "mouse button must be specified".to_string(),
                    ));
                }
                self.sink.pointer_button(parsed, button.pressed)
            }
            input_event::Body::PointerScroll(s) => self.sink.pointer_scroll(s.dx, s.dy),
            input_event::Body::KeyChord(chord) => {
                let mut modifiers = Vec::with_capacity(chord.modifiers.len());
                for raw in &chord.modifiers {
                    let modifier = Modifier::try_from(*raw)
                        .map_err(|_| InputError::InvalidKey(format!("invalid modifier: {raw}")))?;
                    if modifier == Modifier::Unspecified {
                        return Err(InputError::InvalidKey(
                            "modifier must be specified".to_string(),
                        ));
                    }
                    modifiers.push(modifier);
                }
                if !validate_key(&chord.key) {
                    return Err(InputError::InvalidKey(chord.key.clone()));
                }
                self.tap(&modifiers, &chord.key)
            }
            input_event::Body::TextInput(input) => {
                validate_text(&input.text)?;
                self.sink.text(&input.text)
            }
            input_event::Body::DesktopAction(action) => {
                let kind = DesktopActionKind::try_from(action.action)
                    .map_err(|_| InputError::InvalidEvent("invalid desktop action".to_string()))?;
                if kind == DesktopActionKind::Unspecified {
                    return Err(InputError::InvalidEvent(
                        "desktop action must be specified".to_string(),
                    ));
                }
                self.desktop.perform(kind, self.clone())
            }
        }
    }
}

/// Removes one holder of `button` and says whether that was the last one.
fn drop_holder(holders: &mut HashMap<i32, usize>, button: i32) -> bool {
    let count = holders.entry(button).or_default();
    *count = count.saturating_sub(1);
    let last = *count == 0;
    if last {
        holders.remove(&button);
    }
    last
}

/// Sink used on platforms without a native input backend.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnsupportedInputSink;

impl UnsupportedInputSink {
    fn unsupported<T>() -> Result<T, InputError> {
        Err(InputError::Unsupported(
            "system input requires Windows SendInput or Linux /dev/uinput access".to_string(),
        ))
    }
}

impl InputSink for UnsupportedInputSink {
    fn pointer_move(&self, _dx: i32, _dy: i32) -> Result<(), InputError> {
        Self::unsupported()
    }

    fn pointer_button(&self, _button: MouseButton, _pressed: bool) -> Result<(), InputError> {
        Self::unsupported()
    }

    fn pointer_scroll(&self, _dx: i32, _dy: i32) -> Result<(), InputError> {
        Self::unsupported()
    }

    fn key_chord(&self, _modifiers: &[Modifier], _key: &str) -> Result<(), InputError> {
        Self::unsupported()
    }

    fn text(&self, _text: &str) -> Result<(), InputError> {
        Self::unsupported()
    }
}

/// Returns the native input sink for the current platform.
#[cfg(windows)]
pub fn platform_sink() -> Arc<dyn InputSink> {
    Arc::new(WindowsInputSink::new())
}

/// Returns the native input sink for the current platform.
#[cfg(target_os = "linux")]
pub fn platform_sink() -> Arc<dyn InputSink> {
    match LinuxUinputSink::new() {
        Ok(sink) => Arc::new(sink),
        Err(_) => Arc::new(UnsupportedInputSink),
    }
}

/// Returns the native input sink for the current platform.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn platform_sink() -> Arc<dyn InputSink> {
    Arc::new(UnsupportedInputSink)
}

#[cfg(test)]
mod tests {
    use super::{accepted_key_names, validate_key};

    #[test]
    fn validate_key_accepts_exact_set_and_rejects_boundaries() {
        for key in [
            "a",
            "z",
            "0",
            "9",
            "enter",
            "escape",
            "tab",
            "backspace",
            "delete",
            "insert",
            "home",
            "end",
            "page_up",
            "page_down",
            "up",
            "down",
            "left",
            "right",
            "space",
            "f1",
            "f12",
            "volume_up",
            "volume_down",
            "mute",
            "play_pause",
            "next_track",
            "prev_track",
            "stop_media",
            "print_screen",
            "kp0",
            "kp5",
            "kp9",
            "kp_dot",
            "kp_divide",
            "kp_multiply",
            "kp_minus",
            "kp_plus",
            "kp_enter",
        ] {
            assert!(validate_key(key), "expected {key:?} to be valid");
        }

        for key in [
            "",
            "A",
            "Z",
            "ab",
            "aa",
            "f0",
            "f13",
            "F1",
            "F12",
            "ctrl",
            "page up",
            "page-down",
            "back space",
            "spacebar",
            "return",
            "esc",
            "1 ",
            " a",
            "!",
            "é",
            "volume",
            "VOLUME_UP",
            "play",
            "media_play",
            "media_next",
            "stop",
            "print",
            "printscreen",
            "mute ",
            "Mute",
            "kp",
            "kp10",
            "KP5",
            "kp_enter2",
            "kp.",
            "numpad5",
            "kp_equal",
            "kp_decimal",
        ] {
            assert!(!validate_key(key), "expected {key:?} to be rejected");
        }
    }

    #[test]
    fn accepted_key_names_are_exactly_the_names_validate_key_accepts() {
        let names = accepted_key_names();
        assert_eq!(names.len(), 26 + 10 + 55);
        for name in &names {
            assert!(validate_key(name), "expected {name:?} to be valid");
        }
        assert!(names.contains(&"a".to_string()));
        assert!(names.contains(&"9".to_string()));
        assert!(names.contains(&"stop_media".to_string()));
        assert!(!names.contains(&"A".to_string()));
    }
}

#[cfg(test)]
mod hold_tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// A sink whose button calls can be made to fail; it records the ones that worked.
    #[derive(Default)]
    struct FlakySink {
        failing: AtomicBool,
        buttons: std::sync::Mutex<Vec<bool>>,
    }

    impl InputSink for FlakySink {
        fn pointer_button(&self, _: MouseButton, pressed: bool) -> Result<(), InputError> {
            if self.failing.load(Ordering::SeqCst) {
                return Err(InputError::Backend("failed".to_string()));
            }
            self.buttons.lock().unwrap().push(pressed);
            Ok(())
        }
        fn pointer_move(&self, _: i32, _: i32) -> Result<(), InputError> {
            Ok(())
        }
        fn pointer_scroll(&self, _: i32, _: i32) -> Result<(), InputError> {
            Ok(())
        }
        fn key_chord(&self, _: &[Modifier], _: &str) -> Result<(), InputError> {
            Ok(())
        }
        fn text(&self, _: &str) -> Result<(), InputError> {
            Ok(())
        }
    }

    fn left(pressed: bool) -> InputEvent {
        InputEvent {
            body: Some(input_event::Body::PointerButton(
                deck_protocol::PointerButton {
                    button: MouseButton::Left as i32,
                    pressed,
                },
            )),
        }
    }

    #[test]
    fn a_failed_press_is_not_held_and_a_failed_release_stays_held() {
        let sink = Arc::new(FlakySink::default());
        let input = InputController::new(sink.clone());
        let mut held = BTreeSet::new();

        sink.failing.store(true, Ordering::SeqCst);
        assert!(input.handle_from(&mut held, &left(true)).is_err());
        assert!(held.is_empty());

        sink.failing.store(false, Ordering::SeqCst);
        input.handle_from(&mut held, &left(true)).unwrap();
        sink.failing.store(true, Ordering::SeqCst);
        assert!(input.handle_from(&mut held, &left(false)).is_err());

        sink.failing.store(false, Ordering::SeqCst);
        input.release_held(&mut held);
        assert_eq!(*sink.buttons.lock().unwrap(), [true, false]);
        assert!(held.is_empty());
    }
}
