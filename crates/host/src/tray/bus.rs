//! The session bus side (Linux): the app's own name with its one method `Open`,
//! the icon (`org.kde.StatusNotifierItem`), its menu (`com.canonical.dbusmenu`)
//! and the one message. zbus is built here without its object server, so this
//! answers the calls itself. One thread does all of it; it sleeps until the bus
//! or the app says something.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use zbus::fdo::RequestNameFlags;
use zbus::message::{Header, Type as MessageType};
use zbus::{Connection, Message, MessageStream, ObjectPath, Structure, Variant};

use super::icon::{self, Pixmap};
use super::menu::{self, Device, Menu, Row};
use super::raise::{self, Windows};
use super::{APP_NAME, Config, Signal, Start, bus_name};
use crate::connections::scripts::{NO_ANSWER_LINE, NOT_RUNNING_LINE, TAKEN_LINE};
use crate::media::MediaError;
use crate::media::kwin::{KWIN_SERVICE, KWinBus, window_uuid};
use crate::media::linux::ZbusPlayerBus;

const APP_PATH: &str = "/io/github/caneroma/DrawerDeck";
const ITEM_PATH: &str = "/StatusNotifierItem";
const ITEM_IFACE: &str = "org.kde.StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const MENU_IFACE: &str = "com.canonical.dbusmenu";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const DBUS: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const TITLE: &str = "DrawerDeck";
const MESSAGE_TITLE: &str = "DrawerDeck is still running";
const ALERT: &str = "Alert";
const MESSAGE_LINE: &str = "You find it beside the clock.";

/// The longest one call on the bus is waited for.
const CALL_TIMEOUT: Duration = Duration::from_secs(3);
/// How long, and how often, a copy that is just ending is waited out.
const CLOSING_WAIT: Duration = Duration::from_millis(200);
const CLOSING_TRIES: u32 = 25;

/// What the app and the thread's own tasks ask of the thread.
enum Command {
    /// The devices with a connection open, as (id, name).
    Devices(Vec<Device>),
    Notify(SyncSender<bool>),
    /// The system's message with these words, sent and not waited for.
    Show(String, String),
    Raise,
    Release(SyncSender<()>),
    Claim,
    /// The watcher was asked whether the icon stands: the question's number and the answer.
    Stands(u64, bool),
    Stop,
}

#[derive(Default)]
struct Shared {
    available: AtomicBool,
    closing: AtomicBool,
}

/// Sends the system's messages through the icon's connection. Clones of it are
/// kept by whoever tells the person something; it sends nothing once the icon is gone.
#[derive(Clone)]
pub struct Messenger {
    commands: UnboundedSender<Command>,
}

impl Messenger {
    /// Shows the system's message with `title` and `line`. Returns at once.
    pub fn show(&self, title: &str, line: &str) {
        let _ = self
            .commands
            .send(Command::Show(title.to_string(), line.to_string()));
    }
}

/// The running icon. Dropping it takes the icon away and gives the name back.
pub struct Tray {
    commands: UnboundedSender<Command>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    /// A way to show the system's messages through this icon's connection.
    pub fn messenger(&self) -> Messenger {
        Messenger {
            commands: self.commands.clone(),
        }
    }

    /// Whether the icon stands beside the clock now.
    pub fn available(&self) -> bool {
        self.shared.available.load(Ordering::SeqCst)
    }

    /// The devices with a connection open, as (id, name): the menu's first row counts them and lists them.
    pub fn set_devices(&self, devices: &[(String, String)]) {
        let devices = devices
            .iter()
            .map(|(id, name)| Device {
                id: id.clone(),
                name: name.clone(),
            })
            .collect();
        let _ = self.commands.send(Command::Devices(devices));
    }

    /// Shows the system's message that the app is still running. False when
    /// nothing took it.
    pub fn notify_still_running(&self) -> bool {
        let (reply, answer) = sync_channel(1);
        let _ = self.commands.send(Command::Notify(reply));
        answer.recv_timeout(CALL_TIMEOUT).unwrap_or(false)
    }

