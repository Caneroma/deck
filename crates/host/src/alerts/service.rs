//! The alerts of this PC, kept for all devices: the list, the two sources reading the
//! chats and the buttons, and what each device may see. The chats are read only while a
//! device with the right to them watches the alerts (the AI chats switch off means no
//! device has it). A button's run is looked at all the time, so that an alert is there
//! when a device comes. The list goes out to a device at each change, filtered by its
//! rights; a device that gets a right again signs in again, as its connection does.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deck_protocol::MacroList;
use tokio::sync::watch;

use super::Source;
use super::book::{Alert, Book, Change, Right, What};
use super::button_source::{ButtonAlerts, ButtonInput};
use super::chat_source::ChatAlerts;
use crate::chats::ChatService;
use crate::connections::github::{self, Github};
use crate::connections::rules;
use crate::connections::scripts::{
    NO_WORDS_LINE, NOT_READY_LINE, OFF_LINE, Pace, TOO_MANY_LINE, clean_words,
};
use crate::connections::store::{ConnectionsStore, SaveError};
use crate::connections::{CHATS, Connections, GITHUB, SCRIPTS, chat_choice};
use crate::macros::{MacroKind, MacroService};

/// How many alerts from scripts the window is shown.
const RECENT_SCRIPTS: usize = 3;
/// How often the list drops the alerts that are a day old while nobody changes it.
const PRUNE_EVERY: Duration = Duration::from_secs(60);

/// What a device may see: the AI chats, the buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rights {
    pub chats: bool,
    pub buttons: bool,
}

impl Rights {
    pub fn sees(self, right: Right) -> bool {
        match right {
            Right::Chats => self.chats,
            Right::Buttons => self.buttons,
            // A connection's alerts go by its list, not by a scope.
            Right::Connection(_) => false,
        }
    }
}

#[derive(Clone)]
pub struct AlertService {
    inner: Arc<Inner>,
}

struct Inner {
    book: Mutex<Book>,
    /// Counts the changes of the list: a watching device is sent it again.
    changes: watch::Sender<u64>,
    /// How many devices with the chats right watch the alerts: the chats are read while any.
    chat_demand: watch::Sender<usize>,
    chat_source: Mutex<ChatAlerts>,
    button_source: Mutex<ButtonAlerts>,
    chats: ChatService,
    macros: MacroService,
    /// The connections: which devices get the alerts of each one, and its switch.
    connections: Arc<ConnectionsStore>,
    /// GitHub through its tool: the state the window shows, and the looks.
    github: Arc<Github>,
    /// The alerts from scripts taken lately, for the limit of a minute.
    pace: Mutex<Pace>,
    /// How many watches each device holds: a device with one watches the alerts.
    watchers: Mutex<HashMap<String, usize>>,
    /// The last three alerts from scripts, for the window.
    recent: Mutex<VecDeque<(u64, String)>>,
    /// Numbers the alerts from scripts, so that each one is a matter of its own.
    alerts_from_scripts: AtomicU64,
}

/// The one service of this PC: the command's words over the session bus reach it.
static SCRIPT_SINK: OnceLock<AlertService> = OnceLock::new();

/// One device's watch of the alerts: the list as it changes, and the chats' demand while held.
pub struct AlertWatch {
    inner: Arc<Inner>,
    device: String,
    pub rights: Rights,
    pub changes: watch::Receiver<u64>,
}

impl Drop for AlertWatch {
    fn drop(&mut self) {
        if self.rights.chats {
            self.inner
                .chat_demand
                .send_modify(|count| *count = count.saturating_sub(1));
        }
        let mut watchers = lock(&self.inner.watchers);
        if let Some(count) = watchers.get_mut(&self.device) {
            *count -= 1;
            if *count == 0 {
                watchers.remove(&self.device);
            }
        }
    }
}

