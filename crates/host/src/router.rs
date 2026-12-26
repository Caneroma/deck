//! Authenticated request routing, scope enforcement, error mapping, and
//! per-connection watch forwarders.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use deck_protocol::{
    Ack, Alert, AlertList, Chat, ChatList, Envelope, Event, HostConfig, InputEvent, MacroIcon,
    MacroList, MacroRunAck, PingRequest, Pong, ProtocolError, Request, Response, Scope,
    SetTimerRequest, Stream, SystemPowerResult, SystemSnapshot, Timer, TimerList, TimerState,
    UnwatchRequest, UsageSnapshot, WatchRequest, envelope, event, request, response,
};
use thiserror::Error;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use crate::alerts::book::Alert as ShownAlert;
use crate::alerts::service::{AlertService, AlertWatch, Rights};
use crate::chats::{ChatService, ChatView, ChatWatch};
use crate::input::{HoldTimes, Holding, InputController};
use crate::layout::LayoutStore;
use crate::levels::{LevelError, LevelService};
use crate::macros::few::FewSpec;
use crate::macros::level::LevelSpec;
use crate::macros::registry::MacroKind;
use crate::macros::{MacroDefinition, MacroError, MacroService};
use crate::media::{MediaCommand, MediaError, MediaService, MediaSnapshotData};
use crate::power::{PowerAction, PowerBackend, PowerError};
use crate::server::encode_message;
use crate::system::SystemService;
use crate::timers::service::TimerError;
use crate::timers::{Phase, TimerService, View};
use crate::usage::{UsageError, UsageService, WatcherGuard};

/// How long each step of ending the chats stream may take: the forwarder to end
/// before it is aborted, and the empty list to find room in the queue.
const CHATS_END_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);
/// Media control requests allowed per connection: a burst of 20, refilled at 20 per second.
const MEDIA_CONTROL_BURST: f64 = 20.0;
const MEDIA_CONTROL_PER_SECOND: f64 = 20.0;

/// Fatal protocol violations that end an authenticated connection.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RouterError {
    #[error("protocol violation: {0}")]
    Protocol(&'static str),
}

/// Services a connection's router reads from. Shared by every connection.
#[derive(Clone)]
pub struct RouterServices {
    pub usage: UsageService,
    pub system: Arc<SystemService>,
    pub macros: MacroService,
    pub media: MediaService,
    pub input: InputController,
    pub layout: Arc<LayoutStore>,
    pub power: Arc<dyn PowerBackend>,
    pub levels: LevelService,
    pub chats: ChatService,
    pub timers: TimerService,
    pub alerts: AlertService,
}

/// Numbers the connections, so that the key presses one connection turned are
/// dropped when it ends.
static NEXT_CONNECTION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Per-connection router owning the set of active watch forwarders.
pub struct Router {
    usage: UsageService,
    system: Arc<SystemService>,
    macros: MacroService,
    media: MediaService,
    input: InputController,
    /// Mouse buttons this connection pressed and has not released.
    held_buttons: BTreeSet<i32>,
    /// The keys this connection holds, by button. Dropping one lets it go.
    held_keys: HashMap<String, Box<dyn Holding>>,
    hold_times: HoldTimes,
    layout: Arc<LayoutStore>,
    power: Arc<dyn PowerBackend>,
    levels: LevelService,
    chats: ChatService,
    timers: TimerService,
    alerts: AlertService,
    /// Held while this connection watches the alerts: the chats are read while one with the right does.
    alerts_watch: Option<AlertWatch>,
    /// The id of the paired device this connection belongs to: its connections' lists are checked by it.
    device: String,
    /// The task that forwards the chats while they are watched.
    chats_task: Option<tokio::task::JoinHandle<()>>,
    /// This connection, for the key presses it turns.
    connection: u64,
    scopes: Vec<i32>,
    out_tx: mpsc::Sender<Message>,
    watches: HashMap<Stream, oneshot::Sender<()>>,
    /// Held while this connection watches usage; dropping it releases the count.
    usage_watch: Option<WatcherGuard>,
    /// Held while this connection watches media; dropping it releases the count.
    media_watch: Option<WatcherGuard>,
    /// Held while this connection watches the system; dropping it releases the count.
    system_watch: Option<WatcherGuard>,
    /// Held while this connection watches the buttons: their states are read
    /// only while somebody does.
    macros_watch: Option<WatcherGuard>,
    media_limiter: ControlRateLimiter,
}

impl Router {
    pub fn new(services: RouterServices, scopes: Vec<i32>, out_tx: mpsc::Sender<Message>) -> Self {
        Self {
            usage: services.usage,
            system: services.system,
            macros: services.macros,
            media: services.media,
            input: services.input,
            held_buttons: BTreeSet::new(),
            held_keys: HashMap::new(),
            hold_times: HoldTimes::default(),
            layout: services.layout,
            power: services.power,
            levels: services.levels,
            chats: services.chats,
            timers: services.timers,
            alerts: services.alerts,
            alerts_watch: None,
            device: String::new(),
            chats_task: None,
            connection: NEXT_CONNECTION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            scopes,
            out_tx,
            watches: HashMap::new(),
            usage_watch: None,
            media_watch: None,
            system_watch: None,
            macros_watch: None,
            media_limiter: ControlRateLimiter::new(),
        }
    }

    /// Handle one decoded envelope from an authenticated client.
    pub async fn handle(&mut self, envelope: Envelope) -> Result<(), RouterError> {
        if envelope.protocol_version != deck_protocol::PROTOCOL_VERSION {
            return Err(RouterError::Protocol("unsupported protocol version"));
        }
        match envelope.body {
            Some(envelope::Body::Request(request)) => self.handle_request(request).await,
            Some(envelope::Body::Input(input)) => {
                self.handle_input(input);
                Ok(())
            }
            Some(_) => Err(RouterError::Protocol(
                "unexpected envelope after authentication",
            )),
            None => Err(RouterError::Protocol("missing envelope body")),
        }
    }

