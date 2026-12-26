//! A script's alert over the wire, with two paired devices of which one is in the
//! connection's list. The words come in as `drawerdeck alert` brings them to the service;
//! the session bus is only used by the tray check in its container. A device gets the
//! alert while the connection is on and it is in the list; a new list reaches an open
//! watch at once; a removed device leaves every list.

mod common;

use std::time::Duration;

use common::{
    DeviceCreds, Harness, HostOptions, PrePairedDevice, TestClient, authenticate_client,
    start_harness,
};
use deck_host::connections::SCRIPTS;
use deck_protocol::{AlertList, Event, Scope, Stream, WatchRequest, event, request};

/// Two paired devices: the phone (first) and the tablet (second), both with the buttons right.
async fn start() -> (Harness, DeviceCreds, DeviceCreds, String, String) {
    let phone = DeviceCreds::generate();
    let tablet = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Phone".to_string(),
            public_key_der: phone.public_key_der.clone(),
            scopes: vec![Scope::MacrosRead],
        }),
        also_paired: vec![PrePairedDevice {
            name: "Tablet".to_string(),
            public_key_der: tablet.public_key_der.clone(),
            scopes: vec![Scope::MacrosRead],
        }],
        ..HostOptions::default()
    })
    .await;
    let phone_id = harness
        .pre_paired
        .as_ref()
        .expect("phone")
        .device_id
        .clone();
    let tablet_id = harness.also_paired[0].device_id.clone();
    (harness, phone, tablet, phone_id, tablet_id)
}

async fn connect_watching(harness: &Harness, creds: &DeviceCreds, device_id: &str) -> TestClient {
    let mut client = harness.connect().await;
    let auth = authenticate_client(&mut client, creds, device_id).await;
    assert!(auth.ok, "auth failed: {}", auth.reason);
    let ack = client
        .send_request(
            1,
            request::Body::Watch(WatchRequest {
                stream: Stream::Alerts as i32,
            }),
        )
        .await;
    assert!(ack.ok, "watch accepted: {ack:?}");
    client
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

fn says(list: &AlertList) -> bool {
    list.alerts
        .iter()
        .any(|a| a.source == "Script" && a.what == "says" && a.name == "Backup is done")
}

/// The first list a watch is sent: what the device may see when it starts, nothing here.
async fn first_list(client: &mut TestClient) {
    match client.recv_event().await.body {
        Some(event::Body::AlertList(list)) => assert!(list.alerts.is_empty(), "{list:?}"),
        other => panic!("expected the alert list, got {other:?}"),
    }
}

#[tokio::test]
async fn a_script_alert_goes_to_the_device_in_the_list_and_only_there() {
    let (harness, phone, tablet, phone_id, tablet_id) = start().await;
    let known = [phone_id.clone(), tablet_id.clone()];
    harness
        .alerts
        .set_connection(SCRIPTS, true, &known)
        .expect("switched on");
    harness
        .alerts
        .set_connection_device(SCRIPTS, &tablet_id, false, &known)
        .expect("tablet taken out of the list");

    let mut phone_client = connect_watching(&harness, &phone, &phone_id).await;
    let mut tablet_client = connect_watching(&harness, &tablet, &tablet_id).await;
    first_list(&mut phone_client).await;
    first_list(&mut tablet_client).await;

    assert_eq!(harness.alerts.take_script_alert("Backup is done"), Ok(()));
    let list = until_alerts(&mut phone_client, Duration::from_secs(5), says)
        .await
        .expect("the phone in the list gets the script's words");
    let alert = list
        .alerts
        .iter()
        .find(|a| a.name == "Backup is done")
        .expect("alert");
    assert!(!alert.needs_you, "a script's words never wait");
    assert_eq!(list.alerts.len(), 1, "one line for one matter");
    tablet_client.expect_no_event(Duration::from_secs(1)).await;

    harness
        .alerts
        .set_connection_device(SCRIPTS, &tablet_id, true, &known)
        .expect("tablet put back");
    let shown = until_alerts(&mut tablet_client, Duration::from_secs(5), says).await;
    assert!(shown.is_some(), "a new list reaches the open watch at once");

    harness.admin.remove_device(&tablet_id).expect("removed");
    assert_eq!(
        harness.alerts.connections().get(SCRIPTS).devices,
        [phone_id],
        "a removed device leaves every list"
    );
}

#[tokio::test]
async fn a_script_alert_is_refused_while_its_connection_is_off() {
    let (harness, phone, _tablet, phone_id, _tablet_id) = start().await;
    let mut phone_client = connect_watching(&harness, &phone, &phone_id).await;
    first_list(&mut phone_client).await;
    assert_eq!(
        harness.alerts.take_script_alert("Backup is done"),
        Err("Alerts from scripts are off in DrawerDeck.")
    );
    phone_client.expect_no_event(Duration::from_secs(1)).await;
}
