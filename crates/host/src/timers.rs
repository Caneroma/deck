//! The timers of the deck: one for each timer tile. A tile is resting, running with
//! a name, a length and an end, or up. Pure: no file, no device, no sound. The clock
//! is handed in, so that tests turn it. A timer's name is typed text: it is never
//! written to a log, and `Debug` leaves it out.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

pub mod clock;
pub mod ring;
pub mod service;

pub use ring::{NoTell, PcAlarm, Sound, Tell, TellSlot};
pub use service::{Alarm, Quiet, TimerError, TimerService};

/// The shortest and the longest length of a timer.
pub const MIN_LENGTH: Duration = Duration::from_secs(1);
pub const MAX_LENGTH: Duration = Duration::from_secs(24 * 60 * 60);
/// The most characters of a name.
pub const MAX_NAME_CHARS: usize = 40;

/// Where a timer tile stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Resting,
    Running,
    Up,
}

/// A length outside 1 s to 24 h.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LengthOutOfRange;

/// One timer as it stands at a moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub id: String,
    pub name: String,
    pub phase: Phase,
    pub length: Duration,
    /// Until the end, while it runs; zero otherwise.
    pub left: Duration,
}

#[derive(Clone, PartialEq, Eq)]
struct Timer {
    name: String,
    length: Duration,
    phase: Phase,
    ends: Option<Duration>,
}

impl fmt::Debug for Timer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Timer")
            .field("length", &self.length)
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

/// The timers of all the timer tiles, by button id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timers {
    timers: BTreeMap<String, Timer>,
}

/// The name as it is kept: no control characters, no spaces at the ends, at most 40 characters.
pub fn clean_name(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_NAME_CHARS)
        .collect()
}

impl Timers {
    /// Starts the timer of `id` for `length`, from `now`. A timer that runs or is up starts again.
    pub fn set(
        &mut self,
        id: &str,
        name: &str,
        length: Duration,
        now: Duration,
    ) -> Result<(), LengthOutOfRange> {
        if !(MIN_LENGTH..=MAX_LENGTH).contains(&length) {
            return Err(LengthOutOfRange);
        }
        self.timers.insert(
            id.to_string(),
            Timer {
                name: clean_name(name),
                length,
                phase: Phase::Running,
                ends: Some(now + length),
            },
        );
        Ok(())
    }

    /// Ends a timer that runs or is up: it rests, with its name and length kept.
    /// False when nothing changed.
    pub fn stop(&mut self, id: &str) -> bool {
        match self.timers.get_mut(id) {
            Some(timer) if timer.phase != Phase::Resting => {
                timer.phase = Phase::Resting;
                timer.ends = None;
                true
            }
            _ => false,
        }
    }

    /// Takes the timer of a tile that is gone. False when there was none.
    pub fn remove(&mut self, id: &str) -> bool {
        self.timers.remove(id).is_some()
    }

    /// Takes away the timers whose tile `keep` does not name. True when any went.
    pub fn keep_only(&mut self, keep: impl Fn(&str) -> bool) -> bool {
        let before = self.timers.len();
        self.timers.retain(|id, _| keep(id));
        self.timers.len() != before
    }

    /// Makes the running timers that are over up. Returns the ids that went up now.
    pub fn expire(&mut self, now: Duration) -> Vec<String> {
        let mut went_up = Vec::new();
        for (id, timer) in self.timers.iter_mut() {
            if timer.phase == Phase::Running && timer.ends.is_some_and(|ends| ends <= now) {
                timer.phase = Phase::Up;
                timer.ends = None;
                went_up.push(id.clone());
            }
        }
        went_up
    }

    /// When the soonest running timer is over.
    pub fn next_end(&self) -> Option<Duration> {
        self.timers
            .values()
            .filter(|timer| timer.phase == Phase::Running)
            .filter_map(|timer| timer.ends)
            .min()
    }

    /// Whether a timer is up now: it rings.
    pub fn any_up(&self) -> bool {
        self.timers.values().any(|timer| timer.phase == Phase::Up)
    }

    /// Every timer as it stands at `now`, by id.
    pub fn views(&self, now: Duration) -> Vec<View> {
        self.timers
            .iter()
            .map(|(id, timer)| View {
                id: id.clone(),
                name: timer.name.clone(),
                phase: timer.phase,
                length: timer.length,
                left: match (timer.phase, timer.ends) {
                    (Phase::Running, Some(ends)) => ends.saturating_sub(now),
                    _ => Duration::ZERO,
                },
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "timers_tests.rs"]
mod tests;