    /// Lets keys go after `times` instead of the usual ones.
    pub fn with_hold_times(mut self, times: HoldTimes) -> Self {
        self.hold_times = times;
        self
    }

    /// The paired device this connection belongs to.
    pub fn with_device(mut self, device: &str) -> Self {
        self.device = device.to_string();
        self
    }

    pub fn holds_button(&self) -> bool {
        !self.held_buttons.is_empty()
    }

    /// Ends this connection's holds; see `InputController::release_held`.
    pub fn release_held_buttons(&mut self) {
        self.input.release_held(&mut self.held_buttons);
    }

    /// Lets go of every mouse button and every key this connection holds.
    pub fn release_held(&mut self) {
        self.release_held_buttons();
        self.held_keys.clear();
    }

    fn handle_input(&mut self, input: InputEvent) {
        if !self.has_scope(Scope::InputControl) {
            self.log_permission_denied(Scope::InputControl);
            return;
        }
        // Input is fire-and-forget: validation and backend failures are dropped
        // silently and never echoed or logged with event contents.
        let _ = self.input.handle_from(&mut self.held_buttons, &input);
    }

    async fn handle_request(&mut self, request: Request) -> Result<(), RouterError> {
        let id = request.id;
        let Some(body) = request.body else {
            return self
                .send_error(id, ErrorSpec::invalid_argument("Invalid request"))
                .await;
        };

        match body {
            request::Body::Watch(watch) => self.handle_watch(id, watch).await,
            request::Body::Unwatch(unwatch) => self.handle_unwatch(id, unwatch).await,
            request::Body::RefreshUsage(refresh) => {
                if !self.require_scope(id, Scope::UsageRead).await? {
                    return Ok(());
                }
                let usage = self.usage.clone();
                let out_tx = self.out_tx.clone();
                let provider_id = refresh.provider_id;
                tokio::spawn(async move {
                    let filter = if provider_id.is_empty() {
                        None
                    } else {
                        Some(provider_id.as_str())
                    };
                    match usage.refresh(filter).await {
                        Ok(()) => {
                            let _ = send_ack(&out_tx, id).await;
                        }
                        Err(UsageError::RateLimited { retry_after_secs }) => {
                            tracing::info!(
                                provider = ?provider_id,
                                "usage refresh rate limited"
                            );
                            let _ = send_error_with_message(
                                &out_tx,
                                id,
                                "RATE_LIMITED",
                                &rate_limited_message(retry_after_secs),
                                true,
                            )
                            .await;
                        }
                        Err(error) => {
                            let _ =
                                send_error_response(&out_tx, id, usage_error_spec(&error)).await;
                        }
                    }
                });
                Ok(())
            }
            request::Body::RunMacro(run) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                if let Some(kind) = self
                    .macros
                    .definition(&run.macro_id)
                    .map(|definition| definition.kind)
                    .filter(|kind| {
                        matches!(
                            kind,
                            MacroKind::Level
                                | MacroKind::Few
                                | MacroKind::Music
                                | MacroKind::Limits
                                | MacroKind::Timer
                        )
                    })
                {
                    let words = match kind {
                        MacroKind::Few => "An output is chosen, not run",
                        MacroKind::Music | MacroKind::Limits => "A tile shows, it is not run",
                        MacroKind::Timer => "A timer is set on its tile, not run",
                        _ => "A level is turned, not run",
                    };
                    return self
                        .send_error(id, ErrorSpec::invalid_argument(words))
                        .await;
                }
                let macros = self.macros.clone();
                let out_tx = self.out_tx.clone();
                tokio::spawn(async move {
                    match macros.run(&run.macro_id, run.confirm_acknowledged) {
                        Ok(ack) => {
                            let response = Response {
                                id,
                                ok: true,
                                error: None,
                                result: Some(response::Result::RunAck(MacroRunAck {
                                    run_id: ack.run_id,
                                })),
                            };
                            let _ = send_response(&out_tx, response).await;
                        }
                        Err(error) => {
                            let _ =
                                send_error_response(&out_tx, id, macro_error_spec(&error)).await;
                        }
                    }
                });
                Ok(())
            }
            request::Body::StopMacro(stop) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                match self.macros.stop(&stop.macro_id) {
                    Ok(()) => self.send_ack(id).await,
                    Err(error) => self.send_error(id, macro_error_spec(&error)).await,
                }
            }
            // Holding and letting go are done here and not beside the loop, so
            // that they happen in the order they were sent.
            request::Body::HoldKeys(hold) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                match self.hold_keys(&hold.macro_id, hold.again).await {
                    Ok(()) => self.send_ack(id).await,
                    Err(spec) => self.send_error(id, spec).await,
                }
            }
            request::Body::ReleaseKeys(release) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                self.held_keys.remove(&release.macro_id);
                self.send_ack(id).await
            }
            request::Body::SetLevel(set) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                let Some((macro_id, spec)) = self.level_button(id, &set.macro_id).await? else {
                    return Ok(());
                };
                // Spawned, so that the connection goes on reading while the PC is set.
                let levels = self.levels.clone();
                let out_tx = self.out_tx.clone();
                let value = set.value;
                tokio::spawn(async move {
                    let answer = levels.set(&macro_id, &spec, value).await;
                    let _ = send_level_answer(&out_tx, id, answer).await;
                });
                Ok(())
            }
            request::Body::TurnKeys(turn) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                let Some((macro_id, spec)) = self.level_button(id, &turn.macro_id).await? else {
                    return Ok(());
                };
                let answer = self
                    .levels
                    .turn(self.connection, &macro_id, &spec, turn.steps)
                    .await;
                self.answer_level(id, answer).await
            }
            request::Body::ClearAlerts(clear) => {
                self.alerts
                    .clear(&clear.ids, &self.device, self.alert_rights());
                self.send_ack(id).await
            }
            request::Body::SetTimer(set) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                self.set_timer(id, set).await
            }
            request::Body::StopTimer(stop) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                match self.timers.stop(&stop.macro_id) {
                    Ok(()) => self.send_ack(id).await,
                    Err(error) => self.send_error(id, timer_error_spec(error)).await,
                }
            }
            request::Body::Choose(choose) => {
                if !self.require_scope(id, Scope::MacrosRun).await? {
                    return Ok(());
                }
                let Some((macro_id, spec)) = self.few_button(id, &choose.macro_id).await? else {
                    return Ok(());
                };
                // Spawned, so that the connection goes on reading while the output is chosen.
                let levels = self.levels.clone();
                let out_tx = self.out_tx.clone();
                let choice = choose.choice;
                tokio::spawn(async move {
                    let answer = levels.choose(&macro_id, &spec, choice).await;
                    let _ = send_level_answer(&out_tx, id, answer).await;
                });
                Ok(())
            }
            request::Body::Ping(ping) => self.handle_ping(id, ping).await,
            request::Body::MediaControl(control) => {
                if !self.require_scope(id, Scope::InputControl).await? {
                    return Ok(());
                }
                if !self.media_limiter.allow() {
                    return self.send_error(id, ErrorSpec::media_rate_limited()).await;
                }
                let command = match MediaCommand::from_proto(&control) {
                    Ok(command) => command,
                    Err(error) => return self.send_error(id, media_error_spec(&error)).await,
                };
                let mutes = matches!(command, MediaCommand::SetMute(_));
                // Awaited inline so controls reach the player in the order they were sent.
                match self.media.control(command).await {
                    Ok(()) => {
                        if mutes {
                            // A button that shows the mute shows it at once.
                            self.macros.poke_states();
                        }
                        self.send_ack(id).await
                    }
                    Err(error) => self.send_error(id, media_error_spec(&error)).await,
                }
            }
            request::Body::GetMacroIcon(icon) => {
                if !self.require_scope(id, Scope::MacrosRead).await? {
                    return Ok(());
                }
                if icon.macro_id.trim().is_empty() {
                    return self
                        .send_error(id, ErrorSpec::invalid_argument("Invalid macro id"))
                        .await;
                }
                let macros = self.macros.clone();
                let out_tx = self.out_tx.clone();
                tokio::spawn(async move {
                    // The icon file is read from disk, so the read runs off the async workers.
                    let macro_id = icon.macro_id;
                    let read =
                        tokio::task::spawn_blocking(move || macros.site_icon(&macro_id)).await;
                    match read {
                        Ok(Ok(site_icon)) => {
                            let response = Response {
                                id,
                                ok: true,
                                error: None,
                                result: Some(response::Result::MacroIcon(MacroIcon {
                                    mime_type: site_icon.mime_type.to_string(),
                                    data: site_icon.data.clone(),
                                })),
                            };
                            let _ = send_response(&out_tx, response).await;
                        }
                        Ok(Err(error)) => {
                            let _ = send_error_response(&out_tx, id, macro_icon_error_spec(&error))
                                .await;
                        }
                        Err(_) => {
                            let _ = send_error_response(
                                &out_tx,
                                id,
                                macro_icon_error_spec(&MacroError::Internal(String::new())),
                            )
                            .await;
                        }
                    }
                });
                Ok(())
            }
            request::Body::SystemPower(power) => {
                if !self.require_scope(id, Scope::SystemPower).await? {
                    return Ok(());
                }
                let Some(action) = PowerAction::from_proto(power.action) else {
                    return self
                        .send_error(id, ErrorSpec::invalid_argument("Invalid power action"))
                        .await;
                };
                let backend = Arc::clone(&self.power);
                let out_tx = self.out_tx.clone();
                tokio::spawn(async move {
                    let result = tokio::task::spawn_blocking(move || backend.perform(action)).await;
                    match result {
                        Ok(Ok(())) => {
                            let response = Response {
                                id,
                                ok: true,
                                error: None,
                                result: Some(response::Result::SystemPowerResult(
                                    SystemPowerResult {
                                        action: action.to_proto(),
                                    },
                                )),
                            };
                            let _ = send_response(&out_tx, response).await;
                        }
                        Ok(Err(error)) => {
                            let _ = send_error_with_message(
                                &out_tx,
                                id,
                                "INTERNAL",
                                &error.to_string(),
                                false,
                            )
                            .await;
                        }
                        Err(_) => {
                            let _ = send_error_with_message(
                                &out_tx,
                                id,
                                "INTERNAL",
                                &PowerError::Unavailable.to_string(),
                                false,
                            )
                            .await;
                        }
                    }
                });
                Ok(())
            }
            request::Body::GetMediaArtwork(artwork) => {
                if !self.require_scope(id, Scope::SystemRead).await? {
                    return Ok(());
                }
                if artwork.artwork_id.trim().is_empty() {
                    return self
                        .send_error(id, ErrorSpec::invalid_argument("Invalid artwork id"))
                        .await;
                }
                let media = self.media.clone();
                let out_tx = self.out_tx.clone();
                tokio::spawn(async move {
                    match media.artwork(&artwork.artwork_id).await {
                        Ok(bytes) => {
                            let response = Response {
                                id,
                                ok: true,
                                error: None,
                                result: Some(response::Result::MediaArtwork(bytes.to_proto())),
                            };
                            let _ = send_response(&out_tx, response).await;
                        }
                        Err(error) => {
                            let _ =
                                send_error_response(&out_tx, id, artwork_error_spec(&error)).await;
                        }
                    }
                });
                Ok(())
            }
        }
    }

    async fn handle_watch(&mut self, id: u64, watch: WatchRequest) -> Result<(), RouterError> {
        let Some(stream) = parse_stream(watch.stream) else {
            return self
                .send_error(id, ErrorSpec::invalid_argument("Invalid stream"))
                .await;
        };
        if let Some(required) = scope_for_stream(stream)
            && !self.require_scope(id, required).await?
        {
            return Ok(());
        }

        self.send_ack(id).await?;
        if let Some(previous) = self.watches.remove(&stream) {
            let _ = previous.send(());
        }
        let (cancel_tx, cancel_rx) = oneshot::channel();
        self.watches.insert(stream, cancel_tx);
        let out_tx = self.out_tx.clone();
        match stream {
            Stream::Usage => {
                // Release the previous guard before taking a new one so a repeat
                // Watch counts once per connection.
                self.usage_watch = None;
                self.usage_watch = Some(self.usage.watcher_guard());
                let rx = self.usage.subscribe();
                tokio::spawn(forward_usage(rx, cancel_rx, out_tx));
            }
            Stream::System => {
                // Take the new guard before the old one goes, so a repeat Watch
                // never lets the count fall to zero.
                let guard = self.system.watcher_guard();
                self.system_watch = Some(guard);
                let rx = self.system.subscribe();
                tokio::spawn(forward_system(rx, cancel_rx, out_tx));
            }
            Stream::Macros => {
                self.macros_watch = None;
                self.macros_watch = Some(self.macros.watcher_guard());
                let rx = self.macros.subscribe();
                tokio::spawn(forward_macros(rx, cancel_rx, out_tx, self.levels.clone()));
            }
            Stream::Media => {
                // Same guard rule as usage: a repeat Watch counts once per connection.
                self.media_watch = None;
                self.media_watch = Some(self.media.watcher_guard());
                let rx = self.media.subscribe();
                tokio::spawn(forward_media(rx, cancel_rx, out_tx));
            }
            Stream::Config => {
                let rx = self.layout.subscribe();
                tokio::spawn(forward_config(rx, cancel_rx, out_tx));
            }
            Stream::Chats => {
                let watch = self.chats.watch();
                self.chats_task = Some(tokio::spawn(forward_chats(watch, cancel_rx, out_tx)));
            }
            Stream::Alerts => {
                // The new watch counts before the old one is let go, so a repeat Watch counts once.
                let watch = self.alerts.watch(&self.device, self.alert_rights());
                let changes = watch.changes.clone();
                let rights = watch.rights;
                self.alerts_watch = Some(watch);
                tokio::spawn(forward_alerts(
                    self.alerts.clone(),
                    self.device.clone(),
                    rights,
                    changes,
                    cancel_rx,
                    out_tx,
                ));
            }
            Stream::Timers => {
                let changes = self.timers.subscribe();
                tokio::spawn(forward_timers(
                    self.timers.clone(),
                    changes,
                    cancel_rx,
                    out_tx,
                ));
            }
            Stream::Unspecified => {}
        }
        Ok(())
    }

    /// Ends the chats stream when it runs, with an empty list sent last. Called when
    /// the connection ends, which is also how a switched-off right takes effect. The
    /// forwarding task has ended before the empty list is sent, so no list of the
    /// chats can come after it; a task that does not end in time is aborted. A phone
    /// that has stopped reading gets no empty list: its connection ends all the same.
    pub async fn end_chats(&mut self) {
        let Some(cancel) = self.watches.remove(&Stream::Chats) else {
            return;
        };
        let _ = cancel.send(());
        if let Some(task) = self.chats_task.take() {
            let abort = task.abort_handle();
            if tokio::time::timeout(CHATS_END_LIMIT, task).await.is_err() {
                abort.abort();
            }
        }
        let empty = event::Body::ChatList(ChatList { chats: Vec::new() });
        let _ = tokio::time::timeout(CHATS_END_LIMIT, send_event(&self.out_tx, empty)).await;
    }

    async fn handle_unwatch(
        &mut self,
        id: u64,
        unwatch: UnwatchRequest,
    ) -> Result<(), RouterError> {
        let Some(stream) = parse_stream(unwatch.stream) else {
            return self
                .send_error(id, ErrorSpec::invalid_argument("Invalid stream"))
                .await;
        };
        if let Some(required) = scope_for_stream(stream)
            && !self.require_scope(id, required).await?
        {
            return Ok(());
        }
        if let Some(cancel) = self.watches.remove(&stream) {
            let _ = cancel.send(());
        }
        if stream == Stream::Usage {
            self.usage_watch = None;
        }
        if stream == Stream::Media {
            self.media_watch = None;
        }
        if stream == Stream::System {
            self.system_watch = None;
        }
        if stream == Stream::Macros {
            self.macros_watch = None;
        }
        if stream == Stream::Alerts {
            self.alerts_watch = None;
        }
        self.send_ack(id).await
    }

    /// Presses the keys of a button that holds them, or keeps them down. With
    /// `again` nothing is pressed: keys that were let go stay up.
    async fn hold_keys(&mut self, macro_id: &str, again: bool) -> Result<(), ErrorSpec> {
        let keys = self.macros.held_keys(macro_id);
        // The button may have been changed or taken away meanwhile.
        if keys.is_err() {
            self.held_keys.remove(macro_id);
        }
        let (modifiers, key) = keys.map_err(|error| macro_error_spec(&error))?;
        if self
            .held_keys
            .get(macro_id)
            .is_some_and(|hold| hold.refresh())
        {
            return Ok(());
        }
        self.held_keys.remove(macro_id);
        if again {
            return Err(ErrorSpec::not_held());
        }
        let hold: Box<dyn Holding> = if self.macros.goes_to_program(macro_id) {
            self.macros
                .hold_in_program(macro_id, self.hold_times)
                .await
                .map_err(|failure| ErrorSpec::press_words(failure.words()))?
        } else {
            Box::new(
                self.input
                    .hold_keys(&modifiers, &key, self.hold_times)
                    .map_err(|_| ErrorSpec::press_failed())?,
            )
        };
        self.held_keys.insert(macro_id.to_string(), hold);
        Ok(())
    }

    async fn handle_ping(&mut self, id: u64, ping: PingRequest) -> Result<(), RouterError> {
        if !self.has_any_scope() {
            self.log_permission_denied(Scope::Unspecified);
            return self.send_error(id, ErrorSpec::permission_denied()).await;
        }
        let response = Response {
            id,
            ok: true,
            error: None,
            result: Some(response::Result::Pong(Pong {
                client_time_ms: ping.client_time_ms,
                server_time_ms: now_ms(),
            })),
        };
        send_response(&self.out_tx, response).await
    }

    /// The level button `macro_id`, or the error that is sent for the request:
    /// not found, or not a level. None when the error was sent.
    async fn level_button(
        &mut self,
        id: u64,
        macro_id: &str,
    ) -> Result<Option<(String, LevelSpec)>, RouterError> {
        match self.macros.definition(macro_id) {
            None => {
                self.send_error(id, not_found_spec()).await?;
                Ok(None)
            }
            Some(MacroDefinition {
                kind: MacroKind::Level,
                level: Some(spec),
                id: found,
                ..
            }) => Ok(Some((found, spec))),
            Some(_) => {
                self.send_error(id, ErrorSpec::invalid_argument("Not a level button"))
                    .await?;
                Ok(None)
            }
        }
    }

    async fn set_timer(&mut self, id: u64, set: SetTimerRequest) -> Result<(), RouterError> {
        let length = std::time::Duration::from_millis(set.length_ms);
        match self.timers.set(&set.macro_id, &set.name, length) {
            Ok(()) => self.send_ack(id).await,
            Err(error) => self.send_error(id, timer_error_spec(error)).await,
        }
    }

    /// The button of one of a few `macro_id`, or the error that is sent for the
    /// request: not found, or not one of a few. None when the error was sent.
    async fn few_button(
        &mut self,
        id: u64,
        macro_id: &str,
    ) -> Result<Option<(String, FewSpec)>, RouterError> {
        match self.macros.definition(macro_id) {
            None => {
                self.send_error(id, not_found_spec()).await?;
                Ok(None)
            }
            Some(MacroDefinition {
                kind: MacroKind::Few,
                few: Some(spec),
                id: found,
                ..
            }) => Ok(Some((found, spec))),
            Some(_) => {
                self.send_error(
                    id,
                    ErrorSpec::invalid_argument("Not a button that picks one of a few"),
                )
                .await?;
                Ok(None)
            }
        }
    }

    async fn answer_level(
        &mut self,
        id: u64,
        answer: Result<(), LevelError>,
    ) -> Result<(), RouterError> {
        match answer {
            Ok(()) => self.send_ack(id).await,
            Err(error) => self.send_error(id, level_error_spec(&error)).await,
        }
    }

    async fn require_scope(&mut self, id: u64, scope: Scope) -> Result<bool, RouterError> {
        if self.has_scope(scope) {
            return Ok(true);
        }
        self.log_permission_denied(scope);
        self.send_error(id, ErrorSpec::permission_denied()).await?;
        Ok(false)
    }

    fn has_scope(&self, scope: Scope) -> bool {
        self.scopes.contains(&(scope as i32))
    }

    /// What this connection may see of the alerts.
    fn alert_rights(&self) -> Rights {
        Rights {
            chats: self.has_scope(Scope::ChatsRead),
            buttons: self.has_scope(Scope::MacrosRead),
        }
    }

    fn has_any_scope(&self) -> bool {
        self.scopes
            .iter()
            .any(|&number| number != Scope::Unspecified as i32)
    }

    fn log_permission_denied(&self, scope: Scope) {
        tracing::warn!(scope = ?scope, "permission denied");
    }

    async fn send_ack(&self, id: u64) -> Result<(), RouterError> {
        send_ack(&self.out_tx, id).await
    }

    async fn send_error(&self, id: u64, spec: ErrorSpec) -> Result<(), RouterError> {
        send_error_response(&self.out_tx, id, spec).await
    }
}

