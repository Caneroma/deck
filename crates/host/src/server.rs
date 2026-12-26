//! TLS WebSocket server, connection handshake, pairing/authentication, and
//! authenticated session plumbing.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use deck_protocol::{
    AuthResult, ClientAuth, Envelope, PairDecision, PairPending, PairRequest, Scope, ServerHello,
    envelope,
};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{FutureExt, SinkExt, StreamExt};
use prost::Message as _;
use rand::RngCore;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, broadcast, mpsc};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::{WebSocketStream, accept_async_with_config};

use crate::alerts::service::AlertService;
use crate::chats::ChatService;
use crate::connections::store::ConnectionsStore;
use crate::devices::{DeviceStore, DeviceSummary};
use crate::error::HostError;
pub use crate::error::ServerError;
use crate::identity::HostIdentity;
use crate::input::{HoldTimes, InputController};
use crate::layout::LayoutStore;
use crate::levels::{LevelService, LevelTools};
use crate::macros::MacroService;
use crate::media::MediaService;
use crate::pairing::{
    APPROVAL_TIMEOUT, ApprovalRequest, ClientKind, DepartureFlag, PairingApprover, PairingManager,
    VerifiedPairing, auth_signing_bytes, verify_device_signature,
};
use crate::power::PowerBackend;
use crate::router::{Router, RouterServices};
use crate::system::SystemService;
use crate::timers::TimerService;
use crate::usage::UsageService;
use crate::web::{self, PrefixedStream, Route, WebConfig};

const PROTOCOL_VERSION: u32 = deck_protocol::PROTOCOL_VERSION;
const TLS_ACCEPT_TIMEOUT: Duration = Duration::from_secs(5);
const WS_UPGRADE_TIMEOUT: Duration = Duration::from_secs(5);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_WEBSOCKET_SIZE: usize = 128 * 1024;
const OUTBOUND_CAPACITY: usize = 128;
const REVOCATION_CAPACITY: usize = 32;
const WRITER_FLUSH_TIMEOUT: Duration = Duration::from_millis(250);
/// A connection that holds a mouse button and says nothing for this long has lost it.
const HELD_BUTTON_SILENCE: Duration = Duration::from_secs(5);
/// A message that is not written to its device in this time, and the time its size
/// adds, means the device is gone. One that reads nothing for a few seconds and
/// goes on loses nothing.
const WRITE_LIMIT: Duration = Duration::from_secs(10);
/// A large message, like a picture, gets one more second for each of these bytes.
const BYTES_PER_EXTRA_SECOND: u64 = 32 * 1024;
/// How long a request that is under way may still send to a device that was removed.
const REMOVAL_GRACE: Duration = Duration::from_secs(1);
/// The WebSocket close code of a connection that the PC ended with Disconnect. The device
/// stays paired and its page does not connect again by itself (`docs/protocol.md`).
pub const CLOSE_DISCONNECTED_ON_PC: u16 = 4001;

/// Services and persistent state the server needs. `Server::new` takes
/// ownership and shares what connection tasks need.
pub struct ServerDeps {
    pub identity: HostIdentity,
    pub devices: DeviceStore,
    pub pairing: PairingManager,
    pub approver: Arc<dyn PairingApprover>,
    pub usage: UsageService,
    pub system: Arc<SystemService>,
    pub macros: MacroService,
    pub media: MediaService,
    pub input: InputController,
    pub layout: Arc<LayoutStore>,
    pub power: Arc<dyn PowerBackend>,
    /// The tools of the level buttons: this PC's, or the pretended ones of a dev host.
    pub levels: Arc<dyn LevelTools>,
    /// The AI chats: this PC's programs, or the pretended ones of a dev host and of tests.
    pub chats: ChatService,
    /// The timers of the timer tiles: they end and ring on this PC, whether or not a device watches.
    pub timers: TimerService,
    /// The alerts this PC keeps for all devices.
    pub alerts: AlertService,
    /// Browser client files and the `web.enabled` switch.
    pub web: WebConfig,
}

/// Handle for managing paired devices while the server runs. Removing a
/// device takes it out of the shared store, so it can no longer authenticate,
/// and every live connection that belongs to it is closed.
#[derive(Clone)]
pub struct DeviceAdmin {
    devices: Arc<std::sync::Mutex<DeviceStore>>,
    revoked: broadcast::Sender<String>,
    disconnected: broadcast::Sender<String>,
    sessions: Sessions,
    /// The connections of the alerts: a removed device leaves every list.
    connections: Arc<ConnectionsStore>,
}

/// A paired device as the window lists it: its id, its name and whether it has the AI chats right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub chats_read: bool,
    /// How many rights the device has; a device keeps at least one.
    pub rights: usize,
}

impl DeviceAdmin {
    /// Every paired device, in the order they were paired.
    pub fn paired_devices(&self) -> Vec<PairedDevice> {
        lock_devices(&self.devices)
            .list()
            .into_iter()
            .map(|record| PairedDevice {
                chats_read: record.scope_numbers.contains(&(Scope::ChatsRead as i32)),
                rights: record.scope_numbers.len(),
                id: record.device_id,
                name: record.name,
            })
            .collect()
    }

    /// Takes removed devices out of every connection's list. A save that fails is logged
    /// without any of the lists' content.
    fn forget_in_connections(&self, devices: &[String]) {
        if self.connections.forget_devices(devices).is_err() {
            tracing::warn!("connections file could not be saved after a device was removed");
        }
    }

    /// The ids of the devices with an open, signed-in connection now, in order.
    pub fn connected_device_ids(&self) -> Vec<String> {
        connected_ids(&self.sessions)
    }

    /// Ends every open connection of a device, as Disconnect on the PC does. Each
    /// connection closes with [`CLOSE_DISCONNECTED_ON_PC`]. The device stays paired:
    /// nothing is stored, and it may sign in again. Returns whether a connection was open.
    pub fn disconnect(&self, device_id: &str) -> bool {
        let was_open = lock_sessions(&self.sessions).contains_key(device_id);
        // With no connection open there is no receiver, which is fine.
        let _ = self.disconnected.send(device_id.to_string());
        tracing::info!("device disconnected on the PC");
        was_open
    }