    /// Brings the app's window that just opened to the front, where KWin would
    /// leave it behind. Does nothing on other desktops.
    pub fn raise_window(&self) {
        let _ = self.commands.send(Command::Raise);
    }

    /// The app is ending: from now on a second start is told to take over itself.
    pub fn closing(&self) {
        self.shared.closing.store(true, Ordering::SeqCst);
    }

    /// Gives the app's name back at once, so that a new copy started by this one
    /// does not hand itself over to it.
    pub fn release_name(&self) {
        let (reply, answer) = sync_channel(1);
        let _ = self.commands.send(Command::Release(reply));
        let _ = answer.recv_timeout(CALL_TIMEOUT);
    }

    /// Takes the name again after `release_name`.
    pub fn claim_name(&self) {
        let _ = self.commands.send(Command::Claim);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum Outcome {
    Running,
    AlreadyRunning,
    NoBus,
}

pub fn start(config: Config, on_signal: Box<dyn Fn(Signal) + Send>) -> Start {
    let (commands, command_rx) = unbounded_channel();
    let (ready, outcome) = sync_channel(1);
    let shared = Arc::new(Shared::default());
    let thread = {
        let (commands, shared) = (commands.clone(), Arc::clone(&shared));
        std::thread::Builder::new()
            .name("deck-tray".to_string())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                runtime.block_on(run(config, on_signal, commands, command_rx, shared, ready));
            })
    };
    let Ok(thread) = thread else {
        return Start::NoBus;
    };
    match outcome.recv_timeout(CALL_TIMEOUT * 4) {
        Ok(Outcome::Running) => Start::Running(Tray {
            commands,
            shared,
            thread: Some(thread),
        }),
        Ok(Outcome::AlreadyRunning) => Start::AlreadyRunning,
        Ok(Outcome::NoBus) | Err(_) => {
            let _ = commands.send(Command::Stop);
            Start::NoBus
        }
    }
}

/// `future` with the bus's time limit; an error when it runs out.
async fn bounded<T>(future: impl Future<Output = zbus::Result<T>>) -> zbus::Result<T> {
    tokio::time::timeout(CALL_TIMEOUT, future)
        .await
        .unwrap_or_else(|_| {
            Err(zbus::Error::Failure(
                "the session bus did not answer".into(),
            ))
        })
}

/// What it means that another copy may hold the app's name.
enum Name {
    Ours,
    Theirs,
    /// Neither: the app starts as it would without the name.
    Unclaimed,
}

async fn claim(connection: &Connection, name: &str, open_other: bool) -> Name {
    for _ in 0..CLOSING_TRIES {
        let asked =
            bounded(connection.request_name_with_flags(name, RequestNameFlags::DO_NOT_QUEUE)).await;
        match asked {
            Ok(_) => return Name::Ours,
            Err(zbus::Error::NameTaken) => {}
            Err(error) => {
                tracing::warn!(%error, "could not ask the session bus for the app's name");
                return Name::Unclaimed;
            }
        }
        if !open_other {
            return Name::Theirs;
        }
        let opened: zbus::Result<bool> = bounded(async {
            connection
                .call_method(Some(name), APP_PATH, Some(APP_NAME), "Open", &())
                .await?
                .body()
                .deserialize()
        })
        .await;
        match opened {
            Ok(true) => return Name::Theirs,
            // It is ending: its name is about to be free.
            Ok(false) => tokio::time::sleep(CLOSING_WAIT).await,
            Err(error) => {
                tracing::warn!(%error, "the running copy did not answer");
                return Name::Unclaimed;
            }
        }
    }
    Name::Unclaimed
}

struct Service {
    connection: Connection,
    name: String,
    item_name: String,
    icons: Vec<Pixmap>,
    menu: Menu,
    revision: u32,
    /// The number of the last question to the watcher; older answers are dropped.
    asked: u64,
    commands: UnboundedSender<Command>,
    shared: Arc<Shared>,
    on_signal: Box<dyn Fn(Signal) + Send>,
}

