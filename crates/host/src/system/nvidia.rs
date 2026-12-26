//! NVIDIA graphics card: whether it sleeps, and how often its `nvidia-smi` is asked.
//!
//! Asking the driver wakes a sleeping card, and a card that is asked every second
//! never falls asleep. So the card is looked at through sysfs first (reading the
//! power files does not wake it), and the questions are spaced so that an idle
//! card can go to sleep.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use super::linux::{NvidiaGpuInfo, read_trimmed};

const NVIDIA_VENDOR: &str = "0x10de";
const DISPLAY_CLASS_PREFIX: &str = "0x03";
/// Shortest time between two questions to the driver.
const ASK_EVERY: Duration = Duration::from_secs(2);
/// Wait after a question that failed (tool missing, timeout, bad output).
const FAILED_WAIT: Duration = Duration::from_secs(60);
/// Answers in a row with no load before the card is left alone.
const IDLE_ANSWERS: u32 = 10;
/// How long the card is left alone: it needs about 20 s without a question to sleep.
const LET_SLEEP: Duration = Duration::from_secs(45);
/// After a card stayed awake through `LET_SLEEP`, no more waits for this long.
const TRY_AGAIN: Duration = Duration::from_secs(300);

/// Power state of the NVIDIA display card, read through sysfs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardSleep {
    /// No NVIDIA display card found, or its power management is not automatic.
    #[default]
    Unmanaged,
    Awake,
    Asleep,
}

/// What to do for one sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// Ask `nvidia-smi` now and report the answer with `answered`.
    Ask,
    /// Do not ask: use the last reading (none if there is none).
    Keep,
    /// The card sleeps: do not ask; the snapshot shows it idle.
    Asleep,
}

/// Read the power state of the NVIDIA display card below `pci_root`
/// (normally `/sys/bus/pci/devices`). Only sysfs files are read.
pub fn card_sleep(pci_root: &Path) -> CardSleep {
    let Ok(entries) = fs::read_dir(pci_root) else {
        return CardSleep::Unmanaged;
    };
    let mut cards = 0usize;
    let mut all_asleep = true;
    for entry in entries.flatten() {
        let device = entry.path();
        if read_trimmed(&device.join("vendor")).as_deref() != Some(NVIDIA_VENDOR) {
            continue;
        }
        let is_display = read_trimmed(&device.join("class"))
            .is_some_and(|class| class.starts_with(DISPLAY_CLASS_PREFIX));
        if !is_display {
            continue;
        }
        cards += 1;
        if read_trimmed(&device.join("power/control")).as_deref() != Some("auto") {
            return CardSleep::Unmanaged;
        }
        match read_trimmed(&device.join("power/runtime_status")).as_deref() {
            Some("suspended" | "suspending") => {}
            Some("active" | "resuming") => all_asleep = false,
            _ => return CardSleep::Unmanaged,
        }
    }
    match (cards, all_asleep) {
        (0, _) => CardSleep::Unmanaged,
        (_, true) => CardSleep::Asleep,
        (_, false) => CardSleep::Awake,
    }
}

/// Decides when `nvidia-smi` is asked. It has no clock and no process of its own:
/// the caller passes the time and the card state, and reports each answer.
#[derive(Debug, Default)]
pub struct NvidiaTurns {
    /// When the last question was asked.
    asked_at: Option<Instant>,
    /// No question before this time, after a question that failed.
    failed_until: Option<Instant>,
    /// Answers in a row with no load, while the card is awake.
    idle_answers: u32,
    /// No question before this time, so that the card can fall asleep.
    let_sleep_until: Option<Instant>,
    /// Waiting for the card to sleep is not tried again before this time.
    try_again_at: Option<Instant>,
    /// Card state seen at the last `next`.
    last_sleep: CardSleep,
}

