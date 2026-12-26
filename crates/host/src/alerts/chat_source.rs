//! What the AI chats raise on the list: a chat that asks, a chat that failed, and a
//! chat that is done after it worked for at least 30 seconds. A chat that stops asking
//! settles its alert. Pure: the views and the times come in; the changes go out.

use std::collections::HashMap;

use deck_protocol::ChatState;

use super::Source;
use super::book::{Change, Right, What};
use crate::chats::ChatView;

/// The work a chat must have had before its being done is an alert.
pub const WORKED_FOR_DONE_MS: u64 = 30_000;

#[derive(Default)]
struct Known {
    state: Option<ChatState>,
    /// The work it had before now, in milliseconds.
    worked_ms: u64,
    /// When the current turn of work began, while it works.
    working_from: Option<u64>,
}

/// The chats as the alerts saw them at the last look.
#[derive(Default)]
pub struct ChatAlerts {
    known: HashMap<u64, Known>,
}

impl Source for ChatAlerts {
    type Input = [ChatView];

    fn look(&mut self, views: &[ChatView], now_ms: u64) -> Vec<Change> {
        self.look_told(views, now_ms, &|_, _| true)
    }
}

impl ChatAlerts {
    /// Looks at the chats now. `told` says whether a matter of a program is raised: the
    /// person's "Tell me when" choices. A matter that is not told is not raised, but the
    /// chat is still followed, so that a later change is seen as one.
    pub fn look_told(
        &mut self,
        views: &[ChatView],
        now_ms: u64,
        told: &dyn Fn(&str, What) -> bool,
    ) -> Vec<Change> {
        let mut changes = Vec::new();
        for view in views {
            let known = self.known.entry(view.id).or_default();
            let before = known.state;
            if before == Some(view.state) {
                continue;
            }
            if before == Some(ChatState::Working) {
                let turn = now_ms.saturating_sub(known.working_from.take().unwrap_or(now_ms));
                known.worked_ms += turn;
            }
            if view.state == ChatState::Working {
                known.working_from = Some(now_ms);
            }
            if before == Some(ChatState::NeedsYou) {
                changes.push(Change::Settle { key: key(view.id) });
            }
            let raise = match view.state {
                ChatState::NeedsYou => Some(What::Waits),
                ChatState::Failed => Some(What::Failed),
                ChatState::Done if known.worked_ms >= WORKED_FOR_DONE_MS => Some(What::Done),
                _ => None,
            };
            if let Some(what) = raise.filter(|what| told(view.program, *what)) {
                changes.push(Change::Raise {
                    key: key(view.id),
                    source: view.program.to_string(),
                    what,
                    name: view.title.clone(),
                    right: Right::Chats,
                });
            }
            known.state = Some(view.state);
        }
        // A chat that left the list is over: what it asked is settled.
        let shown: Vec<u64> = views.iter().map(|view| view.id).collect();
        let gone: Vec<u64> = self
            .known
            .keys()
            .copied()
            .filter(|id| !shown.contains(id))
            .collect();
        for id in gone {
            if let Some(known) = self.known.remove(&id)
                && known.state == Some(ChatState::NeedsYou)
            {
                changes.push(Change::Settle { key: key(id) });
            }
        }
        changes
    }
}

fn key(id: u64) -> String {
    format!("chat:{id}")
}

#[cfg(test)]
#[path = "chat_source_tests.rs"]
mod tests;