    /// Remove a paired device. Returns `Ok(false)` when no device has that id.
    pub fn remove_device(&self, device_id: &str) -> Result<bool, HostError> {
        let removed = lock_devices(&self.devices).remove(device_id)?;
        if removed {
            self.forget_in_connections(&[device_id.to_string()]);
            // With no connection open there is no receiver, which is fine.
            let _ = self.revoked.send(device_id.to_string());
        }
        Ok(removed)
    }

    /// Remove every paired device. Each removed id is announced on the
    /// revocation channel, so its live connection closes. A burst larger than
    /// the channel capacity makes the receivers re-check the store, which is
    /// empty by then. Returns how many devices were removed.
    pub fn remove_all_devices(&self) -> Result<usize, HostError> {
        let removed = lock_devices(&self.devices).remove_all()?;
        let count = removed.len();
        self.forget_in_connections(&removed);
        for device_id in removed {
            // With no connection open there is no receiver, which is fine.
            let _ = self.revoked.send(device_id);
        }
        Ok(count)
    }

    /// Turn power controls on or off for one paired device. A grant or a
    /// revoke that changes the scope is announced on the revocation channel, so
    /// the live connection closes at once. The browser client reconnects and
    /// authenticates again with the new scope. Returns `Ok(false)` when no
    /// device has that id.
    pub fn set_power_control(&self, device_id: &str, enabled: bool) -> Result<bool, HostError> {
        self.set_rights(device_id, &[(Scope::SystemPower, enabled)])
    }

    /// Grant or revoke the AI chats right for one paired device. A grant or a revoke
    /// that changes the right is announced on the revocation channel, so the live
    /// connection closes (an empty list is sent first, when it watched the chats).
    /// The phone signs in again with the new right. Returns `Ok(false)` when no
    /// device has that id.
    pub fn set_chats_read(&self, device_id: &str, enabled: bool) -> Result<bool, HostError> {
        self.set_rights(device_id, &[(Scope::ChatsRead, enabled)])
    }

    /// Grants or revokes several rights of one paired device together. Its live
    /// connection is announced once, however many rights changed, so the phone
    /// signs in once and is not closed again by the next change. A right that is
    /// already as asked for is left alone. Returns `Ok(false)` when no device has
    /// that id.
    pub fn set_rights(&self, device_id: &str, rights: &[(Scope, bool)]) -> Result<bool, HostError> {
        let mut devices = lock_devices(&self.devices);
        let before = devices
            .get(device_id)
            .map(|record| record.scope_numbers.clone());
        let mut result = Ok(before.is_some());
        for (scope, enabled) in rights {
            match devices.set_scope(device_id, *scope, *enabled) {
                Ok(found) => result = Ok(found),
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        let after = devices
            .get(device_id)
            .map(|record| record.scope_numbers.clone());
        drop(devices);
        // A right changed before a failure still closes the connection: the store holds it.
        if before != after {
            // With no connection open there is no receiver, which is fine.
            let _ = self.revoked.send(device_id.to_string());
        }
        result
    }

    /// Groups of two or more paired devices that share a name. Each group lists
    /// the newest sighting first.
    pub fn duplicates(&self) -> Vec<Vec<DeviceSummary>> {
        lock_devices(&self.devices)
            .duplicate_groups()
            .iter()
            .map(|group| group.iter().map(DeviceSummary::from).collect())
            .collect()
    }

    /// Remove every device that is not the newest sighting of its name. The
    /// live connections of removed devices close. Returns how many were removed.
    pub fn remove_older_duplicates(&self) -> Result<usize, HostError> {
        let removed = lock_devices(&self.devices).remove_older_duplicates()?;
        let count = removed.len();
        for device_id in removed {
            // With no connection open there is no receiver, which is fine.
            let _ = self.revoked.send(device_id);
        }
        Ok(count)
    }
}

/// Deck TLS WebSocket server.
pub struct Server {
    identity: HostIdentity,
    devices: Arc<std::sync::Mutex<DeviceStore>>,
    revoked: broadcast::Sender<String>,
    disconnected: broadcast::Sender<String>,
    pairing: Arc<PairingManager>,
    approver: Arc<dyn PairingApprover>,
    usage: UsageService,
    system: Arc<SystemService>,
    macros: MacroService,
    media: MediaService,
    input: InputController,
    layout: Arc<LayoutStore>,
    power: Arc<dyn PowerBackend>,
    levels: LevelService,
    chats: ChatService,
    timers: TimerService,
    alerts: AlertService,
    web: WebConfig,
    /// Serializes pairing verification, host approval, device persistence, and
    /// token consumption so a single-use token can never admit two devices.
    pairing_gate: Mutex<()>,
    approval_timeout: Duration,
    hold_times: HoldTimes,
    /// How long a connection that holds a mouse button may say nothing.
    button_silence: Duration,
    /// How long one message to a device may take to be written.
    write_limit: Duration,
    /// The open signed-in connections of each device, for `DeviceAdmin`.
    sessions: Sessions,
}

impl Server {
    pub fn new(deps: ServerDeps) -> Self {
        let (revoked, _) = broadcast::channel(REVOCATION_CAPACITY);
        let (disconnected, _) = broadcast::channel(REVOCATION_CAPACITY);
        let levels = LevelService::new(deps.levels, Arc::new(deps.macros.clone()));
        Self {
            identity: deps.identity,
            devices: Arc::new(std::sync::Mutex::new(deps.devices)),
            revoked,
            disconnected,
            pairing: Arc::new(deps.pairing),
            approver: deps.approver,
            usage: deps.usage,
            system: deps.system,
            macros: deps.macros,
            media: deps.media,
            input: deps.input,
            layout: deps.layout,
            power: deps.power,
            levels,
            chats: deps.chats,
            timers: deps.timers,
            alerts: deps.alerts,
            web: deps.web,
            pairing_gate: Mutex::new(()),
            approval_timeout: APPROVAL_TIMEOUT,
            hold_times: HoldTimes::default(),
            button_silence: HELD_BUTTON_SILENCE,
            write_limit: WRITE_LIMIT,
            sessions: Sessions::default(),
        }
    }

    /// Wait this long for an answer to a pairing request instead of
    /// [`APPROVAL_TIMEOUT`]. For tests.
    pub fn with_approval_timeout(mut self, limit: Duration) -> Self {
        self.approval_timeout = limit;
        self
    }

    /// Level tools other than this PC's, for tests. The buttons are this server's.
    pub fn with_level_tools(mut self, tools: Arc<dyn LevelTools>) -> Self {
        self.levels = LevelService::new(tools, Arc::new(self.macros.clone()));
        self
    }

    /// The level service of this server: what this PC offers is asked from it.
    pub fn levels(&self) -> LevelService {
        self.levels.clone()
    }

    /// Let held keys go after `times` instead of the usual ones. For tests.
    pub fn with_hold_times(mut self, times: HoldTimes) -> Self {
        self.hold_times = times;
        self
    }

    /// Let a held mouse button go after `silence` instead of the usual time. For tests.
    pub fn with_button_silence(mut self, silence: Duration) -> Self {
        self.button_silence = silence;
        self
    }

    /// Give a device that takes nothing up after `limit` instead of the usual time. For tests.
    pub fn with_write_limit(mut self, limit: Duration) -> Self {
        self.write_limit = limit;
        self
    }

    /// Shared pairing manager for printing and rotating QR tokens.
    pub fn pairing(&self) -> Arc<PairingManager> {
        Arc::clone(&self.pairing)
    }

    /// Handle for removing paired devices. Take it before `serve` consumes the server.
    pub fn device_admin(&self) -> DeviceAdmin {
        DeviceAdmin {
            devices: Arc::clone(&self.devices),
            revoked: self.revoked.clone(),
            disconnected: self.disconnected.clone(),
            sessions: Arc::clone(&self.sessions),
            connections: self.alerts.connections_store(),
        }
    }

    fn device_exists(&self, device_id: &str) -> bool {
        lock_devices(&self.devices).get(device_id).is_some()
    }

    /// Build the TLS acceptor for the host identity.
    pub fn tls_acceptor(&self) -> Result<TlsAcceptor, HostError> {
        ensure_crypto_provider();
        let config = self.identity.tls_server_config()?;
        Ok(TlsAcceptor::from(Arc::new(config)))
    }

    /// Accept TLS WebSocket connections on `listener` until the task is
    /// aborted or the listener fails.
    pub async fn serve(self, listener: TcpListener) -> Result<(), ServerError> {
        let acceptor = self
            .tls_acceptor()
            .map_err(|error| ServerError::Tls(error.to_string()))?;
        let server = Arc::new(self);
        loop {
            let (stream, peer_addr) = listener.accept().await?;
            let server = Arc::clone(&server);
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                if let Err(error) = handle_connection(server, acceptor, stream, peer_addr).await {
                    tracing::debug!(%peer_addr, error = %error, "connection closed");
                }
            });
        }
    }
}