impl NvidiaTurns {
    pub fn next(&mut self, now: Instant, sleep: CardSleep) -> Turn {
        self.last_sleep = sleep;
        if sleep == CardSleep::Asleep {
            self.idle_answers = 0;
            self.let_sleep_until = None;
            return Turn::Asleep;
        }
        if let Some(until) = self.let_sleep_until {
            if sleep == CardSleep::Awake && now < until {
                return Turn::Keep;
            }
            self.let_sleep_until = None;
            if sleep == CardSleep::Awake {
                // The wait is over and the card is still awake: something else keeps it up.
                self.try_again_at = Some(now + TRY_AGAIN);
            }
        }
        if let Some(until) = self.failed_until {
            if now < until {
                return Turn::Keep;
            }
            self.failed_until = None;
        }
        if let Some(asked) = self.asked_at
            && now.saturating_duration_since(asked) < ASK_EVERY
        {
            return Turn::Keep;
        }
        self.asked_at = Some(now);
        Turn::Ask
    }

    pub fn answered(&mut self, now: Instant, reading: Option<&NvidiaGpuInfo>) {
        let Some(reading) = reading else {
            self.failed_until = Some(now + FAILED_WAIT);
            self.idle_answers = 0;
            return;
        };
        let idle = reading.utilization_percent.is_none_or(|load| load <= 0.0);
        if !idle {
            self.idle_answers = 0;
            return;
        }
        self.idle_answers = self.idle_answers.saturating_add(1);
        let trying_again = self.try_again_at.is_some_and(|until| now < until);
        if self.idle_answers >= IDLE_ANSWERS
            && self.last_sleep == CardSleep::Awake
            && !trying_again
            && self.let_sleep_until.is_none()
        {
            self.let_sleep_until = Some(now + LET_SLEEP);
            self.idle_answers = 0;
        }
    }

    /// The source was idle and is sampled again: forget the idle count and an
    /// unfinished wait. The try-again and failed waits stay.
    pub fn resume(&mut self) {
        self.idle_answers = 0;
        self.let_sleep_until = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle_reading() -> NvidiaGpuInfo {
        NvidiaGpuInfo {
            temp_c: Some(40.0),
            utilization_percent: Some(0.0),
            memory_used_bytes: None,
            memory_total_bytes: None,
            power_watts: None,
        }
    }

    fn busy_reading() -> NvidiaGpuInfo {
        NvidiaGpuInfo {
            temp_c: Some(55.0),
            utilization_percent: Some(60.0),
            memory_used_bytes: Some(1024),
            memory_total_bytes: Some(4096),
            power_watts: None,
        }
    }

    /// One question that must be asked at `now`, answered with `reading`.
    fn ask_and_answer(turns: &mut NvidiaTurns, now: Instant, reading: &NvidiaGpuInfo) {
        assert_eq!(turns.next(now, CardSleep::Awake), Turn::Ask, "at {now:?}");
        turns.answered(now, Some(reading));
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(path, text).expect("write file");
    }

    fn add_device(root: &Path, name: &str, vendor: &str, class: &str, control: &str, status: &str) {
        let device = root.join(name);
        write(&device.join("vendor"), &format!("{vendor}\n"));
        write(&device.join("class"), &format!("{class}\n"));
        write(&device.join("power/control"), &format!("{control}\n"));
        write(&device.join("power/runtime_status"), &format!("{status}\n"));
    }

    #[test]
    fn a_machine_without_an_nvidia_card_is_unmanaged() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(
            card_sleep(&dir.path().join("missing")),
            CardSleep::Unmanaged
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Unmanaged);

        add_device(
            dir.path(),
            "0000:00:02.0",
            "0x1002",
            "0x030000",
            "auto",
            "active",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Unmanaged);
    }

    #[test]
    fn an_nvidia_audio_function_is_not_a_display_card() {
        let dir = tempfile::tempdir().expect("temp dir");
        add_device(
            dir.path(),
            "0000:01:00.1",
            "0x10de",
            "0x040300",
            "auto",
            "suspended",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Unmanaged);
    }

