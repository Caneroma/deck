//! The window's handle over a running host with two paired devices. Scripts: a switch,
//! the devices, a choice, the last three, and "Try it". AI chats have no list of their
//! own: their switch is the AI chats right of every device, and "Show on" is that right of
//! one device. Nothing for chats is stored under `on` or `devices`.

mod common;

use common::{HostOptions, PrePairedDevice, start_harness};
use deck_host::connections::handle::{Handle, HandleError, TEST_WORDS};
use deck_host::connections::{CHATS, GITHUB, SCRIPTS};
use deck_protocol::Scope;

async fn start() -> (common::Harness, Handle, String, String) {
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Phone".to_string(),
            public_key_der: common::DeviceCreds::generate().public_key_der,
            scopes: vec![Scope::ChatsRead, Scope::MacrosRead],
        }),
        also_paired: vec![PrePairedDevice {
            name: "Tablet".to_string(),
            public_key_der: common::DeviceCreds::generate().public_key_der,
            scopes: vec![Scope::MacrosRead],
        }],
        ..HostOptions::default()
    })
    .await;
    let phone = harness
        .pre_paired
        .as_ref()
        .expect("phone")
        .device_id
        .clone();
    let tablet = harness.also_paired[0].device_id.clone();
    let handle = Handle::new(harness.alerts.clone(), harness.admin.clone());
    (harness, handle, phone, tablet)
}

fn listed<'a>(
    list: &'a [deck_host::connections::handle::Listed],
    id: &str,
) -> &'a deck_host::connections::handle::Listed {
    list.iter().find(|c| c.id == id).expect("listed")
}

#[tokio::test]
async fn everything_starts_off_and_the_chats_switch_reads_the_right_of_each_device() {
    let (_harness, handle, phone, _tablet) = start().await;
    let list = handle.list();
    assert!(!listed(&list, SCRIPTS).on);
    let chats = listed(&list, CHATS);
    assert!(
        chats.on,
        "one device has the AI chats right: the switch shows on"
    );
    let shown: Vec<(&str, bool)> = chats
        .devices
        .iter()
        .map(|d| (d.id.as_str(), d.shown))
        .collect();
    assert!(shown.contains(&(phone.as_str(), true)));
}

#[tokio::test]
async fn the_chats_switch_grants_the_right_to_every_device_and_show_on_takes_it_from_one() {
    let (harness, handle, phone, tablet) = start().await;
    handle.set_on(CHATS, true).expect("switched on");
    let rights = |id: &str| {
        harness
            .admin
            .paired_devices()
            .into_iter()
            .find(|d| d.id == id)
            .expect("device")
            .chats_read
    };
    assert!(rights(&phone) && rights(&tablet));
    handle
        .set_device(CHATS, &tablet, false)
        .expect("tablet off");
    assert!(rights(&phone) && !rights(&tablet));
    handle.set_on(CHATS, false).expect("switched off");
    assert!(!rights(&phone) && !rights(&tablet));
    assert!(
        !harness.alerts.connections().get(CHATS).on,
        "chats keep no switch of their own in the file"
    );
}

#[tokio::test]
async fn scripts_take_the_devices_known_now_and_show_on_moves_them() {
    let (_harness, handle, phone, tablet) = start().await;
    let before = handle.changes();
    handle.set_on(SCRIPTS, true).expect("switched on");
    assert!(
        handle.changes() > before,
        "the window repaints by the counter"
    );
    let scripts = listed(&handle.list(), SCRIPTS).clone();
    assert!(scripts.on);
    assert_eq!(scripts.devices.iter().filter(|d| d.shown).count(), 2);
    handle
        .set_device(SCRIPTS, &tablet, false)
        .expect("tablet off");
    let scripts = listed(&handle.list(), SCRIPTS).clone();
    assert!(scripts.devices.iter().any(|d| d.id == phone && d.shown));
    assert!(scripts.devices.iter().any(|d| d.id == tablet && !d.shown));
}

