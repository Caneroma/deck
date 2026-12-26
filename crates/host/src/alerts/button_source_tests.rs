//! What the buttons raise: a script or a command button whose run failed or timed out,
//! by the button's name. A person's stop is never an alert, and a run that succeeds
//! takes the alert away. Runs that were over before the PC started raise nothing.

use std::collections::HashMap;

use deck_protocol::{MacroRun, MacroRunState};

use super::{ButtonAlerts, ButtonInput};
use crate::alerts::Source;
use crate::alerts::book::{Change, Right, What};

fn run(id: &str, macro_id: &str, state: MacroRunState, stopped: bool) -> MacroRun {
    MacroRun {
        run_id: id.to_string(),
        macro_id: macro_id.to_string(),
        state: state as i32,
        stopped,
        ..Default::default()
    }
}

fn watched() -> HashMap<String, String> {
    HashMap::from([("backup".to_string(), "Back up".to_string())])
}

/// The button source looked at these runs and watched buttons, at time zero.
fn look(
    source: &mut ButtonAlerts,
    runs: &[MacroRun],
    watched: &HashMap<String, String>,
) -> Vec<Change> {
    let input = ButtonInput {
        runs: runs.to_vec(),
        watched: watched.clone(),
    };
    source.look(&input, 0)
}

fn raised() -> Change {
    Change::Raise {
        key: "button:backup".to_string(),
        source: "Button".to_string(),
        what: What::Failed,
        name: "Back up".to_string(),
        right: Right::Buttons,
    }
}

#[test]
fn a_run_that_failed_raises_failed_by_the_buttons_name() {
    let mut source = ButtonAlerts::default();
    assert!(look(&mut source, &[], &watched()).is_empty());
    let runs = [run("r1", "backup", MacroRunState::Failed, false)];
    assert_eq!(look(&mut source, &runs, &watched()), [raised()]);
}

#[test]
fn a_run_that_timed_out_raises_failed_too() {
    let mut source = ButtonAlerts::default();
    look(&mut source, &[], &watched());
    let runs = [run("r1", "backup", MacroRunState::TimedOut, false)];
    assert_eq!(look(&mut source, &runs, &watched()), [raised()]);
}

#[test]
fn a_run_a_person_stopped_is_no_alert() {
    let mut source = ButtonAlerts::default();
    look(&mut source, &[], &watched());
    let runs = [run("r1", "backup", MacroRunState::Failed, true)];
    assert!(look(&mut source, &runs, &watched()).is_empty());
}

#[test]
fn a_run_that_succeeds_takes_its_alert_away() {
    let mut source = ButtonAlerts::default();
    look(&mut source, &[], &watched());
    look(
        &mut source,
        &[run("r1", "backup", MacroRunState::Failed, false)],
        &watched(),
    );
    let runs = [
        run("r2", "backup", MacroRunState::Succeeded, false),
        run("r1", "backup", MacroRunState::Failed, false),
    ];
    assert_eq!(
        look(&mut source, &runs, &watched()),
        [Change::Settle {
            key: "button:backup".into()
        }]
    );
}

#[test]
fn runs_that_were_over_before_the_start_raise_nothing() {
    let mut source = ButtonAlerts::default();
    let before = [run("old", "backup", MacroRunState::Failed, false)];
    assert!(look(&mut source, &before, &watched()).is_empty());
    assert!(look(&mut source, &before, &watched()).is_empty());
}

#[test]
fn a_run_that_is_still_running_raises_only_when_it_ends() {
    let mut source = ButtonAlerts::default();
    look(&mut source, &[], &watched());
    assert!(
        look(
            &mut source,
            &[run("r1", "backup", MacroRunState::Running, false)],
            &watched()
        )
        .is_empty()
    );
    assert_eq!(
        look(
            &mut source,
            &[run("r1", "backup", MacroRunState::Failed, false)],
            &watched()
        ),
        [raised()]
    );
}

#[test]
fn a_button_that_is_not_watched_raises_nothing() {
    let mut source = ButtonAlerts::default();
    look(&mut source, &[], &watched());
    let runs = [run("r1", "lock", MacroRunState::Failed, false)];
    assert!(look(&mut source, &runs, &watched()).is_empty());
}