async fn run(
    config: Config,
    on_signal: Box<dyn Fn(Signal) + Send>,
    commands: UnboundedSender<Command>,
    mut command_rx: UnboundedReceiver<Command>,
    shared: Arc<Shared>,
    ready: SyncSender<Outcome>,
) {
    let Ok(connection) = bounded(Connection::session()).await else {
        let _ = ready.send(Outcome::NoBus);
        return;
    };
    // Read before the name is taken, so that no call for it can be missed.
    let mut messages = MessageStream::from(&connection);
    let name = bus_name(&config.data_dir);
    if matches!(
        claim(&connection, &name, config.open_other).await,
        Name::Theirs
    ) {
        let _ = ready.send(Outcome::AlreadyRunning);
        return;
    }
    let mut item_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let named = bounded(
        connection.request_name_with_flags(item_name.as_str(), RequestNameFlags::DO_NOT_QUEUE),
    )
    .await;
    if named.is_err()
        && let Some(unique) = connection.unique_name()
    {
        item_name = unique.to_string();
    }
    for rule in [
        format!(
            "type='signal',sender='{DBUS}',interface='{DBUS}',member='NameOwnerChanged',arg0='{WATCHER}'"
        ),
        format!("type='signal',interface='{WATCHER}'"),
    ] {
        let added = bounded(connection.call_method(
            Some(DBUS),
            DBUS_PATH,
            Some(DBUS),
            "AddMatch",
            &(rule,),
        ))
        .await;
        if let Err(error) = added {
            tracing::warn!(%error, "could not listen for the panel");
        }
    }
    let mut service = Service {
        connection,
        name,
        item_name,
        icons: icon::pixmaps(&config.icon_rgba, config.icon_side),
        menu: Menu::default(),
        revision: 1,
        asked: 0,
        commands,
        shared,
        on_signal,
    };
    // The start is reported once it is known whether the icon stands.
    let mut ready = Some(ready);
    service.ask_watcher(true);
    loop {
        tokio::select! {
            message = messages.next() => match message {
                Some(Ok(message)) => service.receive(&message).await,
                Some(Err(error)) => tracing::debug!(%error, "unreadable message on the bus"),
                None => {
                    // The bus is gone, and the icon with it.
                    service.stands(false);
                    break;
                }
            },
            command = command_rx.recv() => match command {
                Some(Command::Devices(devices)) => service.set_devices(devices).await,
                Some(Command::Notify(reply)) => service.notify(reply),
                Some(Command::Show(title, line)) => service.show(title, line, None),
                Some(Command::Raise) => service.raise_window(),
                Some(Command::Release(reply)) => {
                    let _ = bounded(service.connection.release_name(service.name.as_str())).await;
                    let _ = reply.send(());
                }
                Some(Command::Claim) => {
                    claim(&service.connection, &service.name, false).await;
                }
                Some(Command::Stands(number, stands)) => {
                    if number == service.asked {
                        service.stands(stands);
                        if let Some(ready) = ready.take() {
                            let _ = ready.send(Outcome::Running);
                        }
                    }
                }
                Some(Command::Stop) | None => break,
            },
        }
    }
}

/// Sends the words of a script's alert to the running app with this data folder, and
/// waits for its answer: whether it was taken, and the line to say. Nothing starts: when
/// no app holds the name, the answer is that it is not running.
pub fn send_script_alert(data_dir: &Path, words: &str) -> Result<(bool, String), String> {
    let name = bus_name(data_dir);
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return Err(NO_ANSWER_LINE.to_string());
    };
    runtime.block_on(async {
        let connection = bounded(Connection::session())
            .await
            .map_err(|_| NO_ANSWER_LINE.to_string())?;
        let answer = bounded(async {
            connection
                .call_method(
                    Some(name.as_str()),
                    APP_PATH,
                    Some(APP_NAME),
                    ALERT,
                    &(words,),
                )
                .await?
                .body()
                .deserialize::<(bool, String)>()
        })
        .await;
        answer.map_err(|error| {
            if is_no_owner(&error) {
                NOT_RUNNING_LINE.to_string()
            } else {
                NO_ANSWER_LINE.to_string()
            }
        })
    })
}

