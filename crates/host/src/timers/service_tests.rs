//! The clock of the timers, with a paused tokio clock: a timer ends at its time
//! whether or not anybody watches, the alarm is told once, the watchers hear of a
//! change and not of each second, and a tile that is gone takes its timer along.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{Alarm, Phase, TimerError, TimerService};
use crate::macros::{MacroRegistry, MacroService, MacroSettings};
use crate::timers::clock::TestClock;

const TEXT: &str = "[[macros]]\nid = \"tea\"\nlabel = \"Tea\"\nkind = \"timer\"\n\n\
[[macros]]\nid = \"eggs\"\nlabel = \"Eggs\"\nkind = \"timer\"\n\n\
[[macros]]\nid = \"lock\"\nlabel = \"Lock\"\nkind = \"lock\"\n";

#[derive(Default)]
struct Recorder {
    ups: Mutex<Vec<Vec<(String, String)>>>,
    silences: Mutex<u32>,
}

impl Alarm for Recorder {
    fn up(&self, timers: &[(String, String)]) {
        self.ups.lock().expect("lock").push(timers.to_vec());
    }
    fn silence(&self) {
        *self.silences.lock().expect("lock") += 1;
    }
}

fn setup() -> (TimerService, MacroService, Arc<Recorder>) {
    let (timers, macros, recorder, _clock) = setup_with_clock();
    (timers, macros, recorder)
}

fn setup_with_clock() -> (TimerService, MacroService, Arc<Recorder>, Arc<TestClock>) {
    let macros = MacroService::new(
        MacroRegistry::from_toml(TEXT).expect("valid macros"),
        MacroSettings::default(),
    );
    let recorder = Arc::new(Recorder::default());
    let clock = TestClock::new();
    let timers = TimerService::with_clock(macros.clone(), recorder.clone(), clock.clone());
    (timers, macros, recorder, clock)
}

/// Lets the clock task run until it waits again.
async fn settle() {
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
}

async fn wait(duration: Duration) {
    tokio::time::sleep(duration).await;
    settle().await;
}

#[tokio::test(start_paused = true)]
async fn a_timer_is_up_at_its_end_and_the_alarm_is_told_once_with_its_name() {
    let (timers, _macros, recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(2))
        .expect("valid");
    wait(Duration::from_secs(1)).await;
    assert!(recorder.ups.lock().expect("lock").is_empty(), "not yet");
    wait(Duration::from_secs(2)).await;
    let ups = recorder.ups.lock().expect("lock").clone();
    assert_eq!(ups, vec![vec![("tea".to_string(), "Tea".to_string())]]);
    assert_eq!(timers.views()[0].phase, Phase::Up);
    wait(Duration::from_secs(60)).await;
    assert_eq!(recorder.ups.lock().expect("lock").len(), 1, "told once");
}

#[tokio::test(start_paused = true)]
async fn watchers_hear_of_a_change_and_not_of_each_second() {
    let (timers, _macros, _recorder) = setup();
    let mut changes = timers.subscribe();
    timers
        .set("tea", "Tea", Duration::from_secs(10))
        .expect("valid");
    assert!(changes.has_changed().expect("open"));
    changes.borrow_and_update();

    wait(Duration::from_secs(5)).await;
    assert!(
        !changes.has_changed().expect("open"),
        "no change while it runs"
    );

    wait(Duration::from_secs(5)).await;
    assert!(changes.has_changed().expect("open"), "the end is a change");
}

#[tokio::test(start_paused = true)]
async fn a_stopped_timer_rests_and_the_alarm_is_silenced() {
    let (timers, _macros, recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(5))
        .expect("valid");
    timers.stop("tea").expect("a timer tile");
    wait(Duration::from_secs(10)).await;
    assert_eq!(timers.views()[0].phase, Phase::Resting);
    assert!(recorder.ups.lock().expect("lock").is_empty());
    assert_eq!(*recorder.silences.lock().expect("lock"), 1);
}

#[tokio::test(start_paused = true)]
async fn a_tile_that_is_gone_takes_its_timer_along() {
    let (timers, macros, recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(30))
        .expect("valid");
    macros.replace_registry(
        MacroRegistry::from_toml("[[macros]]\nid = \"lock\"\nlabel = \"Lock\"\nkind = \"lock\"\n")
            .expect("valid macros"),
    );
    wait(Duration::from_secs(1)).await;
    assert!(timers.views().is_empty());
    wait(Duration::from_secs(60)).await;
    assert!(
        recorder.ups.lock().expect("lock").is_empty(),
        "it never goes up"
    );
}

#[tokio::test(start_paused = true)]
async fn only_timer_tiles_are_set_or_stopped() {
    let (timers, _macros, _recorder) = setup();
    assert_eq!(
        timers.set("lock", "", Duration::from_secs(5)),
        Err(TimerError::NotATimer)
    );
    assert_eq!(timers.stop("lock"), Err(TimerError::NotATimer));
    assert_eq!(
        timers.set("nothing", "", Duration::from_secs(5)),
        Err(TimerError::NotFound)
    );
    assert_eq!(timers.stop("nothing"), Err(TimerError::NotFound));
    assert_eq!(
        timers.set("tea", "", Duration::ZERO),
        Err(TimerError::Length)
    );
}