/// Install rustls's ring provider once per process; later calls are harmless.
pub fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let _ = provider.install_default();
    });
}

fn lock_devices(devices: &std::sync::Mutex<DeviceStore>) -> MutexGuard<'_, DeviceStore> {
    devices.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How many open connections each device has. A device leaves the map when its
/// last connection closes.
type Sessions = Arc<std::sync::Mutex<BTreeMap<String, usize>>>;

fn lock_sessions(sessions: &Sessions) -> MutexGuard<'_, BTreeMap<String, usize>> {
    sessions.lock().unwrap_or_else(PoisonError::into_inner)
}

fn connected_ids(sessions: &Sessions) -> Vec<String> {
    lock_sessions(sessions).keys().cloned().collect()
}

/// One open signed-in connection of a device. Dropping it closes the connection
/// in the count, so a connection that ends by any path is counted out.
struct SessionGuard {
    sessions: Sessions,
    device_id: String,
}

impl SessionGuard {
    fn open(sessions: &Sessions, device_id: &str) -> Self {
        *lock_sessions(sessions)
            .entry(device_id.to_owned())
            .or_insert(0) += 1;
        Self {
            sessions: Arc::clone(sessions),
            device_id: device_id.to_owned(),
        }
    }
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        let mut open = lock_sessions(&self.sessions);
        if let Some(count) = open.get_mut(&self.device_id) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.device_id);
            }
        }
    }
}

pub(crate) fn encode_message(envelope: &Envelope) -> Message {
    Message::Binary(envelope.encode_to_vec().into())
}

fn decode_envelope(bytes: &[u8]) -> Result<Envelope, ServerError> {
    Envelope::decode(bytes)
        .map_err(|error| ServerError::Protocol(format!("malformed envelope: {error}")))
}

/// The accepted TLS stream, with the request head bytes read ahead of the handshake.
type TlsIo = PrefixedStream<tokio_rustls::server::TlsStream<TcpStream>>;
type Sink = SplitSink<WebSocketStream<TlsIo>, Message>;
type Stream = SplitStream<WebSocketStream<TlsIo>>;

