//! The connections kept in `connections.toml` in the data folder. Owner-only and written
//! as `layout.toml` is; keys this version does not know are kept as they are. A file that
//! cannot be read or is not valid means every connection is off, and the file is kept
//! aside as `connections.toml.broken`, so that nothing is written over it. Nothing of
//! the file is logged: it holds the passwords and links of the connections.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::rules;
use super::{CHATS, Connection, Connections};
use crate::layout::write_atomic;

/// The file's name in the data folder.
pub const FILE_NAME: &str = "connections.toml";
const FILE_HEADER: &str = "# DrawerDeck connections, saved by DrawerDeck on this PC.\n";

/// The file could not be saved; nothing changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("couldn't save the connections file")]
pub struct SaveError;

#[derive(Default)]
struct State {
    current: Connections,
    /// The file as it was read or last saved, with the keys this version does not know.
    raw: toml::Table,
}

/// The connections of this PC, in memory and in their file.
pub struct ConnectionsStore {
    /// Where the file is kept. None: the connections live in memory only.
    path: Option<PathBuf>,
    state: Mutex<State>,
}

impl ConnectionsStore {
    /// Loads the connections at `path`. A missing file means everything off.
    pub fn load(path: Option<PathBuf>) -> Self {
        let state = match &path {
            Some(path) => read(path),
            None => State::default(),
        };
        Self {
            path,
            state: Mutex::new(state),
        }
    }

    /// The connections now.
    pub fn current(&self) -> Connections {
        lock(&self.state).current.clone()
    }

    /// Takes the devices out of every connection's list and saves them.
    pub fn forget_devices(&self, devices: &[String]) -> Result<Connections, SaveError> {
        self.update(|connections| {
            for device in devices {
                rules::forget_device(connections, device);
            }
        })
    }

    /// Changes the connections with `change` and saves them. Nothing changes when the save
    /// fails. Returns the connections after the change.
    pub fn update(&self, change: impl FnOnce(&mut Connections)) -> Result<Connections, SaveError> {
        let mut state = lock(&self.state);
        let mut next = state.current.clone();
        change(&mut next);
        if next == state.current {
            return Ok(next);
        }
        let raw = with_connections(&state.raw, &next);
        if let Some(path) = &self.path {
            let text = text(&raw)?;
            write_atomic(path, &text).map_err(|_| SaveError)?;
        }
        state.current = next.clone();
        state.raw = raw;
        Ok(next)
    }
}

fn read(path: &Path) -> State {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return State::default(),
        Err(_) => return aside(path),
    };
    match parse(&text) {
        Some(state) => state,
        None => aside(path),
    }
}

/// Moves a file that cannot be used away, and starts with every connection off.
fn aside(path: &Path) -> State {
    tracing::warn!("connections file is not valid; every connection is off");
    let _ = fs::rename(path, path.with_extension("toml.broken"));
    State::default()
}

/// The connections of a file's text, or None when the text is not a valid file.
fn parse(text: &str) -> Option<State> {
    let raw: toml::Table = toml::from_str(text).ok()?;
    let mut current = Connections::default();
    if let Some(value) = raw.get("connections") {
        for (id, value) in value.as_table()?.iter() {
            let entry = value.as_table()?;
            let mut connection = Connection::default();
            // AI chats keep no switch and no list of their own (see `with_connections`).
            if id == CHATS {
                if let Some(choices) = entry.get("choices") {
                    for (name, on) in choices.as_table()?.iter() {
                        connection.choices.insert(name.clone(), on.as_bool()?);
                    }
                }
                current.set(id, connection);
                continue;
            }
            if let Some(on) = entry.get("on") {
                connection.on = on.as_bool()?;
            }
            if let Some(devices) = entry.get("devices") {
                connection.devices = devices
                    .as_array()?
                    .iter()
                    .map(|device| device.as_str().map(str::to_string))
                    .collect::<Option<Vec<String>>>()?;
            }
            if let Some(choices) = entry.get("choices") {
                for (name, on) in choices.as_table()?.iter() {
                    connection.choices.insert(name.clone(), on.as_bool()?);
                }
            }
            if let Some(projects) = entry.get("projects") {
                connection.projects = projects
                    .as_array()?
                    .iter()
                    .map(|project| project.as_str().map(str::to_string))
                    .collect::<Option<Vec<String>>>()?;
            }
            current.set(id, connection);
        }
    }
    Some(State { current, raw })
}

/// The file as it is after `next`: every connection written, every other key kept.
fn with_connections(raw: &toml::Table, next: &Connections) -> toml::Table {
    let mut raw = raw.clone();
    let mut connections = raw
        .get("connections")
        .and_then(|value| value.as_table())
        .cloned()
        .unwrap_or_default();
    for (id, connection) in next.iter() {
        let mut entry = connections
            .get(id)
            .and_then(|value| value.as_table())
            .cloned()
            .unwrap_or_default();
        // AI chats keep no switch and no list of their own: their right is the device's.
        if id == CHATS {
            entry.remove("on");
            entry.remove("devices");
        } else {
            entry.insert("on".to_string(), toml::Value::Boolean(connection.on));
            let devices = connection
                .devices
                .iter()
                .map(|device| toml::Value::String(device.clone()))
                .collect();
            entry.insert("devices".to_string(), toml::Value::Array(devices));
        }
        if connection.projects.is_empty() {
            entry.remove("projects");
        } else {
            let projects = connection
                .projects
                .iter()
                .map(|project| toml::Value::String(project.clone()))
                .collect();
            entry.insert("projects".to_string(), toml::Value::Array(projects));
        }
        if connection.choices.is_empty() {
            entry.remove("choices");
        } else {
            let choices: toml::Table = connection
                .choices
                .iter()
                .map(|(name, on)| (name.clone(), toml::Value::Boolean(*on)))
                .collect();
            entry.insert("choices".to_string(), toml::Value::Table(choices));
        }
        connections.insert(id.to_string(), toml::Value::Table(entry));
    }
    raw.insert("connections".to_string(), toml::Value::Table(connections));
    raw
}

fn text(raw: &toml::Table) -> Result<String, SaveError> {
    let body = toml::to_string(raw).map_err(|_| SaveError)?;
    Ok(format!("{FILE_HEADER}{body}"))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
