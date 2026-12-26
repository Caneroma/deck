//! What the window needs of the connections, as one handle: the list of each connection
//! with its switch, its devices, its choices and its state in words; the switches, devices,
//! choices and projects set; the last three alerts from scripts; "Try it"; GitHub's sign-in;
//! and a counter the window repaints by.
//!
//! AI chats have no list of their own. Their switch is the AI chats right of every device,
//! and "Show on" for a device is that right of that device. Only their choices are stored.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::github::state::Status;
use super::store::SaveError;
use super::{CHAT_MATTERS, CHAT_PROGRAMS, CHATS, Connection, GITHUB, SCRIPTS, chat_choice};
use crate::alerts::service::AlertService;
use crate::server::DeviceAdmin;

/// The words "Try it" raises: the same way as a script's alert.
pub const TEST_WORDS: &str = "This is a test";

/// A device as the window lists it for one connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub id: String,
    pub name: String,
    /// Whether the connection reaches this device: in its list, or with the chats right.
    pub shown: bool,
}

/// One connection as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: &'static str,
    pub on: bool,
    /// The state in words for the window, such as "Off" or "On for 2 devices".
    pub state: String,
    pub devices: Vec<Shown>,
    /// Every choice the connection has, by name, and whether it is on.
    pub choices: Vec<(String, bool)>,
    /// The projects the connection counts; none means every project.
    pub projects: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandleError {
    UnknownConnection,
    Save,
    /// The device could not be changed.
    Device,
    /// The device's only right is this one: it keeps at least one right, so it is not changed.
    LastRight,
    /// A project is not `owner/name`.
    Project,
}

impl From<SaveError> for HandleError {
    fn from(_: SaveError) -> Self {
        Self::Save
    }
}

/// The window's view of the connections. Cheap to clone.
#[derive(Clone)]
pub struct Handle {
    alerts: AlertService,
    devices: DeviceAdmin,
    own_changes: Arc<AtomicU64>,
}

impl Handle {
    pub fn new(alerts: AlertService, devices: DeviceAdmin) -> Self {
        Self {
            alerts,
            devices,
            own_changes: Arc::new(AtomicU64::new(0)),
        }
    }

    /// A number that goes up at each change of a connection or of an alert.
    pub fn changes(&self) -> u64 {
        self.alerts
            .change_count()
            .wrapping_add(self.own_changes.load(Ordering::SeqCst))
    }

    /// Every connection, in the order the window shows them.
    pub fn list(&self) -> Vec<Listed> {
        [CHATS, SCRIPTS, GITHUB]
            .into_iter()
            .map(|id| self.listed(id))
            .collect()
    }

    fn listed(&self, id: &'static str) -> Listed {
        let paired = self.devices.paired_devices();
        let connections = self.alerts.connections();
        let stored = connections.get(id);
        let choices = choices_of(id, &stored);
        if id == CHATS {
            let devices: Vec<Shown> = paired
                .iter()
                .map(|d| Shown {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    shown: d.chats_read,
                })
                .collect();
            let count = devices.iter().filter(|d| d.shown).count();
            return Listed {
                id,
                on: count > 0,
                state: on_for(count),
                devices,
                choices,
                projects: Vec::new(),
            };
        }
        let devices: Vec<Shown> = paired
            .iter()
            .map(|d| Shown {
                id: d.id.clone(),
                name: d.name.clone(),
                shown: connections.sees(id, &d.id),
            })
            .collect();
        let state = if !stored.on {
            "Off".to_string()
        } else if id == GITHUB {
            self.alerts.github_sentence()
        } else {
            match devices.iter().filter(|d| d.shown).count() {
                0 => "On, no device in the list".to_string(),
                count => on_for(count),
            }
        };
        Listed {
            id,
            on: stored.on,
            state,
            devices,
            choices,
            projects: stored.projects.clone(),
        }
    }

    /// Switches a connection on or off. Scripts and GitHub take the devices known now; AI
    /// chats grant or take their right on every device.
    pub fn set_on(&self, id: &str, on: bool) -> Result<(), HandleError> {
        match id {
            CHATS => {
                // Refused before anything changes when a device would keep no right at all.
                let paired = self.devices.paired_devices();
                if !on && paired.iter().any(|d| d.chats_read && d.rights == 1) {
                    return Err(HandleError::LastRight);
                }
                for device in paired {
                    self.devices
                        .set_chats_read(&device.id, on)
                        .map_err(|_| HandleError::Device)?;
                }
                self.bumped();
                Ok(())
            }
            SCRIPTS | GITHUB => {
                let known = self.known_devices();
                self.alerts.set_connection(kept_id(id)?, on, &known)?;
                Ok(())
            }
            _ => Err(HandleError::UnknownConnection),
        }
    }

