//! What the buttons raise on the list: a script or a command button whose run failed
//! or timed out, by the button's name. A run that succeeds settles its alert. Pure: the
//! runs and the watched buttons come in; the changes go out.

use std::collections::{HashMap, HashSet};

use deck_protocol::{MacroRun, MacroRunState};

use super::Source;
use super::book::{Change, Right, What};

/// What the buttons' source reads: the runs of the macro list, and the script and command
/// buttons by id, with their names.
pub struct ButtonInput {
    pub runs: Vec<MacroRun>,
    pub watched: HashMap<String, String>,
}

/// The runs of the buttons, as the alerts saw them.
#[derive(Default)]
pub struct ButtonAlerts {
    /// Whether the first look has been made: the runs before it raise nothing.
    started: bool,
    /// The runs that ended and were looked at.
    looked_at: HashSet<String>,
}

impl Source for ButtonAlerts {
    type Input = ButtonInput;

    fn look(&mut self, input: &ButtonInput, _now_ms: u64) -> Vec<Change> {
        let (runs, watched) = (&input.runs, &input.watched);
        let first = !self.started;
        self.started = true;
        let mut changes = Vec::new();
        for run in runs {
            let ended = matches!(
                MacroRunState::try_from(run.state),
                Ok(MacroRunState::Succeeded | MacroRunState::Failed | MacroRunState::TimedOut)
            );
            if !ended || self.looked_at.contains(&run.run_id) {
                continue;
            }
            self.looked_at.insert(run.run_id.clone());
            if first {
                continue;
            }
            let Some(name) = watched.get(&run.macro_id) else {
                continue;
            };
            let key = format!("button:{}", run.macro_id);
            match MacroRunState::try_from(run.state) {
                Ok(MacroRunState::Succeeded) => changes.push(Change::Settle { key }),
                Ok(MacroRunState::TimedOut) => changes.push(raise(key, name)),
                Ok(MacroRunState::Failed) if !run.stopped => changes.push(raise(key, name)),
                _ => {}
            }
        }
        let listed: HashSet<&str> = runs.iter().map(|run| run.run_id.as_str()).collect();
        self.looked_at.retain(|id| listed.contains(id.as_str()));
        changes
    }
}

fn raise(key: String, name: &str) -> Change {
    Change::Raise {
        key,
        source: "Button".to_string(),
        what: What::Failed,
        name: name.to_string(),
        right: Right::Buttons,
    }
}

#[cfg(test)]
#[path = "button_source_tests.rs"]
mod tests;