/// Whether a call failed because no program holds the name on the bus.
fn is_no_owner(error: &zbus::Error) -> bool {
    match error {
        zbus::Error::MethodError(name, _, _) => matches!(
            name.as_str(),
            "org.freedesktop.DBus.Error.ServiceUnknown"
                | "org.freedesktop.DBus.Error.NameHasNoOwner"
        ),
        zbus::Error::FDO(error) => matches!(
            error.as_ref(),
            zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_)
        ),
        _ => false,
    }
}

/// Whether some program holds `name` on the bus now.
async fn has_owner(connection: &Connection, name: &str) -> bool {
    bounded(async {
        connection
            .call_method(Some(DBUS), DBUS_PATH, Some(DBUS), "NameHasOwner", &(name,))
            .await?
            .body()
            .deserialize()
    })
    .await
    .unwrap_or(false)
}

/// Registers the icon with the watcher if asked to, then whether a panel shows
/// icons. A watcher without a panel shows nothing.
async fn icon_stands(connection: Connection, item_name: String, register: bool) -> bool {
    if !has_owner(&connection, WATCHER).await {
        return false;
    }
    if register {
        let registered = bounded(connection.call_method(
            Some(WATCHER),
            WATCHER_PATH,
            Some(WATCHER),
            "RegisterStatusNotifierItem",
            &(item_name.as_str(),),
        ))
        .await;
        if let Err(error) = registered {
            tracing::warn!(%error, "the panel did not take the icon");
            return false;
        }
    }
    bounded(async {
        let reply = connection
            .call_method(
                Some(WATCHER),
                WATCHER_PATH,
                Some(PROPERTIES),
                "Get",
                &(WATCHER, "IsStatusNotifierHostRegistered"),
            )
            .await?;
        let value: zbus::OwnedVariant = reply.body().deserialize()?;
        Ok(matches!(&*value, Variant::Bool(true)))
    })
    .await
    .unwrap_or(false)
}

