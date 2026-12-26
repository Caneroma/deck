mod common;

use std::sync::Arc;
use std::time::Duration;
#[cfg(unix)]
use std::time::SystemTime;

#[cfg(unix)]
use common::pair_client;
use common::{
    DeviceCreds, Harness, HostOptions, PrePairedDevice, TestClient, all_scopes,
    authenticate_client, envelope as make_envelope, scope_numbers, start_harness,
};
use deck_host::input::InputCall;
use deck_host::macros::probes;
use deck_host::macros::{MacroRegistry, MacroStore};
use deck_host::media::MockMediaBackend;
use deck_host::power::{FakePowerBackend, PowerAction as HostPowerAction, PowerError};
use deck_protocol::{
    Event, GetMacroIconRequest, GetMediaArtworkRequest, MediaAction, MediaControlRequest,
    MediaSnapshot, PlaybackState, PowerAction, ProtocolError, RepeatMode, Request, Response, Scope,
    Stream, SwitchState, SystemPowerRequest, SystemSnapshot, UnwatchRequest, UsageSnapshot,
    WatchRequest, envelope, event, input_event, request, response,
};
#[cfg(unix)]
use deck_protocol::{MacroList, MacroRun, MacroRunState};

fn expect_ack(response: Response) {
    assert!(response.ok, "expected Ack, got error {:?}", response.error);
    assert!(response.error.is_none());
    assert!(
        matches!(response.result, Some(response::Result::Ack(_))),
        "expected Ack result, got {:?}",
        response.result
    );
}

fn expect_error(response: Response, code: &str) -> ProtocolError {
    assert!(!response.ok, "expected error response ok=false");
    assert!(
        response.result.is_none(),
        "error response must not carry a result"
    );
    let error = response.error.expect("error response has ProtocolError");
    assert_eq!(error.code, code);
    assert!(!error.message.is_empty());
    error
}

fn usage_event(event: Event) -> UsageSnapshot {
    match event.body {
        Some(event::Body::Usage(usage)) => usage,
        other => panic!("expected usage event, got {other:?}"),
    }
}

fn system_event(event: Event) -> SystemSnapshot {
    match event.body {
        Some(event::Body::System(system)) => system,
        other => panic!("expected system event, got {other:?}"),
    }
}

#[cfg(unix)]
fn macro_list_event(event: Event) -> MacroList {
    match event.body {
        Some(event::Body::MacroList(list)) => list,
        other => panic!("expected macro list event, got {other:?}"),
    }
}

#[cfg(unix)]
fn run_id_from(response: Response) -> String {
    assert!(
        response.ok,
        "expected RunMacro ack, got {:?}",
        response.error
    );
    match response.result {
        Some(response::Result::RunAck(ack)) => {
            assert!(!ack.run_id.is_empty());
            ack.run_id
        }
        other => panic!("expected RunMacro ack, got {other:?}"),
    }
}

async fn watch(client: &mut TestClient, id: u64, stream: Stream) {
    let response = client
        .send_request(
            id,
            request::Body::Watch(WatchRequest {
                stream: stream as i32,
            }),
        )
        .await;
    expect_ack(response);
}

async fn unwatch(client: &mut TestClient, id: u64, stream: Stream) {
    let response = client
        .send_request(
            id,
            request::Body::Unwatch(UnwatchRequest {
                stream: stream as i32,
            }),
        )
        .await;
    expect_ack(response);
    client.clear_pending_events();
}

async fn harness_with_device(scopes: &[Scope]) -> (Harness, DeviceCreds, String) {
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Test Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: scopes.to_vec(),
        }),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    (harness, creds, device_id)
}

async fn connect_authenticated(
    harness: &Harness,
    creds: &DeviceCreds,
    device_id: &str,
) -> TestClient {
    let mut client = harness.connect().await;
    let auth = authenticate_client(&mut client, creds, device_id).await;
    assert!(auth.ok, "auth failed: {}", auth.reason);
    client
}

#[cfg(unix)]
async fn wait_for_macro_finish(
    client: &mut TestClient,
    run_id: &str,
) -> (Vec<MacroRunState>, MacroRun) {
    let mut states = Vec::new();
    loop {
        let list = macro_list_event(client.recv_event().await);
        if let Some(run) = list.runs.iter().find(|run| run.run_id == run_id) {
            let state = MacroRunState::try_from(run.state).expect("valid run state");
            if states.last() != Some(&state) {
                states.push(state);
            }
            if state != MacroRunState::Running {
                return (states, run.clone());
            }
        }
    }
}

#[tokio::test]
async fn watch_and_events_flow() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Usage).await;
    let initial = usage_event(client.recv_event().await);
    assert_eq!(initial.providers.len(), 3);
    let mut ids: Vec<&str> = initial.providers.iter().map(|p| p.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, vec!["antigravity", "claude", "opencode"]);
    assert!(initial.fetched_at_ms > 0);

    let updated = usage_event(client.recv_event().await);
    assert!(
        updated.fetched_at_ms > initial.fetched_at_ms,
        "expected a newer snapshot on poll change"
    );
    assert_eq!(updated.providers.len(), 3);
}

#[tokio::test]
async fn refresh_updates_watched_usage() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Usage).await;
    let before = usage_event(client.recv_event().await);

    let response = client
        .send_request(
            2,
            request::Body::RefreshUsage(deck_protocol::RefreshUsageRequest {
                provider_id: "opencode".to_string(),
            }),
        )
        .await;
    expect_ack(response);

    let mut saw_newer = false;
    for _ in 0..8 {
        let snapshot = usage_event(client.recv_event().await);
        if snapshot.fetched_at_ms > before.fetched_at_ms {
            assert!(snapshot.providers.iter().any(|p| p.id == "opencode"));
            assert_eq!(snapshot.providers.len(), 3);
            saw_newer = true;
            break;
        }
    }
    assert!(saw_newer, "expected a newer usage snapshot after refresh");
}

#[tokio::test]
async fn usage_watcher_count_is_exact_across_watch_unwatch_and_disconnect() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    assert_eq!(harness.usage.watcher_count(), 0);

    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    watch(&mut client, 1, Stream::Usage).await;
    assert_eq!(harness.usage.watcher_count(), 1);

    // Watching again replaces the forwarder and must not add a second count.
    watch(&mut client, 2, Stream::Usage).await;
    assert_eq!(harness.usage.watcher_count(), 1);

    unwatch(&mut client, 3, Stream::Usage).await;
    assert_eq!(harness.usage.watcher_count(), 0);

    watch(&mut client, 4, Stream::Usage).await;
    assert_eq!(harness.usage.watcher_count(), 1);

    let mut second = connect_authenticated(&harness, &creds, &device_id).await;
    watch(&mut second, 1, Stream::Usage).await;
    assert_eq!(harness.usage.watcher_count(), 2);

    drop(client);
    wait_for_watcher_count(&harness, 1).await;
    drop(second);
    wait_for_watcher_count(&harness, 0).await;
}

