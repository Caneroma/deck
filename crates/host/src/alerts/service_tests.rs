//! The alerts of the PC as devices see them: each device gets what its rights allow,
//! a connection's alerts go to the devices in its list while it is on, a tap takes only
//! what the device sees, and the chats are read only while a device with the chats
//! right watches.

use deck_protocol::{ChatState, MacroRun, MacroRunState};

use super::{AlertService, Rights};
use crate::alerts::book::{Alert, Right, What};
use crate::chats::{ChatService, ChatView};
use crate::connections::store::ConnectionsStore;
use crate::connections::{CHATS as CHATS_CONNECTION, SCRIPTS};
use crate::macros::{MacroRegistry, MacroService, MacroSettings};

const TEXT: &str = "[[macros]]\nid = \"backup\"\nlabel = \"Back up\"\ncommand = \"backup-tool\"\n";

const CHATS: Rights = Rights {
    chats: true,
    buttons: false,
};
const BUTTONS: Rights = Rights {
    chats: false,
    buttons: true,
};
const NONE: Rights = Rights {
    chats: false,
    buttons: false,
};

fn service() -> AlertService {
    let macros = MacroService::new(
        MacroRegistry::from_toml(TEXT).expect("valid macros"),
        MacroSettings::default(),
    );
    AlertService::start(macros, ChatService::pretend(), ConnectionsStore::load(None))
}

/// Lets the tasks of the service run until they wait.
async fn settle() {
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
}

