//! AI chats over the wire: the scope that lets the list leave the PC, the list
//! itself, and what happens when the right is switched off or on. The chats of the
//! test host are pretended; no program of this PC is run.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{
    DeviceCreds, Harness, HostOptions, PrePairedDevice, TestClient, authenticate_client,
    start_harness,
};
use deck_host::chats::ChatService;
use deck_host::input::{InputController, MockInputSink};
use deck_host::levels::{LevelService, tools_for};
use deck_host::power::RefusingPowerBackend;
use deck_host::router::{Router, RouterServices};
use deck_protocol::{
    ChatList, ChatState, Event, Request, Response, Scope, Stream, WatchRequest, envelope, event,
    request, response,
};
use tokio::sync::mpsc;

const ALL_BUT_CHATS: [Scope; 5] = [
    Scope::UsageRead,
    Scope::SystemRead,
    Scope::MacrosRead,
    Scope::MacrosRun,
    Scope::InputControl,
];

/// The five pairing scopes and the chats right: what a phone holds once the PC switches chats on.
fn with_chats() -> Vec<Scope> {
    let mut scopes = ALL_BUT_CHATS.to_vec();
    scopes.push(Scope::ChatsRead);
    scopes
}

async fn start(scopes: &[Scope]) -> (Harness, DeviceCreds, String) {
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Chat Phone".to_string(),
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

fn watch_chats() -> request::Body {
    request::Body::Watch(WatchRequest {
        stream: Stream::Chats as i32,
    })
}

fn error_code(response: &Response) -> String {
    assert!(!response.ok, "expected an error: {response:?}");
    response
        .error
        .as_ref()
        .map(|e| e.code.clone())
        .unwrap_or_default()
}

/// The next chat list the phone gets, within `limit`.
async fn next_list(client: &mut TestClient, limit: Duration) -> Option<ChatList> {
    until_list(client, limit, |_| true).await
}

/// The first chat list within `limit` that `wanted` accepts. The list sent first is
/// often empty, before the PC has read the programs.
async fn until_list(
    client: &mut TestClient,
    limit: Duration,
    wanted: impl Fn(&ChatList) -> bool,
) -> Option<ChatList> {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return None;
        }
        let event: Event = tokio::time::timeout(remaining, client.recv_event())
            .await
            .ok()?;
        if let Some(event::Body::ChatList(list)) = event.body
            && wanted(&list)
        {
            return Some(list);
        }
    }
}

#[tokio::test]
async fn without_the_chats_right_nothing_of_the_chats_leaves_the_pc() {
    let (harness, creds, device_id) = start(&ALL_BUT_CHATS).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let response = client.send_request(1, watch_chats()).await;
    assert_eq!(error_code(&response), "PERMISSION_DENIED");
    client.expect_no_event(Duration::from_secs(3)).await;
}

#[tokio::test]
async fn with_the_chats_right_the_list_comes_with_its_four_fields_and_no_more() {
    let (harness, creds, device_id) = start(&with_chats()).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let ack = client.send_request(1, watch_chats()).await;
    assert!(ack.ok, "watch accepted: {ack:?}");
    let list = until_list(&mut client, Duration::from_secs(6), |list| {
        !list.chats.is_empty()
    })
    .await
    .expect("a list with chats");
    let tidy = list
        .chats
        .iter()
        .find(|chat| chat.title == "Tidy the photo folder")
        .expect("the working chat");
    assert_eq!(tidy.program, "Claude Code");
    assert_eq!(tidy.state(), ChatState::Working);
    assert!(tidy.id > 0, "the PC's own id");
    let asking = list
        .chats
        .iter()
        .find(|chat| chat.title == "Plan the trip")
        .expect("the asking chat");
    assert_eq!(asking.state(), ChatState::NeedsYou);
    assert_eq!(
        list.chats[0].state(),
        ChatState::NeedsYou,
        "asks you comes first"
    );
}

#[tokio::test]
async fn switching_the_right_off_ends_the_stream_with_an_empty_list_and_the_connection() {
    let (harness, creds, device_id) = start(&with_chats()).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    assert!(client.send_request(1, watch_chats()).await.ok);
    let list = until_list(&mut client, Duration::from_secs(6), |list| {
        !list.chats.is_empty()
    })
    .await
    .expect("a list with chats");
    assert!(!list.chats.is_empty());

    assert!(harness.set_chats_read(&device_id, false));
    let empty = next_list(&mut client, Duration::from_secs(3))
        .await
        .expect("an empty list before the end");
    assert!(
        empty.chats.is_empty(),
        "the switch off sends nothing of the chats"
    );
    client.expect_closed_within(Duration::from_secs(3)).await;
}

#[tokio::test]
async fn switching_the_right_on_closes_the_connection_so_the_phone_signs_in_with_it() {
    let (harness, creds, device_id) = start(&ALL_BUT_CHATS).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    assert!(harness.set_chats_read(&device_id, true));
    client.expect_closed_within(Duration::from_secs(3)).await;

    let mut again = connect(&harness, &creds, &device_id).await;
    let ack = again.send_request(2, watch_chats()).await;
    assert!(ack.ok, "the new right is in the sign-in: {ack:?}");
    assert!(
        until_list(&mut again, Duration::from_secs(6), |list| !list
            .chats
            .is_empty())
        .await
        .is_some()
    );
}