async fn handle_connection(
    server: Arc<Server>,
    acceptor: TlsAcceptor,
    tcp: TcpStream,
    peer_addr: std::net::SocketAddr,
) -> Result<(), ServerError> {
    let _ = tcp.set_nodelay(true);
    let mut tls = tokio::time::timeout(TLS_ACCEPT_TIMEOUT, acceptor.accept(tcp))
        .await
        .map_err(|_| ServerError::Tls("TLS accept timed out".into()))?
        .map_err(|error| ServerError::Tls(error.to_string()))?;

    let request = match tokio::time::timeout(WS_UPGRADE_TIMEOUT, web::read_request(&mut tls)).await
    {
        Ok(Ok(request)) => request,
        Ok(Err(error)) => {
            if let Some(response) = error.response() {
                let _ = web::write_response(&mut tls, &response, false).await;
            }
            tracing::debug!(%peer_addr, error = ?error, "request head rejected");
            return Ok(());
        }
        Err(_) => {
            tracing::debug!(%peer_addr, "request head timed out");
            return Ok(());
        }
    };
    let client_kind = match web::route(&request.head, &server.web) {
        Route::Respond(response) => {
            let head_only = request.head.method == "HEAD";
            let _ = web::write_response(&mut tls, &response, head_only).await;
            return Ok(());
        }
        Route::WebSocket(kind) => kind,
    };

    let websocket = accept_websocket(
        PrefixedStream::new(request.buffered, tls),
        WS_UPGRADE_TIMEOUT,
    )
    .await?;
    let (mut ws_sink, mut ws_stream) = websocket.split();

    let mut server_nonce = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut server_nonce);
    let hello = Envelope {
        protocol_version: PROTOCOL_VERSION,
        body: Some(envelope::Body::ServerHello(ServerHello {
            protocol_version: PROTOCOL_VERSION,
            host_id: server.identity.host_id.clone(),
            host_name: server.identity.host_name.clone(),
            server_nonce: server_nonce.to_vec(),
            server_time_ms: now_ms(),
        })),
    };
    ws_sink
        .send(encode_message(&hello))
        .await
        .map_err(|error| ServerError::WebSocket(error.to_string()))?;

    let first_bytes =
        match tokio::time::timeout(HANDSHAKE_TIMEOUT, read_binary(&mut ws_stream)).await {
            Ok(Ok(Some(bytes))) => bytes,
            Ok(Ok(None)) => return Ok(()),
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                tracing::debug!(%peer_addr, "handshake timed out");
                let _ = ws_sink.close().await;
                return Ok(());
            }
        };
    let first = match decode_envelope(&first_bytes) {
        Ok(envelope) => envelope,
        Err(error) => {
            let _ = ws_sink.close().await;
            return Err(error);
        }
    };
    if first.protocol_version != PROTOCOL_VERSION {
        let _ = ws_sink.close().await;
        return Err(ServerError::Protocol(
            "unsupported envelope protocol version".into(),
        ));
    }

    match first.body {
        Some(envelope::Body::PairRequest(request)) => {
            let result = handle_pair(
                &server,
                &mut ws_sink,
                &mut ws_stream,
                peer_addr,
                request,
                &server_nonce,
                client_kind,
            )
            .await;
            let _ = ws_sink.close().await;
            result
        }
        Some(envelope::Body::ClientAuth(auth)) => {
            // Subscribe before the store check so a removal that lands after
            // the check is still seen by this connection.
            let revoked = server.revoked.subscribe();
            let disconnects = server.disconnected.subscribe();
            let device_id = auth.device_id.clone();
            let Some(scopes) = handle_auth(&server, &mut ws_sink, auth, &server_nonce).await?
            else {
                let _ = ws_sink.close().await;
                return Ok(());
            };
            let _session = SessionGuard::open(&server.sessions, &device_id);
            run_authenticated(
                server,
                ws_sink,
                ws_stream,
                scopes,
                Revocation {
                    device_id,
                    events: revoked,
                    disconnects,
                },
            )
            .await
        }
        _ => {
            let _ = ws_sink.close().await;
            Err(ServerError::Protocol(
                "unexpected first handshake envelope".into(),
            ))
        }
    }
}

async fn accept_websocket<S>(
    stream: S,
    timeout: Duration,
) -> Result<WebSocketStream<S>, ServerError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut config = WebSocketConfig::default();
    config.max_message_size = Some(MAX_WEBSOCKET_SIZE);
    config.max_frame_size = Some(MAX_WEBSOCKET_SIZE);
    match tokio::time::timeout(timeout, accept_async_with_config(stream, Some(config))).await {
        Ok(Ok(websocket)) => Ok(websocket),
        Ok(Err(error)) => Err(ServerError::Handshake(error.to_string())),
        Err(_) => Err(ServerError::Handshake("WebSocket upgrade timed out".into())),
    }
}

async fn read_binary(stream: &mut Stream) -> Result<Option<Vec<u8>>, ServerError> {
    loop {
        match stream.next().await {
            None => return Ok(None),
            Some(Err(error)) => return Err(ServerError::WebSocket(error.to_string())),
            Some(Ok(Message::Binary(data))) => return Ok(Some(data.to_vec())),
            Some(Ok(Message::Close(_))) => return Ok(None),
            Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => continue,
            Some(Ok(Message::Text(_))) => {
                return Err(ServerError::Protocol("text frames are not accepted".into()));
            }
            Some(Ok(_)) => {
                return Err(ServerError::Protocol("unsupported websocket frame".into()));
            }
        }
    }
}

async fn send_envelope_sink(sink: &mut Sink, envelope: &Envelope) -> Result<(), ServerError> {
    sink.send(encode_message(envelope))
        .await
        .map_err(|error| ServerError::WebSocket(error.to_string()))
}

/// The refusal for a code that is wrong, expired or already used. It never says which check failed.
const CODE_REFUSED: &str = "Pairing code invalid or expired";

/// The refusal when nobody answers on the PC within the approval timeout.
const NO_ANSWER: &str = "No answer on the PC. Try again.";

/// What a wait on the PC came to: the answer, or the device moving first.
enum Watched<T> {
    Done(T),
    /// The device sent anything, or its connection ended.
    Left,
}

/// Waits for `waiting`, and meanwhile watches the device. Once it sends
/// anything but a ping, or closes, it has left: a phone says nothing after its
/// request, so the wait ends there.
async fn watch_device<T>(stream: &mut Stream, waiting: impl Future<Output = T>) -> Watched<T> {
    tokio::pin!(waiting);
    tokio::select! {
        done = &mut waiting => Watched::Done(done),
        _moved = read_binary(stream) => Watched::Left,
    }
}