/// However a connection ends, the PC must not be left with a button down.
impl Drop for Router {
    fn drop(&mut self) {
        self.release_held_buttons();
        self.levels.connection_ended(self.connection);
    }
}

/// Token bucket that limits media control requests on one connection.
struct ControlRateLimiter {
    tokens: f64,
    updated: Instant,
}

impl ControlRateLimiter {
    fn new() -> Self {
        Self {
            tokens: MEDIA_CONTROL_BURST,
            updated: Instant::now(),
        }
    }

    fn allow(&mut self) -> bool {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.updated).as_secs_f64();
        self.updated = now;
        self.tokens = (self.tokens + elapsed * MEDIA_CONTROL_PER_SECOND).min(MEDIA_CONTROL_BURST);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ErrorSpec {
    code: &'static str,
    message: &'static str,
    retryable: bool,
}

impl ErrorSpec {
    fn permission_denied() -> Self {
        Self {
            code: "PERMISSION_DENIED",
            message: "Permission denied",
            retryable: false,
        }
    }

    fn invalid_argument(message: &'static str) -> Self {
        Self {
            code: "INVALID_ARGUMENT",
            message,
            retryable: false,
        }
    }

    fn not_held() -> Self {
        Self {
            code: "NOT_HELD",
            message: "Those keys are not held",
            retryable: false,
        }
    }

