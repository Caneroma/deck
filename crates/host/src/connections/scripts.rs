//! What an alert from a script may hold and how often one may come: the words are
//! cleaned like a timer's name, at most 120 characters; at most 20 are taken in a minute.
//! Pure: the clock is handed in.

use std::collections::VecDeque;

/// The most characters of the words of one alert.
pub const MAX_WORDS_CHARS: usize = 120;
/// The lines the command and the app answer with. None holds a word of an alert.
pub const OFF_LINE: &str = "Alerts from scripts are off in DrawerDeck.";
pub const NO_WORDS_LINE: &str = "Say what the alert is about, in quotes.";
pub const TOO_MANY_LINE: &str = "Too many alerts from scripts: wait a minute.";
pub const TAKEN_LINE: &str = "Taken: it shows on the devices that get alerts from scripts.";
pub const NOT_RUNNING_LINE: &str = "DrawerDeck is not running on this PC.";
pub const NOT_READY_LINE: &str = "DrawerDeck is starting: try again in a moment.";
pub const NO_ANSWER_LINE: &str = "DrawerDeck did not answer.";
pub const NOT_ON_WINDOWS_LINE: &str = "Alerts from scripts are not on Windows yet.";
/// The most alerts from scripts taken in one minute.
pub const MAX_PER_MINUTE: usize = 20;
const MINUTE_MS: u64 = 60_000;

/// The words as they are kept: no control characters, no spaces at the ends, at most
/// 120 characters. Empty when nothing is left.
pub fn clean_words(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_WORDS_CHARS)
        .collect()
}

/// The alerts from scripts taken lately, for the limit of 20 in a minute.
#[derive(Debug, Default)]
pub struct Pace {
    taken: VecDeque<u64>,
}

impl Pace {
    /// Takes one alert at `now_ms` when the minute allows it. True when it was taken.
    pub fn take(&mut self, now_ms: u64) -> bool {
        while self
            .taken
            .front()
            .is_some_and(|&then| now_ms.saturating_sub(then) >= MINUTE_MS)
        {
            self.taken.pop_front();
        }
        if self.taken.len() >= MAX_PER_MINUTE {
            return false;
        }
        self.taken.push_back(now_ms);
        true
    }
}

#[cfg(test)]
#[path = "scripts_tests.rs"]
mod tests;
