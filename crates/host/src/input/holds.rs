//! Keys that are held down: a button whose keys stay down while a finger is on
//! it. Every key is counted by who holds it, so it goes up only when the last
//! one lets go, and a tap of the same key in between does not lift it. A hold
//! ends by itself after a few seconds without a sign from its device, and after
//! a few minutes whatever the device says.

use std::collections::HashMap;
use std::sync::{MutexGuard, PoisonError};
use std::time::Duration;

use deck_protocol::Modifier;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::Instant;

use super::{InputController, InputError, validate_key};

/// How often a key that would not go up is tried again.
const LIFT_AGAIN: Duration = Duration::from_secs(1);

/// How long a hold lasts without a sign from its device, and at the longest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldTimes {
    pub silence: Duration,
    pub max: Duration,
}

impl Default for HoldTimes {
    fn default() -> Self {
        Self {
            silence: Duration::from_secs(5),
            max: Duration::from_secs(5 * 60),
        }
    }
}

/// One key of a chord.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Part {
    Modifier(i32),
    Key(String),
}

/// What is held now. The lock is kept across every call of the sink, so that a
/// lift cannot overtake a press.
#[derive(Debug, Default)]
pub(super) struct Keys {
    /// The keys of every hold that has not let go.
    holds: HashMap<u64, Vec<Part>>,
    /// How many holds have each key down.
    count: HashMap<Part, usize>,
    /// Keys that would not go up: tried again until they do.
    stuck: Vec<Part>,
    next: u64,
}

/// The modifiers and the key of `parts`, as the sink takes them.
fn split(parts: &[Part]) -> (Vec<Modifier>, Option<&str>) {
    let modifiers = parts
        .iter()
        .filter_map(|part| match part {
            Part::Modifier(number) => Modifier::try_from(*number).ok(),
            Part::Key(_) => None,
        })
        .collect();
    let key = parts.iter().find_map(|part| match part {
        Part::Key(key) => Some(key.as_str()),
        Part::Modifier(_) => None,
    });
    (modifiers, key)
}

