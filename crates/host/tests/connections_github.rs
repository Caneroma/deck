//! GitHub over a running host with a fake `gh` in a temp folder: a shell script that
//! answers from files of invented data. The real `gh` is never run. A device in the list
//! watches; the alerts reach it only while the connection is on; projects are chosen; a
//! matter that is no longer there is taken away; a missing sign-in is said in words.

#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    DeviceCreds, Harness, HostOptions, PrePairedDevice, TestClient, authenticate_client,
    start_harness,
};
use deck_host::connections::GITHUB;
use deck_host::connections::github::state::Status;
use deck_protocol::{AlertList, Event, Scope, Stream, WatchRequest, event, request};

const STATUS: &str = r#"{"hosts":{"github.com":[{"active":true,"host":"github.com","login":"example-user","state":"success"}]}}"#;
const GRAPH: &str = r#"{"data":{
  "reviews":{"nodes":[{"number":12,"title":"Add a page","repository":{"nameWithOwner":"acme/site"}}]},
  "mine":{"nodes":[{"number":7,"title":"Failing","repository":{"nameWithOwner":"acme/site"},
    "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE"}}}]}}]}}}"#;
const NOTIFICATIONS: &str = r#"[{"id":"101","reason":"mention","repository":{"full_name":"acme/site"},"subject":{"title":"Question","type":"Issue"}}]"#;

/// A fake `gh` whose answers are the files in `dir`: `status.json`, `graph.json`, `notifications.json`.
fn fake_gh(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let d = dir.display();
    let script = format!(
        "#!/bin/sh\n\
         case \"$*\" in\n\
           \"auth status --json hosts\") cat \"{d}/status.json\" ;;\n\
           \"api graphql\"*) cat \"{d}/graph.json\" ;;\n\
           \"api notifications\") cat \"{d}/notifications.json\" ;;\n\
           *) echo 'unexpected call' >&2; exit 2 ;;\n\
         esac\n"
    );
    let path = dir.join("gh");
    std::fs::write(&path, script).expect("written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("mode");
    path
}

fn answers(dir: &Path, status: &str, graph: &str, notifications: &str) {
    std::fs::write(dir.join("status.json"), status).expect("status");
    std::fs::write(dir.join("graph.json"), graph).expect("graph");
    std::fs::write(dir.join("notifications.json"), notifications).expect("notifications");
}

async fn start(gh: PathBuf) -> (Harness, DeviceCreds, String) {
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: vec![Scope::MacrosRead],
        }),
        github: Some(gh),
        ..HostOptions::default()
    })
    .await;
    let phone = harness
        .pre_paired
        .as_ref()
        .expect("phone")
        .device_id
        .clone();
    (harness, creds, phone)
}