fn known(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

fn names(alerts: Vec<Alert>) -> Vec<String> {
    alerts.into_iter().map(|a| a.name).collect()
}

/// A connection's alert, raised the way a source raises one.
fn raise_script(alerts: &AlertService) {
    super::lock(&alerts.inner.book).raise(
        "script:1",
        "Script",
        What::Done,
        "Backup is done",
        Right::Connection(SCRIPTS),
        1,
    );
}

fn asking() -> ChatView {
    ChatView {
        id: 1,
        program: "Claude",
        title: "Plan the trip".to_string(),
        state: ChatState::NeedsYou,
        since_ms: 1,
    }
}

fn failed_run() -> MacroRun {
    MacroRun {
        run_id: "r1".to_string(),
        macro_id: "backup".to_string(),
        state: MacroRunState::Failed as i32,
        ..Default::default()
    }
}

#[tokio::test]
async fn a_device_sees_only_the_alerts_of_its_rights() {
    let alerts = service();
    settle().await;
    alerts.look_chats(&[asking()]);
    alerts.look_buttons(&[failed_run()]);

    let chats: Vec<String> = alerts
        .visible("phone", CHATS)
        .into_iter()
        .map(|a| a.source)
        .collect();
    assert_eq!(chats, ["Claude"]);
    let buttons: Vec<String> = alerts
        .visible("phone", BUTTONS)
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(buttons, ["Back up"]);
    assert!(alerts.visible("phone", NONE).is_empty());
}

#[tokio::test]
async fn a_tap_takes_only_what_the_device_sees() {
    let alerts = service();
    settle().await;
    alerts.look_chats(&[ChatView {
        state: ChatState::Failed,
        ..asking()
    }]);
    alerts.look_buttons(&[failed_run()]);

    alerts.clear(&[], "phone", BUTTONS);
    let left: Vec<String> = alerts
        .visible(
            "phone",
            Rights {
                chats: true,
                buttons: true,
            },
        )
        .into_iter()
        .map(|a| a.source)
        .collect();
    assert_eq!(
        left,
        ["Claude"],
        "the button's alert went, the chat's stayed"
    );
}

#[tokio::test]
async fn the_chats_are_read_only_while_a_device_with_the_chats_right_watches() {
    let alerts = service();
    settle().await;
    assert_eq!(alerts.chat_demand(), 0);
    let chats = alerts.watch("phone", CHATS);
    assert_eq!(alerts.chat_demand(), 1);
    let buttons = alerts.watch("phone", BUTTONS);
    assert_eq!(
        alerts.chat_demand(),
        1,
        "a device without the chats right adds no demand"
    );
    drop(chats);
    assert_eq!(alerts.chat_demand(), 0);
    drop(buttons);
    assert_eq!(alerts.chat_demand(), 0);
}

#[tokio::test]
async fn a_watcher_hears_of_each_change_of_the_list() {
    let alerts = service();
    settle().await;
    let mut watch = alerts.watch("phone", BUTTONS);
    watch.changes.borrow_and_update();
    alerts.look_chats(&[asking()]);
    alerts.look_buttons(&[failed_run()]);
    assert!(watch.changes.has_changed().expect("open"));
}

#[tokio::test]
async fn a_connection_alert_goes_to_the_devices_in_its_list_while_it_is_on() {
    let alerts = service();
    settle().await;
    raise_script(&alerts);
    assert!(
        alerts.visible("phone", NONE).is_empty(),
        "a connection that is off shows nothing"
    );

    alerts
        .set_connection(SCRIPTS, true, &known(&["phone", "tablet"]))
        .expect("saved");
    assert_eq!(names(alerts.visible("phone", NONE)), ["Backup is done"]);
    assert_eq!(names(alerts.visible("tablet", NONE)), ["Backup is done"]);
    assert!(
        alerts.visible("watch", NONE).is_empty(),
        "a device that was not known when it was switched on is in no list"
    );

    alerts
        .set_connection_device(SCRIPTS, "tablet", false, &known(&["phone", "tablet"]))
        .expect("saved");
    assert!(alerts.visible("tablet", NONE).is_empty());
    assert_eq!(names(alerts.visible("phone", NONE)), ["Backup is done"]);

    alerts.set_connection(SCRIPTS, false, &[]).expect("saved");
    assert!(alerts.visible("phone", NONE).is_empty());
}

#[tokio::test]
async fn a_connection_alert_needs_no_scope_only_the_list() {
    let alerts = service();
    settle().await;
    raise_script(&alerts);
    alerts
        .set_connection(SCRIPTS, true, &known(&["phone"]))
        .expect("saved");
    assert_eq!(
        names(alerts.visible("phone", Rights::default())),
        ["Backup is done"]
    );
}

#[tokio::test]
async fn a_change_of_a_connection_is_sent_to_a_watcher_at_once() {
    let alerts = service();
    settle().await;
    raise_script(&alerts);
    let mut watch = alerts.watch("phone", Rights::default());
    watch.changes.borrow_and_update();
    alerts
        .set_connection(SCRIPTS, true, &known(&["phone"]))
        .expect("saved");
    assert!(
        watch.changes.has_changed().expect("open"),
        "a new list reaches the open watch"
    );
}

#[tokio::test]
async fn a_tap_by_a_device_outside_the_list_leaves_the_connection_alert() {
    let alerts = service();
    settle().await;
    raise_script(&alerts);
    alerts
        .set_connection(SCRIPTS, true, &known(&["phone"]))
        .expect("saved");
    alerts.clear(&[], "tablet", NONE);
    assert_eq!(names(alerts.visible("phone", NONE)), ["Backup is done"]);
    alerts.clear(&[], "phone", NONE);
    assert!(alerts.visible("phone", NONE).is_empty());
}

#[tokio::test]
async fn a_removed_device_leaves_every_connection_list() {
    let alerts = service();
    settle().await;
    raise_script(&alerts);
    alerts
        .set_connection(SCRIPTS, true, &known(&["phone", "tablet"]))
        .expect("saved");
    alerts.forget_devices(&known(&["phone"])).expect("saved");
    assert!(alerts.visible("phone", NONE).is_empty());
    assert_eq!(names(alerts.visible("tablet", NONE)), ["Backup is done"]);
}

#[tokio::test]
async fn a_matter_switched_off_in_tell_me_when_is_not_raised() {
    let alerts = service();
    settle().await;
    alerts
        .set_choice(CHATS_CONNECTION, "claude.waits", false)
        .expect("saved");
    alerts.look_chats(&[asking()]);
    assert!(alerts.visible("phone", CHATS).is_empty());
    alerts
        .set_choice(CHATS_CONNECTION, "claude.waits", true)
        .expect("saved");
    alerts.look_chats(&[ChatView {
        state: ChatState::Working,
        ..asking()
    }]);
    alerts.look_chats(&[asking()]);
    assert_eq!(names(alerts.visible("phone", CHATS)), ["Plan the trip"]);
}

#[tokio::test]
async fn a_script_alert_is_refused_while_its_connection_is_off() {
    let alerts = service();
    settle().await;
    assert_eq!(
        alerts.take_script_alert("Backup is done"),
        Err("Alerts from scripts are off in DrawerDeck.")
    );
    assert!(alerts.visible("phone", NONE).is_empty());
}

#[tokio::test]
async fn a_script_alert_is_kept_as_says_from_script_for_the_devices_in_its_list() {
    let alerts = service();
    settle().await;
    alerts
        .set_connection(SCRIPTS, true, &known(&["phone"]))
        .expect("saved");
    assert_eq!(alerts.take_script_alert("  Backup\u{7} is done  "), Ok(()));

    let seen = alerts.visible("phone", NONE);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].source, "Script");
    assert_eq!(seen[0].what.word(), "says");
    assert_eq!(seen[0].name, "Backup is done");
    assert!(!seen[0].needs_you(), "a script's words never wait");
    assert!(alerts.visible("tablet", NONE).is_empty());
}

#[tokio::test]
async fn a_script_alert_needs_words_and_at_most_twenty_a_minute() {
    let alerts = service();
    settle().await;
    alerts
        .set_connection(SCRIPTS, true, &known(&["phone"]))
        .expect("saved");
    assert_eq!(
        alerts.take_script_alert(" \n "),
        Err("Say what the alert is about, in quotes.")
    );
    for n in 0..20 {
        assert_eq!(alerts.take_script_alert(&format!("Alert {n}")), Ok(()));
    }
    assert_eq!(
        alerts.take_script_alert("One too many"),
        Err("Too many alerts from scripts: wait a minute.")
    );
    assert_eq!(alerts.visible("phone", NONE).len(), 20);
}

#[tokio::test]
async fn a_device_that_watches_is_listed_until_it_lets_go() {
    let alerts = service();
    settle().await;
    assert!(alerts.watching_devices().is_empty());
    let phone = alerts.watch("phone", NONE);
    let tablet = alerts.watch("tablet", BUTTONS);
    let mut watching = alerts.watching_devices();
    watching.sort();
    assert_eq!(watching, ["phone", "tablet"]);
    drop(phone);
    assert_eq!(alerts.watching_devices(), ["tablet"]);
    drop(tablet);
    assert!(alerts.watching_devices().is_empty());
}
