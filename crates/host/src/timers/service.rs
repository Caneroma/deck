//! The timers' clock. A timer is set, stopped and ends here, whether or not a device
//! watches: while one runs or is up, a task of its own waits for the soonest end,
//! for a change of the buttons (a tile that is gone takes its timer), or for a
//! change of the timers, and it ends the timers that are over. Each change is
//! published; a device is sent the list as it is at that moment, so the time left
//! is counted from the sending, never sent each second.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{Notify, watch};

use super::clock::{Clock, PcClock};
use super::{Phase, Timers, View};
use crate::macros::{MacroKind, MacroService};

/// What the PC does when timers go up and when they stop. Nothing about the
/// timers is decided by it; a test or a dev host has one that does nothing.
pub trait Alarm: Send + Sync {
    /// Some timers went up now, as (button id, name). Never called with the lock held.
    fn up(&self, timers: &[(String, String)]);
    /// No timer is up any more: a stopped or ended ringing.
    fn silence(&self);
}

/// An alarm that rings nothing and tells nobody.
pub struct Quiet;

impl Alarm for Quiet {
    fn up(&self, _timers: &[(String, String)]) {}
    fn silence(&self) {}
}

/// Why a timer was not set or stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerError {
    /// No button has this id.
    NotFound,
    /// The button is not a timer tile.
    NotATimer,
    /// The length is not from one second to 24 hours.
    Length,
}

#[derive(Clone)]
pub struct TimerService {
    inner: Arc<Inner>,
}

struct Inner {
    core: Mutex<Core>,
    /// Counts the changes of the timers: a device that watches is sent the list again.
    changes: watch::Sender<u64>,
    /// Wakes the clock: a timer was set or stopped.
    wake: Notify,
    tiles: MacroService,
    alarm: Arc<dyn Alarm>,
    /// The time the timers count by: it goes on while the PC sleeps.
    clock: Arc<dyn Clock>,
}

struct Core {
    timers: Timers,
    /// Whether the clock task runs. Checked and changed under the same lock as `timers`.
    ticking: bool,
}

/// Far enough away to mean "never": the clock waits for a change instead.
const NEVER: Duration = Duration::from_secs(366 * 24 * 60 * 60);
/// While a timer runs, the clock looks again at least this often: a sleep of the PC
/// does not wait the timer out on a long sleep.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// More than this between the clock and the waiting means the PC slept: the list is sent again.
const JUMP: Duration = Duration::from_secs(2);

impl TimerService {
    pub fn new(tiles: MacroService, alarm: Arc<dyn Alarm>) -> Self {
        Self::with_clock(tiles, alarm, Arc::new(PcClock))
    }

    /// A service that counts by `clock`: this PC's, or a test's.
    pub fn with_clock(tiles: MacroService, alarm: Arc<dyn Alarm>, clock: Arc<dyn Clock>) -> Self {
        let (changes, _) = watch::channel(0);
        Self {
            inner: Arc::new(Inner {
                core: Mutex::new(Core {
                    timers: Timers::default(),
                    ticking: false,
                }),
                changes,
                wake: Notify::new(),
                tiles,
                alarm,
                clock,
            }),
        }
    }

    /// A service whose timers make no sound and show no message: tests and a dev host.
    pub fn quiet(tiles: MacroService) -> Self {
        Self::new(tiles, Arc::new(Quiet))
    }

    /// Starts the timer of the tile `id` for `length`. Needs a running tokio runtime.
    pub fn set(&self, id: &str, name: &str, length: Duration) -> Result<(), TimerError> {
        self.check_tile(id)?;
        let silent = {
            let mut core = lock(&self.inner.core);
            let ringing = core.timers.any_up();
            core.timers
                .set(id, name, length, self.inner.clock.now())
                .map_err(|_| TimerError::Length)?;
            self.changed();
            self.start_clock(&mut core);
            self.inner.wake.notify_one();
            // A new start ends the ringing that its timer was part of, unless another timer still is up.
            ringing && !core.timers.any_up()
        };
        if silent {
            self.inner.alarm.silence();
        }
        Ok(())
    }