impl AlertService {
    /// The alerts of this PC, with the connections the store holds. Needs a running tokio
    /// runtime: its tasks start here.
    pub fn start(macros: MacroService, chats: ChatService, connections: ConnectionsStore) -> Self {
        Self::start_with_github(macros, chats, connections, None)
    }

    /// The same, with GitHub read through the tool at `github` (None: the `gh` on the PATH).
    pub fn start_with_github(
        macros: MacroService,
        chats: ChatService,
        connections: ConnectionsStore,
        github: Option<github::Program>,
    ) -> Self {
        let (changes, _) = watch::channel(0);
        let (chat_demand, _) = watch::channel(0);
        let inner = Arc::new(Inner {
            book: Mutex::new(Book::default()),
            changes,
            chat_demand,
            chat_source: Mutex::new(ChatAlerts::default()),
            button_source: Mutex::new(ButtonAlerts::default()),
            chats,
            macros,
            connections: Arc::new(connections),
            github: Arc::new(Github::new(github)),
            pace: Mutex::new(Pace::default()),
            watchers: Mutex::new(HashMap::new()),
            recent: Mutex::new(VecDeque::new()),
            alerts_from_scripts: AtomicU64::new(0),
        });
        tokio::spawn(run_buttons(Arc::clone(&inner)));
        tokio::spawn(run_chats(Arc::clone(&inner)));
        tokio::spawn(run_prune(Arc::clone(&inner)));
        let service = Self { inner };
        tokio::spawn(github::run(
            service.clone(),
            Arc::clone(&service.inner.github),
        ));
        let _ = SCRIPT_SINK.set(service.clone());
        service
    }

    /// The device `device` watches the alerts with these rights.
    pub fn watch(&self, device: &str, rights: Rights) -> AlertWatch {
        if rights.chats {
            self.inner.chat_demand.send_modify(|count| *count += 1);
        }
        *lock(&self.inner.watchers)
            .entry(device.to_string())
            .or_insert(0) += 1;
        AlertWatch {
            inner: Arc::clone(&self.inner),
            device: device.to_string(),
            rights,
            changes: self.inner.changes.subscribe(),
        }
    }

    /// The devices that watch the alerts now, in no order.
    pub fn watching_devices(&self) -> Vec<String> {
        lock(&self.inner.watchers).keys().cloned().collect()
    }

    /// The alerts the device `device` may see with these rights, in the order to show them.
    /// A connection's alert is seen while its connection is on and the device is in its list.
    pub fn visible(&self, device: &str, rights: Rights) -> Vec<Alert> {
        let connections = self.inner.connections.current();
        lock(&self.inner.book)
            .list()
            .into_iter()
            .filter(|alert| seen(&connections, device, rights, alert.right))
            .collect()
    }

    /// A tap on Clear: takes the alerts the device sees with these ids that do not wait;
    /// empty takes every one of them that does not wait.
    pub fn clear(&self, ids: &[u64], device: &str, rights: Rights) {
        let connections = self.inner.connections.current();
        let mut book = lock(&self.inner.book);
        let picked: Vec<u64> = book
            .list()
            .iter()
            .filter(|alert| seen(&connections, device, rights, alert.right))
            .filter(|alert| ids.is_empty() || ids.contains(&alert.id))
            .map(|alert| alert.id)
            .collect();
        if book.clear(&picked) {
            self.changed();
        }
    }

    /// The connections now: each one's switch, its devices and its choices.
    pub fn connections(&self) -> Connections {
        self.inner.connections.current()
    }

    /// Switches a connection on or off. Switching it on takes the devices `known` now.
    /// The open watches are sent the new list at once. Nothing changes when the save fails.
    pub fn set_connection(
        &self,
        id: &str,
        on: bool,
        known: &[String],
    ) -> Result<Connections, SaveError> {
        let next = self.inner.connections.update(|connections| {
            rules::switch(connections.get_mut(id), on, known);
        })?;
        self.changed();
        Ok(next)
    }