async fn watching(harness: &Harness, creds: &DeviceCreds, phone: &str) -> TestClient {
    let mut client = harness.connect().await;
    let auth = authenticate_client(&mut client, creds, phone).await;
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

async fn until_github(
    client: &mut TestClient,
    wanted: impl Fn(&AlertList) -> bool,
) -> Option<AlertList> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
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

fn names_of(list: &AlertList) -> Vec<(String, String, String)> {
    list.alerts
        .iter()
        .filter(|a| a.source == "GitHub")
        .map(|a| (a.what.clone(), a.name.clone(), a.source.clone()))
        .collect()
}

#[tokio::test]
async fn the_reviews_builds_and_mentions_reach_the_device_in_the_list_while_on() {
    let dir = tempfile::tempdir().expect("temp dir");
    let gh = fake_gh(dir.path());
    answers(dir.path(), STATUS, GRAPH, NOTIFICATIONS);
    let (harness, creds, phone) = start(gh).await;
    let known = vec![phone.clone()];
    harness
        .alerts
        .set_connection(GITHUB, true, &known)
        .expect("on");
    let mut client = watching(&harness, &creds, &phone).await;

    harness.alerts.look_github_now().await;

    let list = until_github(&mut client, |list| {
        list.alerts.iter().any(|a| a.source == "GitHub")
    })
    .await
    .expect("the GitHub alerts");
    let got = names_of(&list);
    assert!(got.contains(&(
        "waits".to_string(),
        "1 review in acme/site".to_string(),
        "GitHub".to_string()
    )));
    assert!(got.contains(&(
        "failed".to_string(),
        "acme/site".to_string(),
        "GitHub".to_string()
    )));
    assert!(got.contains(&(
        "mentioned".to_string(),
        "acme/site".to_string(),
        "GitHub".to_string()
    )));
    assert_eq!(
        harness.alerts.github_sentence(),
        "Signed in as example-user."
    );
}

#[tokio::test]
async fn a_matter_that_is_no_longer_there_is_taken_away() {
    let dir = tempfile::tempdir().expect("temp dir");
    let gh = fake_gh(dir.path());
    answers(dir.path(), STATUS, GRAPH, NOTIFICATIONS);
    let (harness, creds, phone) = start(gh).await;
    harness
        .alerts
        .set_connection(GITHUB, true, std::slice::from_ref(&phone))
        .expect("on");
    let mut client = watching(&harness, &creds, &phone).await;
    harness.alerts.look_github_now().await;
    until_github(&mut client, |list| !names_of(list).is_empty())
        .await
        .expect("raised");

    answers(
        dir.path(),
        STATUS,
        r#"{"data":{"reviews":{"nodes":[]},"mine":{"nodes":[]}}}"#,
        "[]",
    );
    harness.alerts.look_github_now().await;
    let gone = until_github(&mut client, |list| names_of(list).is_empty()).await;
    assert!(
        gone.is_some(),
        "the review, the build and the mention are settled"
    );
}

#[tokio::test]
async fn a_chosen_project_leaves_the_others_out() {
    let dir = tempfile::tempdir().expect("temp dir");
    let gh = fake_gh(dir.path());
    answers(dir.path(), STATUS, GRAPH, NOTIFICATIONS);
    let (harness, creds, phone) = start(gh).await;
    harness
        .alerts
        .set_connection(GITHUB, true, std::slice::from_ref(&phone))
        .expect("on");
    harness
        .alerts
        .set_projects(GITHUB, vec!["acme/tools".to_string()])
        .expect("saved");
    let mut client = watching(&harness, &creds, &phone).await;
    first_list(&mut client).await;
    harness.alerts.look_github_now().await;
    client.expect_no_event(Duration::from_secs(1)).await;
    assert!(
        harness
            .alerts
            .visible(&phone, deck_host::alerts::service::Rights::default())
            .iter()
            .all(|a| a.source != "GitHub"),
        "no alert of acme/site when only acme/tools is chosen"
    );
}

async fn first_list(client: &mut TestClient) {
    match client.recv_event().await.body {
        Some(event::Body::AlertList(list)) => assert!(list.alerts.is_empty(), "{list:?}"),
        other => panic!("expected the alert list, got {other:?}"),
    }
}

#[tokio::test]
async fn nothing_is_read_while_the_connection_is_off_or_no_device_in_its_list_watches() {
    let dir = tempfile::tempdir().expect("temp dir");
    let gh = fake_gh(dir.path());
    answers(dir.path(), STATUS, GRAPH, NOTIFICATIONS);
    let (harness, _creds, phone) = start(gh).await;
    assert!(!deck_host::connections::github::in_use(
        &harness.alerts,
        &harness.alerts.connections().get(GITHUB)
    ));
    harness
        .alerts
        .set_connection(GITHUB, true, &[phone])
        .expect("on");
    assert!(
        !deck_host::connections::github::in_use(
            &harness.alerts,
            &harness.alerts.connections().get(GITHUB)
        ),
        "on, but no device of the list watches"
    );
}

#[tokio::test]
async fn a_signed_out_tool_says_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let gh = fake_gh(dir.path());
    answers(dir.path(), r#"{"hosts":{}}"#, GRAPH, NOTIFICATIONS);
    let (harness, _creds, phone) = start(gh).await;
    harness
        .alerts
        .set_connection(GITHUB, true, &[phone])
        .expect("on");
    harness.alerts.look_github_now().await;
    assert_eq!(harness.alerts.github_status(), Status::NotSignedIn);
}