async fn wait_for_watcher_count(harness: &Harness, expected: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while harness.usage.watcher_count() != expected {
        assert!(
            tokio::time::Instant::now() < deadline,
            "watcher count stuck at {} (expected {expected})",
            harness.usage.watcher_count()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn refresh_errors_map_to_safe_protocol_errors() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::RefreshUsage(deck_protocol::RefreshUsageRequest {
                provider_id: "opencode".to_string(),
            }),
        )
        .await;
    expect_ack(response);

    let response = client
        .send_request(
            2,
            request::Body::RefreshUsage(deck_protocol::RefreshUsageRequest {
                provider_id: "opencode".to_string(),
            }),
        )
        .await;
    let error = expect_error(response, "RATE_LIMITED");
    assert!(error.retryable);
    let wait = error
        .message
        .strip_prefix("Refresh rate limited; try again in ")
        .and_then(|rest| rest.strip_suffix("s."))
        .and_then(|secs| secs.parse::<u64>().ok());
    assert!(
        wait.is_some_and(|secs| secs >= 1),
        "unexpected RATE_LIMITED message {:?}",
        error.message
    );

    let response = client
        .send_request(
            3,
            request::Body::RefreshUsage(deck_protocol::RefreshUsageRequest {
                provider_id: "does_not_exist".to_string(),
            }),
        )
        .await;
    let error = expect_error(response, "NOT_FOUND");
    assert!(!error.retryable);
    assert!(!error.message.contains("does_not_exist"));
}

struct FailingUsageAdapter;

#[async_trait::async_trait]
impl deck_host::usage::UsageAdapter for FailingUsageAdapter {
    fn provider_id(&self) -> &'static str {
        "broken"
    }

    fn display_name(&self) -> &'static str {
        "Broken Provider"
    }

    fn poll_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    async fn fetch(
        &self,
    ) -> Result<deck_host::usage::ProviderReading, deck_host::usage::UsageFetchError> {
        Err(deck_host::usage::UsageFetchError::Transient(
            "sensitive-provider-error".to_string(),
        ))
    }
}

#[tokio::test]
async fn refresh_fetch_failure_maps_to_retryable_internal_without_leaking_error() {
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        adapters: Some(vec![Box::new(FailingUsageAdapter)]),
        pre_paired: Some(PrePairedDevice {
            name: "Refresh Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: all_scopes(),
        }),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    let response = client
        .send_request(
            1,
            request::Body::RefreshUsage(deck_protocol::RefreshUsageRequest {
                provider_id: "broken".to_string(),
            }),
        )
        .await;
    let error = expect_error(response, "INTERNAL");
    assert!(error.retryable);
    assert_eq!(error.message, "Provider refresh failed");
    assert!(!error.message.contains("sensitive-provider-error"));
}

#[tokio::test]
async fn watch_replaces_and_unwatch_stops_streams() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Usage).await;
    let first = usage_event(client.recv_event().await);
    assert_eq!(first.providers.len(), 3);

    // Watching the same stream again replaces the forwarder rather than
    // duplicating it: each published snapshot should arrive once.
    watch(&mut client, 2, Stream::Usage).await;
    client.clear_pending_events();
    let mut usage_timestamps = Vec::new();
    for _ in 0..6 {
        usage_timestamps.push(usage_event(client.recv_event().await).fetched_at_ms);
    }
    let tail = &usage_timestamps[usage_timestamps.len() - 4..];
    assert!(
        tail.windows(2).all(|pair| pair[0] < pair[1]),
        "duplicate or out-of-order usage events after duplicate Watch: {usage_timestamps:?}"
    );

    unwatch(&mut client, 3, Stream::Usage).await;
    client.expect_no_event(Duration::from_millis(150)).await;

    // Unwatch on a non-watched stream is a harmless Ack.
    unwatch(&mut client, 4, Stream::Usage).await;

    // SYSTEM forwards current value and updates, and stops when unwatched.
    watch(&mut client, 5, Stream::System).await;
    client.clear_pending_events();
    let initial_system = system_event(client.recv_event().await);
    assert_eq!(initial_system.hostname, "deck-dev");
    let updated_system = system_event(client.recv_event().await);
    assert!(updated_system.timestamp_ms >= initial_system.timestamp_ms);

    unwatch(&mut client, 6, Stream::System).await;
    client.expect_no_event(Duration::from_millis(120)).await;

    // Watching SYSTEM again resumes pushes with a fresh initial value.
    watch(&mut client, 7, Stream::System).await;
    client.clear_pending_events();
    let resumed_initial = system_event(client.recv_event().await);
    let resumed_update = system_event(client.recv_event().await);
    assert!(resumed_update.timestamp_ms >= resumed_initial.timestamp_ms);
}