    fn press_failed() -> Self {
        Self::press_words("Couldn't press the keys on this PC")
    }

    /// A press that did not happen, in the words the press gives.
    fn press_words(message: &'static str) -> Self {
        Self {
            code: "INTERNAL",
            message,
            retryable: false,
        }
    }

    fn media_rate_limited() -> Self {
        Self {
            code: "RATE_LIMITED",
            message: "Too many media controls. Slow down.",
            retryable: true,
        }
    }
}

/// Fixed phone-facing text for media control failures. Raw backend errors are never echoed.
fn media_error_spec(error: &MediaError) -> ErrorSpec {
    match error {
        MediaError::Unsupported => ErrorSpec {
            code: "INVALID_ARGUMENT",
            message: "This media action is not supported on this PC.",
            retryable: false,
        },
        MediaError::InvalidArgument => ErrorSpec::invalid_argument("Invalid media control."),
        MediaError::NotFound => ErrorSpec {
            code: "NOT_FOUND",
            message: "Media player not found.",
            retryable: false,
        },
        MediaError::Unavailable(_) => ErrorSpec {
            code: "INTERNAL",
            message: "Media is not available right now.",
            retryable: true,
        },
    }
}

fn artwork_error_spec(error: &MediaError) -> ErrorSpec {
    match error {
        MediaError::NotFound => ErrorSpec {
            code: "NOT_FOUND",
            message: "Artwork not found.",
            retryable: false,
        },
        _ => ErrorSpec {
            code: "INTERNAL",
            message: "Artwork is not available right now.",
            retryable: true,
        },
    }
}

fn macro_icon_error_spec(error: &MacroError) -> ErrorSpec {
    match error {
        MacroError::NotFound(_) => ErrorSpec {
            code: "NOT_FOUND",
            message: "Icon not found.",
            retryable: false,
        },
        _ => ErrorSpec {
            code: "INTERNAL",
            message: "Icon is not available right now.",
            retryable: true,
        },
    }
}

fn usage_error_spec(error: &UsageError) -> ErrorSpec {
    match error {
        UsageError::ProviderNotFound(_) => ErrorSpec {
            code: "NOT_FOUND",
            message: "Provider not found",
            retryable: false,
        },
        UsageError::RateLimited { .. } => ErrorSpec {
            code: "RATE_LIMITED",
            message: "Refresh rate limited; try again shortly",
            retryable: true,
        },
        UsageError::FetchFailed(_) => ErrorSpec {
            code: "INTERNAL",
            message: "Provider refresh failed",
            retryable: true,
        },
        UsageError::Internal(_) => ErrorSpec {
            code: "INTERNAL",
            message: "Internal error",
            retryable: false,
        },
    }
}

fn not_found_spec() -> ErrorSpec {
    ErrorSpec {
        code: "NOT_FOUND",
        message: "Macro not found",
        retryable: false,
    }
}

fn level_error_spec(error: &LevelError) -> ErrorSpec {
    match error {
        LevelError::Invalid(message) => ErrorSpec::invalid_argument(message),
        LevelError::NotPlaying => ErrorSpec {
            code: "NOT_PLAYING",
            message: "Not playing",
            retryable: false,
        },
        LevelError::Failed => ErrorSpec {
            code: "INTERNAL",
            message: "Couldn't change the level on this PC",
            retryable: true,
        },
        // The output is not listed, or its port is not available: nothing was set.
        LevelError::NotThere => ErrorSpec {
            code: "NOT_THERE",
            message: "Not connected",
            retryable: false,
        },
    }
}

/// Sends the answer to a level request that was spawned off the connection.
async fn send_level_answer(
    out_tx: &mpsc::Sender<Message>,
    id: u64,
    answer: Result<(), LevelError>,
) -> Result<(), RouterError> {
    match answer {
        Ok(()) => send_ack(out_tx, id).await,
        Err(error) => send_error_response(out_tx, id, level_error_spec(&error)).await,
    }
}

fn macro_error_spec(error: &MacroError) -> ErrorSpec {
    match error {
        MacroError::NotFound(_) => ErrorSpec {
            code: "NOT_FOUND",
            message: "Macro not found",
            retryable: false,
        },
        MacroError::ConfirmRequired => ErrorSpec {
            code: "CONFIRM_REQUIRED",
            message: "Macro requires confirmation",
            retryable: false,
        },
        MacroError::Busy => ErrorSpec {
            code: "BUSY",
            message: "Macro is busy",
            retryable: true,
        },
        MacroError::Internal(_) | MacroError::InvalidConfig(_) => ErrorSpec {
            code: "INTERNAL",
            message: "Internal error",
            retryable: false,
        },
    }
}

fn parse_stream(number: i32) -> Option<Stream> {
    match Stream::try_from(number) {
        Ok(Stream::Usage) => Some(Stream::Usage),
        Ok(Stream::System) => Some(Stream::System),
        Ok(Stream::Macros) => Some(Stream::Macros),
        Ok(Stream::Media) => Some(Stream::Media),
        Ok(Stream::Config) => Some(Stream::Config),
        Ok(Stream::Chats) => Some(Stream::Chats),
        Ok(Stream::Timers) => Some(Stream::Timers),
        Ok(Stream::Alerts) => Some(Stream::Alerts),
        _ => None,
    }
}

/// The scope a stream needs. `None` for streams that carry no secrets.
fn scope_for_stream(stream: Stream) -> Option<Scope> {
    match stream {
        Stream::Usage => Some(Scope::UsageRead),
        Stream::System => Some(Scope::SystemRead),
        Stream::Macros => Some(Scope::MacrosRead),
        Stream::Media => Some(Scope::SystemRead),
        Stream::Config => None,
        Stream::Chats => Some(Scope::ChatsRead),
        Stream::Timers => Some(Scope::MacrosRead),
        // Every device may watch: the list it gets is what its rights allow.
        Stream::Alerts => None,
        Stream::Unspecified => Some(Scope::Unspecified),
    }
}

async fn send_ack(out_tx: &mpsc::Sender<Message>, id: u64) -> Result<(), RouterError> {
    let response = Response {
        id,
        ok: true,
        error: None,
        result: Some(response::Result::Ack(Ack {})),
    };
    send_response(out_tx, response).await
}

async fn send_error_response(
    out_tx: &mpsc::Sender<Message>,
    id: u64,
    spec: ErrorSpec,
) -> Result<(), RouterError> {
    send_error_with_message(out_tx, id, spec.code, spec.message, spec.retryable).await
}

async fn send_error_with_message(
    out_tx: &mpsc::Sender<Message>,
    id: u64,
    code: &str,
    message: &str,
    retryable: bool,
) -> Result<(), RouterError> {
    let response = Response {
        id,
        ok: false,
        error: Some(ProtocolError {
            code: code.to_string(),
            message: message.to_string(),
            retryable,
        }),
        result: None,
    };
    send_response(out_tx, response).await
}

/// Text for a `RATE_LIMITED` refresh error. The phone reads the wait from it.
fn rate_limited_message(retry_after_secs: u64) -> String {
    format!("Refresh rate limited; try again in {retry_after_secs}s.")
}

async fn send_response(
    out_tx: &mpsc::Sender<Message>,
    response: Response,
) -> Result<(), RouterError> {
    let envelope = Envelope {
        protocol_version: deck_protocol::PROTOCOL_VERSION,
        body: Some(envelope::Body::Response(response)),
    };
    out_tx
        .send(encode_message(&envelope))
        .await
        .map_err(|_| RouterError::Protocol("connection writer stopped"))
}

async fn send_event(out_tx: &mpsc::Sender<Message>, body: event::Body) -> Result<(), ()> {
    let envelope = Envelope {
        protocol_version: deck_protocol::PROTOCOL_VERSION,
        body: Some(envelope::Body::Event(Event { body: Some(body) })),
    };
    out_tx.send(encode_message(&envelope)).await.map_err(|_| ())
}

async fn forward_usage(
    mut rx: watch::Receiver<UsageSnapshot>,
    mut cancel: oneshot::Receiver<()>,
    out_tx: mpsc::Sender<Message>,
) {
    let initial = rx.borrow_and_update().clone();
    if send_event(&out_tx, event::Body::Usage(initial))
        .await
        .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            biased;
            _ = &mut cancel => return,
            changed = rx.changed() => {
                if changed.is_err() {
                    return;
                }
                let snapshot = rx.borrow_and_update().clone();
                if send_event(&out_tx, event::Body::Usage(snapshot)).await.is_err() {
                    return;
                }
            }
        }
    }
}