    /// Puts a known device in a connection's list, or takes it out. The open watches are
    /// sent the new list at once.
    pub fn set_connection_device(
        &self,
        id: &str,
        device: &str,
        shown: bool,
        known: &[String],
    ) -> Result<Connections, SaveError> {
        let next = self.inner.connections.update(|connections| {
            rules::set_device(connections.get_mut(id), device, shown, known);
        })?;
        self.changed();
        Ok(next)
    }

    /// Switches one choice of a connection ("Tell me when") on or off.
    pub fn set_choice(&self, id: &str, name: &str, on: bool) -> Result<Connections, SaveError> {
        let next = self.inner.connections.update(|connections| {
            connections.get_mut(id).choices.insert(name.to_string(), on);
        })?;
        self.changed();
        Ok(next)
    }

    /// Devices removed from the PC leave every connection's list. Nothing changes when the
    /// save fails.
    pub fn forget_devices(&self, devices: &[String]) -> Result<(), SaveError> {
        self.inner.connections.forget_devices(devices)?;
        self.changed();
        Ok(())
    }

    /// An alert from a script with these words. Refused, with the line to say, while the
    /// connection is off, when the words are empty, and past 20 in a minute. Taken: it is
    /// kept as an alert that does not wait, for the devices in the connection's list.
    pub fn take_script_alert(&self, raw: &str) -> Result<(), &'static str> {
        if !self.inner.connections.current().get(SCRIPTS).on {
            return Err(OFF_LINE);
        }
        let words = clean_words(raw);
        if words.is_empty() {
            return Err(NO_WORDS_LINE);
        }
        let now = unix_ms();
        if !lock(&self.inner.pace).take(now) {
            return Err(TOO_MANY_LINE);
        }
        let number = self
            .inner
            .alerts_from_scripts
            .fetch_add(1, Ordering::Relaxed)
            + 1;
        let key = format!("script:{number}");
        lock(&self.inner.book).raise(
            &key,
            "Script",
            What::Says,
            &words,
            Right::Connection(SCRIPTS),
            now,
        );
        {
            let mut recent = lock(&self.inner.recent);
            recent.push_back((now, words));
            while recent.len() > RECENT_SCRIPTS {
                recent.pop_front();
            }
        }
        self.changed();
        Ok(())
    }

    /// How many times the list has changed: the window repaints by it.
    pub fn change_count(&self) -> u64 {
        *self.inner.changes.borrow()
    }

    /// The last three alerts from scripts, oldest first, with their time and words. In memory only.
    pub fn recent_scripts(&self) -> Vec<(u64, String)> {
        lock(&self.inner.recent).iter().cloned().collect()
    }

    /// The connections themselves, for the device handle that takes removed devices out.
    pub fn connections_store(&self) -> Arc<ConnectionsStore> {
        Arc::clone(&self.inner.connections)
    }

    /// Whether the chats are read now: how many devices with the chats right watch.
    pub fn chat_demand(&self) -> usize {
        *self.inner.chat_demand.borrow()
    }

    fn changed(&self) {
        self.inner
            .changes
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Looks at the buttons' runs now, as the macro list has them.
    pub(crate) fn look_buttons(&self, runs: &[deck_protocol::MacroRun]) {
        let watched: HashMap<String, String> = self
            .inner
            .macros
            .definitions()
            .into_iter()
            .filter(|definition| matches!(definition.kind, MacroKind::Script | MacroKind::Command))
            .map(|definition| (definition.id, definition.label))
            .collect();
        let input = ButtonInput {
            runs: runs.to_vec(),
            watched,
        };
        let changes = lock(&self.inner.button_source).look(&input, unix_ms());
        self.apply(changes);
    }

    /// Looks at the chats now, raising the matters the person has told about ("Tell me when").
    pub(crate) fn look_chats(&self, views: &[crate::chats::ChatView]) {
        let chats = self.inner.connections.current().get(CHATS);
        let told = |program: &str, what: What| chats.choice(&chat_choice(program, what.word()));
        let changes = lock(&self.inner.chat_source).look_told(views, unix_ms(), &told);
        self.apply(changes);
    }

    /// Drops the alerts that are a day old now.
    pub(crate) fn prune(&self) {
        if lock(&self.inner.book).prune(unix_ms()) {
            self.changed();
        }
    }

    /// GitHub as the window and the alerts see it.
    pub fn github(&self) -> Arc<Github> {
        Arc::clone(&self.inner.github)
    }

    /// GitHub's state now, as the window reads it.
    pub fn github_status(&self) -> crate::connections::github::state::Status {
        self.inner.github.status()
    }

    /// GitHub's state as a sentence for the window.
    pub fn github_sentence(&self) -> String {
        self.inner.github.sentence()
    }

    /// Looks at GitHub now, whether or not a look is due. The loop does this itself when
    /// the connection is in use.
    pub async fn look_github_now(&self) {
        let settings = github::settings_of(&self.inner.connections.current().get(GITHUB));
        self.inner.github.look(self, settings).await;
    }

    /// Sets the projects a connection's alerts count for; none means every project.
    pub fn set_projects(&self, id: &str, projects: Vec<String>) -> Result<Connections, SaveError> {
        let next = self.inner.connections.update(|connections| {
            connections.get_mut(id).projects = projects;
        })?;
        self.changed();
        Ok(next)
    }

    pub(crate) fn apply(&self, changes: Vec<Change>) {
        let now = unix_ms();
        let mut book = lock(&self.inner.book);
        let mut changed = false;
        for change in changes {
            changed |= book.apply(change, now);
        }
        if changed {
            self.changed();
        }
    }
}