/// The keys of a chord, each once: the modifiers, then the key.
fn parts_of(modifiers: &[Modifier], key: &str) -> Result<Vec<Part>, InputError> {
    let mut parts = Vec::with_capacity(modifiers.len() + 1);
    for &modifier in modifiers {
        if modifier == Modifier::Unspecified {
            return Err(InputError::InvalidKey(
                "modifier must be specified".to_string(),
            ));
        }
        let part = Part::Modifier(modifier as i32);
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    if !validate_key(key) {
        return Err(InputError::InvalidKey(key.to_string()));
    }
    parts.push(Part::Key(key.to_string()));
    Ok(parts)
}

/// Keys that are down until this is dropped, or until the hold ends by itself.
pub struct KeyHold {
    input: InputController,
    token: u64,
    /// When the device last said the finger is still there.
    touched: watch::Sender<Instant>,
}

impl KeyHold {
    /// The finger is still there. False when the keys were let go already: a
    /// late sign presses nothing.
    pub fn refresh(&self) -> bool {
        let held = self.input.lock_keys().holds.contains_key(&self.token);
        if held {
            self.touched.send_replace(Instant::now());
        }
        held
    }
}

/// Keys that a press keeps down: asked whether the finger is still there, and
/// letting them go when it is dropped.
pub trait Holding: Send + Sync {
    /// See [`KeyHold::refresh`].
    fn refresh(&self) -> bool;
    /// Whether the keys are still down: false once they went up by themselves.
    fn is_held(&self) -> bool;
}

impl Holding for KeyHold {
    fn refresh(&self) -> bool {
        KeyHold::refresh(self)
    }

    fn is_held(&self) -> bool {
        self.input.lock_keys().holds.contains_key(&self.token)
    }
}

impl Drop for KeyHold {
    fn drop(&mut self) {
        self.input.let_go(self.token);
    }
}

impl InputController {
    /// Puts the keys of a chord down. Needs a tokio runtime, which ends the hold
    /// in time.
    pub fn hold_keys(
        &self,
        modifiers: &[Modifier],
        key: &str,
        times: HoldTimes,
    ) -> Result<KeyHold, InputError> {
        let parts = parts_of(modifiers, key)?;
        let runtime = Handle::try_current()
            .map_err(|_| InputError::Unsupported("keys cannot be held here".to_string()))?;
        let token = {
            let mut keys = self.lock_keys();
            let free: Vec<Part> = parts
                .iter()
                .filter(|part| !keys.count.contains_key(part))
                .cloned()
                .collect();
            if !free.is_empty() {
                let (modifiers, key) = split(&free);
                if let Err(error) = self.sink.keys(&modifiers, key, true) {
                    // Whatever went down before the failure comes up again.
                    let _ = self.sink.keys(&modifiers, key, false);
                    return Err(error);
                }
                keys.stuck.retain(|part| !free.contains(part));
            }
            for part in &parts {
                *keys.count.entry(part.clone()).or_default() += 1;
            }
            keys.next += 1;
            let token = keys.next;
            keys.holds.insert(token, parts);
            token
        };

        let (touched, mut signs) = watch::channel(Instant::now());
        let input = self.clone();
        runtime.spawn(async move {
            let latest = Instant::now() + times.max;
            loop {
                let due = (*signs.borrow_and_update() + times.silence).min(latest);
                if due <= Instant::now() {
                    break;
                }
                tokio::select! {
                    () = tokio::time::sleep_until(due) => {}
                    changed = signs.changed() => {
                        if changed.is_err() {
                            return;
                        }
                    }
                }
            }
            input.let_go(token);
        });

        Ok(KeyHold {
            input: self.clone(),
            token,
            touched,
        })
    }

    /// Lifts every key that is held, for the end of the host.
    pub fn release_all_keys(&self) {
        let mut keys = self.lock_keys();
        let mut down: Vec<Part> = keys.count.drain().map(|(part, _)| part).collect();
        down.append(&mut keys.stuck);
        keys.holds.clear();
        if !down.is_empty() {
            let (modifiers, key) = split_all(&down);
            for key in key {
                let _ = self.sink.keys(&[], Some(key), false);
            }
            if !modifiers.is_empty() {
                let _ = self.sink.keys(&modifiers, None, false);
            }
        }
    }

    /// Ends one hold. A key goes up when no other hold has it.
    fn let_go(&self, token: u64) {
        let mut keys = self.lock_keys();
        let Some(parts) = keys.holds.remove(&token) else {
            return;
        };
        let mut free = Vec::with_capacity(parts.len());
        for part in parts {
            let count = keys.count.entry(part.clone()).or_default();
            *count = count.saturating_sub(1);
            if *count == 0 {
                keys.count.remove(&part);
                free.push(part);
            }
        }
        if free.is_empty() {
            return;
        }
        let (modifiers, key) = split(&free);
        if self.sink.keys(&modifiers, key, false).is_ok() {
            return;
        }
        tracing::warn!("held keys would not go up; trying again");
        keys.stuck.extend(free);
        drop(keys);
        if let Ok(runtime) = Handle::try_current() {
            let input = self.clone();
            runtime.spawn(async move {
                loop {
                    tokio::time::sleep(LIFT_AGAIN).await;
                    if input.lift_stuck() {
                        break;
                    }
                }
            });
        }
    }

    /// Tries to lift what would not go up. True when nothing is left.
    fn lift_stuck(&self) -> bool {
        let mut keys = self.lock_keys();
        // A key that is held again is that hold's to lift.
        let Keys { stuck, count, .. } = &mut *keys;
        stuck.retain(|part| !count.contains_key(part));
        let (modifiers, names) = split_all(stuck);
        let mut lifted = true;
        for name in names {
            lifted &= self.sink.keys(&[], Some(name), false).is_ok();
        }
        if !modifiers.is_empty() {
            lifted &= self.sink.keys(&modifiers, None, false).is_ok();
        }
        if lifted {
            stuck.clear();
        }
        lifted
    }

    /// Presses a chord and lets it go again, leaving alone every key that is
    /// held: its holder lifts it.
    pub(super) fn tap(&self, modifiers: &[Modifier], key: &str) -> Result<(), InputError> {
        let keys = self.lock_keys();
        if keys.count.is_empty() {
            return self.sink.key_chord(modifiers, key);
        }
        if keys.count.contains_key(&Part::Key(key.to_string())) {
            return Ok(());
        }
        let free: Vec<Modifier> = modifiers
            .iter()
            .copied()
            .filter(|&modifier| !keys.count.contains_key(&Part::Modifier(modifier as i32)))
            .collect();
        if free.len() == modifiers.len() {
            return self.sink.key_chord(modifiers, key);
        }
        let pressed = self.sink.keys(&free, Some(key), true);
        let lifted = self.sink.keys(&free, Some(key), false);
        pressed.and(lifted)
    }

    /// Presses one modifier alone and lets it go again, leaving alone a modifier that is held.
    pub(super) fn tap_modifier(&self, modifier: Modifier) -> Result<(), InputError> {
        let keys = self.lock_keys();
        if keys.count.contains_key(&Part::Modifier(modifier as i32)) {
            return Ok(());
        }
        let pressed = self.sink.keys(&[modifier], None, true);
        let lifted = self.sink.keys(&[modifier], None, false);
        pressed.and(lifted)
    }

    fn lock_keys(&self) -> MutexGuard<'_, Keys> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The modifiers and every key of `parts`, which may come from several chords.
fn split_all(parts: &[Part]) -> (Vec<Modifier>, Vec<&str>) {
    let modifiers = split(parts).0;
    let names = parts
        .iter()
        .filter_map(|part| match part {
            Part::Key(key) => Some(key.as_str()),
            Part::Modifier(_) => None,
        })
        .collect();
    (modifiers, names)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use deck_protocol::{InputEvent, KeyChord, Modifier, MouseButton, input_event};

    use super::*;
    use crate::input::{InputController, InputError, InputSink};

    /// A pretended keyboard: the keys that are down, and everything that happened.
    #[derive(Default)]
    struct Board {
        down: Mutex<BTreeSet<String>>,
        log: Mutex<Vec<String>>,
        no_press: Mutex<Option<String>>,
        no_lift: AtomicBool,
    }

    fn names(modifiers: &[Modifier], key: Option<&str>) -> Vec<String> {
        modifiers
            .iter()
            .map(|m| format!("{m:?}").to_lowercase())
            .chain(key.map(str::to_string))
            .collect()
    }

    impl Board {
        fn down(&self) -> Vec<String> {
            self.down.lock().unwrap().iter().cloned().collect()
        }
        fn log(&self) -> String {
            std::mem::take(&mut *self.log.lock().unwrap()).join(" ")
        }
        fn set(&self, name: &str, pressed: bool) {
            let sign = if pressed { '+' } else { '-' };
            self.log.lock().unwrap().push(format!("{sign}{name}"));
            if pressed {
                self.down.lock().unwrap().insert(name.to_string());
            } else {
                self.down.lock().unwrap().remove(name);
            }
        }
    }

    impl InputSink for Board {
        fn pointer_move(&self, _: i32, _: i32) -> Result<(), InputError> {
            Ok(())
        }
        fn pointer_button(&self, _: MouseButton, _: bool) -> Result<(), InputError> {
            Ok(())
        }
        fn pointer_scroll(&self, _: i32, _: i32) -> Result<(), InputError> {
            Ok(())
        }
        fn text(&self, _: &str) -> Result<(), InputError> {
            Ok(())
        }
        fn key_chord(&self, modifiers: &[Modifier], key: &str) -> Result<(), InputError> {
            self.keys(modifiers, Some(key), true)?;
            self.keys(modifiers, Some(key), false)
        }
        fn keys(
            &self,
            modifiers: &[Modifier],
            key: Option<&str>,
            pressed: bool,
        ) -> Result<(), InputError> {
            let mut names = names(modifiers, key);
            if !pressed {
                if self.no_lift.load(Ordering::SeqCst) {
                    return Err(InputError::Backend("no".to_string()));
                }
                names.reverse();
            }
            for name in names {
                if pressed && self.no_press.lock().unwrap().as_deref() == Some(name.as_str()) {
                    return Err(InputError::Backend("no".to_string()));
                }
                self.set(&name, pressed);
            }
            Ok(())
        }
    }

    fn board() -> (Arc<Board>, InputController) {
        let board = Arc::new(Board::default());
        (board.clone(), InputController::new(board))
    }

    const LONG: HoldTimes = HoldTimes {
        silence: Duration::from_secs(600),
        max: Duration::from_secs(600),
    };

    #[tokio::test]
    async fn keys_go_down_in_order_and_up_in_reverse_once() {
        let (board, input) = board();
        let hold = input
            .hold_keys(&[Modifier::Ctrl, Modifier::Shift], "c", LONG)
            .unwrap();
        assert_eq!(board.log(), "+ctrl +shift +c");
        drop(hold);
        assert_eq!(board.log(), "-c -shift -ctrl");
        input.release_all_keys();
        assert_eq!(board.log(), "");
    }

    #[tokio::test]
    async fn keys_two_hold_go_up_when_the_last_lets_go() {
        let (board, input) = board();
        let first = input.hold_keys(&[Modifier::Ctrl], "a", LONG).unwrap();
        let second = input.hold_keys(&[Modifier::Ctrl], "a", LONG).unwrap();
        assert_eq!(board.log(), "+ctrl +a");
        drop(first);
        assert_eq!(board.log(), "");
        assert_eq!(board.down(), ["a", "ctrl"]);
        drop(second);
        assert_eq!(board.log(), "-a -ctrl");
    }

    #[tokio::test]
    async fn a_key_two_chords_share_stays_down_for_the_one_still_held() {
        let (board, input) = board();
        let first = input.hold_keys(&[Modifier::Ctrl], "a", LONG).unwrap();
        let second = input.hold_keys(&[Modifier::Ctrl], "b", LONG).unwrap();
        drop(first);
        assert_eq!(board.down(), ["b", "ctrl"]);
        drop(second);
        assert!(board.down().is_empty());
    }

    #[tokio::test]
    async fn a_tap_does_not_lift_a_key_that_is_held() {
        let (board, input) = board();
        let hold = input.hold_keys(&[Modifier::Ctrl], "space", LONG).unwrap();
        board.log();
        input.press_chord(&[Modifier::Ctrl], "c").unwrap();
        assert_eq!(board.log(), "+c -c");
        // The key itself is down already: there is nothing to tap.
        input.press_chord(&[Modifier::Alt], "space").unwrap();
        assert_eq!(board.log(), "");
        let chord = InputEvent {
            body: Some(input_event::Body::KeyChord(KeyChord {
                modifiers: vec![Modifier::Ctrl as i32],
                key: "v".to_string(),
            })),
        };
        input.handle(&chord).unwrap();
        assert_eq!(board.log(), "+v -v");
        assert_eq!(board.down(), ["ctrl", "space"]);
        drop(hold);
        assert!(board.down().is_empty());
    }

    #[tokio::test]
    async fn ending_the_host_lifts_every_key_once() {
        let (board, input) = board();
        let first = input.hold_keys(&[Modifier::Ctrl], "a", LONG).unwrap();
        let second = input.hold_keys(&[Modifier::Ctrl], "b", LONG).unwrap();
        board.log();
        input.release_all_keys();
        assert!(board.down().is_empty());
        board.log();
        assert!(!first.refresh());
        drop(first);
        drop(second);
        assert_eq!(board.log(), "");
    }

    #[tokio::test]
    async fn a_press_that_fails_leaves_no_key_down() {
        let (board, input) = board();
        *board.no_press.lock().unwrap() = Some("c".to_string());
        assert!(input.hold_keys(&[Modifier::Ctrl], "c", LONG).is_err());
        assert!(board.down().is_empty());
        assert!(
            input
                .hold_keys(&[Modifier::Unspecified], "c", LONG)
                .is_err()
        );
        assert!(input.hold_keys(&[], "nope", LONG).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_key_that_would_not_go_up_is_tried_again() {
        let (board, input) = board();
        let hold = input.hold_keys(&[], "a", LONG).unwrap();
        board.no_lift.store(true, Ordering::SeqCst);
        drop(hold);
        assert_eq!(board.down(), ["a"]);
        board.no_lift.store(false, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(board.down().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_ends_after_five_silent_seconds() {
        let (board, input) = board();
        let hold = input.hold_keys(&[], "a", HoldTimes::default()).unwrap();
        tokio::time::sleep(Duration::from_millis(4900)).await;
        assert_eq!(board.down(), ["a"]);
        assert!(hold.refresh());
        tokio::time::sleep(Duration::from_millis(4900)).await;
        assert_eq!(board.down(), ["a"], "a sign from the device keeps it");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(board.down().is_empty());
        assert!(!hold.refresh(), "a late sign does not press again");
        assert!(board.down().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_ends_after_five_minutes_whatever_the_device_says() {
        let (board, input) = board();
        let hold = input.hold_keys(&[], "a", HoldTimes::default()).unwrap();
        for _ in 0..299 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert!(hold.refresh());
        }
        assert_eq!(board.down(), ["a"]);
        tokio::time::sleep(Duration::from_millis(1100)).await;
        assert!(board.down().is_empty());
        assert!(!hold.refresh());
    }
}