#[tokio::test(start_paused = true)]
async fn the_time_left_is_counted_from_the_moment_it_is_read() {
    let (timers, _macros, _recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(60))
        .expect("valid");
    wait(Duration::from_secs(20)).await;
    assert_eq!(timers.views()[0].left, Duration::from_secs(40));
}

#[tokio::test(start_paused = true)]
async fn a_timer_can_start_again_after_it_rang() {
    let (timers, _macros, recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(1))
        .expect("valid");
    wait(Duration::from_secs(2)).await;
    timers
        .set("tea", "Tea", Duration::from_secs(3))
        .expect("valid");
    wait(Duration::from_secs(4)).await;
    assert_eq!(recorder.ups.lock().expect("lock").len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_resting_timer_of_a_tile_that_is_gone_is_not_listed() {
    let (timers, macros, _recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(5))
        .expect("valid");
    timers.stop("tea").expect("a timer tile");
    macros.replace_registry(MacroRegistry::empty());
    settle().await;
    assert!(timers.views().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_ringing_timer_whose_tile_goes_stops_the_ringing() {
    let (timers, macros, recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(1))
        .expect("valid");
    wait(Duration::from_secs(2)).await;
    assert_eq!(recorder.ups.lock().expect("lock").len(), 1);
    assert_eq!(*recorder.silences.lock().expect("lock"), 0);
    macros.replace_registry(MacroRegistry::empty());
    wait(Duration::from_secs(1)).await;
    assert_eq!(*recorder.silences.lock().expect("lock"), 1);
}

#[tokio::test(start_paused = true)]
async fn the_running_timers_are_named_with_the_time_left() {
    let (timers, _macros, _recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(180))
        .expect("valid");
    timers.stop("tea").expect("a timer tile");
    timers
        .set("tea", "Tea", Duration::from_secs(180))
        .expect("valid");
    wait(Duration::from_secs(60)).await;
    assert_eq!(
        timers.running(),
        vec![("Tea".to_string(), Duration::from_secs(120))]
    );
    timers.stop("tea").expect("a timer tile");
    assert!(timers.running().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_new_start_ends_the_ringing_of_the_timer_that_was_up() {
    let (timers, _macros, recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(1))
        .expect("valid");
    wait(Duration::from_secs(2)).await;
    assert_eq!(*recorder.silences.lock().expect("lock"), 0);
    timers
        .set("tea", "Tea", Duration::from_secs(60))
        .expect("valid");
    assert_eq!(
        *recorder.silences.lock().expect("lock"),
        1,
        "the ringing ends"
    );
}

#[tokio::test(start_paused = true)]
async fn a_new_start_keeps_the_ringing_while_another_timer_is_up() {
    let (timers, _macros, recorder) = setup();
    timers
        .set("tea", "Tea", Duration::from_secs(1))
        .expect("valid");
    timers
        .set("eggs", "", Duration::from_secs(1))
        .expect("valid");
    wait(Duration::from_secs(2)).await;
    timers
        .set("tea", "Tea", Duration::from_secs(60))
        .expect("valid");
    assert_eq!(
        *recorder.silences.lock().expect("lock"),
        0,
        "eggs still rings"
    );
}

#[tokio::test(start_paused = true)]
async fn a_timer_that_is_over_when_the_pc_wakes_goes_up_within_five_seconds() {
    let (timers, _macros, recorder, clock) = setup_with_clock();
    timers
        .set("tea", "Tea", Duration::from_secs(60))
        .expect("valid");
    // The PC slept for 100 s: the clock went on, the waiting did not.
    clock.jump(Duration::from_secs(100));
    wait(Duration::from_secs(5)).await;
    assert_eq!(recorder.ups.lock().expect("lock").len(), 1);
    assert_eq!(timers.views()[0].phase, Phase::Up);
}

#[tokio::test(start_paused = true)]
async fn a_jump_of_the_clock_sends_the_list_again_with_the_time_left_right() {
    let (timers, _macros, _recorder, clock) = setup_with_clock();
    let mut changes = timers.subscribe();
    timers
        .set("tea", "Tea", Duration::from_secs(600))
        .expect("valid");
    changes.borrow_and_update();
    clock.jump(Duration::from_secs(100));
    wait(Duration::from_secs(5)).await;
    assert!(
        changes.has_changed().expect("open"),
        "the list is sent again"
    );
    assert_eq!(timers.views()[0].left, Duration::from_secs(495));
}

#[tokio::test(start_paused = true)]
async fn a_small_difference_between_the_clocks_is_no_jump() {
    let (timers, _macros, _recorder, clock) = setup_with_clock();
    timers
        .set("tea", "Tea", Duration::from_secs(600))
        .expect("valid");
    let mut changes = timers.subscribe();
    changes.borrow_and_update();
    clock.jump(Duration::from_secs(1));
    wait(Duration::from_secs(5)).await;
    assert!(
        !changes.has_changed().expect("open"),
        "under two seconds is nothing"
    );
}
