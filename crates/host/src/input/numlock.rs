//! Whether Num Lock is on, read from the keyboard LEDs on Linux. DrawerDeck never
//! switches Num Lock; it only needs to know which keys a numpad key should send.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The kernel's LED folders. Each keyboard's Num Lock LED is `*::numlock`.
pub const LEDS_ROOT: &str = "/sys/class/leds";
/// How long a reading is kept. The LEDs are read at a press, at most this often.
pub const READ_EVERY: Duration = Duration::from_secs(1);

/// What the keyboard LEDs say about Num Lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumLock {
    On,
    Off,
    /// No Num Lock LED could be read.
    Unknown,
}

/// Reads the Num Lock LEDs under `root`: any lit one means on; LEDs that read as
/// dark mean off; no readable Num Lock LED at all means unknown.
pub fn read_numlock(root: &Path) -> NumLock {
    let Ok(entries) = fs::read_dir(root) else {
        return NumLock::Unknown;
    };
    let mut readable = false;
    let mut lit = false;
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().ends_with("::numlock") {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path().join("brightness")) else {
            continue;
        };
        let Ok(value) = text.trim().parse::<u32>() else {
            continue;
        };
        readable = true;
        lit |= value != 0;
    }
    match (readable, lit) {
        (false, _) => NumLock::Unknown,
        (true, true) => NumLock::On,
        (true, false) => NumLock::Off,
    }
}

/// Keeps the last reading for `READ_EVERY`, so that a burst of presses reads once.
#[derive(Debug)]
pub struct NumLockReader {
    root: PathBuf,
    last: Mutex<Option<(Instant, NumLock)>>,
}

impl NumLockReader {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            last: Mutex::new(None),
        }
    }

    /// The reader for this PC's keyboard LEDs.
    pub fn system() -> Self {
        Self::new(LEDS_ROOT)
    }

    /// Num Lock as it was read at most `READ_EVERY` before `now`.
    pub fn state_at(&self, now: Instant) -> NumLock {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((at, state)) = *last
            && now.saturating_duration_since(at) < READ_EVERY
        {
            return state;
        }
        let state = read_numlock(&self.root);
        *last = Some((now, state));
        state
    }

    pub fn state(&self) -> NumLock {
        self.state_at(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a Num Lock LED folder with this brightness text under `root`.
    fn led(root: &Path, name: &str, brightness: &str) {
        let folder = root.join(name);
        fs::create_dir_all(&folder).expect("led folder");
        fs::write(folder.join("brightness"), brightness).expect("brightness");
    }

    #[test]
    fn a_lit_num_lock_led_means_on() {
        let dir = tempfile::tempdir().expect("temp dir");
        led(dir.path(), "input3::numlock", "1\n");
        assert_eq!(read_numlock(dir.path()), NumLock::On);
    }

    #[test]
    fn a_dark_num_lock_led_means_off() {
        let dir = tempfile::tempdir().expect("temp dir");
        led(dir.path(), "input3::numlock", "0\n");
        assert_eq!(read_numlock(dir.path()), NumLock::Off);
    }

    #[test]
    fn one_lit_led_of_several_means_on() {
        let dir = tempfile::tempdir().expect("temp dir");
        led(dir.path(), "input3::numlock", "0");
        led(dir.path(), "input7::numlock", "1");
        assert_eq!(read_numlock(dir.path()), NumLock::On);
    }

    #[test]
    fn other_leds_are_not_the_num_lock_led() {
        let dir = tempfile::tempdir().expect("temp dir");
        led(dir.path(), "input3::capslock", "1");
        led(dir.path(), "input3::scrolllock", "1");
        assert_eq!(read_numlock(dir.path()), NumLock::Unknown);
    }

    #[test]
    fn no_led_folder_means_unknown() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(read_numlock(dir.path()), NumLock::Unknown);
        assert_eq!(read_numlock(&dir.path().join("missing")), NumLock::Unknown);
    }

    #[test]
    fn an_unreadable_brightness_is_not_a_reading() {
        let dir = tempfile::tempdir().expect("temp dir");
        led(dir.path(), "input3::numlock", "soon");
        assert_eq!(read_numlock(dir.path()), NumLock::Unknown);
        led(dir.path(), "input4::numlock", "0");
        assert_eq!(read_numlock(dir.path()), NumLock::Off);
    }

    #[test]
    fn a_reading_is_kept_for_one_second() {
        let dir = tempfile::tempdir().expect("temp dir");
        led(dir.path(), "input3::numlock", "1");
        let reader = NumLockReader::new(dir.path());
        let start = Instant::now();
        assert_eq!(reader.state_at(start), NumLock::On);

        fs::write(dir.path().join("input3::numlock").join("brightness"), "0").expect("write");
        assert_eq!(
            reader.state_at(start + Duration::from_millis(900)),
            NumLock::On
        );
        assert_eq!(
            reader.state_at(start + Duration::from_millis(1100)),
            NumLock::Off
        );
    }
}
