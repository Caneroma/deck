//! Alerts over the wire: what a device sees depends on its rights. The chat's question
//! comes with the chats right; a script button that failed comes with the buttons right,
//! by the button's name only, and a tap takes it away. The chats of the test host are
//! pretended; no program of this PC is run.

mod common;

use std::time::Duration;

use common::{
    DeviceCreds, Harness, HostOptions, PrePairedDevice, TestClient, authenticate_client,
    start_harness,
};
use deck_host::macros::MacroRegistry;
use deck_protocol::{
    AlertList, ClearAlertsRequest, Event, RunMacroRequest, Scope, Stream, WatchRequest, event,
    request,
};

/// A script that fails at once: the sh program ends with code 3.
const MACROS: &str = "[[macros]]\nid = \"backup\"\nlabel = \"Back up\"\nkind = \"script\"\n\
interpreter = \"sh\"\nscript = \"exit 3\"\n";

async fn start(scopes: &[Scope]) -> (Harness, DeviceCreds, String) {
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        macros: Some(MacroRegistry::from_toml(MACROS).expect("valid macros")),
        pre_paired: Some(PrePairedDevice {
            name: "Alert Phone".to_string(),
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

async fn connect(harness: &Harness, creds: &DeviceCreds, device_id: &str) -> TestClient {
    let mut client = harness.connect().await;
    let auth = authenticate_client(&mut client, creds, device_id).await;
    assert!(auth.ok, "auth failed: {}", auth.reason);
    client
}

fn watch_alerts() -> request::Body {
    request::Body::Watch(WatchRequest {
        stream: Stream::Alerts as i32,
    })
}

/// The first alert list within `limit` that `wanted` accepts.
async fn until_alerts(
    client: &mut TestClient,
    limit: Duration,
    wanted: impl Fn(&AlertList) -> bool,
) -> Option<AlertList> {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return None;
        }
        let event: Event = tokio::time::timeout(remaining, client.recv_event())
            .await
            .ok()?;
        if let Some(event::Body::AlertList(list)) = event.body
            && wanted(&list)
        {
            return Some(list);
        }
    }
}

#[tokio::test]
async fn a_phone_with_the_chats_right_sees_what_the_chat_asks_and_only_its_title() {
    let (harness, creds, device_id) = start(&[Scope::ChatsRead]).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let ack = client.send_request(1, watch_alerts()).await;
    assert!(ack.ok, "watch accepted: {ack:?}");
    let list = until_alerts(&mut client, Duration::from_secs(15), |list| {
        list.alerts.iter().any(|a| a.source == "Claude Code")
    })
    .await
    .expect("the question of the chat");
    let alert = list
        .alerts
        .iter()
        .find(|a| a.source == "Claude Code")
        .expect("alert");
    assert_eq!(alert.what, "waits");
    assert!(alert.needs_you);
    assert_eq!(alert.name, "Plan the trip");
}

#[tokio::test]
async fn a_phone_without_the_chats_right_is_sent_no_chat_alert() {
    let (harness, creds, device_id) = start(&[Scope::MacrosRead]).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let ack = client.send_request(1, watch_alerts()).await;
    assert!(ack.ok, "watch accepted: {ack:?}");
    let first = client.recv_event().await;
    match first.body {
        Some(event::Body::AlertList(list)) => assert!(list.alerts.is_empty(), "{list:?}"),
        other => panic!("expected the alert list, got {other:?}"),
    }
    client.expect_no_event(Duration::from_secs(4)).await;
}

#[tokio::test]
async fn a_failed_script_raises_failed_by_the_buttons_name_and_a_tap_takes_it() {
    let (harness, creds, device_id) = start(&[Scope::MacrosRead, Scope::MacrosRun]).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let ack = client.send_request(1, watch_alerts()).await;
    assert!(ack.ok, "watch accepted: {ack:?}");

    let run = client
        .send_request(
            2,
            request::Body::RunMacro(RunMacroRequest {
                macro_id: "backup".to_string(),
                confirm_acknowledged: false,
            }),
        )
        .await;
    assert!(run.ok, "run accepted: {run:?}");
    let list = until_alerts(&mut client, Duration::from_secs(10), |list| {
        list.alerts.iter().any(|a| a.name == "Back up")
    })
    .await
    .expect("the failed run");
    let alert = list
        .alerts
        .iter()
        .find(|a| a.name == "Back up")
        .expect("alert");
    assert_eq!(alert.what, "failed");
    assert_eq!(alert.source, "Button");
    assert!(!alert.needs_you);

    let clear = client
        .send_request(
            3,
            request::Body::ClearAlerts(ClearAlertsRequest { ids: Vec::new() }),
        )
        .await;
    assert!(clear.ok, "clear accepted: {clear:?}");
    let gone = until_alerts(&mut client, Duration::from_secs(5), |list| {
        !list.alerts.iter().any(|a| a.name == "Back up")
    })
    .await;
    assert!(gone.is_some(), "a tap takes the alert away");
}