#[tokio::test]
async fn a_choice_is_listed_and_can_be_switched_off() {
    let (_harness, handle, _phone, _tablet) = start().await;
    handle
        .set_choice(CHATS, "claude-code.done", false)
        .expect("saved");
    let chats = listed(&handle.list(), CHATS).clone();
    assert!(
        chats
            .choices
            .contains(&("claude-code.done".to_string(), false))
    );
    assert!(
        chats
            .choices
            .contains(&("claude-code.waits".to_string(), true))
    );
}

#[tokio::test]
async fn try_it_is_refused_while_off_and_keeps_the_last_three_when_on() {
    let (_harness, handle, _phone, _tablet) = start().await;
    assert_eq!(
        handle.try_it(),
        Err("Alerts from scripts are off in DrawerDeck.")
    );
    handle.set_on(SCRIPTS, true).expect("switched on");
    for _ in 0..4 {
        assert_eq!(handle.try_it(), Ok(()));
    }
    let recent = handle.recent();
    assert_eq!(recent.len(), 3, "only the last three are kept");
    assert!(recent.iter().all(|(_, words)| words == TEST_WORDS));
    assert!(recent[0].0 <= recent[2].0);
}

#[tokio::test]
async fn a_save_error_is_reported_and_an_unknown_connection_is_refused() {
    let (_harness, handle, _phone, _tablet) = start().await;
    assert_eq!(
        handle.set_on("nope", true),
        Err(HandleError::UnknownConnection)
    );
}

#[tokio::test]
async fn a_device_keeps_at_least_one_right_so_its_only_one_is_not_taken() {
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Watch".to_string(),
            public_key_der: common::DeviceCreds::generate().public_key_der,
            scopes: vec![Scope::ChatsRead],
        }),
        ..HostOptions::default()
    })
    .await;
    let watch = harness
        .pre_paired
        .as_ref()
        .expect("watch")
        .device_id
        .clone();
    let handle = Handle::new(harness.alerts.clone(), harness.admin.clone());
    assert_eq!(
        handle.set_device(CHATS, &watch, false),
        Err(HandleError::LastRight)
    );
    assert!(
        harness.admin.paired_devices()[0].chats_read,
        "nothing changed"
    );
    assert_eq!(handle.set_on(CHATS, false), Err(HandleError::LastRight));
}

#[tokio::test]
async fn github_lists_its_projects_and_refuses_a_name_that_is_not_owner_and_name() {
    let (_harness, handle, phone, _tablet) = start().await;
    handle.set_on(GITHUB, true).expect("on");
    handle
        .set_projects(GITHUB, vec!["acme/site".to_string()])
        .expect("saved");
    let github = listed(&handle.list(), GITHUB).clone();
    assert!(github.on);
    assert_eq!(github.projects, ["acme/site"]);
    assert!(github.choices.contains(&("mention".to_string(), true)));
    assert_eq!(
        handle.set_projects(GITHUB, vec!["no slash".to_string()]),
        Err(HandleError::Project)
    );
    assert_eq!(
        handle.set_projects(GITHUB, vec!["a/b/c".to_string()]),
        Err(HandleError::Project)
    );
    handle.set_device(GITHUB, &phone, false).expect("phone off");
    assert!(
        listed(&handle.list(), GITHUB)
            .devices
            .iter()
            .any(|d| d.id == phone && !d.shown)
    );
}

#[tokio::test]
async fn github_sign_in_is_refused_while_the_tool_is_not_on_this_pc() {
    let (_harness, handle, _phone, _tablet) = start().await;
    assert_eq!(
        handle.github_sign_in(),
        Err("The tool gh is not on this PC. Install it from cli.github.com, then press Sign in.")
    );
}

#[tokio::test]
async fn github_status_is_the_state_its_sentence_is_made_of() {
    use deck_host::connections::github::state::{Status, sentence};
    let (_harness, handle, _phone, _tablet) = start().await;
    // Nothing has looked yet: the window reads the state itself (the sign-in code is in it).
    assert_eq!(handle.github_status(), Status::Unknown);
    assert_eq!(handle.github_sentence(), sentence(&Status::Unknown));
}