impl Service {
    /// Asks the watcher in the background: it may call back before it answers.
    fn ask_watcher(&mut self, register: bool) {
        self.asked += 1;
        let number = self.asked;
        let (connection, item_name) = (self.connection.clone(), self.item_name.clone());
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let stands = icon_stands(connection, item_name, register).await;
            let _ = commands.send(Command::Stands(number, stands));
        });
    }

    fn stands(&mut self, stands: bool) {
        if self.shared.available.swap(stands, Ordering::SeqCst) != stands {
            (self.on_signal)(Signal::Available(stands));
        }
    }

    /// In the background: the window is waited for.
    fn raise_window(&self) {
        let connection = self.connection.clone();
        tokio::spawn(async move {
            if !has_owner(&connection, KWIN_SERVICE).await {
                return;
            }
            let kwin = KWin(ZbusPlayerBus::on(connection));
            if !raise::raise_own(&kwin, std::process::id()).await {
                tracing::debug!("KWin lists no window to bring forward");
            }
        });
    }

    fn notify(&self, reply: SyncSender<bool>) {
        self.show(
            MESSAGE_TITLE.to_string(),
            MESSAGE_LINE.to_string(),
            Some(reply),
        );
    }

    /// Sends a message to the session's notifications. The words are never logged; `reply`, when
    /// given, is told whether the message was taken.
    fn show(&self, title: String, line: String, reply: Option<SyncSender<bool>>) {
        let connection = self.connection.clone();
        tokio::spawn(async move {
            let hints = HashMap::from([("desktop-entry", Variant::from("deck-host"))]);
            let actions: [&str; 0] = [];
            let sent = bounded(connection.call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &(
                    TITLE,
                    0u32,
                    "deck-host",
                    title.as_str(),
                    line.as_str(),
                    &actions[..],
                    hints,
                    -1i32,
                ),
            ))
            .await;
            if let Err(error) = &sent {
                tracing::debug!(%error, "the message was not shown");
            }
            if let Some(reply) = reply {
                let _ = reply.send(sent.is_ok());
            }
        });
    }

    /// The menu changed: the panel is told the layout is new, and the words of the rows that stand.
    /// The menu changed: each list whose rows changed is announced, so that a list the panel has opened is fetched
    /// again, and the words of the rows that stand are sent.
    async fn set_devices(&mut self, devices: Vec<Device>) {
        if !self.menu.set_devices(&devices) {
            return;
        }
        self.revision += 1;
        let changed: Vec<(i32, Properties)> = self
            .menu
            .ids()
            .into_iter()
            .filter(|&id| self.menu.row(id).is_some())
            .map(|id| (id, row_properties(id, &self.menu)))
            .collect();
        let removed: Vec<(i32, Vec<&str>)> = Vec::new();
        let mut sent = Ok(());
        for parent in self.menu.layouts_to_announce() {
            let layout = self
                .connection
                .emit_signal(
                    None::<&str>,
                    MENU_PATH,
                    MENU_IFACE,
                    "LayoutUpdated",
                    &(self.revision, parent),
                )
                .await;
            sent = sent.and(layout);
        }
        let rows = self
            .connection
            .emit_signal(
                None::<&str>,
                MENU_PATH,
                MENU_IFACE,
                "ItemsPropertiesUpdated",
                &(changed, removed),
            )
            .await;
        if let Err(error) = sent.and(rows) {
            tracing::debug!(%error, "the menu's change was not sent");
        }
    }

    async fn receive(&mut self, message: &Message) {
        let header = message.header();
        let member = header.member().map(|member| member.as_str().to_string());
        let interface = header.interface().map(|name| name.as_str().to_string());
        let Some(member) = member else {
            return;
        };
        match message.message_type() {
            MessageType::Signal => match (interface.as_deref(), member.as_str()) {
                (Some(DBUS), "NameOwnerChanged") => {
                    let changed: zbus::Result<(String, String, String)> =
                        message.body().deserialize();
                    if let Ok((name, _, owner)) = changed
                        && name == WATCHER
                    {
                        if owner.is_empty() {
                            self.asked += 1;
                            self.stands(false);
                        } else {
                            // A new watcher knows nothing of the icon yet.
                            self.ask_watcher(true);
                        }
                    }
                }
                (
                    Some(WATCHER),
                    "StatusNotifierHostRegistered" | "StatusNotifierHostUnregistered",
                ) => self.ask_watcher(false),
                _ => {}
            },
            MessageType::MethodCall => {
                if let Err(error) = self
                    .answer(message, &header, interface.as_deref(), &member)
                    .await
                {
                    tracing::debug!(%error, member, "a call on the bus was not answered");
                    let _ = self
                        .connection
                        .reply_error(
                            &header,
                            "org.freedesktop.DBus.Error.InvalidArgs",
                            &("not understood",),
                        )
                        .await;
                }
            }
            _ => {}
        }
    }

    async fn answer(
        &mut self,
        message: &Message,
        header: &Header<'_>,
        interface: Option<&str>,
        member: &str,
    ) -> zbus::Result<()> {
        let path = header
            .path()
            .map(|path| path.as_str().to_string())
            .unwrap_or_default();
        let bus = &self.connection;
        let body = message.body();
        match (path.as_str(), interface.unwrap_or_default(), member) {
            (_, "org.freedesktop.DBus.Peer", "Ping") => bus.reply(header, &()).await,
            (_, "org.freedesktop.DBus.Introspectable", "Introspect") => {
                bus.reply(header, &(introspection(&path),)).await
            }
            (_, PROPERTIES, "GetAll") => {
                let (of,): (String,) = body.deserialize()?;
                bus.reply(header, &(self.properties(&of)?,)).await
            }
            (_, PROPERTIES, "Get") => {
                let (of, name): (String, String) = body.deserialize()?;
                let value = self
                    .properties(&of)?
                    .remove(name.as_str())
                    .ok_or_else(|| zbus::Error::Failure("no such property".into()))?;
                bus.reply(header, &(value,)).await
            }
            (APP_PATH, APP_NAME, "Open") => {
                let open = !self.shared.closing.load(Ordering::SeqCst);
                if open {
                    (self.on_signal)(Signal::Open);
                }
                bus.reply(header, &(open,)).await
            }
            (APP_PATH, APP_NAME, ALERT) => {
                let (words,): (String,) = body.deserialize()?;
                // The words are never logged, nor put in an error text.
                let answer = match crate::alerts::service::script_alert(&words) {
                    Ok(()) => (true, TAKEN_LINE.to_string()),
                    Err(line) => (false, line.to_string()),
                };
                bus.reply(header, &answer).await
            }
            (ITEM_PATH, ITEM_IFACE, "Activate" | "SecondaryActivate") => {
                (self.on_signal)(Signal::Open);
                bus.reply(header, &()).await
            }
            // The panel draws the menu itself, and the rest means nothing here.
            (ITEM_PATH, ITEM_IFACE, "ContextMenu" | "Scroll" | "ProvideXdgActivationToken") => {
                bus.reply(header, &()).await
            }
            (MENU_PATH, MENU_IFACE, "GetLayout") => {
                let (parent, depth, _): (i32, i32, Vec<String>) = body.deserialize()?;
                let layout = self.layout(parent, depth)?;
                bus.reply(header, &(self.revision, layout)).await
            }
            (MENU_PATH, MENU_IFACE, "GetGroupProperties") => {
                let (ids, _): (Vec<i32>, Vec<String>) = body.deserialize()?;
                let ids = if ids.is_empty() { self.menu.ids() } else { ids };
                let rows: Vec<(i32, Properties)> = ids
                    .into_iter()
                    .filter(|&id| id == menu::ROOT || self.menu.row(id).is_some())
                    .map(|id| (id, row_properties(id, &self.menu)))
                    .collect();
                bus.reply(header, &(rows,)).await
            }
            (MENU_PATH, MENU_IFACE, "GetProperty") => {
                let (id, name): (i32, String) = body.deserialize()?;
                let value = row_properties(id, &self.menu)
                    .remove(name.as_str())
                    .ok_or_else(|| zbus::Error::Failure("no such property".into()))?;
                bus.reply(header, &(value,)).await
            }
            (MENU_PATH, MENU_IFACE, "Event") => {
                let (id, event, _, _): (i32, String, zbus::OwnedVariant, u32) =
                    body.deserialize()?;
                self.event(id, &event);
                bus.reply(header, &()).await
            }
            (MENU_PATH, MENU_IFACE, "EventGroup") => {
                let (events,): (Vec<(i32, String, zbus::OwnedVariant, u32)>,) =
                    body.deserialize()?;
                for (id, event, _, _) in events {
                    self.event(id, &event);
                }
                let unknown: Vec<i32> = Vec::new();
                bus.reply(header, &(unknown,)).await
            }
            (MENU_PATH, MENU_IFACE, "AboutToShow") => bus.reply(header, &(false,)).await,
            (MENU_PATH, MENU_IFACE, "AboutToShowGroup") => {
                let none: (Vec<i32>, Vec<i32>) = (Vec::new(), Vec::new());
                bus.reply(header, &none).await
            }
            _ => {
                bus.reply_error(
                    header,
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    &("no such method",),
                )
                .await
            }
        }
    }

    fn event(&self, id: i32, event: &str) {
        if event == "clicked"
            && let Some(signal) = self.menu.clicked(id)
        {
            (self.on_signal)(signal);
        }
    }

    /// The row `parent` with `depth` levels below it (all when negative).
    fn layout(&self, parent: i32, depth: i32) -> zbus::Result<(i32, Properties, Vec<Structured>)> {
        Ok((
            parent,
            row_properties(parent, &self.menu),
            self.children_of(parent, depth),
        ))
    }

    fn children_of(&self, parent: i32, depth: i32) -> Vec<Structured> {
        if depth == 0 {
            return Vec::new();
        }
        let below_depth = if depth < 0 { depth } else { depth - 1 };
        self.menu
            .children(parent)
            .into_iter()
            .map(|id| {
                let below = self.children_of(id, below_depth);
                Variant::from(Structure::from((id, row_properties(id, &self.menu), below)))
            })
            .collect()
    }

    /// The properties of the icon or of the menu.
    fn properties(&self, interface: &str) -> zbus::Result<Properties> {
        let empty: Vec<Pixmap> = Vec::new();
        let mut all: Properties = HashMap::new();
        match interface {
            ITEM_IFACE => {
                let tip: (&str, Vec<Pixmap>, &str, &str) = ("", empty.clone(), TITLE, "");
                all.insert("Category", Variant::from("ApplicationStatus"));
                all.insert("Id", Variant::from(TITLE));
                all.insert("Title", Variant::from(TITLE));
                all.insert("Status", Variant::from("Active"));
                all.insert("WindowId", Variant::from(0i32));
                all.insert("IconThemePath", Variant::from(""));
                all.insert("IconName", Variant::from(""));
                all.insert("IconPixmap", Variant::from(self.icons.clone()));
                all.insert("OverlayIconName", Variant::from(""));
                all.insert("OverlayIconPixmap", Variant::from(empty.clone()));
                all.insert("AttentionIconName", Variant::from(""));
                all.insert("AttentionIconPixmap", Variant::from(empty));
                all.insert("AttentionMovieName", Variant::from(""));
                all.insert("ToolTip", Variant::from(Structure::from(tip)));
                all.insert("ItemIsMenu", Variant::from(false));
                all.insert("Menu", Variant::from(ObjectPath::try_from(MENU_PATH)?));
            }
            MENU_IFACE => {
                let folders: Vec<String> = Vec::new();
                all.insert("Version", Variant::from(3u32));
                all.insert("Status", Variant::from("normal"));
                all.insert("TextDirection", Variant::from("ltr"));
                all.insert("IconThemePath", Variant::from(folders));
            }
            _ => {}
        }
        Ok(all)
    }
}