    /// Shows a device on a connection, or takes it off: for AI chats the device's right,
    /// for scripts and GitHub its place in the list.
    pub fn set_device(&self, id: &str, device: &str, shown: bool) -> Result<(), HandleError> {
        match id {
            CHATS => {
                let last = self
                    .devices
                    .paired_devices()
                    .into_iter()
                    .any(|d| d.id == device && d.chats_read && d.rights == 1);
                if !shown && last {
                    return Err(HandleError::LastRight);
                }
                self.devices
                    .set_chats_read(device, shown)
                    .map_err(|_| HandleError::Device)?;
                self.bumped();
                Ok(())
            }
            SCRIPTS | GITHUB => {
                let known = self.known_devices();
                self.alerts
                    .set_connection_device(kept_id(id)?, device, shown, &known)?;
                Ok(())
            }
            _ => Err(HandleError::UnknownConnection),
        }
    }

    /// Switches one choice on or off.
    pub fn set_choice(&self, id: &str, name: &str, on: bool) -> Result<(), HandleError> {
        match id {
            CHATS | GITHUB => {
                self.alerts.set_choice(kept_id(id)?, name, on)?;
                Ok(())
            }
            _ => Err(HandleError::UnknownConnection),
        }
    }

    /// Sets the projects GitHub's alerts count for, as `owner/name`; none means every project.
    pub fn set_projects(&self, id: &str, projects: Vec<String>) -> Result<(), HandleError> {
        match id {
            GITHUB => {
                if projects.iter().any(|project| !valid_project(project)) {
                    return Err(HandleError::Project);
                }
                self.alerts.set_projects(GITHUB, projects)?;
                Ok(())
            }
            _ => Err(HandleError::UnknownConnection),
        }
    }

    /// Starts GitHub's sign-in; the code and the address come in the state.
    pub fn github_sign_in(&self) -> Result<(), &'static str> {
        self.alerts.github().start_sign_in()
    }

    /// Ends GitHub's sign-in under way: the tool is stopped.
    pub fn github_cancel(&self) {
        self.alerts.github().cancel_sign_in();
    }

    /// GitHub's state, as it is: the window reads the sign-in code from it.
    pub fn github_status(&self) -> Status {
        self.alerts.github_status()
    }

    /// GitHub's state as a sentence for the window.
    pub fn github_sentence(&self) -> String {
        self.alerts.github_sentence()
    }

    /// The last three alerts from scripts, oldest first.
    pub fn recent(&self) -> Vec<(u64, String)> {
        self.alerts.recent_scripts()
    }

    /// "Try it": raises the test words the way a script's alert is raised.
    pub fn try_it(&self) -> Result<(), &'static str> {
        self.alerts.take_script_alert(TEST_WORDS)
    }

    fn known_devices(&self) -> Vec<String> {
        self.devices
            .paired_devices()
            .into_iter()
            .map(|d| d.id)
            .collect()
    }

    fn bumped(&self) {
        self.own_changes.fetch_add(1, Ordering::SeqCst);
    }
}

/// The choices of a connection, each with whether it is on.
fn choices_of(id: &str, stored: &Connection) -> Vec<(String, bool)> {
    match id {
        CHATS => CHAT_PROGRAMS
            .iter()
            .flat_map(|program| {
                CHAT_MATTERS.iter().map(move |word| {
                    let name = chat_choice(program, word);
                    let on = stored.choice(&name);
                    (name, on)
                })
            })
            .collect(),
        GITHUB => ["review", "build_failed", "mention"]
            .iter()
            .map(|name| (name.to_string(), stored.choice(name)))
            .collect(),
        _ => Vec::new(),
    }
}

/// The id of a connection the handle changes through the alerts' store.
fn kept_id(id: &str) -> Result<&'static str, HandleError> {
    match id {
        SCRIPTS => Ok(SCRIPTS),
        GITHUB => Ok(GITHUB),
        CHATS => Ok(CHATS),
        _ => Err(HandleError::UnknownConnection),
    }
}

fn on_for(count: usize) -> String {
    match count {
        0 => "Off".to_string(),
        1 => "On for 1 device".to_string(),
        n => format!("On for {n} devices"),
    }
}

/// A project is `owner/name`: letters, digits, dots, dashes and underscores on each side.
pub fn valid_project(project: &str) -> bool {
    let Some((owner, name)) = project.split_once('/') else {
        return false;
    };
    let part = |text: &str| {
        !text.is_empty()
            && text.len() <= 100
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    part(owner) && part(name) && !name.contains('/')
}