    /// Stops the timer of the tile `id`: it rests, and a ringing one stops ringing.
    /// Nothing to stop is no error.
    pub fn stop(&self, id: &str) -> Result<(), TimerError> {
        self.check_tile(id)?;
        let silent = {
            let mut core = lock(&self.inner.core);
            if core.timers.stop(id) {
                self.changed();
                self.inner.wake.notify_one();
            }
            !core.timers.any_up()
        };
        if silent {
            self.inner.alarm.silence();
        }
        Ok(())
    }

    /// The timers that run now, as (name, time left), for a question that names them.
    pub fn running(&self) -> Vec<(String, Duration)> {
        self.views()
            .into_iter()
            .filter(|view| view.phase == Phase::Running)
            .map(|view| (view.name, view.left))
            .collect()
    }

    /// Every timer whose tile is still a timer tile, as it is now, by button id.
    pub fn views(&self) -> Vec<View> {
        let views = lock(&self.inner.core).timers.views(self.inner.clock.now());
        views
            .into_iter()
            .filter(|view| is_timer_tile(&self.inner.tiles, &view.id))
            .collect()
    }

    /// The changes of the timers: the value counts them and only changes.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.inner.changes.subscribe()
    }

    fn check_tile(&self, id: &str) -> Result<(), TimerError> {
        match self.inner.tiles.definition(id) {
            None => Err(TimerError::NotFound),
            Some(definition) if definition.kind == MacroKind::Timer => Ok(()),
            Some(_) => Err(TimerError::NotATimer),
        }
    }

    fn changed(&self) {
        self.inner
            .changes
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Starts the clock task unless it runs already. Called with the lock held.
    fn start_clock(&self, core: &mut Core) {
        if core.ticking {
            return;
        }
        core.ticking = true;
        // The two clocks are read here, so that a jump before the task first runs is seen.
        let mark = (tokio::time::Instant::now(), self.inner.clock.now());
        tokio::spawn(run_clock(Arc::clone(&self.inner), mark));
    }
}

/// The clock: ends the timers that are over, takes the timers of tiles that are
/// gone, and tells the alarm which timers went up. While a timer runs it looks at
/// least every five seconds, and it sends the list again when the clocks say the PC
/// slept. It stops when nothing runs and nothing is up.
async fn run_clock(inner: Arc<Inner>, mark: (tokio::time::Instant, Duration)) {
    let mut tiles = inner.tiles.subscribe();
    let mut last = mark;
    loop {
        let (went_up, silent, wait) = {
            let mut core = lock(&inner.core);
            let now = inner.clock.now();
            let waited = last.0.elapsed();
            let counted = now.saturating_sub(last.1);
            last = (tokio::time::Instant::now(), now);
            let gone = core.timers.keep_only(|id| is_timer_tile(&inner.tiles, id));
            let ended = core.timers.expire(now);
            // The clock went on by more than the waiting did: the PC slept.
            let jumped = counted > waited + JUMP;
            if jumped || gone || !ended.is_empty() {
                inner
                    .changes
                    .send_modify(|count| *count = count.wrapping_add(1));
            }
            // A ringing timer whose tile went is no longer up: the ringing stops with it.
            let silent = gone && !core.timers.any_up();
            let went_up: Vec<(String, String)> = core
                .timers
                .views(now)
                .into_iter()
                .filter(|view| view.phase == Phase::Up && ended.contains(&view.id))
                .map(|view| (view.id, view.name))
                .collect();
            let next = core.timers.next_end();
            let busy = next.is_some() || core.timers.any_up();
            if !busy {
                core.ticking = false;
            }
            let wait =
                busy.then(|| next.map_or(NEVER, |end| end.saturating_sub(now).min(LOOK_EVERY)));
            (went_up, silent, wait)
        };
        if !went_up.is_empty() {
            inner.alarm.up(&went_up);
        }
        if silent {
            inner.alarm.silence();
        }
        let Some(wait) = wait else {
            return;
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = inner.wake.notified() => {}
            changed = tiles.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }
    }
}

fn is_timer_tile(tiles: &MacroService, id: &str) -> bool {
    tiles
        .definition(id)
        .is_some_and(|definition| definition.kind == MacroKind::Timer)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