/// Checks the code and the signature. A failure is refused on the spot and
/// gives `None`.
async fn check_request(
    server: &Server,
    sink: &mut Sink,
    peer_addr: std::net::SocketAddr,
    request: &PairRequest,
    server_nonce: &[u8; 32],
) -> Result<Option<VerifiedPairing>, ServerError> {
    match server
        .pairing
        .verify_request(request, server_nonce, SystemTime::now())
    {
        Ok(verified) => Ok(Some(verified)),
        Err(error) => {
            tracing::warn!(%peer_addr, reason = ?error, "pairing request rejected");
            send_pair_decision(sink, false, "", Vec::new(), CODE_REFUSED).await?;
            Ok(None)
        }
    }
}

async fn handle_pair(
    server: &Arc<Server>,
    sink: &mut Sink,
    stream: &mut Stream,
    peer_addr: std::net::SocketAddr,
    request: PairRequest,
    server_nonce: &[u8; 32],
    kind: ClientKind,
) -> Result<(), ServerError> {
    // A wrong, used or old code is refused at once, even while the PC asks about another device.
    if check_request(server, sink, peer_addr, &request, server_nonce)
        .await?
        .is_none()
    {
        return Ok(());
    }

    let pending = Envelope {
        protocol_version: PROTOCOL_VERSION,
        body: Some(envelope::Body::PairPending(PairPending {})),
    };
    send_envelope_sink(sink, &pending).await?;

    // Waiting in line: the device may leave meanwhile, and then gets no card.
    let _gate = match watch_device(stream, server.pairing_gate.lock()).await {
        Watched::Done(gate) => gate,
        Watched::Left => {
            tracing::info!("pairing request dropped: the device left while queued");
            return Ok(());
        }
    };
    // Its turn: the code can have been used meanwhile, so it is checked again.
    let Some(verified) = check_request(server, sink, peer_addr, &request, server_nonce).await?
    else {
        return Ok(());
    };

    // A device that left in the same moment its turn came gets no card.
    if read_binary(stream).now_or_never().is_some() {
        tracing::info!("pairing request dropped: the device left while queued");
        return Ok(());
    }

    let approver = Arc::clone(&server.approver);
    let replaces = lock_devices(&server.devices)
        .find_by_name(&verified.device_name)
        .first()
        .map(DeviceSummary::from);
    // The two minutes start when the card shows, not while the device queued.
    let deadline = Instant::now() + server.approval_timeout;
    let departed = DepartureFlag::default();
    let approval_request = ApprovalRequest {
        device_name: verified.device_name.clone(),
        scopes: verified.scopes.clone(),
        remote_addr: Some(peer_addr.to_string()),
        kind,
        replaces,
        deadline,
        departed: departed.clone(),
    };
    // The approver's thread cannot be cancelled, so from the deadline on its
    // answer is ignored, whatever it is. Once the device has left, nothing
    // more is waited for, and the approver is told to stop.
    let answer = tokio::time::timeout_at(
        deadline.into(),
        tokio::task::spawn_blocking(move || approver.approve(&approval_request)),
    );
    let approved = match watch_device(stream, answer).await {
        Watched::Left => {
            departed.set_left();
            tracing::info!("pairing request dropped: the device left");
            return Ok(());
        }
        Watched::Done(Ok(result)) if Instant::now() < deadline => result.unwrap_or(false),
        Watched::Done(_) => {
            tracing::info!(device_name = ?verified.device_name, "pairing request timed out");
            send_pair_decision(sink, false, "", Vec::new(), NO_ANSWER).await?;
            return Ok(());
        }
    };
    if !approved {
        tracing::info!(device_name = ?verified.device_name, "pairing denied on host");
        send_pair_decision(sink, false, "", Vec::new(), "Denied on host").await?;
        return Ok(());
    }
    // Last look: a device that left at the same moment as the answer pairs nothing.
    if read_binary(stream).now_or_never().is_some() {
        departed.set_left();
        tracing::info!(device_name = ?verified.device_name, "pairing request dropped: the device left");
        return Ok(());
    }

    let added = lock_devices(&server.devices).add_replacing_name(
        verified.device_name.clone(),
        verified.public_key_der.clone(),
        &verified.scopes,
    );
    let record = match added {
        Ok(outcome) => {
            for old in &outcome.removed {
                // With no connection open there is no receiver, which is fine.
                let _ = server.revoked.send(old.device_id.clone());
            }
            outcome.record
        }
        Err(error) => {
            tracing::error!(
                device_name = ?verified.device_name,
                error = %error,
                "failed to persist paired device"
            );
            send_pair_decision(sink, false, "", Vec::new(), "Pairing failed").await?;
            return Ok(());
        }
    };

    server.pairing.consume_token(&request.token);
    tracing::info!(
        device_name = ?record.name,
        device_id = ?record.device_id,
        "pairing accepted"
    );
    send_pair_decision(
        sink,
        true,
        &record.device_id,
        record.scope_numbers.clone(),
        "",
    )
    .await?;
    Ok(())
}

async fn send_pair_decision(
    sink: &mut Sink,
    accepted: bool,
    device_id: &str,
    granted_scopes: Vec<i32>,
    reason: &str,
) -> Result<(), ServerError> {
    let envelope = Envelope {
        protocol_version: PROTOCOL_VERSION,
        body: Some(envelope::Body::PairDecision(PairDecision {
            accepted,
            device_id: device_id.to_string(),
            granted_scopes,
            reason: reason.to_string(),
        })),
    };
    send_envelope_sink(sink, &envelope).await
}