#[tokio::test]
async fn streams_are_latest_value_and_ordered() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Usage).await;
    let initial_usage = usage_event(client.recv_event().await);
    let mut usage_times = vec![initial_usage.fetched_at_ms];
    let mut system_times = Vec::new();

    watch(&mut client, 2, Stream::System).await;

    while usage_times.len() < 5 || system_times.len() < 4 {
        match client.recv_event().await.body {
            Some(event::Body::Usage(snapshot)) => {
                assert_eq!(snapshot.providers.len(), 3);
                usage_times.push(snapshot.fetched_at_ms);
            }
            Some(event::Body::System(snapshot)) => {
                system_times.push(snapshot.timestamp_ms);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    assert!(
        usage_times.windows(2).all(|pair| pair[0] < pair[1]),
        "usage snapshots out of order: {usage_times:?}"
    );
    assert!(
        system_times.windows(2).all(|pair| pair[0] <= pair[1]),
        "system timestamps decreased: {system_times:?}"
    );
}

#[tokio::test]
async fn enforces_scopes() {
    let scopes = vec![Scope::UsageRead];
    let (harness, creds, device_id) = harness_with_device(&scopes).await;
    let mut client = harness.connect().await;
    let auth = authenticate_client(&mut client, &creds, &device_id).await;
    assert!(auth.ok);
    assert_eq!(auth.granted_scopes, scope_numbers(&scopes));

    watch(&mut client, 1, Stream::Usage).await;
    let _ = usage_event(client.recv_event().await);
    unwatch(&mut client, 2, Stream::Usage).await;

    let response = client
        .send_request(
            3,
            request::Body::Watch(WatchRequest {
                stream: Stream::System as i32,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");
    let response = client
        .send_request(
            4,
            request::Body::Watch(WatchRequest {
                stream: Stream::Macros as i32,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");
    let response = client
        .send_request(
            5,
            request::Body::Unwatch(UnwatchRequest {
                stream: Stream::System as i32,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");

    // RefreshUsage needs USAGE_READ, which this device has.
    let response = client
        .send_request(
            6,
            request::Body::RefreshUsage(deck_protocol::RefreshUsageRequest {
                provider_id: "opencode".to_string(),
            }),
        )
        .await;
    expect_ack(response);

    // RunMacro requires MACROS_RUN.
    let response = client
        .send_request(
            7,
            request::Body::RunMacro(deck_protocol::RunMacroRequest {
                macro_id: "anything".to_string(),
                confirm_acknowledged: true,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");

    // InputEvent without INPUT_CONTROL is dropped silently: no response, no
    // sink call.
    client
        .send_input(input_event::Body::PointerMove(deck_protocol::PointerMove {
            dx: 5,
            dy: 6,
        }))
        .await;
    client
        .send_input(input_event::Body::TextInput(deck_protocol::TextInput {
            text: "secret text".to_string(),
        }))
        .await;
    client
        .send_input(input_event::Body::DesktopAction(
            deck_protocol::DesktopAction {
                action: deck_protocol::DesktopActionKind::ShowDesktop as i32,
            },
        ))
        .await;
    client.expect_no_event(Duration::from_millis(100)).await;
    assert!(harness.input_sink.calls().is_empty());
    assert_eq!(
        harness
            .desktop
            .count(deck_protocol::DesktopActionKind::ShowDesktop),
        0
    );

    // Ping only needs an authenticated device with any scope.
    let pong = client
        .send_request(
            8,
            request::Body::Ping(deck_protocol::PingRequest { client_time_ms: 42 }),
        )
        .await;
    assert!(pong.ok);
    assert!(matches!(
        pong.result,
        Some(response::Result::Pong(deck_protocol::Pong {
            client_time_ms: 42,
            ..
        }))
    ));

    // A device without USAGE_READ is denied usage watches and refreshes.
    let (system_harness, system_creds, system_device_id) =
        harness_with_device(&[Scope::SystemRead]).await;
    let mut system_client =
        connect_authenticated(&system_harness, &system_creds, &system_device_id).await;
    let response = system_client
        .send_request(
            1,
            request::Body::Watch(WatchRequest {
                stream: Stream::Usage as i32,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");
    let response = system_client
        .send_request(
            2,
            request::Body::RefreshUsage(deck_protocol::RefreshUsageRequest {
                provider_id: String::new(),
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");
    let response = system_client
        .send_request(
            3,
            request::Body::RunMacro(deck_protocol::RunMacroRequest {
                macro_id: "anything".to_string(),
                confirm_acknowledged: false,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");

    watch(&mut system_client, 4, Stream::System).await;
    let _ = system_event(system_client.recv_event().await);
    unwatch(&mut system_client, 5, Stream::System).await;
}

#[tokio::test]
async fn invalid_requests_map_to_invalid_argument() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    for (id, stream) in [(1, 0), (2, 99), (3, -1)] {
        let response = client
            .send_request(id, request::Body::Watch(WatchRequest { stream }))
            .await;
        expect_error(response, "INVALID_ARGUMENT");
    }
    for (id, stream) in [(10, 0), (11, 99)] {
        let response = client
            .send_request(id, request::Body::Unwatch(UnwatchRequest { stream }))
            .await;
        expect_error(response, "INVALID_ARGUMENT");
    }

    client
        .send_envelope(&make_envelope(envelope::Body::Request(Request {
            id: 20,
            body: None,
        })))
        .await;
    let response = client.recv_response(20).await;
    expect_error(response, "INVALID_ARGUMENT");

    // An unexpected envelope body after authentication closes the connection.
    client
        .send_envelope(&make_envelope(envelope::Body::PairPending(
            deck_protocol::PairPending {},
        )))
        .await;
    client.expect_closed().await;
}

#[tokio::test]
async fn ping_and_input_flow() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::Ping(deck_protocol::PingRequest {
                client_time_ms: 123_456_789,
            }),
        )
        .await;
    assert!(response.ok);
    match response.result {
        Some(response::Result::Pong(pong)) => {
            assert_eq!(pong.client_time_ms, 123_456_789);
            assert!(pong.server_time_ms > 0);
        }
        other => panic!("expected Pong, got {other:?}"),
    }

    client
        .send_input(input_event::Body::PointerMove(deck_protocol::PointerMove {
            dx: -12,
            dy: 34,
        }))
        .await;
    client
        .send_input(input_event::Body::PointerButton(
            deck_protocol::PointerButton {
                button: deck_protocol::MouseButton::Left as i32,
                pressed: true,
            },
        ))
        .await;
    client
        .send_input(input_event::Body::PointerButton(
            deck_protocol::PointerButton {
                button: deck_protocol::MouseButton::Right as i32,
                pressed: false,
            },
        ))
        .await;
    client
        .send_input(input_event::Body::PointerScroll(
            deck_protocol::PointerScroll { dx: 2, dy: -3 },
        ))
        .await;
    client
        .send_input(input_event::Body::KeyChord(deck_protocol::KeyChord {
            modifiers: vec![
                deck_protocol::Modifier::Ctrl as i32,
                deck_protocol::Modifier::Shift as i32,
            ],
            key: "a".to_string(),
        }))
        .await;
    client
        .send_input(input_event::Body::TextInput(deck_protocol::TextInput {
            text: "héllo, 世界".to_string(),
        }))
        .await;

    // A following Ping is processed after the inline input frames.
    let pong = client
        .send_request(
            2,
            request::Body::Ping(deck_protocol::PingRequest { client_time_ms: 7 }),
        )
        .await;
    assert!(pong.ok);

    assert_eq!(
        harness.input_sink.calls(),
        vec![
            InputCall::PointerMove(-12, 34),
            InputCall::PointerButton(1, true),
            InputCall::PointerButton(2, false),
            InputCall::PointerScroll(2, -3),
            InputCall::KeyChord(vec![1, 3], "a".to_string()),
            InputCall::Text("héllo, 世界".to_string()),
        ]
    );

    // Invalid events are dropped silently and do not reach the sink or
    // generate responses.
    client
        .send_input(input_event::Body::KeyChord(deck_protocol::KeyChord {
            modifiers: Vec::new(),
            key: "F1".to_string(),
        }))
        .await;
    client
        .send_input(input_event::Body::TextInput(deck_protocol::TextInput {
            text: String::new(),
        }))
        .await;
    client
        .send_input(input_event::Body::TextInput(deck_protocol::TextInput {
            text: "x".repeat(4097),
        }))
        .await;
    let pong = client
        .send_request(
            3,
            request::Body::Ping(deck_protocol::PingRequest { client_time_ms: 8 }),
        )
        .await;
    assert!(pong.ok);
    assert_eq!(harness.input_sink.calls().len(), 6);
}

#[tokio::test]
async fn malformed_and_oversized_frames_close_connection() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;

    let mut malformed = connect_authenticated(&harness, &creds, &device_id).await;
    malformed.send_raw_binary(vec![0xff, 0xff, 0xff]).await;
    malformed.expect_closed().await;

    let mut oversized = connect_authenticated(&harness, &creds, &device_id).await;
    oversized.send_raw_binary(vec![0u8; 128 * 1024 + 1]).await;
    oversized.expect_closed().await;

    let mut text = connect_authenticated(&harness, &creds, &device_id).await;
    text.send_raw_text("not a protobuf envelope").await;
    text.expect_closed().await;

    let mut wrong_version = connect_authenticated(&harness, &creds, &device_id).await;
    let mut request = make_envelope(envelope::Body::Request(Request {
        id: 1,
        body: Some(request::Body::Ping(deck_protocol::PingRequest {
            client_time_ms: 1,
        })),
    }));
    request.protocol_version = 2;
    wrong_version.send_envelope(&request).await;
    wrong_version.expect_closed().await;
}

#[cfg(unix)]
const MACRO_TOML: &str = r##"
[[macros]]
id = "echo_macro"
label = "Echo Macro"
description = "Echo output"
group = "Tests"
icon = ">_"
color = "#5EEAD4"
confirm = false
command = "sh"
args = ["-c", "echo macro-ok"]
timeout_secs = 10

[[macros]]
id = "confirm_echo"
label = "Confirm Echo"
description = "Needs confirmation"
group = "Tests"
icon = ">_"
color = "#60A5FA"
confirm = true
command = "sh"
args = ["-c", "sleep 0.2; echo confirmed"]
timeout_secs = 10
"##;

#[cfg(unix)]
#[tokio::test]
async fn run_macro_flow() {
    let registry = MacroRegistry::from_toml(MACRO_TOML).expect("valid macros");
    let creds = DeviceCreds::generate();
    let scopes = vec![Scope::MacrosRead, Scope::MacrosRun];
    let harness = start_harness(HostOptions {
        macros: Some(registry),
        pre_paired: Some(PrePairedDevice {
            name: "Macro Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: scopes.clone(),
        }),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Macros).await;
    let catalog = macro_list_event(client.recv_event().await);
    assert_eq!(catalog.macros.len(), 2);
    assert!(catalog.runs.is_empty());
    let confirm = catalog
        .macros
        .iter()
        .find(|m| m.id == "confirm_echo")
        .expect("confirm macro metadata");
    assert_eq!(confirm.label, "Confirm Echo");
    assert!(confirm.confirm);
    assert_eq!(confirm.color, "#60A5FA");
    let echo = catalog
        .macros
        .iter()
        .find(|m| m.id == "echo_macro")
        .expect("echo macro metadata");
    assert!(!echo.confirm);

    let response = client
        .send_request(
            2,
            request::Body::RunMacro(deck_protocol::RunMacroRequest {
                macro_id: "confirm_echo".to_string(),
                confirm_acknowledged: false,
            }),
        )
        .await;
    let error = expect_error(response, "CONFIRM_REQUIRED");
    assert!(!error.retryable);
    assert_eq!(error.message, "Macro requires confirmation");

    let response = client
        .send_request(
            3,
            request::Body::RunMacro(deck_protocol::RunMacroRequest {
                macro_id: "confirm_echo".to_string(),
                confirm_acknowledged: true,
            }),
        )
        .await;
    let run_id = run_id_from(response);

    let (states, run) = wait_for_macro_finish(&mut client, &run_id).await;
    assert_eq!(
        states,
        vec![MacroRunState::Running, MacroRunState::Succeeded],
        "expected RUNNING then SUCCEEDED events"
    );
    assert_eq!(run.run_id, run_id);
    assert_eq!(run.macro_id, "confirm_echo");
    assert_eq!(run.macro_label, "Confirm Echo");
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert_eq!(run.exit_code, Some(0));
    assert!(run.finished_at_ms >= run.started_at_ms);
    assert!(
        run.output_tail.is_empty(),
        "printed output never reaches a phone"
    );
    assert!(run.error.is_empty());

    let response = client
        .send_request(
            4,
            request::Body::RunMacro(deck_protocol::RunMacroRequest {
                macro_id: "missing".to_string(),
                confirm_acknowledged: true,
            }),
        )
        .await;
    let error = expect_error(response, "NOT_FOUND");
    assert!(!error.retryable);
    assert_eq!(error.message, "Macro not found");
    assert!(!error.message.contains("missing"));
}

#[cfg(unix)]
const FAILING_OUTPUT_TOML: &str = r##"
[[macros]]
id = "loud_failure"
label = "Loud Failure"
description = "Prints a line, then fails"
group = "Tests"
icon = ">_"
color = "#5EEAD4"
confirm = false
command = "sh"
args = ["-c", "echo printed-line; exit 3"]
timeout_secs = 10
"##;

/// A phone gets a failed run's state and its error, never what the program printed. The PC
/// window reads the printed text from the macro service itself.
#[cfg(unix)]
#[tokio::test]
async fn run_output_never_reaches_phones() {
    let registry = MacroRegistry::from_toml(FAILING_OUTPUT_TOML).expect("valid macros");
    let creds = DeviceCreds::generate();
    let scopes = vec![Scope::MacrosRead, Scope::MacrosRun];
    let harness = start_harness(HostOptions {
        macros: Some(registry),
        pre_paired: Some(PrePairedDevice {
            name: "Output Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: scopes.clone(),
        }),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Macros).await;
    let _catalog = macro_list_event(client.recv_event().await);

    let response = client
        .send_request(
            2,
            request::Body::RunMacro(deck_protocol::RunMacroRequest {
                macro_id: "loud_failure".to_string(),
                confirm_acknowledged: false,
            }),
        )
        .await;
    let run_id = run_id_from(response);

    let (states, run) = wait_for_macro_finish(&mut client, &run_id).await;
    assert_eq!(states.last(), Some(&MacroRunState::Failed));
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert!(!run.error.is_empty(), "the error still reaches the phone");
    assert!(
        run.output_tail.is_empty(),
        "printed output never reaches a phone"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn multi_device_fanout() {
    const FANOUT_TOML: &str = r##"
[[macros]]
id = "fanout"
label = "Fanout"
description = "Fanout test macro"
group = "Tests"
icon = ">_"
color = "#4ADE80"
confirm = false
command = "sh"
args = ["-c", "sleep 0.2; echo fanout-ok"]
timeout_secs = 10
"##;
    let registry = MacroRegistry::from_toml(FANOUT_TOML).expect("valid fanout macro");
    let harness = start_harness(HostOptions {
        macros: Some(registry),
        ..HostOptions::default()
    })
    .await;
    let scopes = vec![Scope::MacrosRead, Scope::MacrosRun];
    let mut clients = Vec::new();
    for name in ["Phone A", "Phone B"] {
        let creds = DeviceCreds::generate();
        let token = harness.pairing.rotate_token(SystemTime::now()).token;
        let mut pairing_client = harness.connect().await;
        let decision = pair_client(&mut pairing_client, &creds, &token, name, &scopes).await;
        assert!(decision.accepted, "pairing failed: {}", decision.reason);
        pairing_client.expect_closed().await;
        let mut client = harness.connect().await;
        let auth = authenticate_client(&mut client, &creds, &decision.device_id).await;
        assert!(auth.ok, "auth failed: {}", auth.reason);
        clients.push(client);
    }
    let mut first = clients.remove(0);
    let mut second = clients.remove(0);

    watch(&mut first, 100, Stream::Macros).await;
    let first_catalog = macro_list_event(first.recv_event().await);
    assert_eq!(first_catalog.macros.len(), 1);
    watch(&mut second, 200, Stream::Macros).await;
    let second_catalog = macro_list_event(second.recv_event().await);
    assert_eq!(second_catalog.macros.len(), 1);

    let response = first
        .send_request(
            1,
            request::Body::RunMacro(deck_protocol::RunMacroRequest {
                macro_id: "fanout".to_string(),
                confirm_acknowledged: false,
            }),
        )
        .await;
    let run_id = run_id_from(response);

    let (states_first, run_first) = wait_for_macro_finish(&mut first, &run_id).await;
    let (states_second, run_second) = wait_for_macro_finish(&mut second, &run_id).await;
    let expected = vec![MacroRunState::Running, MacroRunState::Succeeded];
    assert_eq!(states_first, expected);
    assert_eq!(states_second, expected);
    assert_eq!(run_first.run_id, run_second.run_id);
    assert_eq!(run_first.state, MacroRunState::Succeeded as i32);
    assert_eq!(run_second.state, MacroRunState::Succeeded as i32);
    // Both phones get the state; the printed text stays on the PC.
    assert!(run_first.output_tail.is_empty());
    assert!(run_second.output_tail.is_empty());
}

// Media stream, controls, and artwork.

fn media_event(event: Event) -> MediaSnapshot {
    match event.body {
        Some(event::Body::Media(snapshot)) => snapshot,
        other => panic!("expected media event, got {other:?}"),
    }
}

fn media_control(action: MediaAction) -> request::Body {
    request::Body::MediaControl(MediaControlRequest {
        action: action as i32,
        ..MediaControlRequest::default()
    })
}

async fn control_media(client: &mut TestClient, id: u64, body: request::Body) -> Response {
    client.send_request(id, body).await
}

/// Read media events until one satisfies `predicate`, or fail after a few.
async fn next_media_matching(
    client: &mut TestClient,
    predicate: impl Fn(&MediaSnapshot) -> bool,
) -> MediaSnapshot {
    for _ in 0..12 {
        let snapshot = media_event(client.recv_event().await);
        if predicate(&snapshot) {
            return snapshot;
        }
    }
    panic!("no matching media snapshot arrived");
}

async fn wait_for_media_watchers(harness: &Harness, expected: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while harness.media.watcher_count() != expected {
        assert!(
            tokio::time::Instant::now() < deadline,
            "media watcher count stuck at {} (expected {expected})",
            harness.media.watcher_count()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn watching_media_yields_the_current_snapshot_and_follows_controls() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Media).await;
    let first = media_event(client.recv_event().await);
    assert!(first.available);
    assert!(first.unavailable_reason.is_empty());
    assert_eq!(first.title, "Simulated Track One");
    assert_eq!(first.players.len(), 2);
    assert_eq!(first.active_player_id, "spotify");
    assert_eq!(first.artwork_id.len(), 16);
    assert_eq!(first.state, PlaybackState::Playing as i32);

    let response = control_media(&mut client, 2, media_control(MediaAction::Pause)).await;
    expect_ack(response);
    let paused = next_media_matching(&mut client, |snapshot| {
        snapshot.state == PlaybackState::Paused as i32
    })
    .await;
    assert_eq!(paused.title, "Simulated Track One");
}

#[tokio::test]
async fn media_stream_and_artwork_need_system_read() {
    let (harness, creds, device_id) =
        harness_with_device(&[Scope::UsageRead, Scope::InputControl]).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::Watch(WatchRequest {
                stream: Stream::Media as i32,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");

    let response = client
        .send_request(
            2,
            request::Body::GetMediaArtwork(GetMediaArtworkRequest {
                artwork_id: "0123456789abcdef".into(),
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");
}

#[tokio::test]
async fn media_control_needs_input_control_and_not_system_read() {
    let (harness, creds, device_id) = harness_with_device(&[Scope::SystemRead]).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = control_media(&mut client, 1, media_control(MediaAction::Pause)).await;
    expect_error(response, "PERMISSION_DENIED");
    assert_eq!(
        harness.media.snapshot().await.state,
        PlaybackState::Playing,
        "a denied control never reaches the backend"
    );

    watch(&mut client, 2, Stream::Media).await;
    let _ = media_event(client.recv_event().await);
}

#[tokio::test]
async fn media_controls_reach_the_backend() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    expect_ack(control_media(&mut client, 1, media_control(MediaAction::Pause)).await);
    assert_eq!(harness.media.snapshot().await.state, PlaybackState::Paused);

    expect_ack(control_media(&mut client, 2, media_control(MediaAction::Next)).await);
    assert_eq!(harness.media.snapshot().await.title, "Simulated Track Two");

    expect_ack(
        control_media(
            &mut client,
            3,
            request::Body::MediaControl(MediaControlRequest {
                action: MediaAction::SetVolume as i32,
                volume: 0.3,
                ..MediaControlRequest::default()
            }),
        )
        .await,
    );
    assert_eq!(harness.media.snapshot().await.volume, Some(0.3));

    expect_ack(control_media(&mut client, 4, media_control(MediaAction::SetMute)).await);
    assert_eq!(
        harness.media.snapshot().await.muted,
        Some(false),
        "flag false keeps it unmuted"
    );
    expect_ack(
        control_media(
            &mut client,
            5,
            request::Body::MediaControl(MediaControlRequest {
                action: MediaAction::SetMute as i32,
                flag: true,
                ..MediaControlRequest::default()
            }),
        )
        .await,
    );
    assert_eq!(harness.media.snapshot().await.muted, Some(true));

    expect_ack(
        control_media(
            &mut client,
            6,
            request::Body::MediaControl(MediaControlRequest {
                action: MediaAction::SetShuffle as i32,
                flag: true,
                ..MediaControlRequest::default()
            }),
        )
        .await,
    );
    assert!(harness.media.snapshot().await.shuffle);

    expect_ack(
        control_media(
            &mut client,
            7,
            request::Body::MediaControl(MediaControlRequest {
                action: MediaAction::SetRepeat as i32,
                repeat: RepeatMode::All as i32,
                ..MediaControlRequest::default()
            }),
        )
        .await,
    );
    assert_eq!(harness.media.snapshot().await.repeat, RepeatMode::All);

    expect_ack(
        control_media(
            &mut client,
            8,
            request::Body::MediaControl(MediaControlRequest {
                action: MediaAction::SeekTo as i32,
                position_ms: 90_000,
                ..MediaControlRequest::default()
            }),
        )
        .await,
    );
    let seeked = harness.media.snapshot().await;
    assert!(seeked.position_ms >= 90_000 && seeked.position_ms < 120_000);

    expect_ack(
        control_media(
            &mut client,
            9,
            request::Body::MediaControl(MediaControlRequest {
                action: MediaAction::SelectPlayer as i32,
                player_id: "browser".into(),
                ..MediaControlRequest::default()
            }),
        )
        .await,
    );
    assert_eq!(harness.media.snapshot().await.active_player_id, "browser");
}

#[tokio::test]
async fn media_control_validation_maps_to_protocol_errors() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let unspecified = control_media(
        &mut client,
        1,
        request::Body::MediaControl(MediaControlRequest::default()),
    )
    .await;
    expect_error(unspecified, "INVALID_ARGUMENT");

    let nan_volume = control_media(
        &mut client,
        2,
        request::Body::MediaControl(MediaControlRequest {
            action: MediaAction::SetVolume as i32,
            volume: f64::NAN,
            ..MediaControlRequest::default()
        }),
    )
    .await;
    expect_error(nan_volume, "INVALID_ARGUMENT");

    let unspecified_repeat = control_media(
        &mut client,
        3,
        request::Body::MediaControl(MediaControlRequest {
            action: MediaAction::SetRepeat as i32,
            ..MediaControlRequest::default()
        }),
    )
    .await;
    expect_error(unspecified_repeat, "INVALID_ARGUMENT");

    let no_player = control_media(&mut client, 4, media_control(MediaAction::SelectPlayer)).await;
    expect_error(no_player, "INVALID_ARGUMENT");

    let unknown_player = control_media(
        &mut client,
        5,
        request::Body::MediaControl(MediaControlRequest {
            action: MediaAction::SelectPlayer as i32,
            player_id: "no-such-player".into(),
            ..MediaControlRequest::default()
        }),
    )
    .await;
    let error = expect_error(unknown_player, "NOT_FOUND");
    assert!(
        !error.message.contains("no-such-player"),
        "ids are not echoed"
    );

    assert_eq!(harness.media.snapshot().await.active_player_id, "spotify");
}

#[tokio::test]
async fn media_artwork_is_fetched_by_id_and_unknown_ids_are_not_found() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Media).await;
    let first = media_event(client.recv_event().await);

    let response = client
        .send_request(
            2,
            request::Body::GetMediaArtwork(GetMediaArtworkRequest {
                artwork_id: first.artwork_id.clone(),
            }),
        )
        .await;
    assert!(response.ok, "artwork fetch: {:?}", response.error);
    match response.result {
        Some(response::Result::MediaArtwork(artwork)) => {
            assert_eq!(artwork.artwork_id, first.artwork_id);
            assert_eq!(artwork.mime_type, "image/png");
            assert_eq!(
                &artwork.data[..8],
                &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
            );
            assert!(artwork.data.len() <= 1024 * 1024);
        }
        other => panic!("expected media artwork, got {other:?}"),
    }

    let unknown = client
        .send_request(
            3,
            request::Body::GetMediaArtwork(GetMediaArtworkRequest {
                artwork_id: "0000000000000000".into(),
            }),
        )
        .await;
    expect_error(unknown, "NOT_FOUND");

    let empty = client
        .send_request(
            4,
            request::Body::GetMediaArtwork(GetMediaArtworkRequest {
                artwork_id: String::new(),
            }),
        )
        .await;
    expect_error(empty, "INVALID_ARGUMENT");
}

#[tokio::test]
async fn media_control_rate_guard_drops_excess_requests() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let started = std::time::Instant::now();
    const SENT: u64 = 40;
    for id in 1..=SENT {
        let action = if id % 2 == 0 {
            MediaAction::Play
        } else {
            MediaAction::Pause
        };
        client
            .send_envelope(&make_envelope(envelope::Body::Request(Request {
                id,
                body: Some(media_control(action)),
            })))
            .await;
    }

    let mut acks = 0u64;
    let mut limited = 0u64;
    for id in 1..=SENT {
        let response = client.recv_response(id).await;
        if response.ok {
            acks += 1;
        } else {
            let error = expect_error(response, "RATE_LIMITED");
            assert_eq!(error.message, "Too many media controls. Slow down.");
            assert!(error.retryable);
            limited += 1;
        }
    }
    assert_eq!(acks + limited, SENT);
    // The bucket holds 20 tokens at the start, so the first 20 always pass.
    assert!(acks >= 20, "burst of 20 accepted, got {acks}");
    let elapsed = started.elapsed().as_secs_f64();
    assert!(
        (acks as f64) <= 21.0 + 20.0 * elapsed,
        "acks {acks} exceed the refill allowance after {elapsed:.3}s"
    );
}

#[tokio::test]
async fn media_watchers_are_counted_exactly() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    assert_eq!(harness.media.watcher_count(), 0);

    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    watch(&mut client, 1, Stream::Media).await;
    wait_for_media_watchers(&harness, 1).await;

    watch(&mut client, 2, Stream::Media).await;
    assert_eq!(
        harness.media.watcher_count(),
        1,
        "a repeat watch counts once"
    );

    unwatch(&mut client, 3, Stream::Media).await;
    wait_for_media_watchers(&harness, 0).await;

    watch(&mut client, 4, Stream::Media).await;
    wait_for_media_watchers(&harness, 1).await;

    let mut second = connect_authenticated(&harness, &creds, &device_id).await;
    watch(&mut second, 1, Stream::Media).await;
    wait_for_media_watchers(&harness, 2).await;

    drop(client);
    wait_for_media_watchers(&harness, 1).await;
    drop(second);
    wait_for_media_watchers(&harness, 0).await;
}

async fn wait_for_system_watchers(harness: &Harness, expected: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while harness.system.watcher_count() != expected {
        assert!(
            tokio::time::Instant::now() < deadline,
            "system watcher count stuck at {} (expected {expected})",
            harness.system.watcher_count()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn system_watchers_are_counted_exactly() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    assert_eq!(harness.system.watcher_count(), 0);

    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    watch(&mut client, 1, Stream::System).await;
    wait_for_system_watchers(&harness, 1).await;

    watch(&mut client, 2, Stream::System).await;
    assert_eq!(
        harness.system.watcher_count(),
        1,
        "a repeat watch counts once"
    );

    unwatch(&mut client, 3, Stream::System).await;
    wait_for_system_watchers(&harness, 0).await;

    watch(&mut client, 4, Stream::System).await;
    wait_for_system_watchers(&harness, 1).await;

    let mut second = connect_authenticated(&harness, &creds, &device_id).await;
    watch(&mut second, 1, Stream::System).await;
    wait_for_system_watchers(&harness, 2).await;

    drop(client);
    wait_for_system_watchers(&harness, 1).await;
    drop(second);
    wait_for_system_watchers(&harness, 0).await;
}

fn host_config_event(event: Event) -> deck_protocol::HostConfig {
    match event.body {
        Some(event::Body::HostConfig(config)) => config,
        other => panic!("expected HostConfig event, got {other:?}"),
    }
}

#[tokio::test]
async fn config_stream_needs_no_scope_and_follows_layout_changes() {
    let (harness, creds, device_id) = harness_with_device(&[Scope::InputControl]).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    watch(&mut client, 1, Stream::Config).await;
    let initial = host_config_event(client.recv_event().await);
    assert_eq!(initial.revision, 1);
    let order: Vec<&str> = initial.pages.iter().map(|page| page.id.as_str()).collect();
    assert_eq!(
        order,
        ["usage", "system", "macros", "media", "keyboard", "touchpad"]
    );

    harness
        .layout
        .set_pages(vec![deck_protocol::PageConfig {
            id: "media".to_string(),
            enabled: false,
        }])
        .expect("valid layout");
    let changed = host_config_event(client.recv_event().await);
    assert_eq!(changed.revision, 2);
    assert_eq!(changed.pages[0].id, "media");
    assert!(!changed.pages[0].enabled);

    unwatch(&mut client, 2, Stream::Config).await;
    harness
        .layout
        .set_pages(vec![deck_protocol::PageConfig {
            id: "usage".to_string(),
            enabled: true,
        }])
        .expect("valid layout");
    client.expect_no_event(Duration::from_millis(300)).await;

    let response = client
        .send_request(
            3,
            request::Body::Watch(WatchRequest {
                stream: Stream::Usage as i32,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");
}

const ICON_MACRO_TOML: &str = r#"
[[macros]]
id = "open-docs"
label = "Open docs"
kind = "url"
url = "https://example.com/docs"

[[macros]]
id = "plain"
label = "Plain"
kind = "url"
url = "https://example.com/plain"
"#;

const ICON_PNG: &[u8] = &[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x09];

#[tokio::test]
async fn get_macro_icon_serves_the_stored_icon_to_macros_read_only() {
    let registry = MacroRegistry::from_toml(ICON_MACRO_TOML).expect("valid macros");
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        macros: Some(registry),
        pre_paired: Some(PrePairedDevice {
            name: "Icon Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: vec![Scope::MacrosRead],
        }),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let scratch = tempfile::tempdir().expect("temp dir");
    MacroStore::new(scratch.path().join("macros.toml"), harness.macros.clone())
        .set_site_icon("open-docs", ICON_PNG, "image/png")
        .expect("icon saved");
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::GetMacroIcon(GetMacroIconRequest {
                macro_id: "open-docs".into(),
            }),
        )
        .await;
    assert!(response.ok, "{response:?}");
    match response.result {
        Some(response::Result::MacroIcon(icon)) => {
            assert_eq!(icon.mime_type, "image/png");
            assert_eq!(icon.data, ICON_PNG);
        }
        other => panic!("unexpected result: {other:?}"),
    }

    let response = client
        .send_request(
            2,
            request::Body::GetMacroIcon(GetMacroIconRequest {
                macro_id: "plain".into(),
            }),
        )
        .await;
    let error = expect_error(response, "NOT_FOUND");
    assert_eq!(error.message, "Icon not found.");

    let response = client
        .send_request(
            3,
            request::Body::GetMacroIcon(GetMacroIconRequest {
                macro_id: " ".into(),
            }),
        )
        .await;
    expect_error(response, "INVALID_ARGUMENT");
}

#[tokio::test]
async fn system_power_needs_the_power_scope() {
    // The five pairing scopes do not include power control; it is granted on the PC later.
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::SystemPower(deck_protocol::SystemPowerRequest {
                action: deck_protocol::PowerAction::PowerOff as i32,
            }),
        )
        .await;
    let error = expect_error(response, "PERMISSION_DENIED");
    assert_eq!(error.message, "Permission denied");
    assert!(!error.retryable);
}

#[tokio::test]
async fn system_power_executes_through_the_backend() {
    let backend = Arc::new(FakePowerBackend::new());
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Power Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: vec![Scope::SystemPower],
        }),
        power: Some(backend.clone()),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let cases = [
        (1, PowerAction::PowerOff, HostPowerAction::PowerOff),
        (2, PowerAction::Suspend, HostPowerAction::Suspend),
        (3, PowerAction::Restart, HostPowerAction::Restart),
    ];
    for (id, proto_action, expected) in cases {
        let response = client
            .send_request(
                id,
                request::Body::SystemPower(SystemPowerRequest {
                    action: proto_action as i32,
                }),
            )
            .await;
        assert!(response.ok, "power action failed: {:?}", response.error);
        assert!(response.error.is_none());
        match response.result {
            Some(response::Result::SystemPowerResult(result)) => {
                assert_eq!(result.action, proto_action as i32);
            }
            other => panic!("expected SystemPowerResult, got {other:?}"),
        }
        assert_eq!(backend.actions().last(), Some(&expected));
    }
    assert_eq!(
        backend.actions(),
        vec![
            HostPowerAction::PowerOff,
            HostPowerAction::Suspend,
            HostPowerAction::Restart
        ]
    );

    let invalid = client
        .send_request(
            4,
            request::Body::SystemPower(SystemPowerRequest {
                action: PowerAction::Unspecified as i32,
            }),
        )
        .await;
    let error = expect_error(invalid, "INVALID_ARGUMENT");
    assert_eq!(error.message, "Invalid power action");
    assert!(!error.retryable);
    assert_eq!(
        backend.actions().len(),
        3,
        "invalid action never reaches the backend"
    );
}

#[tokio::test]
async fn system_power_dev_backend_refuses_with_a_plain_message() {
    let (harness, creds, device_id) = harness_with_device(&[Scope::SystemPower]).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::SystemPower(SystemPowerRequest {
                action: PowerAction::PowerOff as i32,
            }),
        )
        .await;
    assert!(!response.ok);
    assert!(response.result.is_none());
    let error = response.error.expect("power refusal carries an error");
    assert_eq!(error.code, "INTERNAL");
    assert_eq!(error.message, "Power controls are off in development mode.");
    assert!(!error.retryable);
}

#[tokio::test]
async fn system_power_backend_failure_is_a_plain_error() {
    let backend = Arc::new(FakePowerBackend::failing(PowerError::Unavailable));
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Power Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: vec![Scope::SystemPower],
        }),
        power: Some(backend.clone()),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::SystemPower(SystemPowerRequest {
                action: PowerAction::Suspend as i32,
            }),
        )
        .await;
    assert!(!response.ok);
    assert!(response.result.is_none());
    let error = response.error.expect("power failure carries an error");
    assert_eq!(error.code, "INTERNAL");
    assert_eq!(error.message, "Power controls are not available right now.");
    assert!(!error.retryable);
    assert_eq!(backend.actions(), vec![HostPowerAction::Suspend]);
}

#[tokio::test]
async fn system_power_lock_goes_through_the_backend_as_the_power_scope_allows() {
    let backend = Arc::new(FakePowerBackend::new());
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Power Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: vec![Scope::SystemPower],
        }),
        power: Some(backend.clone()),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::SystemPower(SystemPowerRequest {
                action: PowerAction::Lock as i32,
            }),
        )
        .await;
    assert!(response.ok, "lock failed: {:?}", response.error);
    assert!(response.error.is_none());
    match response.result {
        Some(response::Result::SystemPowerResult(result)) => {
            assert_eq!(result.action, PowerAction::Lock as i32);
        }
        other => panic!("expected SystemPowerResult, got {other:?}"),
    }
    assert_eq!(backend.actions(), vec![HostPowerAction::Lock]);
}

#[tokio::test]
async fn system_power_lock_needs_the_power_scope_and_never_reaches_the_backend() {
    let backend = Arc::new(FakePowerBackend::new());
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Test Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: all_scopes(),
        }),
        power: Some(backend.clone()),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::SystemPower(SystemPowerRequest {
                action: PowerAction::Lock as i32,
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");
    assert!(backend.actions().is_empty());
}

#[tokio::test]
async fn system_power_lock_is_refused_in_dev_with_the_same_plain_message() {
    let (harness, creds, device_id) = harness_with_device(&[Scope::SystemPower]).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    let response = client
        .send_request(
            1,
            request::Body::SystemPower(SystemPowerRequest {
                action: PowerAction::Lock as i32,
            }),
        )
        .await;
    assert!(!response.ok);
    assert!(response.result.is_none());
    let error = response.error.expect("lock refusal carries an error");
    assert_eq!(error.code, "INTERNAL");
    assert_eq!(error.message, "Power controls are off in development mode.");
    assert!(!error.retryable);
}

#[tokio::test]
async fn get_macro_icon_needs_macros_read() {
    let (harness, creds, device_id) = harness_with_device(&[Scope::MacrosRun]).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    let response = client
        .send_request(
            1,
            request::Body::GetMacroIcon(GetMacroIconRequest {
                macro_id: "open-docs".into(),
            }),
        )
        .await;
    expect_error(response, "PERMISSION_DENIED");
}

// Held mouse buttons: a connection that ends, or goes quiet, lets go of what it pressed.

async fn button(client: &mut TestClient, button: deck_protocol::MouseButton, pressed: bool) {
    client
        .send_input(input_event::Body::PointerButton(
            deck_protocol::PointerButton {
                button: button as i32,
                pressed,
            },
        ))
        .await;
}

async fn still_pointer_move(client: &mut TestClient) {
    client
        .send_input(input_event::Body::PointerMove(deck_protocol::PointerMove {
            dx: 0,
            dy: 0,
        }))
        .await;
}

/// Returns once the host has handled everything this client sent before.
async fn settle(client: &mut TestClient, id: u64) {
    let pong = client
        .send_request(
            id,
            request::Body::Ping(deck_protocol::PingRequest { client_time_ms: 1 }),
        )
        .await;
    assert!(pong.ok);
}

/// Closes the only connection and returns once the host has dropped its router.
async fn disconnect(harness: &Harness, mut client: TestClient) {
    watch(&mut client, 900, Stream::Usage).await;
    wait_for_watcher_count(harness, 1).await;
    drop(client);
    wait_for_watcher_count(harness, 0).await;
}

/// Moves the host's clock on without waiting. Sockets run on real time again afterwards.
async fn pass(duration: Duration) {
    tokio::time::pause();
    tokio::time::advance(duration).await;
    // An expired timer wakes the host's task; these let it run, without real waiting.
    for _ in 0..3 {
        tokio::task::yield_now().await;
    }
    tokio::time::resume();
}

/// Waits until the input sink has seen exactly these calls.
async fn wait_for_calls(harness: &Harness, expected: &[InputCall]) {
    // Short: the clock is running again, and a long wait would let a late timer pass.
    let deadline = std::time::Instant::now() + Duration::from_millis(300);
    while harness.input_sink.calls() != expected {
        assert!(
            std::time::Instant::now() < deadline,
            "expected {expected:?}, got {:?}",
            harness.input_sink.calls()
        );
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

fn button_call(button: deck_protocol::MouseButton, pressed: bool) -> InputCall {
    InputCall::PointerButton(button as i32, pressed)
}

use deck_protocol::MouseButton::{Left, Right};

#[tokio::test]
async fn a_held_button_is_released_once_on_disconnect() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut client, Left, true).await;
    disconnect(&harness, client).await;
    assert_eq!(
        harness.input_sink.calls(),
        vec![button_call(Left, true), button_call(Left, false)]
    );
}

#[tokio::test]
async fn a_released_button_and_no_button_release_nothing_on_disconnect() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let client = connect_authenticated(&harness, &creds, &device_id).await;
    disconnect(&harness, client).await;
    assert!(harness.input_sink.calls().is_empty());

    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut client, Left, true).await;
    button(&mut client, Left, false).await;
    disconnect(&harness, client).await;
    assert_eq!(
        harness.input_sink.calls(),
        vec![button_call(Left, true), button_call(Left, false)]
    );
}

#[tokio::test]
async fn two_held_buttons_are_both_released() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut client, Left, true).await;
    button(&mut client, Right, true).await;
    disconnect(&harness, client).await;
    assert_eq!(
        harness.input_sink.calls()[2..],
        [button_call(Left, false), button_call(Right, false)]
    );
}

#[tokio::test]
async fn a_connection_without_input_control_releases_nothing() {
    let (harness, creds, device_id) = harness_with_device(&[Scope::UsageRead]).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut client, Left, true).await;
    disconnect(&harness, client).await;
    assert!(harness.input_sink.calls().is_empty());
}

#[tokio::test]
async fn removing_the_device_releases_its_held_button() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut client, Left, true).await;
    settle(&mut client, 1).await;
    assert!(harness.remove_device(&device_id));
    client.expect_closed().await;
    assert_eq!(
        harness.input_sink.calls(),
        vec![button_call(Left, true), button_call(Left, false)]
    );
}

#[test]
fn stopping_the_host_releases_a_held_button() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (harness, _client) = runtime.block_on(async {
        let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
        let mut client = connect_authenticated(&harness, &creds, &device_id).await;
        button(&mut client, Left, true).await;
        settle(&mut client, 1).await;
        (harness, client)
    });
    runtime.shutdown_timeout(Duration::from_secs(1));
    assert_eq!(
        harness.input_sink.calls(),
        vec![button_call(Left, true), button_call(Left, false)]
    );
}

#[tokio::test]
async fn five_seconds_of_silence_releases_once_and_keeps_the_connection() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut client, Left, true).await;
    settle(&mut client, 1).await;

    pass(Duration::from_millis(4_500)).await;
    assert_eq!(harness.input_sink.calls(), vec![button_call(Left, true)]);
    pass(Duration::from_millis(1_000)).await;
    let released = vec![button_call(Left, true), button_call(Left, false)];
    wait_for_calls(&harness, &released).await;

    pass(Duration::from_secs(30)).await;
    settle(&mut client, 2).await;
    disconnect(&harness, client).await;
    assert_eq!(harness.input_sink.calls(), released);
}

#[tokio::test]
async fn a_still_pointer_move_every_second_keeps_a_button_held_without_moving() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut client, Left, true).await;
    settle(&mut client, 1).await;
    for _ in 0..12 {
        pass(Duration::from_secs(1)).await;
        // Nothing else is sent, so this move alone has to keep the button down.
        still_pointer_move(&mut client).await;
        // The host must read it before the clock moves again, and a move leaves nothing to poll.
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    settle(&mut client, 2).await;
    assert_eq!(harness.input_sink.calls(), vec![button_call(Left, true)]);
}

#[tokio::test]
async fn another_connections_held_button_is_left_alone() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut holder = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut holder, Right, true).await;
    settle(&mut holder, 1).await;
    let mut other = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut other, Left, true).await;
    disconnect(&harness, other).await;
    assert_eq!(
        harness.input_sink.calls(),
        vec![
            button_call(Right, true),
            button_call(Left, true),
            button_call(Left, false),
        ]
    );
}

#[tokio::test]
async fn a_button_two_connections_hold_is_released_when_the_last_one_ends() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut first = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut first, Left, true).await;
    settle(&mut first, 1).await;
    let mut second = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut second, Left, true).await;
    settle(&mut second, 1).await;
    let pressed = [button_call(Left, true), button_call(Left, true)];

    disconnect(&harness, first).await;
    assert_eq!(harness.input_sink.calls(), pressed);
    disconnect(&harness, second).await;
    assert_eq!(harness.input_sink.calls()[2..], [button_call(Left, false)]);
}

