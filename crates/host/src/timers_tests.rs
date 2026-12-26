//! The state of the timer tiles, with made-up clocks: a timer runs from its
//! length, is up when the time is over, stops, and goes with its tile.

use std::time::Duration;

use super::{MAX_LENGTH, MAX_NAME_CHARS, MIN_LENGTH, Phase, Timers, clean_name};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn a_timer_runs_from_its_length_and_is_up_when_the_time_is_over() {
    let start = Duration::from_secs(1000);
    let mut timers = Timers::default();
    timers
        .set("tea", "Tea", secs(180), start)
        .expect("three minutes");

    let running = &timers.views(start + secs(2))[0];
    assert_eq!(running.phase, Phase::Running);
    assert_eq!(running.left, secs(178));
    assert_eq!(running.length, secs(180));
    assert!(timers.expire(start + secs(179)).is_empty());

    let went_up = timers.expire(start + secs(180));
    assert_eq!(went_up, ["tea".to_string()]);
    let up = &timers.views(start + secs(181))[0];
    assert_eq!(up.phase, Phase::Up);
    assert_eq!(up.left, Duration::ZERO);
    assert!(timers.any_up());
    assert!(
        timers.expire(start + secs(400)).is_empty(),
        "it goes up once"
    );
}

#[test]
fn lengths_from_one_second_to_a_day_only() {
    let start = Duration::from_secs(1000);
    let mut timers = Timers::default();
    assert_eq!(MIN_LENGTH, secs(1));
    assert_eq!(MAX_LENGTH, secs(24 * 60 * 60));
    assert!(timers.set("tea", "", Duration::ZERO, start).is_err());
    assert!(
        timers
            .set("tea", "", secs(0) + Duration::from_millis(999), start)
            .is_err()
    );
    assert!(
        timers
            .set("tea", "", secs(24 * 60 * 60 + 1), start)
            .is_err()
    );
    assert!(timers.set("tea", "", secs(1), start).is_ok());
    assert!(timers.set("tea", "", secs(24 * 60 * 60), start).is_ok());
}

#[test]
fn a_name_loses_control_characters_and_stays_at_forty_characters() {
    assert_eq!(clean_name("  Tea\n\tpot "), "Teapot");
    assert_eq!(clean_name("Tea\u{7}\u{0}x"), "Teax");
    let long: String = "é".repeat(MAX_NAME_CHARS + 10);
    assert_eq!(clean_name(&long).chars().count(), MAX_NAME_CHARS);
    assert_eq!(clean_name(""), "");
}

#[test]
fn a_name_is_kept_as_it_was_cleaned_when_the_timer_starts() {
    let start = Duration::from_secs(1000);
    let mut timers = Timers::default();
    timers
        .set("tea", "Tea\u{1b}[2J", secs(60), start)
        .expect("valid");
    assert_eq!(timers.views(start)[0].name, "Tea[2J");
}

#[test]
fn a_new_start_replaces_a_running_timer_and_starts_again() {
    let start = Duration::from_secs(1000);
    let mut timers = Timers::default();
    timers.set("tea", "Tea", secs(60), start).expect("valid");
    timers
        .set("tea", "Tea", secs(600), start + secs(50))
        .expect("valid");
    let view = &timers.views(start + secs(51))[0];
    assert_eq!(view.phase, Phase::Running);
    assert_eq!(view.length, secs(600));
    assert_eq!(view.left, secs(599));
}

#[test]
fn stop_ends_a_running_or_up_timer_and_keeps_its_words_for_the_next_start() {
    let start = Duration::from_secs(1000);
    let mut timers = Timers::default();
    timers.set("tea", "Tea", secs(60), start).expect("valid");
    assert!(timers.stop("tea"));
    let resting = &timers.views(start + secs(1))[0];
    assert_eq!(resting.phase, Phase::Resting);
    assert_eq!(resting.name, "Tea");
    assert_eq!(resting.length, secs(60));
    assert!(!timers.any_up());

    timers.set("tea", "Tea", secs(5), start).expect("valid");
    timers.expire(start + secs(5));
    assert!(timers.any_up());
    assert!(timers.stop("tea"));
    assert!(!timers.any_up(), "stop ends the ringing too");
    assert!(!timers.stop("nothing-here"));
}

#[test]
fn a_removed_tile_takes_its_timer_with_it() {
    let start = Duration::from_secs(1000);
    let mut timers = Timers::default();
    timers.set("tea", "Tea", secs(60), start).expect("valid");
    timers.set("eggs", "", secs(60), start).expect("valid");
    assert!(timers.keep_only(|id| id == "eggs"));
    let ids: Vec<String> = timers.views(start).into_iter().map(|v| v.id).collect();
    assert_eq!(ids, ["eggs"]);
    assert!(!timers.keep_only(|id| id == "eggs"), "nothing changed");
}

#[test]
fn the_next_end_is_the_soonest_running_timer() {
    let start = Duration::from_secs(1000);
    let mut timers = Timers::default();
    assert_eq!(timers.next_end(), None);
    timers.set("long", "", secs(600), start).expect("valid");
    timers.set("short", "", secs(60), start).expect("valid");
    assert_eq!(timers.next_end(), Some(start + secs(60)));
}

#[test]
fn a_name_is_never_shown_in_the_debug_text_of_a_timer() {
    let start = Duration::from_secs(1000);
    let mut timers = Timers::default();
    timers
        .set("tea", "Secret tea", secs(60), start)
        .expect("valid");
    let text = format!("{timers:?}");
    assert!(!text.contains("Secret"), "{text}");
}