async fn handle_auth(
    server: &Arc<Server>,
    sink: &mut Sink,
    auth: ClientAuth,
    server_nonce: &[u8; 32],
) -> Result<Option<Vec<i32>>, ServerError> {
    let record = { lock_devices(&server.devices).get(&auth.device_id).cloned() };
    let Some(record) = record else {
        tracing::warn!(device_id = ?auth.device_id, reason = "unknown device", "authentication failed");
        send_auth_failure(sink).await?;
        return Ok(None);
    };

    let client_nonce: [u8; 32] = match auth.client_nonce.as_slice().try_into() {
        Ok(nonce) => nonce,
        Err(_) => {
            tracing::warn!(device_id = ?auth.device_id, reason = "invalid nonce length", "authentication failed");
            send_auth_failure(sink).await?;
            return Ok(None);
        }
    };
    if !(8..=128).contains(&auth.signature.len()) {
        tracing::warn!(device_id = ?auth.device_id, reason = "invalid signature length", "authentication failed");
        send_auth_failure(sink).await?;
        return Ok(None);
    }

    let message = auth_signing_bytes(&auth.device_id, server_nonce, &client_nonce);
    if let Err(error) = verify_device_signature(&record.public_key_der, &message, &auth.signature) {
        tracing::warn!(device_id = ?auth.device_id, reason = ?error, "authentication failed");
        send_auth_failure(sink).await?;
        return Ok(None);
    }

    // Recording the sighting is best effort: a failed write must not block the phone.
    if let Err(error) = lock_devices(&server.devices).touch_last_seen(&auth.device_id, now_ms()) {
        tracing::warn!(device_id = ?auth.device_id, error = %error, "could not record last seen");
    }

    let result = Envelope {
        protocol_version: PROTOCOL_VERSION,
        body: Some(envelope::Body::AuthResult(AuthResult {
            ok: true,
            granted_scopes: record.scope_numbers.clone(),
            reason: String::new(),
            server_time_ms: now_ms(),
        })),
    };
    send_envelope_sink(sink, &result).await?;
    Ok(Some(record.scope_numbers))
}

async fn send_auth_failure(sink: &mut Sink) -> Result<(), ServerError> {
    let result = Envelope {
        protocol_version: PROTOCOL_VERSION,
        body: Some(envelope::Body::AuthResult(AuthResult {
            ok: false,
            granted_scopes: Vec::new(),
            reason: "Authentication failed".to_string(),
            server_time_ms: now_ms(),
        })),
    };
    send_envelope_sink(sink, &result).await
}

/// The device an authenticated connection belongs to, and the stream of
/// device removals it listens to.
struct Revocation {
    device_id: String,
    events: broadcast::Receiver<String>,
    disconnects: broadcast::Receiver<String>,
}

/// Why a signed-in connection ends from the PC's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Removed,
    Disconnected,
}

async fn run_authenticated(
    server: Arc<Server>,
    ws_sink: Sink,
    mut ws_stream: Stream,
    scopes: Vec<i32>,
    mut revocation: Revocation,
) -> Result<(), ServerError> {
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(OUTBOUND_CAPACITY);
    let mut ws_sink = ws_sink;
    let write_limit = server.write_limit;
    // The writer is the only one that empties the queue. When it stops, the queue
    // closes: every wait for room in it ends, here and in every forwarder.
    let mut writer = tokio::spawn(async move {
        while let Some(message) = out_rx.recv().await {
            let size_adds = Duration::from_secs(message.len() as u64 / BYTES_PER_EXTRA_SECOND);
            match tokio::time::timeout(write_limit + size_adds, ws_sink.send(message)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => break,
                // The device takes nothing: a close frame would wait for it too.
                Err(_) => return,
            }
        }
        drop(out_rx);
        let _ = ws_sink.close().await;
    });

    let mut router = Router::new(
        RouterServices {
            usage: server.usage.clone(),
            system: Arc::clone(&server.system),
            macros: server.macros.clone(),
            media: server.media.clone(),
            input: server.input.clone(),
            layout: Arc::clone(&server.layout),
            power: Arc::clone(&server.power),
            levels: server.levels.clone(),
            chats: server.chats.clone(),
            timers: server.timers.clone(),
            alerts: server.alerts.clone(),
        },
        scopes,
        out_tx.clone(),
    )
    .with_device(&revocation.device_id)
    .with_hold_times(server.hold_times);

    // The close code sent with the end of this connection, when the PC ended it.
    let mut closing = None;
    let result = loop {
        let next = tokio::select! {
            biased;
            ending = wait_for_ending(&server, &mut revocation) => {
                if ending == Ending::Removed {
                    log_removed(&revocation.device_id);
                } else {
                    closing = Some(CLOSE_DISCONNECTED_ON_PC);
                }
                break Ok(());
            }
            // The writer has stopped: the device takes nothing, or its connection broke.
            () = out_tx.closed() => break Ok(()),
            next = ws_stream.next() => next,
            // Rebuilt on every turn of the loop, so any message restarts the wait.
            () = tokio::time::sleep(server.button_silence), if router.holds_button() => {
                router.release_held_buttons();
                continue;
            }
        };
        let message = match next {
            None => break Ok(()),
            Some(Err(error)) => break Err(ServerError::WebSocket(error.to_string())),
            Some(Ok(message)) => message,
        };

        // Taking a message can wait for room in the queue to the device. A removal
        // and a held button must not wait with it.
        let holds = router.holds_button();
        let mut taking = std::pin::pin!(take_message(&mut router, &out_tx, message));
        let time_left = tokio::select! {
            biased;
            ending = wait_for_ending(&server, &mut revocation) => {
                if ending == Ending::Removed {
                    log_removed(&revocation.device_id);
                } else {
                    closing = Some(CLOSE_DISCONNECTED_ON_PC);
                }
                REMOVAL_GRACE
            }
            () = tokio::time::sleep(server.button_silence), if holds => {
                tracing::info!(
                    device_id = ?revocation.device_id,
                    "a device holds a button and takes nothing; closing connection"
                );
                Duration::ZERO
            }
            end = &mut taking => match end {
                Some(end) => break end,
                None => continue,
            },
        };
        // The request is not dropped half way, as a key may be pressed and not yet
        // remembered. Closing the queue ends a wait for room, and the rest runs out.
        if tokio::time::timeout(time_left, &mut taking).await.is_err() {
            writer.abort();
            let _ = taking.await;
        }
        break Ok(());
    };

    // Nothing stays down on the PC while the last things are sent.
    router.release_held();
    router.end_chats().await;
    drop(router);
    if let Some(code) = closing {
        let frame = CloseFrame {
            code: CloseCode::from(code),
            reason: "".into(),
        };
        let _ = tokio::time::timeout(
            WRITER_FLUSH_TIMEOUT,
            out_tx.send(Message::Close(Some(frame))),
        )
        .await;
    }
    drop(out_tx);
    // Give the writer a moment to send a close frame, then stop it. A handle
    // that finished in time is not polled again: it panics when polled twice.
    if tokio::time::timeout(WRITER_FLUSH_TIMEOUT, &mut writer)
        .await
        .is_err()
    {
        writer.abort();
        let _ = writer.await;
    }
    result
}

