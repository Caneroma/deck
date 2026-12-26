//! What the app does about its window, as plain decisions: what the X does, how a
//! start begins, what brings a window back and how an open one comes to the front.
//! `run.rs` acts on them; nothing here touches a window or the session bus.

use std::time::{Duration, Instant};

/// How long a tray that is not there is waited for: at a start with the PC the
/// panel may come after the app, and a panel that restarts is away for a while.
pub const TRAY_WAIT: Duration = Duration::from_secs(20);

/// How long a new window may take to get the focus.
const SETTLE: Duration = Duration::from_secs(1);

/// Whether an icon can stand beside the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    /// The icon stands there.
    Ready,
    /// It is not there now and may still come.
    Coming,
    /// There is none.
    Gone,
}

/// The tray as last heard of, and since when it is away.
#[derive(Debug, Clone, Copy)]
pub struct TrayWatch {
    ready: bool,
    /// When waiting for it ends. `None` where there can be no tray.
    give_up_at: Option<Instant>,
}

impl TrayWatch {
    /// No tray on this system: no session bus, or one that is not supported.
    pub fn none() -> Self {
        Self {
            ready: false,
            give_up_at: None,
        }
    }

    /// A tray that was asked for at `now`, and whether it took the icon at once.
    pub fn new(ready: bool, now: Instant) -> Self {
        Self {
            ready,
            give_up_at: Some(now + TRAY_WAIT),
        }
    }

    /// The tray said at `now` whether the icon stands there.
    pub fn heard(&mut self, ready: bool, now: Instant) {
        if self.ready && !ready && self.give_up_at.is_some() {
            self.give_up_at = Some(now + TRAY_WAIT);
        }
        self.ready = ready;
    }

    pub fn state(&self, now: Instant) -> TrayState {
        match self.give_up_at {
            _ if self.ready => TrayState::Ready,
            Some(at) if now < at => TrayState::Coming,
            _ => TrayState::Gone,
        }
    }
}

/// What a press on the window's X does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Close {
    /// The window goes and the app ends.
    Quit,
    /// The window goes and the app stays, with its icon beside the clock.
    ToTray,
    /// The window stays and is minimised.
    Minimize,
}

pub fn close_step(
    quitting: bool,
    keep_running: bool,
    start_with_pc: bool,
    tray: TrayState,
) -> Close {
    if quitting {
        Close::Quit
    } else if tray == TrayState::Ready && (keep_running || start_with_pc) {
        Close::ToTray
    } else if tray != TrayState::Ready && keep_running {
        Close::Minimize
    } else {
        Close::Quit
    }
}

/// What the app does when it has no window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Window,
    /// A window that starts minimised.
    Minimized,
    /// Stay without a window.
    Hidden,
    Quit,
}

/// How the app begins. `asked_minimized` is a start with the PC (`--minimized`).
pub fn start_step(asked_minimized: bool, tray: TrayState) -> Next {
    match (asked_minimized, tray) {
        (false, _) => Next::Window,
        (true, TrayState::Gone) => Next::Minimized,
        (true, _) => Next::Hidden,
    }
}

/// What has happened while there is no window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Calls {
    /// The icon, its menu or a second start asked for the window.
    pub open: bool,
    /// Quit was chosen in the icon's menu.
    pub quit: bool,
    /// A device asked to connect.
    pub request: bool,
    /// The icon's menu asked for the window at Devices.
    pub devices: bool,
    /// The host could not start, or stopped.
    pub failed: bool,
}

/// What the app without a window does about `calls`. `still_starting` is true until
/// the first window of a start with the PC.
pub fn hidden_step(calls: Calls, tray: TrayState, still_starting: bool) -> Next {
    if calls.quit {
        Next::Quit
    } else if calls.open || calls.request || calls.failed {
        Next::Window
    } else if tray != TrayState::Gone {
        Next::Hidden
    } else if still_starting {
        Next::Minimized
    } else {
        Next::Window
    }
}

/// What follows a window that is gone: `reopening` when it closed to make room
/// for a new one, `to_tray` when only the icon is to stay.
pub fn after_window(quitting: bool, reopening: bool, to_tray: bool) -> Next {
    if quitting {
        Next::Quit
    } else if reopening {
        Next::Window
    } else if to_tray {
        Next::Hidden
    } else {
        Next::Quit
    }
}

/// Whether the window about to open was asked for, so that it has to come to the
/// front: by the icon or a second start, by a device, by a failure, or to take an
/// old window's place. A window that comes up because the tray has gone was not.
pub fn asked_for(calls: Calls, reopening: bool) -> bool {
    reopening || calls.open || calls.request || calls.failed
}

/// How an open window comes to the front when the icon asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raise {
    /// It is in front already.
    Nothing,
    /// The window system can restore and focus it.
    Focus,
    /// It cannot: the window is closed and a new one is opened.
    Reopen,
}

