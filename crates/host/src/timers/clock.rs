//! The time the timers count by. It keeps counting while the PC sleeps: a timer
//! that is over when the PC wakes is over, and not late by the nap. On Linux that is
//! CLOCK_BOOTTIME; on Windows the wall clock, which goes on through a sleep too.
//! Tests turn a clock of their own, which follows the paused tokio clock and can
//! jump, as a sleep does.

use std::time::Duration;

/// The time since a fixed moment, counting the time the PC sleeps.
pub trait Clock: Send + Sync {
    fn now(&self) -> Duration;
}

/// The clock of this PC.
pub struct PcClock;

impl Clock for PcClock {
    fn now(&self) -> Duration {
        #[cfg(target_os = "linux")]
        {
            boot_time().unwrap_or_else(monotonic)
        }
        #[cfg(not(target_os = "linux"))]
        {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
        }
    }
}

#[cfg(target_os = "linux")]
fn boot_time() -> Option<Duration> {
    clock_time(libc::CLOCK_BOOTTIME)
}

#[cfg(target_os = "linux")]
fn monotonic() -> Duration {
    clock_time(libc::CLOCK_MONOTONIC).unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn clock_time(id: libc::clockid_t) -> Option<Duration> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is a valid timespec for the call to fill in.
    let ok = unsafe { libc::clock_gettime(id, &mut time) } == 0;
    (ok && time.tv_sec >= 0 && time.tv_nsec >= 0)
        .then(|| Duration::new(time.tv_sec as u64, time.tv_nsec as u32))
}

/// A clock for tests: the paused tokio clock, plus the jumps a test makes.
#[cfg(test)]
pub struct TestClock {
    base: tokio::time::Instant,
    jumped: std::sync::Mutex<Duration>,
}

#[cfg(test)]
impl TestClock {
    pub fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            base: tokio::time::Instant::now(),
            jumped: std::sync::Mutex::new(Duration::ZERO),
        })
    }

    /// The clock goes on by `by` at once, as it does while the PC sleeps.
    pub fn jump(&self, by: Duration) {
        *self.jumped.lock().expect("lock") += by;
    }
}

#[cfg(test)]
impl Clock for TestClock {
    fn now(&self) -> Duration {
        self.base.elapsed() + *self.jumped.lock().expect("lock")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pcs_clock_goes_on_and_is_never_behind() {
        let first = PcClock.now();
        let second = PcClock.now();
        assert!(first > Duration::ZERO);
        assert!(second >= first);
    }
}
