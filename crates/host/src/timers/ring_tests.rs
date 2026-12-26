//! The ringing of a timer that is up, with fakes for the sound and the message: once
//! told, ten tones three seconds apart (30 s at most), one ringing for all timers
//! that are up, ended by a stop. Nothing here plays a sound or shows a message.

#[cfg(unix)]
use std::ffi::OsStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{EVERY, PcAlarm, Sound, TIMER_SOUND, TO_STOP, TONES, Tell, words_for};
#[cfg(unix)]
use super::{find_player, write_owner_only};
use crate::timers::Alarm;

#[derive(Default)]
struct FakeSound {
    plays: Mutex<u32>,
    stops: Mutex<u32>,
}

impl Sound for FakeSound {
    fn play(&self) {
        *self.plays.lock().expect("lock") += 1;
    }
    fn stop(&self) {
        *self.stops.lock().expect("lock") += 1;
    }
}

#[derive(Default)]
struct FakeTell {
    said: Mutex<Vec<String>>,
    bodies: Mutex<Vec<String>>,
}

impl Tell for FakeTell {
    fn tell(&self, words: &str, body: &str) {
        self.said.lock().expect("lock").push(words.to_string());
        self.bodies.lock().expect("lock").push(body.to_string());
    }
}

fn alarm() -> (PcAlarm, Arc<FakeSound>, Arc<FakeTell>) {
    let sound = Arc::new(FakeSound::default());
    let tell = Arc::new(FakeTell::default());
    (PcAlarm::new(sound.clone(), tell.clone()), sound, tell)
}

fn plays(sound: &FakeSound) -> u32 {
    *sound.plays.lock().expect("lock")
}

async fn wait(duration: Duration) {
    tokio::time::sleep(duration).await;
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
}

fn named(name: &str) -> Vec<(String, String)> {
    vec![("tea".to_string(), name.to_string())]
}

#[test]
fn the_message_says_the_name_and_that_the_time_is_up() {
    assert_eq!(words_for("Tea"), "Tea: time is up");
    assert_eq!(words_for(""), "Time is up");
    assert_eq!(words_for("   "), "Time is up");
}

#[test]
fn the_body_of_the_message_says_how_to_stop_the_ringing() {
    assert_eq!(
        TO_STOP,
        "To stop it, tap the timer on your phone or tablet."
    );
}

#[tokio::test(start_paused = true)]
async fn the_message_of_a_timer_that_is_up_carries_the_way_to_stop_it() {
    let (alarm, _sound, tell) = alarm();
    alarm.up(&named("Tea"));
    wait(Duration::from_millis(1)).await;
    assert_eq!(*tell.said.lock().expect("lock"), ["Tea: time is up"]);
    assert_eq!(*tell.bodies.lock().expect("lock"), [TO_STOP]);
}

#[tokio::test(start_paused = true)]
async fn a_timer_that_is_up_is_told_once_and_rings_ten_times_three_seconds_apart() {
    assert_eq!(TONES, 10);
    assert_eq!(EVERY, Duration::from_secs(3));
    let (alarm, sound, tell) = alarm();
    alarm.up(&named("Tea"));
    wait(Duration::from_millis(1)).await;
    assert_eq!(*tell.said.lock().expect("lock"), ["Tea: time is up"]);
    assert_eq!(plays(&sound), 1, "the first tone at once");

    wait(Duration::from_secs(3)).await;
    assert_eq!(plays(&sound), 2);
    wait(Duration::from_secs(60)).await;
    assert_eq!(plays(&sound), 10, "at most 30 seconds of tones");
    assert_eq!(
        *tell.said.lock().expect("lock"),
        ["Tea: time is up"],
        "told once"
    );
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_ringing_at_once() {
    let (alarm, sound, _tell) = alarm();
    alarm.up(&named("Tea"));
    wait(Duration::from_secs(4)).await;
    assert_eq!(plays(&sound), 2);
    alarm.silence();
    wait(Duration::from_secs(60)).await;
    assert_eq!(plays(&sound), 2, "no tone after the stop");
    assert!(*sound.stops.lock().expect("lock") >= 1);
}

#[tokio::test(start_paused = true)]
async fn a_second_timer_that_goes_up_is_told_but_does_not_start_a_second_ringing() {
    let (alarm, sound, tell) = alarm();
    alarm.up(&named("Tea"));
    wait(Duration::from_secs(1)).await;
    alarm.up(&[("eggs".to_string(), String::new())]);
    wait(Duration::from_secs(3)).await;
    assert_eq!(plays(&sound), 2, "one ringing: a tone at 0 s and at 3 s");
    assert_eq!(
        *tell.said.lock().expect("lock"),
        ["Tea: time is up", "Time is up"]
    );
}

#[tokio::test(start_paused = true)]
async fn the_ringing_can_start_again_after_it_ended() {
    let (alarm, sound, _tell) = alarm();
    alarm.up(&named("Tea"));
    wait(Duration::from_secs(60)).await;
    assert_eq!(plays(&sound), 10);
    alarm.up(&named("Tea"));
    wait(Duration::from_millis(1)).await;
    assert_eq!(plays(&sound), 11);
}

#[test]
fn the_sound_is_a_wave_of_under_two_seconds_of_16_bit_mono_at_44_1_khz() {
    let bytes = TIMER_SOUND;
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(&bytes[12..16], b"fmt ");
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1, "PCM");
    assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 1, "mono");
    assert_eq!(
        u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
        44_100
    );
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16);
    let data = bytes
        .windows(4)
        .position(|window| window == b"data")
        .expect("a data chunk");
    let size = u32::from_le_bytes([
        bytes[data + 4],
        bytes[data + 5],
        bytes[data + 6],
        bytes[data + 7],
    ]) as f64;
    let seconds = size / 2.0 / 44_100.0;
    assert!(seconds < 2.0 && seconds > 0.5, "{seconds} s");
}

