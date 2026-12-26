//! Browser clients pair through the same single-use token and operator approval
//! as other clients. The approval request says which kind of client asks, and
//! `web.enabled = false` refuses browsers before any pairing request is read.

mod common;

use common::{
    DeviceCreds, HostOptions, ScriptedApprover, all_scopes, authenticate_client, envelope,
    http_head, raw_exchange, start_harness,
};
use deck_host::pairing::ClientKind;
use deck_host::web::{AssetFile, WebConfig};
use deck_protocol::{PairDecision, envelope};

fn expect_decision(envelope: deck_protocol::Envelope) -> PairDecision {
    match envelope.body {
        Some(envelope::Body::PairDecision(decision)) => decision,
        other => panic!("expected PairDecision, got {other:?}"),
    }
}

#[tokio::test]
async fn browser_pairing_is_labelled_browser_and_authenticates_with_raw_signatures() {
    let (approver, decisions) = ScriptedApprover::new();
    let harness = start_harness(HostOptions {
        approver: approver.clone(),
        ..HostOptions::default()
    })
    .await;
    let creds = DeviceCreds::generate().raw_signatures();
    let token = harness.pairing_token();

    let mut browser = harness.connect_browser().await;
    let server_nonce = browser.server_nonce();
    let request = creds.pair_request(&token, "Laptop Browser", &server_nonce, &all_scopes());
    browser
        .send_envelope(&envelope(envelope::Body::PairRequest(request)))
        .await;
    let pending = browser.recv_envelope().await;
    assert!(matches!(pending.body, Some(envelope::Body::PairPending(_))));
    decisions.send(true).expect("approver is waiting");
    let decision = expect_decision(browser.recv_envelope().await);
    assert!(decision.accepted, "reason: {}", decision.reason);
    browser.expect_closed().await;

    let seen = approver.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].kind, ClientKind::Browser);
    assert_eq!(seen[0].device_name, "Laptop Browser");

    let mut reconnect = harness.connect_browser().await;
    let auth = authenticate_client(&mut reconnect, &creds, &decision.device_id).await;
    assert!(auth.ok, "browser authenticates: {}", auth.reason);
}

#[tokio::test]
async fn native_pairing_is_labelled_native() {
    let (approver, decisions) = ScriptedApprover::new();
    let harness = start_harness(HostOptions {
        approver: approver.clone(),
        ..HostOptions::default()
    })
    .await;
    let creds = DeviceCreds::generate();
    let token = harness.pairing_token();
    let mut phone = harness.connect().await;
    let server_nonce = phone.server_nonce();
    let request = creds.pair_request(&token, "Pixel Phone", &server_nonce, &all_scopes());
    phone
        .send_envelope(&envelope(envelope::Body::PairRequest(request)))
        .await;
    let _pending = phone.recv_envelope().await;
    decisions.send(true).expect("approver is waiting");
    let decision = expect_decision(phone.recv_envelope().await);
    assert!(decision.accepted);

    let seen = approver.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].kind, ClientKind::Native);
}

#[tokio::test]
async fn browser_upgrade_is_refused_before_pairing_when_web_is_disabled() {
    let (approver, _decisions) = ScriptedApprover::new();
    let harness = start_harness(HostOptions {
        approver: approver.clone(),
        web: Some(WebConfig::with_assets(
            false,
            vec![AssetFile {
                path: "index.html",
                mime: "text/html; charset=utf-8",
                bytes: b"<!doctype html>",
            }],
        )),
        ..HostOptions::default()
    })
    .await;
    let origin = format!("https://deck.test:{}", harness.addr.port());
    let extra = format!("Upgrade: websocket\r\nConnection: Upgrade\r\nOrigin: {origin}\r\n");
    let response = raw_exchange(&harness, &http_head(&harness, "GET", "/", &extra)).await;
    assert!(String::from_utf8_lossy(&response).starts_with("HTTP/1.1 503"));
    assert!(approver.seen().is_empty());
    assert!(harness.devices().is_empty());
}
