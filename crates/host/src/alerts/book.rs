//! The list of alerts the PC keeps for all devices: what waits for the person comes
//! first; the others follow. At most 30 are kept (the oldest other goes first), an
//! alert that waits goes when it no longer waits, the others go when a person taps
//! them or after a day, and one matter is one alert. Pure: no clock is read, the
//! times are given. The text is only a source's name, a word for the matter and the
//! name the device may see (a chat's title, a button's name).

/// The most alerts kept.
pub const MAX_ALERTS: usize = 30;
/// How long an alert that does not wait is kept.
pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// The matter of an alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// The chat asks for the person: this alert waits.
    Waits,
    /// A chat or a button's run failed.
    Failed,
    /// A chat is done after it worked.
    Done,
    /// A script said its words (`drawerdeck alert`): an alert that does not wait.
    Says,
    /// Somebody mentioned the person on GitHub: an alert that does not wait.
    Mentioned,
}

impl What {
    /// The word the page writes for the matter.
    pub fn word(self) -> &'static str {
        match self {
            Self::Waits => "waits",
            Self::Failed => "failed",
            Self::Done => "done",
            Self::Says => "says",
            Self::Mentioned => "mentioned",
        }
    }
}

/// The right a device needs to see an alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    /// The AI chats: the right to see AI chats.
    Chats,
    /// A button: the right to see the buttons.
    Buttons,
    /// A connection: the devices in its list, while it is on (`connections`).
    Connection(&'static str),
}

/// One alert. `key` is what the matter is about, and is never sent to a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub id: u64,
    pub key: String,
    pub source: String,
    pub what: What,
    pub name: String,
    pub right: Right,
    pub since_ms: u64,
}

impl Alert {
    pub fn needs_you(&self) -> bool {
        self.what == What::Waits
    }
}

/// The alerts, by id, and the number the next one gets.
#[derive(Debug, Default, Clone)]
pub struct Book {
    alerts: Vec<Alert>,
    next_id: u64,
}

/// What a source found: a matter raised or settled, for the list to take in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Raise {
        key: String,
        source: String,
        what: What,
        name: String,
        right: Right,
    },
    Settle {
        key: String,
    },
}

impl Book {
    /// Takes in one change. True when the list changed.
    pub fn apply(&mut self, change: Change, now_ms: u64) -> bool {
        match change {
            Change::Raise {
                key,
                source,
                what,
                name,
                right,
            } => self.raise(&key, &source, what, &name, right, now_ms),
            Change::Settle { key } => self.settle(&key),
        }
    }

    /// Raises the matter `key`. The same matter is one alert: nothing changes when it
    /// is raised again as it is. A new matter for the key replaces the alert. True when
    /// the list changed.
    pub fn raise(
        &mut self,
        key: &str,
        source: &str,
        what: What,
        name: &str,
        right: Right,
        now_ms: u64,
    ) -> bool {
        if let Some(index) = self.alerts.iter().position(|a| a.key == key) {
            if self.alerts[index].what == what {
                // The same matter with another name (a count that changed) keeps its place.
                if self.alerts[index].name == name {
                    return false;
                }
                self.alerts[index].name = name.to_string();
                return true;
            }
            self.alerts.remove(index);
        }
        self.next_id += 1;
        self.alerts.push(Alert {
            id: self.next_id,
            key: key.to_string(),
            source: source.to_string(),
            what,
            name: name.to_string(),
            right,
            since_ms: now_ms,
        });
        while self.alerts.len() > MAX_ALERTS {
            self.drop_oldest();
        }
        true
    }

    /// Takes away the alert of `key`, whatever its matter. True when there was one.
    pub fn settle(&mut self, key: &str) -> bool {
        let before = self.alerts.len();
        self.alerts.retain(|a| a.key != key);
        self.alerts.len() != before
    }

    /// Takes the day-old alerts that do not wait. True when any went.
    pub fn prune(&mut self, now_ms: u64) -> bool {
        let before = self.alerts.len();
        self.alerts
            .retain(|a| a.needs_you() || now_ms.saturating_sub(a.since_ms) < DAY_MS);
        self.alerts.len() != before
    }

    /// A tap: takes the alerts with these ids that do not wait. True when any went.
    pub fn clear(&mut self, ids: &[u64]) -> bool {
        let before = self.alerts.len();
        self.alerts
            .retain(|a| a.needs_you() || !ids.contains(&a.id));
        self.alerts.len() != before
    }

    /// A tap on "Clear": takes every alert that does not wait. True when any went.
    pub fn clear_others(&mut self) -> bool {
        let before = self.alerts.len();
        self.alerts.retain(|a| a.needs_you());
        self.alerts.len() != before
    }

    /// The alerts in the order to show them: what waits, then the others; the newest
    /// first inside each group.
    pub fn list(&self) -> Vec<Alert> {
        let mut list = self.alerts.clone();
        list.sort_by(|a, b| {
            b.needs_you()
                .cmp(&a.needs_you())
                .then(b.since_ms.cmp(&a.since_ms))
                .then(b.id.cmp(&a.id))
        });
        list
    }

    fn drop_oldest(&mut self) {
        let others = self
            .alerts
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.needs_you())
            .min_by_key(|(_, a)| (a.since_ms, a.id))
            .map(|(index, _)| index);
        let index = others.or_else(|| {
            self.alerts
                .iter()
                .enumerate()
                .min_by_key(|(_, a)| (a.since_ms, a.id))
                .map(|(index, _)| index)
        });
        if let Some(index) = index {
            self.alerts.remove(index);
        }
    }
}

#[cfg(test)]
#[path = "book_tests.rs"]
mod tests;
