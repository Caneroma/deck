//! The icon beside the clock, and the one running copy of the app, both on the
//! user's session bus. Nothing here opens a window: the app is told what is asked.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub mod icon;
pub mod menu;
pub mod raise;

#[cfg(target_os = "linux")]
mod bus;

#[cfg(target_os = "linux")]
pub use bus::{Messenger, Tray, send_script_alert};

/// What the icon needs to know.
pub struct Config {
    /// The app's data folder: it makes the app's name on the bus its own.
    pub data_dir: PathBuf,
    /// The square brand mark, RGBA, and its side in pixels.
    pub icon_rgba: Vec<u8>,
    pub icon_side: u32,
    /// Whether a copy that is already running is asked to open its window.
    pub open_other: bool,
}

/// How the start of the icon ended.
pub enum Start {
    /// The app has its name, and its icon stands wherever there is a panel for it.
    Running(Tray),
    /// Another copy with the same data folder runs: this one has nothing to do.
    AlreadyRunning,
    /// No session bus, or a system without a tray: the app goes on without one.
    NoBus,
}

/// Takes the app's name on the session bus and puts its icon beside the clock.
/// `on_signal` is called from the tray's own thread.
pub fn start(config: Config, on_signal: Box<dyn Fn(Signal) + Send>) -> Start {
    #[cfg(target_os = "linux")]
    {
        bus::start(config, on_signal)
    }
    // Windows gets its icon later: it needs more of the `windows` crate than is built in now.
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (config, on_signal);
        Start::NoBus
    }
}

/// Where there is no tray, `start` never returns one; this only has to exist.
#[cfg(not(target_os = "linux"))]
pub struct Tray;

/// Where there is no session bus to ask, a script's alert is not there yet.
#[cfg(not(target_os = "linux"))]
pub fn send_script_alert(_data_dir: &Path, _words: &str) -> Result<(bool, String), String> {
    Err(crate::connections::scripts::NOT_ON_WINDOWS_LINE.to_string())
}

/// Where there is no tray, nothing is shown: this only has to exist.
#[cfg(not(target_os = "linux"))]
#[derive(Clone)]
pub struct Messenger;

#[cfg(not(target_os = "linux"))]
impl Messenger {
    pub fn show(&self, _title: &str, _line: &str) {}
}

#[cfg(not(target_os = "linux"))]
impl Tray {
    pub fn messenger(&self) -> Messenger {
        Messenger
    }
    pub fn available(&self) -> bool {
        false
    }
    pub fn set_devices(&self, _devices: &[(String, String)]) {}
    pub fn raise_window(&self) {}
    pub fn notify_still_running(&self) -> bool {
        false
    }
    pub fn closing(&self) {}
    pub fn release_name(&self) {}
    pub fn claim_name(&self) {}
}

/// What the panel, or a second start of the app, asks of the running one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    Open,
    Quit,
    /// Whether the icon stands beside the clock now.
    Available(bool),
    /// The window opens at Devices.
    Devices,
    /// The device with this id ends its connections; it stays paired.
    Disconnect(String),
}

/// The first part of the app's name on the session bus.
pub const APP_NAME: &str = "io.github.caneroma.DrawerDeck";

/// The name on the session bus of the app that uses `data_dir`. A copy with
/// another data folder has another name, so the two never wake or stop each other.
pub fn bus_name(data_dir: &Path) -> String {
    let folder = data_dir
        .canonicalize()
        .unwrap_or_else(|_| data_dir.to_path_buf());
    let hash = hex::encode(Sha256::digest(folder.as_os_str().as_encoded_bytes()));
    format!("{APP_NAME}.d{}", &hash[..16])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_data_folder_has_its_own_valid_name() {
        let one = bus_name(Path::new("/home/u/.local/share/deck"));
        let two = bus_name(Path::new("/tmp/deck-dev"));
        assert_ne!(one, two);
        assert_eq!(one, bus_name(Path::new("/home/u/.local/share/deck")));
        for name in [&one, &two] {
            let last = name
                .strip_prefix("io.github.caneroma.DrawerDeck.")
                .expect("the app's name");
            assert!(
                last.starts_with('d'),
                "an element may not start with a digit"
            );
            assert_eq!(last.len(), 17);
            assert!(last.chars().all(|c| c.is_ascii_alphanumeric()));
        }
    }

    #[test]
    fn two_ways_to_the_same_folder_give_the_same_name() {
        let dir = tempfile::tempdir().expect("temp dir");
        let inside = dir.path().join("data");
        std::fs::create_dir(&inside).expect("folder");
        assert_eq!(
            bus_name(&inside),
            bus_name(&dir.path().join("data").join("..").join("data"))
        );
    }
}
