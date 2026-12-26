//! What an alert from a script may hold: cleaned like a timer's name, at most 120
//! characters; at most 20 taken in a minute, and the minute counts from the first.

use super::{MAX_PER_MINUTE, MAX_WORDS_CHARS, Pace, clean_words};

#[test]
fn the_words_lose_control_characters_and_the_ends() {
    assert_eq!(clean_words("  Backup\tis\ndone  "), "Backupisdone");
    assert_eq!(clean_words("  Backup is done  "), "Backup is done");
    assert_eq!(clean_words(" \u{7} \n "), "");
}

#[test]
fn the_words_are_at_most_120_characters() {
    let long = "é".repeat(200);
    let kept = clean_words(&long);
    assert_eq!(kept.chars().count(), MAX_WORDS_CHARS);
    assert_eq!(MAX_WORDS_CHARS, 120);
}

#[test]
fn twenty_alerts_a_minute_and_then_a_wait() {
    let mut pace = Pace::default();
    for i in 0..MAX_PER_MINUTE as u64 {
        assert!(pace.take(1_000 + i), "alert {i} is taken");
    }
    assert!(
        !pace.take(1_100),
        "the twenty-first in the minute is not taken"
    );
    assert!(
        pace.take(61_000),
        "the minute counts from the first one taken"
    );
}

#[test]
fn an_alert_taken_long_ago_no_longer_counts() {
    let mut pace = Pace::default();
    for _ in 0..MAX_PER_MINUTE {
        assert!(pace.take(0));
    }
    assert!(!pace.take(59_999));
    assert!(pace.take(60_000));
}