/// KWin's window runner and window information, through the calls the media
/// keys share. A call that does not answer in time is no answer.
struct KWin(ZbusPlayerBus);

/// The answer of one KWin call, or none when it failed or ran out of time.
async fn answered<T>(method: &str, call: impl Future<Output = Result<T, MediaError>>) -> Option<T> {
    match tokio::time::timeout(CALL_TIMEOUT, call).await {
        Ok(Ok(answer)) => Some(answer),
        Ok(Err(error)) => {
            tracing::debug!(%error, method, "KWin was not asked");
            None
        }
        Err(_) => {
            tracing::debug!(method, "KWin did not answer in time");
            None
        }
    }
}

#[async_trait]
impl Windows for KWin {
    async fn matching(&self, query: &str) -> Vec<String> {
        answered("Match", self.0.match_windows(query))
            .await
            .map_or_else(Vec::new, |found| {
                found.into_iter().map(|window| window.id).collect()
            })
    }

    async fn pid(&self, id: &str) -> Option<u32> {
        let uuid = window_uuid(id)?;
        answered("getWindowInfo", self.0.window_pid(uuid)).await
    }

    async fn activate(&self, id: &str) {
        let _ = answered("Run", self.0.run_window(id)).await;
    }
}

type Properties = HashMap<&'static str, Variant<'static>>;
/// A row of the menu, packed as the menu wants its rows.
type Structured = Variant<'static>;

