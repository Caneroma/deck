//! What a timer does when it is up: the tones, and the system's message through the
//! tray's connection. The tones are the embedded `packaging/sounds/timer.wav`: on
//! Linux one of `pw-play`, `paplay` or `aplay` plays a copy written to an owner-only
//! file, and on Windows `PlaySoundW` plays it from memory. Tests and a dev host use
//! no sound and show no message.

use std::ffi::OsStr;
#[cfg(target_os = "linux")]
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use tokio::task::JoinHandle;

use super::service::Alarm;
#[cfg(target_os = "linux")]
use crate::macros::service::variables_not_passed_on;

/// The sound a timer rings with, as a WAV file.
pub const TIMER_SOUND: &[u8] = include_bytes!("../../../../packaging/sounds/timer.wav");
/// The tones of one ringing: ten, three seconds apart, so 30 seconds at most.
pub const TONES: u32 = 10;
pub const EVERY: Duration = Duration::from_secs(3);

/// The players tried in this order; the first one found on the PATH is used.
#[cfg(target_os = "linux")]
const PLAYERS: [&str; 3] = ["pw-play", "paplay", "aplay"];

/// Plays the tones. `play` returns at once; `stop` ends a tone that still plays.
pub trait Sound: Send + Sync {
    fn play(&self);
    fn stop(&self);
}

/// Shows the system's message: its title (the words) and its body. Returns at once.
pub trait Tell: Send + Sync {
    fn tell(&self, words: &str, body: &str);
}

/// The body of the message of a timer that is up: how to stop the ringing.
pub const TO_STOP: &str = "To stop it, tap the timer on your phone or tablet.";

/// Tells nothing: the message is not shown.
pub struct NoTell;

impl Tell for NoTell {
    fn tell(&self, _words: &str, _body: &str) {}
}

/// Where the message goes once the tray stands. Until it is set, nothing is told.
#[derive(Default)]
pub struct TellSlot {
    tell: OnceLock<Arc<dyn Tell>>,
}

impl TellSlot {
    pub fn set(&self, tell: Arc<dyn Tell>) {
        let _ = self.tell.set(tell);
    }
}

impl Tell for TellSlot {
    fn tell(&self, words: &str, body: &str) {
        if let Some(tell) = self.tell.get() {
            tell.tell(words, body);
        }
    }
}

impl Tell for crate::tray::Messenger {
    fn tell(&self, words: &str, body: &str) {
        self.show(words, body);
    }
}

/// The message of a timer that is up: its name, or the words alone when it has none.
pub fn words_for(name: &str) -> String {
    if name.trim().is_empty() {
        "Time is up".to_string()
    } else {
        format!("{name}: time is up")
    }
}

/// The alarm of the PC: it tells each timer that is up, and rings until stopped or
/// for 30 seconds, whichever comes first. One ringing serves all the timers that are up.
pub struct PcAlarm {
    sound: Arc<dyn Sound>,
    tell: Arc<dyn Tell>,
    ringing: Mutex<Option<JoinHandle<()>>>,
}

impl PcAlarm {
    pub fn new(sound: Arc<dyn Sound>, tell: Arc<dyn Tell>) -> Self {
        Self {
            sound,
            tell,
            ringing: Mutex::new(None),
        }
    }
}

impl Alarm for PcAlarm {
    fn up(&self, timers: &[(String, String)]) {
        for (_, name) in timers {
            self.tell.tell(&words_for(name), TO_STOP);
        }
        let mut ringing = lock(&self.ringing);
        if ringing.as_ref().is_some_and(|task| !task.is_finished()) {
            return;
        }
        let sound = Arc::clone(&self.sound);
        *ringing = Some(tokio::spawn(async move {
            for _ in 0..TONES {
                sound.play();
                tokio::time::sleep(EVERY).await;
            }
            sound.stop();
        }));
    }

    fn silence(&self) {
        if let Some(task) = lock(&self.ringing).take() {
            task.abort();
        }
        self.sound.stop();
    }
}