/// Both switches turned on for a phone that is connected: its connection closes
/// once, and the phone signs in again with both rights and keeps its connection.
#[tokio::test]
async fn both_rights_granted_together_close_a_connected_phone_once() {
    let mut scopes = ALL_BUT_CHATS.to_vec();
    scopes.push(Scope::SystemPower);
    let (harness, creds, device_id) = start(&scopes).await;
    let mut client = connect(&harness, &creds, &device_id).await;

    let both = [(Scope::SystemPower, true), (Scope::ChatsRead, true)];
    assert!(harness.set_rights(&device_id, &both));
    client.expect_closed_within(Duration::from_secs(3)).await;

    let mut again = connect(&harness, &creds, &device_id).await;
    assert!(
        again.send_request(2, watch_chats()).await.ok,
        "the phone signs in with both rights"
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    let still_open = again.send_request(3, watch_chats()).await;
    assert!(
        still_open.ok,
        "no second announcement closes the new connection: {still_open:?}"
    );
}

#[tokio::test]
async fn the_chats_right_cannot_be_asked_for_at_pairing() {
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions::default()).await;
    let token = harness.pairing_token();
    let mut client = harness.connect().await;
    let server_nonce = client.server_nonce();
    let request = creds.pair_request(&token, "Chat Phone", &server_nonce, &[Scope::ChatsRead]);
    client
        .send_envelope(&common::envelope(envelope::Body::PairRequest(request)))
        .await;
    match client.recv_envelope().await.body {
        Some(envelope::Body::PairDecision(decision)) => {
            assert!(
                !decision.accepted,
                "the right is granted per device on the PC, never at pairing"
            );
            assert!(decision.granted_scopes.is_empty());
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn an_unwatch_of_the_chats_is_answered_with_the_right() {
    let (harness, creds, device_id) = start(&with_chats()).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    let response: Response = client
        .send_request(
            3,
            request::Body::Unwatch(deck_protocol::UnwatchRequest {
                stream: Stream::Chats as i32,
            }),
        )
        .await;
    assert!(
        response.ok,
        "unwatch with the right is answered: {response:?}"
    );
    assert!(matches!(response.result, Some(response::Result::Ack(_))));
}

#[tokio::test]
async fn after_the_switch_off_no_list_follows_the_empty_one() {
    let (harness, creds, device_id) = start(&with_chats()).await;
    let mut client = connect(&harness, &creds, &device_id).await;
    assert!(client.send_request(1, watch_chats()).await.ok);
    assert!(
        until_list(&mut client, Duration::from_secs(6), |list| !list
            .chats
            .is_empty())
        .await
        .is_some()
    );

    assert!(harness.set_chats_read(&device_id, false));
    let lists = client.chat_lists_until_closed(Duration::from_secs(5)).await;
    let first_empty = lists
        .iter()
        .position(|list| list.chats.is_empty())
        .expect("the empty list is sent before the end");
    assert_eq!(
        first_empty,
        lists.len() - 1,
        "no list follows the empty one: {lists:?}"
    );
}

/// A connection ends with `end_chats` before it closes. A phone that has stopped
/// reading leaves the queue to it full, and that must not keep the connection, after
/// the phone was removed or the right was taken from it.
#[tokio::test]
async fn a_phone_that_has_stopped_reading_does_not_hold_up_the_end_of_its_connection() {
    let harness = start_harness(HostOptions::default()).await;
    let input = InputController::new(Arc::new(MockInputSink::new()));
    let tools = tools_for(true, harness.media.clone(), input.clone());
    let services = RouterServices {
        usage: harness.usage.clone(),
        system: Arc::clone(&harness.system),
        macros: harness.macros.clone(),
        media: harness.media.clone(),
        input,
        layout: Arc::clone(&harness.layout),
        power: Arc::new(RefusingPowerBackend),
        levels: LevelService::new(tools, Arc::new(harness.macros.clone())),
        chats: ChatService::pretend(),
        timers: deck_host::timers::TimerService::quiet(harness.macros.clone()),
        alerts: deck_host::alerts::service::AlertService::start(
            harness.macros.clone(),
            ChatService::pretend(),
            deck_host::connections::store::ConnectionsStore::load(None),
        ),
    };
    // Room for the answer to the watch and no more, and nobody takes it out.
    let (queue, unread) = mpsc::channel(1);
    let mut router = Router::new(services, vec![Scope::ChatsRead as i32], queue);
    let watch = common::envelope(envelope::Body::Request(Request {
        id: 1,
        body: Some(watch_chats()),
    }));
    router.handle(watch).await.expect("watch");

    tokio::time::pause();
    tokio::time::timeout(Duration::from_secs(10), router.end_chats())
        .await
        .expect("the end of the connection waits for a phone that does not read");
    drop(unread);
}