/// What a panel needs to know to draw the row `id`.
fn row_properties(id: i32, menu: &Menu) -> Properties {
    let mut all: Properties = HashMap::new();
    match menu.row(id) {
        Some(row) => {
            match row {
                Row::Said(_) => all.insert("enabled", Variant::from(false)),
                Row::Submenu(_) => {
                    all.insert("children-display", Variant::from("submenu"));
                    all.insert("enabled", Variant::from(true))
                }
                Row::Line => all.insert("type", Variant::from("separator")),
                Row::Action(_) => all.insert("enabled", Variant::from(true)),
            };
            if !matches!(row, Row::Line) {
                all.insert("label", Variant::from(menu::bus_label(&row)));
            }
        }
        None if id == menu::ROOT => {
            all.insert("children-display", Variant::from("submenu"));
        }
        None => {}
    }
    all
}

/// What the object at `path` offers, for panels that look before they ask.
fn introspection(path: &str) -> String {
    let body = match path {
        ITEM_PATH => {
            r#"<interface name="org.kde.StatusNotifierItem">
<property name="Category" type="s" access="read"/><property name="Id" type="s" access="read"/>
<property name="Title" type="s" access="read"/><property name="Status" type="s" access="read"/>
<property name="WindowId" type="i" access="read"/><property name="IconThemePath" type="s" access="read"/>
<property name="IconName" type="s" access="read"/><property name="IconPixmap" type="a(iiay)" access="read"/>
<property name="OverlayIconName" type="s" access="read"/><property name="OverlayIconPixmap" type="a(iiay)" access="read"/>
<property name="AttentionIconName" type="s" access="read"/><property name="AttentionIconPixmap" type="a(iiay)" access="read"/>
<property name="AttentionMovieName" type="s" access="read"/><property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
<property name="ItemIsMenu" type="b" access="read"/><property name="Menu" type="o" access="read"/>
<method name="ContextMenu"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
<method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
<method name="SecondaryActivate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
<method name="Scroll"><arg type="i" direction="in"/><arg type="s" direction="in"/></method>
<signal name="NewIcon"/><signal name="NewToolTip"/><signal name="NewStatus"><arg type="s"/></signal>
</interface>"#
        }
        MENU_PATH => {
            r#"<interface name="com.canonical.dbusmenu">
<property name="Version" type="u" access="read"/><property name="Status" type="s" access="read"/>
<property name="TextDirection" type="s" access="read"/><property name="IconThemePath" type="as" access="read"/>
<method name="GetLayout"><arg type="i" direction="in"/><arg type="i" direction="in"/><arg type="as" direction="in"/><arg type="u" direction="out"/><arg type="(ia{sv}av)" direction="out"/></method>
<method name="GetGroupProperties"><arg type="ai" direction="in"/><arg type="as" direction="in"/><arg type="a(ia{sv})" direction="out"/></method>
<method name="GetProperty"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method>
<method name="Event"><arg type="i" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="in"/><arg type="u" direction="in"/></method>
<method name="EventGroup"><arg type="a(isvu)" direction="in"/><arg type="ai" direction="out"/></method>
<method name="AboutToShow"><arg type="i" direction="in"/><arg type="b" direction="out"/></method>
<method name="AboutToShowGroup"><arg type="ai" direction="in"/><arg type="ai" direction="out"/><arg type="ai" direction="out"/></method>
<signal name="LayoutUpdated"><arg type="u"/><arg type="i"/></signal>
<signal name="ItemsPropertiesUpdated"><arg type="a(ia{sv})"/><arg type="a(ias)"/></signal>
</interface>"#
        }
        APP_PATH => {
            r#"<interface name="io.github.caneroma.DrawerDeck">
<method name="Open"><arg type="b" direction="out"/></method>
<method name="Alert"><arg type="s" direction="in"/><arg type="b" direction="out"/><arg type="s" direction="out"/></method>
</interface>"#
        }
        _ => "",
    };
    format!("<node>{body}</node>")
}