    #[test]
    fn a_suspended_card_is_seen_as_asleep() {
        let dir = tempfile::tempdir().expect("temp dir");
        add_device(
            dir.path(),
            "0000:01:00.0",
            "0x10de",
            "0x030000",
            "auto",
            "suspended",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Asleep);

        write(
            &dir.path().join("0000:01:00.0/power/runtime_status"),
            "suspending\n",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Asleep);
    }

    #[test]
    fn an_active_or_resuming_card_is_seen_as_awake() {
        let dir = tempfile::tempdir().expect("temp dir");
        add_device(
            dir.path(),
            "0000:01:00.0",
            "0x10de",
            "0x030200",
            "auto",
            "active",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Awake);

        write(
            &dir.path().join("0000:01:00.0/power/runtime_status"),
            "resuming\n",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Awake);
    }

    #[test]
    fn two_nvidia_cards_count_as_asleep_only_when_both_sleep() {
        let dir = tempfile::tempdir().expect("temp dir");
        add_device(
            dir.path(),
            "0000:01:00.0",
            "0x10de",
            "0x030000",
            "auto",
            "suspended",
        );
        add_device(
            dir.path(),
            "0000:02:00.0",
            "0x10de",
            "0x030000",
            "auto",
            "active",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Awake);
    }

    #[test]
    fn a_card_with_power_control_left_on_is_unmanaged() {
        let dir = tempfile::tempdir().expect("temp dir");
        add_device(
            dir.path(),
            "0000:01:00.0",
            "0x10de",
            "0x030000",
            "on",
            "active",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Unmanaged);
    }

    #[test]
    fn an_unknown_runtime_status_is_unmanaged() {
        let dir = tempfile::tempdir().expect("temp dir");
        add_device(
            dir.path(),
            "0000:01:00.0",
            "0x10de",
            "0x030000",
            "auto",
            "unsupported",
        );
        assert_eq!(card_sleep(dir.path()), CardSleep::Unmanaged);
    }