async fn run_buttons(inner: Arc<Inner>) {
    let service = AlertService {
        inner: Arc::clone(&inner),
    };
    let mut runs = inner.macros.subscribe();
    let first: MacroList = runs.borrow_and_update().clone();
    service.look_buttons(&first.runs);
    while runs.changed().await.is_ok() {
        let list: MacroList = runs.borrow_and_update().clone();
        service.look_buttons(&list.runs);
    }
}

/// Reads the chats while a device with the chats right watches. Each time the demand
/// starts, the chats are read as if seen for the first time, so that nothing is settled
/// that was not seen to end.
async fn run_chats(inner: Arc<Inner>) {
    let service = AlertService {
        inner: Arc::clone(&inner),
    };
    let mut demand = inner.chat_demand.subscribe();
    loop {
        if demand.wait_for(|count| *count > 0).await.is_err() {
            return;
        }
        *lock(&inner.chat_source) = ChatAlerts::default();
        let mut watch = inner.chats.watch();
        loop {
            let views = watch.views.borrow_and_update().clone();
            service.look_chats(&views);
            tokio::select! {
                changed = watch.views.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
                ended = demand.wait_for(|count| *count == 0) => {
                    if ended.is_err() {
                        return;
                    }
                    break;
                }
            }
        }
    }
}

async fn run_prune(inner: Arc<Inner>) {
    let service = AlertService {
        inner: Arc::clone(&inner),
    };
    let mut every = tokio::time::interval(PRUNE_EVERY);
    every.tick().await;
    loop {
        every.tick().await;
        service.prune();
    }
}

/// An alert from a script, through the one service of this PC. Its line when there is none yet.
pub fn script_alert(words: &str) -> Result<(), &'static str> {
    match SCRIPT_SINK.get() {
        Some(alerts) => alerts.take_script_alert(words),
        None => Err(NOT_READY_LINE),
    }
}

/// Whether the device sees an alert of this right: a connection's by its list, the others
/// by the device's rights.
fn seen(connections: &Connections, device: &str, rights: Rights, right: Right) -> bool {
    match right {
        Right::Connection(id) => connections.sees(id, device),
        other => rights.sees(other),
    }
}

/// The wall clock in milliseconds since 1970: the chats' times are these.
pub fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