#[tokio::test]
async fn a_silent_connection_does_not_release_a_button_another_one_holds() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut old = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut old, Left, true).await;
    settle(&mut old, 1).await;
    pass(Duration::from_secs(3)).await;
    let mut new = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut new, Left, true).await;
    settle(&mut new, 1).await;
    let pressed = [button_call(Left, true), button_call(Left, true)];

    // The old connection has now been silent for over 5 seconds, the new one for under 3.
    pass(Duration::from_millis(2_500)).await;
    assert_eq!(harness.input_sink.calls(), pressed);
    disconnect(&harness, new).await;
    assert_eq!(harness.input_sink.calls()[2..], [button_call(Left, false)]);
}

#[tokio::test]
async fn a_users_own_release_goes_through_while_another_connection_holds() {
    let (harness, creds, device_id) = harness_with_device(&all_scopes()).await;
    let mut first = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut first, Left, true).await;
    settle(&mut first, 1).await;
    let mut second = connect_authenticated(&harness, &creds, &device_id).await;
    button(&mut second, Left, true).await;
    button(&mut first, Left, false).await;
    settle(&mut first, 2).await;
    settle(&mut second, 1).await;
    disconnect(&harness, first).await;
    let calls = [
        button_call(Left, true),
        button_call(Left, true),
        button_call(Left, false),
    ];
    assert_eq!(harness.input_sink.calls(), calls);
    // The last holder ending sends one more "up", which does nothing to a button already up.
    disconnect(&harness, second).await;
    assert_eq!(harness.input_sink.calls()[3..], [button_call(Left, false)]);
}