    #[test]
    fn a_sleeping_card_is_never_asked() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        for step in 0..60 {
            let now = t0 + Duration::from_secs(step);
            assert_eq!(turns.next(now, CardSleep::Asleep), Turn::Asleep);
        }
    }

    #[test]
    fn an_awake_card_is_asked_at_most_every_two_seconds() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        assert_eq!(turns.next(t0, CardSleep::Awake), Turn::Ask);
        turns.answered(t0, Some(&busy_reading()));
        assert_eq!(
            turns.next(t0 + Duration::from_secs(1), CardSleep::Awake),
            Turn::Keep
        );
        assert_eq!(
            turns.next(t0 + Duration::from_secs(2), CardSleep::Awake),
            Turn::Ask
        );
    }

    #[test]
    fn a_missing_tool_is_asked_again_only_after_a_minute() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        assert_eq!(turns.next(t0, CardSleep::Unmanaged), Turn::Ask);
        turns.answered(t0, None);
        assert_eq!(
            turns.next(t0 + Duration::from_secs(1), CardSleep::Unmanaged),
            Turn::Keep
        );
        assert_eq!(
            turns.next(t0 + Duration::from_secs(59), CardSleep::Awake),
            Turn::Keep
        );
        assert_eq!(
            turns.next(t0 + Duration::from_secs(60), CardSleep::Awake),
            Turn::Ask
        );
    }

    #[test]
    fn an_idle_awake_card_is_left_alone_for_45_seconds_after_ten_idle_answers() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        for step in 0..10 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(2 * step),
                &idle_reading(),
            );
        }
        let window_start = t0 + Duration::from_secs(18);
        assert_eq!(
            turns.next(window_start + Duration::from_secs(20), CardSleep::Awake),
            Turn::Keep
        );
        assert_eq!(
            turns.next(window_start + Duration::from_secs(44), CardSleep::Awake),
            Turn::Keep
        );
        assert_eq!(
            turns.next(window_start + Duration::from_secs(45), CardSleep::Awake),
            Turn::Ask
        );
    }

    #[test]
    fn a_busy_card_starts_the_idle_count_again() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        for step in 0..9 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(2 * step),
                &idle_reading(),
            );
        }
        ask_and_answer(&mut turns, t0 + Duration::from_secs(18), &busy_reading());
        for step in 0..9 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(20 + 2 * step),
                &idle_reading(),
            );
        }
    }

    #[test]
    fn an_unmanaged_card_is_never_left_alone() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        for step in 0..12 {
            let now = t0 + Duration::from_secs(2 * step);
            assert_eq!(turns.next(now, CardSleep::Unmanaged), Turn::Ask);
            turns.answered(now, Some(&idle_reading()));
        }
    }

    #[test]
    fn a_card_that_stays_awake_after_the_wait_is_asked_again_and_not_left_alone_for_five_minutes() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        for step in 0..10 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(2 * step),
                &idle_reading(),
            );
        }
        let after_wait = t0 + Duration::from_secs(18 + 45);
        assert_eq!(turns.next(after_wait, CardSleep::Awake), Turn::Ask);
        turns.answered(after_wait, Some(&idle_reading()));
        for step in 1..=12 {
            ask_and_answer(
                &mut turns,
                after_wait + Duration::from_secs(2 * step),
                &idle_reading(),
            );
        }
        // Once TRY_AGAIN has passed, the idle answers count again and the wait comes back.
        let much_later = after_wait + Duration::from_secs(301);
        assert_eq!(turns.next(much_later, CardSleep::Awake), Turn::Ask);
        turns.answered(much_later, Some(&idle_reading()));
        assert_eq!(
            turns.next(much_later + Duration::from_secs(2), CardSleep::Awake),
            Turn::Keep
        );
    }

    #[test]
    fn a_card_that_falls_asleep_during_the_wait_is_never_asked_again_while_asleep() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        for step in 0..10 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(2 * step),
                &idle_reading(),
            );
        }
        assert_eq!(
            turns.next(t0 + Duration::from_secs(30), CardSleep::Asleep),
            Turn::Asleep
        );
        assert_eq!(
            turns.next(t0 + Duration::from_secs(90), CardSleep::Asleep),
            Turn::Asleep
        );
    }

    #[test]
    fn a_card_that_wakes_up_starts_its_idle_count_again() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        for step in 0..9 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(2 * step),
                &idle_reading(),
            );
        }
        assert_eq!(
            turns.next(t0 + Duration::from_secs(18), CardSleep::Asleep),
            Turn::Asleep
        );
        for step in 0..9 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(20 + 2 * step),
                &idle_reading(),
            );
        }
    }

    #[test]
    fn a_pause_forgets_the_idle_count_and_an_unfinished_wait() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        for step in 0..10 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(2 * step),
                &idle_reading(),
            );
        }
        turns.resume();
        assert_eq!(
            turns.next(t0 + Duration::from_secs(20), CardSleep::Awake),
            Turn::Ask
        );

        let mut turns = NvidiaTurns::default();
        for step in 0..9 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(2 * step),
                &idle_reading(),
            );
        }
        turns.resume();
        for step in 0..9 {
            ask_and_answer(
                &mut turns,
                t0 + Duration::from_secs(20 + 2 * step),
                &idle_reading(),
            );
        }
    }

    #[test]
    fn a_pause_keeps_the_failed_wait() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        assert_eq!(turns.next(t0, CardSleep::Awake), Turn::Ask);
        turns.answered(t0, None);
        turns.resume();
        assert_eq!(
            turns.next(t0 + Duration::from_secs(1), CardSleep::Awake),
            Turn::Keep
        );
    }

    #[test]
    fn a_clock_that_runs_backwards_never_panics() {
        let mut turns = NvidiaTurns::default();
        let t0 = Instant::now();
        let later = t0 + Duration::from_secs(5);
        assert_eq!(turns.next(later, CardSleep::Awake), Turn::Ask);
        turns.answered(later, None);
        assert_eq!(turns.next(t0, CardSleep::Awake), Turn::Keep);
    }
}