/// Acts on one message of a signed-in device. Some when the connection ends with it.
async fn take_message(
    router: &mut Router,
    out_tx: &mpsc::Sender<Message>,
    message: Message,
) -> Option<Result<(), ServerError>> {
    match message {
        Message::Binary(data) => {
            let envelope = match decode_envelope(&data) {
                Ok(envelope) => envelope,
                Err(error) => return Some(Err(error)),
            };
            let handled = router.handle(envelope).await;
            handled
                .err()
                .map(|error| Err(ServerError::Protocol(error.to_string())))
        }
        Message::Close(_) => Some(Ok(())),
        Message::Ping(payload) => {
            let gone = out_tx.send(Message::Pong(payload)).await.is_err();
            gone.then_some(Ok(()))
        }
        Message::Pong(_) => None,
        Message::Text(_) => Some(Err(ServerError::Protocol(
            "text frames are not accepted".into(),
        ))),
        _ => Some(Err(ServerError::Protocol(
            "unsupported websocket frame".into(),
        ))),
    }
}

fn log_removed(device_id: &str) {
    tracing::info!(device_id = ?device_id, "paired device removed; closing connection");
}

/// Completes once this connection's device has been removed. Lagged
/// notifications re-check the store, so a dropped message cannot leave a
/// removed device connected.
async fn wait_for_ending(server: &Server, revocation: &mut Revocation) -> Ending {
    let Revocation {
        device_id,
        events,
        disconnects,
    } = revocation;
    tokio::select! {
        () = wait_for_revocation(server, device_id, events) => Ending::Removed,
        () = wait_for_disconnect(device_id, disconnects) => Ending::Disconnected,
    }
}

async fn wait_for_revocation(
    server: &Server,
    device_id: &str,
    events: &mut broadcast::Receiver<String>,
) {
    loop {
        match events.recv().await {
            Ok(removed) if removed == device_id => return,
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => {
                if !server.device_exists(device_id) {
                    return;
                }
            }
            Err(broadcast::error::RecvError::Closed) => {
                std::future::pending::<()>().await;
            }
        }
    }
}