/// The first of `names` that is an executable file on the PATH given, with its path.
pub fn find_player(path: &OsStr, names: &[&str]) -> Option<(String, PathBuf)> {
    names.iter().find_map(|name| {
        std::env::split_paths(path)
            .map(|dir| dir.join(name))
            .find(|candidate| is_executable(candidate))
            .map(|found| ((*name).to_string(), found))
    })
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Writes `bytes` to `dir/name` as a new file that only its owner can read. An
/// existing file is never written over.
pub fn write_owner_only(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let path = dir.join(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(path)
}

/// The sound of this PC: the tones of the platform, or none where there are none.
pub fn this_pc_sound() -> Arc<dyn Sound> {
    #[cfg(target_os = "linux")]
    {
        Arc::new(ProcessSound::new())
    }
    #[cfg(windows)]
    {
        Arc::new(WindowsSound)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Arc::new(NoSound)
    }
}

/// No sound at all.
pub struct NoSound;

impl Sound for NoSound {
    fn play(&self) {}
    fn stop(&self) {}
}

/// Plays the tones with a player program found on `path`. The copy of the sound is
/// written to a file of its own in `temp`, only its owner can read, and removed when
/// the tones stop. The player gets the environment the buttons' programs get.
#[cfg(target_os = "linux")]
pub struct ProcessSound {
    path: OsString,
    temp: PathBuf,
    file: Mutex<Option<PathBuf>>,
    child: Mutex<Option<std::process::Child>>,
}

#[cfg(target_os = "linux")]
impl Default for ProcessSound {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "linux")]
impl ProcessSound {
    /// The players of this PC's PATH, the sound in the temp folder.
    pub fn new() -> Self {
        Self::with_dirs(
            std::env::var_os("PATH").unwrap_or_default(),
            std::env::temp_dir(),
        )
    }

    pub fn with_dirs(path: OsString, temp: PathBuf) -> Self {
        Self {
            path,
            temp,
            file: Mutex::new(None),
            child: Mutex::new(None),
        }
    }
}

#[cfg(target_os = "linux")]
impl Sound for ProcessSound {
    fn play(&self) {
        let Some((_, player)) = find_player(&self.path, &PLAYERS) else {
            return;
        };
        let file = {
            let mut slot = lock(&self.file);
            match slot.as_ref() {
                Some(file) => file.clone(),
                None => {
                    let name = format!("deck-timer-{}-{}.wav", std::process::id(), unique());
                    let Ok(file) = write_owner_only(&self.temp, &name, TIMER_SOUND) else {
                        return;
                    };
                    *slot = Some(file.clone());
                    file
                }
            }
        };
        let mut child = lock(&self.child);
        end_child(child.take());
        let mut command = std::process::Command::new(player);
        for name in variables_not_passed_on() {
            command.env_remove(name);
        }
        *child = command
            .arg(&file)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok();
    }

    fn stop(&self) {
        end_child(lock(&self.child).take());
        if let Some(file) = lock(&self.file).take() {
            let _ = std::fs::remove_file(file);
        }
    }
}

#[cfg(target_os = "linux")]
fn end_child(child: Option<std::process::Child>) {
    if let Some(mut child) = child {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(target_os = "linux")]
fn unique() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos())
}

/// Plays the sound from memory with the system's own player.
#[cfg(windows)]
pub struct WindowsSound;

#[cfg(windows)]
impl Sound for WindowsSound {
    fn play(&self) {
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Media::Audio::{
            PlaySoundW, SND_ASYNC, SND_FLAGS, SND_MEMORY, SND_NODEFAULT,
        };
        use windows::core::PCWSTR;
        // SAFETY: the bytes are a static WAV file that lives for the whole program; with
        // SND_MEMORY the player reads them while the sound plays, and they never move.
        unsafe {
            let flags = SND_FLAGS(SND_MEMORY.0 | SND_ASYNC.0 | SND_NODEFAULT.0);
            // The result is ignored, as on Linux where a player that cannot start is ignored.
            let _ = PlaySoundW(PCWSTR(TIMER_SOUND.as_ptr().cast()), None::<HMODULE>, flags);
        }
    }

    fn stop(&self) {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_FLAGS};
        use windows::core::PCWSTR;
        // SAFETY: a null sound with no flags stops what the player plays.
        unsafe {
            let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "ring_tests.rs"]
mod tests;