pub fn raise_step(wayland: bool, focused: bool, open_for: Duration) -> Raise {
    match (wayland, focused) {
        (false, _) => Raise::Focus,
        (true, false) if open_for >= SETTLE => Raise::Reopen,
        (true, _) => Raise::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TrayState::{Coming, Gone, Ready};

    const BOOL: [bool; 2] = [false, true];

    #[test]
    fn the_x_puts_the_app_in_the_tray_when_either_switch_is_on() {
        assert_eq!(close_step(false, true, false, Ready), Close::ToTray);
        assert_eq!(close_step(false, false, true, Ready), Close::ToTray);
        assert_eq!(close_step(false, true, true, Ready), Close::ToTray);
        assert_eq!(close_step(false, false, false, Ready), Close::Quit);
    }

    #[test]
    fn without_a_tray_the_x_does_what_keep_running_says() {
        for tray in [Coming, Gone] {
            for start_with_pc in BOOL {
                assert_eq!(
                    close_step(false, true, start_with_pc, tray),
                    Close::Minimize
                );
                assert_eq!(close_step(false, false, start_with_pc, tray), Close::Quit);
            }
        }
    }

    #[test]
    fn a_window_that_closes_to_quit_quits_whatever_the_switches_say() {
        for keep in BOOL {
            for start in BOOL {
                for tray in [Ready, Coming, Gone] {
                    assert_eq!(close_step(true, keep, start, tray), Close::Quit);
                }
            }
        }
    }

    #[test]
    fn a_plain_start_opens_the_window_and_a_start_with_the_pc_shows_only_the_icon() {
        for tray in [Ready, Coming, Gone] {
            assert_eq!(start_step(false, tray), Next::Window);
        }
        assert_eq!(start_step(true, Ready), Next::Hidden);
        assert_eq!(start_step(true, Coming), Next::Hidden);
        assert_eq!(start_step(true, Gone), Next::Minimized);
    }

    const QUIET: Calls = Calls {
        open: false,
        quit: false,
        request: false,
        devices: false,
        failed: false,
    };

    #[test]
    fn open_a_request_and_a_failure_each_open_the_window() {
        for calls in [
            Calls {
                open: true,
                ..QUIET
            },
            Calls {
                request: true,
                ..QUIET
            },
            Calls {
                failed: true,
                ..QUIET
            },
        ] {
            for tray in [Ready, Coming, Gone] {
                for starting in BOOL {
                    assert_eq!(
                        hidden_step(calls, tray, starting),
                        Next::Window,
                        "{calls:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn quit_ends_the_app_even_when_something_else_asks_for_the_window() {
        let all = Calls {
            open: true,
            quit: true,
            request: true,
            devices: false,
            failed: true,
        };
        assert_eq!(hidden_step(all, Ready, false), Next::Quit);
        assert_eq!(
            hidden_step(
                Calls {
                    quit: true,
                    ..QUIET
                },
                Ready,
                false
            ),
            Next::Quit
        );
    }

    #[test]
    fn a_tray_that_is_gone_for_good_brings_the_window_back() {
        assert_eq!(hidden_step(QUIET, Ready, false), Next::Hidden);
        assert_eq!(hidden_step(QUIET, Coming, false), Next::Hidden);
        assert_eq!(hidden_step(QUIET, Coming, true), Next::Hidden);
        assert_eq!(hidden_step(QUIET, Gone, false), Next::Window);
        // At a start with the PC it comes up minimised, as where there is no tray.
        assert_eq!(hidden_step(QUIET, Gone, true), Next::Minimized);
    }

    #[test]
    fn a_window_that_is_gone_is_followed_by_a_new_one_the_icon_or_the_end() {
        assert_eq!(after_window(false, true, false), Next::Window);
        assert_eq!(after_window(false, false, true), Next::Hidden);
        assert_eq!(after_window(false, false, false), Next::Quit);
        // Quit chosen while a window makes room for the next one still quits.
        assert_eq!(after_window(true, true, false), Next::Quit);
        assert_eq!(after_window(true, false, true), Next::Quit);
    }

    #[test]
    fn a_window_somebody_asked_for_comes_to_the_front() {
        for calls in [
            Calls {
                open: true,
                ..QUIET
            },
            Calls {
                request: true,
                ..QUIET
            },
            Calls {
                failed: true,
                ..QUIET
            },
        ] {
            assert!(asked_for(calls, false), "{calls:?}");
        }
        assert!(asked_for(QUIET, true), "it takes the old window's place");
        assert!(!asked_for(QUIET, false), "a plain start, or the tray gone");
    }

    #[test]
    fn a_tray_is_waited_for_twenty_seconds() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut watch = TrayWatch::new(false, start);
        assert_eq!(watch.state(at(19)), Coming);
        assert_eq!(watch.state(at(20)), Gone);
        watch.heard(true, at(25));
        assert_eq!(watch.state(at(90)), Ready);
        watch.heard(false, at(100));
        assert_eq!(watch.state(at(119)), Coming);
        // Hearing again that it is away does not start the wait again.
        watch.heard(false, at(110));
        assert_eq!(watch.state(at(120)), Gone);
        assert_eq!(TrayWatch::new(true, start).state(at(500)), Ready);
    }

    #[test]
    fn where_there_can_be_no_tray_none_is_waited_for() {
        assert_eq!(TrayWatch::none().state(Instant::now()), Gone);
    }

    #[test]
    fn an_open_window_is_focused_or_where_that_cannot_be_done_replaced() {
        let old = Duration::from_secs(30);
        assert_eq!(raise_step(false, false, old), Raise::Focus);
        assert_eq!(raise_step(false, true, old), Raise::Focus);
        assert_eq!(raise_step(true, false, old), Raise::Reopen);
        assert_eq!(raise_step(true, true, old), Raise::Nothing);
    }

    #[test]
    fn a_window_that_has_only_just_opened_is_not_replaced_again() {
        // A double click on the icon asks twice, the second time before the new window has the focus.
        let young = Duration::from_millis(300);
        assert_eq!(raise_step(true, false, young), Raise::Nothing);
        assert_eq!(raise_step(false, false, young), Raise::Focus);
    }
}