// Buttons that show a state.

const SOUND_BUTTON: &str = "[[macros]]\nid = \"sound\"\nlabel = \"Sound\"\nkind = \"sound\"\n";

/// The state of the sound button in a list, and none in any other event.
fn sound_state(event: Event) -> Option<SwitchState> {
    match event.body {
        Some(event::Body::MacroList(list)) => list.states.first().map(|state| state.state()),
        _ => None,
    }
}

async fn next_sound_state(client: &mut TestClient, wanted: SwitchState) {
    for _ in 0..8 {
        if sound_state(client.recv_event().await) == Some(wanted) {
            return;
        }
    }
    panic!("the sound button never showed {wanted:?}");
}

#[tokio::test]
async fn watching_the_buttons_reads_their_states_and_the_mute_key_shows_at_once() {
    let media = Arc::new(MockMediaBackend::new());
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Test Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: all_scopes(),
        }),
        macros: Some(MacroRegistry::from_toml(SOUND_BUTTON).expect("button")),
        media: Some(media.clone()),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("paired")
        .device_id
        .clone();
    harness.macros.watch_states(probes::pretended(media));
    let unread = harness.macros.catalog().states[0].state();
    assert_eq!(unread, SwitchState::Unknown, "nobody watches yet");

    let mut client = connect_authenticated(&harness, &creds, &device_id).await;
    watch(&mut client, 1, Stream::Macros).await;
    next_sound_state(&mut client, SwitchState::On).await;

    let mute = request::Body::MediaControl(MediaControlRequest {
        action: MediaAction::SetMute as i32,
        flag: true,
        ..MediaControlRequest::default()
    });
    let started = tokio::time::Instant::now();
    expect_ack(client.send_request(2, mute).await);
    next_sound_state(&mut client, SwitchState::Off).await;
    let taken = started.elapsed();
    assert!(taken < Duration::from_millis(600), "{taken:?}");

    unwatch(&mut client, 3, Stream::Macros).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while harness.macros.catalog().states[0].state() != SwitchState::Unknown {
        assert!(tokio::time::Instant::now() < deadline, "still read");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    watch(&mut client, 4, Stream::Macros).await;
    next_sound_state(&mut client, SwitchState::Off).await;
    drop(client);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while harness.macros.catalog().states[0].state() != SwitchState::Unknown {
        assert!(
            tokio::time::Instant::now() < deadline,
            "read after the device left"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A desktop action from a phone with INPUT_CONTROL reaches the desktop once per action.
#[tokio::test]
async fn a_desktop_action_from_a_phone_with_input_control_reaches_the_desktop() {
    let (harness, creds, device_id) = harness_with_device(&[Scope::InputControl]).await;
    let mut client = connect_authenticated(&harness, &creds, &device_id).await;

    client
        .send_input(input_event::Body::DesktopAction(
            deck_protocol::DesktopAction {
                action: deck_protocol::DesktopActionKind::AllWindows as i32,
            },
        ))
        .await;
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while harness
        .desktop
        .count(deck_protocol::DesktopActionKind::AllWindows)
        == 0
    {
        assert!(
            std::time::Instant::now() < until,
            "the action never arrived"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        harness
            .desktop
            .count(deck_protocol::DesktopActionKind::AllWindows),
        1
    );
    assert!(harness.input_sink.calls().is_empty());
}
