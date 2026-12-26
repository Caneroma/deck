//! Timers over the wire: a phone that may run buttons sets and stops the timer of a
//! timer tile, and a phone that may read the buttons watches the list of timers. The
//! timers are the PC's: a phone sees the state, the length and the time left, and the
//! name the PC kept.

mod common;

use std::time::Duration;

use common::{
    DeviceCreds, Harness, HostOptions, PrePairedDevice, TestClient, authenticate_client,
    start_harness,
};
use deck_host::macros::MacroRegistry;
use deck_protocol::{
    Event, Response, Scope, SetTimerRequest, StopTimerRequest, Stream, TimerList, TimerState,
    WatchRequest, event, request,
};

const MACROS: &str = "[[macros]]\nid = \"tea\"\nlabel = \"Tea\"\nkind = \"timer\"\n\n\
[[macros]]\nid = \"lock\"\nlabel = \"Lock\"\nkind = \"lock\"\n";

const RUN_AND_READ: [Scope; 2] = [Scope::MacrosRead, Scope::MacrosRun];

async fn start(scopes: &[Scope]) -> (Harness, DeviceCreds, String) {
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        macros: Some(MacroRegistry::from_toml(MACROS).expect("valid macros")),
        pre_paired: Some(PrePairedDevice {
            name: "Timer Phone".to_string(),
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

fn error_code(response: &Response) -> String {
    assert!(!response.ok, "expected an error: {response:?}");
    response
        .error
        .as_ref()
        .map(|e| e.code.clone())
        .unwrap_or_default()
}

fn watch_timers() -> request::Body {
    request::Body::Watch(WatchRequest {
        stream: Stream::Timers as i32,
    })
}

fn set_timer(macro_id: &str, name: &str, length_ms: u64) -> request::Body {
    request::Body::SetTimer(SetTimerRequest {
        macro_id: macro_id.to_string(),
        name: name.to_string(),
        length_ms,
    })
}

/// The first timer list within `limit` that `wanted` accepts.
async fn until_list(
    client: &mut TestClient,
    limit: Duration,
    wanted: impl Fn(&TimerList) -> bool,
) -> Option<TimerList> {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return None;
        }
        let event: Event = tokio::time::timeout(remaining, client.recv_event())
            .await
            .ok()?;
        if let Some(event::Body::TimerList(list)) = event.body
            && wanted(&list)
        {
            return Some(list);
        }
    }
}

#[tokio::test]
async fn a_phone_that_may_run_buttons_sets_and_stops_a_timer_and_watches_it() {
    let (harness, creds, device_id) = start(&RUN_AND_READ).await;
    let mut client = connect(&harness, &creds, &device_id).await;

    let ack: Response = client
        .send_request(1, set_timer("tea", "Tea\u{7}", 180_000))
        .await;
    assert!(ack.ok, "set accepted: {ack:?}");

    let ack = client.send_request(2, watch_timers()).await;
    assert!(ack.ok, "watch accepted: {ack:?}");
    let list = until_list(&mut client, Duration::from_secs(5), |list| {
        list.timers
            .iter()
            .any(|t| t.state == TimerState::Running as i32)
    })
    .await
    .expect("the running timer is sent");
    let timer = &list.timers[0];
    assert_eq!(timer.macro_id, "tea");
    assert_eq!(timer.name, "Tea", "the PC cleaned the name");
    assert_eq!(timer.length_ms, 180_000);
    assert!(
        timer.left_ms > 170_000 && timer.left_ms <= 180_000,
        "{timer:?}"
    );

    let stop = client
        .send_request(
            3,
            request::Body::StopTimer(StopTimerRequest {
                macro_id: "tea".to_string(),
            }),
        )
        .await;
    assert!(stop.ok, "stop accepted: {stop:?}");
    let resting = until_list(&mut client, Duration::from_secs(5), |list| {
        list.timers
            .iter()
            .any(|t| t.state == TimerState::Resting as i32)
    })
    .await
    .expect("the stopped timer rests");
    assert_eq!(resting.timers[0].left_ms, 0);
}

#[tokio::test]
async fn without_the_run_right_a_timer_is_not_set_and_without_the_read_right_it_is_not_watched() {
    let (harness, creds, device_id) = start(&[Scope::MacrosRead]).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let response = client.send_request(1, set_timer("tea", "", 60_000)).await;
    assert_eq!(error_code(&response), "PERMISSION_DENIED");

    let (harness, creds, device_id) = start(&[Scope::MacrosRun]).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let response = client.send_request(1, watch_timers()).await;
    assert_eq!(error_code(&response), "PERMISSION_DENIED");
    client.expect_no_event(Duration::from_secs(2)).await;
}

#[tokio::test]
async fn a_timer_is_set_only_on_a_timer_tile_and_only_for_a_length_of_one_second_to_a_day() {
    let (harness, creds, device_id) = start(&RUN_AND_READ).await;
    let mut client = connect(&harness, &creds, &device_id).await;

    let response = client.send_request(1, set_timer("lock", "", 60_000)).await;
    assert_eq!(error_code(&response), "INVALID_ARGUMENT");
    let response = client.send_request(2, set_timer("tea", "", 999)).await;
    assert_eq!(error_code(&response), "INVALID_ARGUMENT");
    let response = client
        .send_request(3, set_timer("tea", "", 86_400_001))
        .await;
    assert_eq!(error_code(&response), "INVALID_ARGUMENT");
    let response = client
        .send_request(4, set_timer("nothing", "", 60_000))
        .await;
    assert_eq!(error_code(&response), "NOT_FOUND");
    let response = client
        .send_request(5, set_timer("tea", "", 86_400_000))
        .await;
    assert!(response.ok, "a day is allowed: {response:?}");
}

#[tokio::test]
async fn stopping_a_timer_that_is_not_running_is_no_error() {
    let (harness, creds, device_id) = start(&RUN_AND_READ).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let response = client
        .send_request(
            1,
            request::Body::StopTimer(StopTimerRequest {
                macro_id: "tea".to_string(),
            }),
        )
        .await;
    assert!(response.ok, "{response:?}");
}
