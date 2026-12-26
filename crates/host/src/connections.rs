//! The connections: where alerts come from (`docs/features/connections.md`). Each one is
//! off until a person switches it on; it has its own list of devices that get its alerts,
//! and its own choices. `store` keeps them in `connections.toml`; `rules` says what a
//! switch, a list and a removed device do; `scripts` says what an alert from a script
//! may hold. Pure apart from the store: no device is read here.

pub mod github;
pub mod handle;
pub mod rules;
pub mod scripts;
pub mod store;

use std::collections::BTreeMap;

/// The AI chats: "Tell me when" for each program.
pub const CHATS: &str = "chats";
/// The person's own scripts: `drawerdeck alert`.
pub const SCRIPTS: &str = "scripts";
/// GitHub, through its tool `gh`: reviews, failed builds and mentions.
pub const GITHUB: &str = "github";

/// The chat programs whose "Tell me when" choices exist, by the name the chats show.
pub const CHAT_PROGRAMS: [&str; 3] = ["Claude Code", "OpenCode", "Antigravity"];
/// The matters a chat has a choice for.
pub const CHAT_MATTERS: [&str; 3] = ["waits", "failed", "done"];

/// One connection: whether it is on, which devices get its alerts, and its choices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Connection {
    pub on: bool,
    /// The ids of the devices that get the alerts, in the order they were taken in.
    pub devices: Vec<String>,
    /// The choices by name, such as `claude-code.waits`. A choice that is not kept is on.
    pub choices: BTreeMap<String, bool>,
    /// The projects (`owner/name`) whose alerts count; none means every project.
    pub projects: Vec<String>,
}

impl Connection {
    /// Whether a choice is on. All are on until one is switched off.
    pub fn choice(&self, name: &str) -> bool {
        self.choices.get(name).copied().unwrap_or(true)
    }
}

/// Every connection by id. An id that is not kept is off, with no devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Connections {
    by_id: BTreeMap<String, Connection>,
}

impl Connections {
    /// The connection with this id, or an off one with no devices.
    pub fn get(&self, id: &str) -> Connection {
        self.by_id.get(id).cloned().unwrap_or_default()
    }

    /// The connection with this id, kept now if it was not.
    pub fn get_mut(&mut self, id: &str) -> &mut Connection {
        self.by_id.entry(id.to_string()).or_default()
    }

    /// Whether the connection is on and the device is in its list: the device gets its alerts.
    pub fn sees(&self, id: &str, device: &str) -> bool {
        self.by_id.get(id).is_some_and(|connection| {
            connection.on && connection.devices.iter().any(|d| d == device)
        })
    }

    /// Every kept connection, by id.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Connection)> {
        self.by_id
            .iter()
            .map(|(id, connection)| (id.as_str(), connection))
    }

    /// Every kept connection, by id, to change.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&str, &mut Connection)> {
        self.by_id
            .iter_mut()
            .map(|(id, connection)| (id.as_str(), connection))
    }

    /// Puts a connection with these parts in place of the one with this id.
    pub fn set(&mut self, id: &str, connection: Connection) {
        self.by_id.insert(id.to_string(), connection);
    }
}

/// The name of the choice "Tell me when" for one matter of a chat program: the program's
/// name made of lower-case letters and dashes, then the matter's word, such as
/// `claude-code.waits`.
pub fn chat_choice(program: &str, word: &str) -> String {
    let slug: String = program
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("{slug}.{word}")
}

#[cfg(test)]
#[path = "connections_tests.rs"]
mod tests;