async fn forward_system(
    mut rx: watch::Receiver<Option<SystemSnapshot>>,
    mut cancel: oneshot::Receiver<()>,
    out_tx: mpsc::Sender<Message>,
) {
    let initial = rx.borrow_and_update().clone();
    if let Some(snapshot) = initial
        && send_event(&out_tx, event::Body::System(snapshot))
            .await
            .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            biased;
            _ = &mut cancel => return,
            changed = rx.changed() => {
                if changed.is_err() {
                    return;
                }
                let latest = rx.borrow_and_update().clone();
                let Some(snapshot) = latest else {
                    continue;
                };
                if send_event(&out_tx, event::Body::System(snapshot)).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// What a phone is told about each run: its state and error, never the text the program printed.
/// The PC window reads that text from the macro service itself.
fn without_run_output(mut list: MacroList) -> MacroList {
    for run in &mut list.runs {
        run.output_tail.clear();
    }
    list
}

/// Sends the buttons at once when they change, with the last known states of the
/// level buttons. The levels are read by the level service, while this forwarder
/// watches; a new reading makes a new list, so a slow sound tool never holds up a
/// change of a button.
async fn forward_macros(
    mut rx: watch::Receiver<MacroList>,
    mut cancel: oneshot::Receiver<()>,
    out_tx: mpsc::Sender<Message>,
    levels: LevelService,
) {
    let mut watch = levels.watch();
    let mut catalog = without_run_output(rx.borrow_and_update().clone());
    let mut sent: Option<MacroList> = None;
    loop {
        let list = with_level_states(&catalog, &watch.states.borrow());
        if sent.as_ref() != Some(&list) {
            if send_event(&out_tx, event::Body::MacroList(list.clone()))
                .await
                .is_err()
            {
                return;
            }
            sent = Some(list);
        }
        tokio::select! {
            biased;
            _ = &mut cancel => return,
            changed = rx.changed() => {
                if changed.is_err() {
                    return;
                }
                catalog = without_run_output(rx.borrow_and_update().clone());
            }
            changed = watch.states.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }
    }
}

/// The catalog with the states of its level buttons as last read. A state of a
/// button that is no longer in the catalog is left out.
fn with_level_states(catalog: &MacroList, readings: &[deck_protocol::MacroState]) -> MacroList {
    let mut list = catalog.clone();
    list.states.extend(
        readings
            .iter()
            .filter(|state| catalog.macros.iter().any(|m| m.id == state.macro_id))
            .cloned(),
    );
    list
}

/// Sends the alerts this device may see, as they are now, and again each time they change.
async fn forward_alerts(
    alerts: AlertService,
    device: String,
    rights: Rights,
    mut changes: watch::Receiver<u64>,
    mut cancel: oneshot::Receiver<()>,
    out_tx: mpsc::Sender<Message>,
) {
    // The list is sent when what this device sees changes, not at each change of the PC's list.
    let mut sent: Option<Vec<ShownAlert>> = None;
    loop {
        changes.borrow_and_update();
        let current = alerts.visible(&device, rights);
        if sent.as_ref() != Some(&current) {
            let list = alert_list(&current);
            if send_event(&out_tx, event::Body::AlertList(list))
                .await
                .is_err()
            {
                return;
            }
            sent = Some(current);
        }
        tokio::select! {
            biased;
            _ = &mut cancel => return,
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }
    }
}

/// The alerts as a device gets them: the fields of an alert and nothing more.
fn alert_list(alerts: &[ShownAlert]) -> AlertList {
    AlertList {
        alerts: alerts
            .iter()
            .map(|alert| Alert {
                id: alert.id,
                source: alert.source.clone(),
                what: alert.what.word().to_string(),
                name: alert.name.clone(),
                needs_you: alert.needs_you(),
                since_ms: alert.since_ms,
            })
            .collect(),
    }
}

/// Sends the timers as they are now, and again each time they change. The time left is
/// counted when each list is sent, so nothing is sent each second.
async fn forward_timers(
    timers: TimerService,
    mut changes: watch::Receiver<u64>,
    mut cancel: oneshot::Receiver<()>,
    out_tx: mpsc::Sender<Message>,
) {
    loop {
        changes.borrow_and_update();
        let list = event::Body::TimerList(timer_list(&timers.views()));
        if send_event(&out_tx, list).await.is_err() {
            return;
        }
        tokio::select! {
            biased;
            _ = &mut cancel => return,
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }
    }
}

/// The timers as a device gets them: the fields of a timer and nothing more.
fn timer_list(views: &[View]) -> TimerList {
    TimerList {
        timers: views
            .iter()
            .map(|view| Timer {
                macro_id: view.id.clone(),
                name: view.name.clone(),
                state: match view.phase {
                    Phase::Resting => TimerState::Resting,
                    Phase::Running => TimerState::Running,
                    Phase::Up => TimerState::Up,
                } as i32,
                length_ms: millis(view.length),
                left_ms: millis(view.left),
            })
            .collect(),
    }
}

fn millis(duration: std::time::Duration) -> u64 {
    duration.as_millis().min(u64::MAX as u128) as u64
}

fn timer_error_spec(error: TimerError) -> ErrorSpec {
    match error {
        TimerError::NotFound => not_found_spec(),
        TimerError::NotATimer => ErrorSpec::invalid_argument("Not a timer tile"),
        TimerError::Length => ErrorSpec::invalid_argument("A timer runs from 1 second to 24 hours"),
    }
}

/// Sends the AI chats each time the list changes, starting with the list as it is
/// now (an empty one when nothing is shown yet).
async fn forward_chats(
    mut watch: ChatWatch,
    mut cancel: oneshot::Receiver<()>,
    out_tx: mpsc::Sender<Message>,
) {
    let mut sent: Option<Vec<ChatView>> = None;
    loop {
        let current = watch.views.borrow_and_update().clone();
        if sent.as_ref() != Some(&current) {
            let list = event::Body::ChatList(chat_list(&current));
            if send_event(&out_tx, list).await.is_err() {
                return;
            }
            sent = Some(current);
        }
        tokio::select! {
            biased;
            _ = &mut cancel => return,
            changed = watch.views.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }
    }
}

/// The list as a device gets it: the four fields of a chat and nothing more.
fn chat_list(views: &[ChatView]) -> ChatList {
    ChatList {
        chats: views
            .iter()
            .map(|view| Chat {
                id: view.id,
                program: view.program.to_string(),
                title: view.title.clone(),
                state: view.state as i32,
                since_ms: view.since_ms,
            })
            .collect(),
    }
}

async fn forward_config(
    mut rx: watch::Receiver<HostConfig>,
    mut cancel: oneshot::Receiver<()>,
    out_tx: mpsc::Sender<Message>,
) {
    let initial = rx.borrow_and_update().clone();
    if send_event(&out_tx, event::Body::HostConfig(initial))
        .await
        .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            biased;
            _ = &mut cancel => return,
            changed = rx.changed() => {
                if changed.is_err() {
                    return;
                }
                let latest = rx.borrow_and_update().clone();
                if send_event(&out_tx, event::Body::HostConfig(latest)).await.is_err() {
                    return;
                }
            }
        }
    }
}

async fn forward_media(
    mut rx: watch::Receiver<Option<MediaSnapshotData>>,
    mut cancel: oneshot::Receiver<()>,
    out_tx: mpsc::Sender<Message>,
) {
    let initial = rx.borrow_and_update().clone();
    if let Some(snapshot) = initial
        && send_event(&out_tx, event::Body::Media(snapshot.to_proto()))
            .await
            .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            biased;
            _ = &mut cancel => return,
            changed = rx.changed() => {
                if changed.is_err() {
                    return;
                }
                let latest = rx.borrow_and_update().clone();
                let Some(snapshot) = latest else {
                    continue;
                };
                if send_event(&out_tx, event::Body::Media(snapshot.to_proto())).await.is_err() {
                    return;
                }
            }
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}