#[cfg(unix)]
fn executable(dir: &std::path::Path, name: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, b"#!/bin/sh\n").expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
}

#[cfg(unix)]
#[test]
fn the_first_player_found_on_the_path_is_the_one_used() {
    let dir = tempfile::tempdir().expect("temp dir");
    executable(dir.path(), "aplay");
    executable(dir.path(), "paplay");
    let path = std::env::join_paths([dir.path()]).expect("path");
    let found = find_player(OsStr::new(&path), &["pw-play", "paplay", "aplay"]).expect("a player");
    assert_eq!(found.0, "paplay");
    assert_eq!(found.1, dir.path().join("paplay"));
    assert!(find_player(OsStr::new(&path), &["pw-play"]).is_none());
}

#[cfg(unix)]
#[test]
fn a_file_that_is_not_run_is_not_a_player() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pw-play");
    std::fs::write(&path, b"").expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("mode");
    let joined = std::env::join_paths([dir.path()]).expect("path");
    assert!(find_player(OsStr::new(&joined), &["pw-play"]).is_none());
}

#[cfg(unix)]
#[test]
fn the_sound_file_is_written_owner_only_and_holds_the_sound() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("temp dir");
    let written =
        write_owner_only(dir.path(), "deck-timer-test.wav", TIMER_SOUND).expect("written");
    let mode = std::fs::metadata(&written)
        .expect("metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(std::fs::read(&written).expect("read"), TIMER_SOUND);
    assert!(
        write_owner_only(dir.path(), "deck-timer-test.wav", TIMER_SOUND).is_err(),
        "an existing file is never written over"
    );
}

/// A player that writes its argument to `started` and its own pid to `pid` in `dir`, then sleeps.
#[cfg(unix)]
fn fake_player_in(dir: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let script = format!(
        "#!/bin/sh\necho \"$1\" > '{d}/started'\necho $$ > '{d}/pid'\nexec sleep 30\n",
        d = dir.display()
    );
    let path = dir.join("pw-play");
    std::fs::write(&path, script).expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
}

#[cfg(unix)]
fn wait_for(path: &std::path::Path) -> bool {
    for _ in 0..500 {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[cfg(unix)]
#[test]
fn a_fake_player_is_started_with_the_sound_file_and_ended_when_the_tones_stop() {
    use super::ProcessSound;
    use std::os::unix::fs::PermissionsExt;
    let players = tempfile::tempdir().expect("players");
    let temp = tempfile::tempdir().expect("temp");
    fake_player_in(players.path());
    let sound = ProcessSound::with_dirs(
        players.path().as_os_str().to_owned(),
        temp.path().to_path_buf(),
    );

    sound.play();
    assert!(
        wait_for(&players.path().join("started")),
        "the player started"
    );
    let file = std::fs::read_dir(temp.path())
        .expect("list")
        .map(|entry| entry.expect("entry").path())
        .next()
        .expect("the sound file is there");
    let said = std::fs::read_to_string(players.path().join("started")).expect("read");
    assert_eq!(
        said.trim_end(),
        file.display().to_string(),
        "the player got the file"
    );
    assert_eq!(
        std::fs::metadata(&file).expect("meta").permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(std::fs::read(&file).expect("read"), TIMER_SOUND);

    let pid: u32 = std::fs::read_to_string(players.path().join("pid"))
        .expect("pid")
        .trim()
        .parse()
        .expect("a pid");
    let alive = |pid: u32| std::path::Path::new(&format!("/proc/{pid}")).exists();
    assert!(alive(pid), "the player runs");

    sound.stop();
    assert!(!alive(pid), "the player is ended at the stop");
    assert!(!file.exists(), "the sound file is removed");
}

#[cfg(unix)]
#[test]
fn with_no_player_on_the_path_nothing_is_written_and_nothing_fails() {
    use super::ProcessSound;
    let empty = tempfile::tempdir().expect("empty");
    let temp = tempfile::tempdir().expect("temp");
    let sound = ProcessSound::with_dirs(
        empty.path().as_os_str().to_owned(),
        temp.path().to_path_buf(),
    );
    sound.play();
    sound.stop();
    assert_eq!(std::fs::read_dir(temp.path()).expect("list").count(), 0);
}