/// Completes once Disconnect was asked for this connection's device. A lagged
/// channel cannot say which ask was missed, so it waits on for the next one.
async fn wait_for_disconnect(device_id: &str, asks: &mut broadcast::Receiver<String>) {
    loop {
        match asks.recv().await {
            Ok(asked) if asked == device_id => return,
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => {
                std::future::pending::<()>().await;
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

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    #[test]
    fn device_admin_lists_duplicates_and_announces_pruned_ids() {
        let dir = tempfile::tempdir().expect("temp dir");
        let key = STANDARD.encode([9u8]);
        let json = format!(
            r#"[{{"device_id":"older","name":"Pixel 9","public_key_der":"{key}","scope_numbers":[1],"paired_at_ms":1000,"last_seen_ms":2000}},{{"device_id":"newer","name":"pixel 9","public_key_der":"{key}","scope_numbers":[1],"paired_at_ms":1500,"last_seen_ms":9000}},{{"device_id":"solo","name":"Tablet","public_key_der":"{key}","scope_numbers":[1],"paired_at_ms":1500}}]"#
        );
        std::fs::write(dir.path().join("devices.json"), json).expect("write devices file");
        let store = DeviceStore::load(dir.path()).expect("load");
        let (revoked, mut revocations) = broadcast::channel(8);
        let admin = DeviceAdmin {
            devices: Arc::new(std::sync::Mutex::new(store)),
            revoked,
            disconnected: broadcast::channel(8).0,
            sessions: Sessions::default(),
            connections: Arc::new(ConnectionsStore::load(None)),
        };

        let groups = admin.duplicates();
        assert_eq!(groups.len(), 1);
        let ids: Vec<&str> = groups[0].iter().map(|d| d.device_id.as_str()).collect();
        assert_eq!(ids, vec!["newer", "older"]);
        assert_eq!(groups[0][1].last_seen_ms, Some(2000));

        assert_eq!(admin.remove_older_duplicates().expect("prune"), 1);
        assert_eq!(revocations.try_recv().expect("older announced"), "older");
        assert!(
            revocations.try_recv().is_err(),
            "only the pruned id is announced"
        );
        assert!(admin.duplicates().is_empty());

        let reloaded = DeviceStore::load(dir.path()).expect("reload");
        let mut left: Vec<String> = reloaded.list().into_iter().map(|d| d.device_id).collect();
        left.sort();
        assert_eq!(left, vec!["newer".to_string(), "solo".to_string()]);
    }

    #[test]
    fn open_sessions_count_each_device_once_until_its_last_connection_closes() {
        let sessions: Sessions = Arc::default();
        let first = SessionGuard::open(&sessions, "phone");
        let second = SessionGuard::open(&sessions, "phone");
        let tablet = SessionGuard::open(&sessions, "tablet");
        assert_eq!(connected_ids(&sessions), ["phone", "tablet"]);
        // The phone has a second connection open, so it is still connected.
        drop(second);
        assert_eq!(connected_ids(&sessions), ["phone", "tablet"]);
        drop(first);
        assert_eq!(connected_ids(&sessions), ["tablet"]);
        drop(tablet);
        assert!(connected_ids(&sessions).is_empty());
    }

    #[test]
    fn set_power_control_announces_grants_and_revokes_that_change_the_scope() {
        let dir = tempfile::tempdir().expect("temp dir");
        let key = STANDARD.encode([9u8]);
        let json = format!(
            r#"[{{"device_id":"phone","name":"Pixel 9","public_key_der":"{key}","scope_numbers":[1],"paired_at_ms":1000}}]"#
        );
        std::fs::write(dir.path().join("devices.json"), json).expect("write devices file");
        let store = DeviceStore::load(dir.path()).expect("load");
        let (revoked, mut revocations) = broadcast::channel(8);
        let admin = DeviceAdmin {
            devices: Arc::new(std::sync::Mutex::new(store)),
            revoked,
            disconnected: broadcast::channel(8).0,
            sessions: Sessions::default(),
            connections: Arc::new(ConnectionsStore::load(None)),
        };

        assert!(!admin.set_power_control("missing", true).expect("grant"));
        assert!(
            revocations.try_recv().is_err(),
            "absent device announces nothing"
        );

        assert!(admin.set_power_control("phone", true).expect("grant"));
        assert_eq!(revocations.try_recv().expect("grant announced"), "phone");

        assert!(
            admin
                .set_power_control("phone", true)
                .expect("repeat grant")
        );
        assert!(
            revocations.try_recv().is_err(),
            "unchanged grant announces nothing"
        );

        assert!(admin.set_power_control("phone", false).expect("revoke"));
        assert_eq!(revocations.try_recv().expect("revoke announced"), "phone");

        assert!(
            admin
                .set_power_control("phone", false)
                .expect("repeat revoke")
        );
        assert!(
            revocations.try_recv().is_err(),
            "unchanged revoke announces nothing"
        );
    }

    #[test]
    fn set_chats_read_announces_only_changes_of_the_chats_right() {
        let dir = tempfile::tempdir().expect("temp dir");
        let key = STANDARD.encode([9u8]);
        let json = format!(
            r#"[{{"device_id":"phone","name":"Pixel 9","public_key_der":"{key}","scope_numbers":[1],"paired_at_ms":1000}}]"#
        );
        std::fs::write(dir.path().join("devices.json"), json).expect("write devices file");
        let store = DeviceStore::load(dir.path()).expect("load");
        let (revoked, mut revocations) = broadcast::channel(8);
        let admin = DeviceAdmin {
            devices: Arc::new(std::sync::Mutex::new(store)),
            revoked,
            disconnected: broadcast::channel(8).0,
            sessions: Sessions::default(),
            connections: Arc::new(ConnectionsStore::load(None)),
        };

        assert!(!admin.set_chats_read("missing", true).expect("grant"));
        assert!(
            revocations.try_recv().is_err(),
            "absent device announces nothing"
        );

        assert!(admin.set_chats_read("phone", true).expect("grant"));
        assert_eq!(revocations.try_recv().expect("grant announced"), "phone");
        assert!(admin.set_chats_read("phone", true).expect("repeat grant"));
        assert!(
            revocations.try_recv().is_err(),
            "unchanged grant announces nothing"
        );

        assert!(admin.set_chats_read("phone", false).expect("revoke"));
        assert_eq!(revocations.try_recv().expect("revoke announced"), "phone");
        let stored = admin.devices.lock().expect("devices");
        let record = stored.get("phone").expect("the phone is still paired");
        assert!(!record.scope_numbers.contains(&(Scope::ChatsRead as i32)));
        assert!(record.scope_numbers.contains(&1), "other rights stay");
    }

    #[test]
    fn set_rights_announces_one_change_for_all_the_rights_it_changes() {
        let dir = tempfile::tempdir().expect("temp dir");
        let key = STANDARD.encode([9u8]);
        let json = format!(
            r#"[{{"device_id":"phone","name":"Pixel 9","public_key_der":"{key}","scope_numbers":[1],"paired_at_ms":1000}}]"#
        );
        std::fs::write(dir.path().join("devices.json"), json).expect("write devices file");
        let store = DeviceStore::load(dir.path()).expect("load");
        let (revoked, mut revocations) = broadcast::channel(8);
        let admin = DeviceAdmin {
            devices: Arc::new(std::sync::Mutex::new(store)),
            revoked,
            disconnected: broadcast::channel(8).0,
            sessions: Sessions::default(),
            connections: Arc::new(ConnectionsStore::load(None)),
        };
        let both = [(Scope::SystemPower, true), (Scope::ChatsRead, true)];

        assert!(!admin.set_rights("missing", &both).expect("absent"));
        assert!(
            revocations.try_recv().is_err(),
            "absent device announces nothing"
        );

        // Two rights granted at once close the live connection once, not once per right.
        assert!(admin.set_rights("phone", &both).expect("grant both"));
        assert_eq!(revocations.try_recv().expect("announced"), "phone");
        assert!(
            revocations.try_recv().is_err(),
            "one announcement for both rights"
        );
        {
            let stored = admin.devices.lock().expect("devices");
            let scopes = &stored.get("phone").expect("paired").scope_numbers;
            assert!(scopes.contains(&(Scope::SystemPower as i32)));
            assert!(scopes.contains(&(Scope::ChatsRead as i32)));
        }

        assert!(admin.set_rights("phone", &both).expect("repeat"));
        assert!(
            revocations.try_recv().is_err(),
            "unchanged rights announce nothing"
        );

        assert!(
            admin
                .set_rights("phone", &[(Scope::ChatsRead, false)])
                .expect("revoke chats")
        );
        assert_eq!(revocations.try_recv().expect("announced"), "phone");
        let stored = admin.devices.lock().expect("devices");
        let scopes = &stored.get("phone").expect("paired").scope_numbers;
        assert!(!scopes.contains(&(Scope::ChatsRead as i32)));
        assert!(
            scopes.contains(&(Scope::SystemPower as i32)),
            "the other right stays"
        );
    }

    #[tokio::test]
    async fn websocket_upgrade_times_out_when_http_request_never_arrives() {
        let (server_side, _client_side) = tokio::io::duplex(1024);
        let started = std::time::Instant::now();
        let result = accept_websocket(server_side, Duration::from_millis(25)).await;
        let error = match result {
            Ok(_) => panic!("upgrade without an HTTP request must time out"),
            Err(error) => error,
        };
        match error {
            ServerError::Handshake(message) => assert!(message.contains("timed out")),
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
