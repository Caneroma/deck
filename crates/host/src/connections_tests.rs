//! The connections' rules: switching on takes the devices known now, a device added
//! later is in no list, a removed device leaves every list, and an alert reaches a
//! device only while its connection is on and the device is in the list.

use super::rules::{forget_device, set_device, switch};
use super::{CHATS, Connection, Connections, SCRIPTS, chat_choice};

fn known(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

#[test]
fn everything_is_off_until_it_is_switched_on() {
    let connections = Connections::default();
    for id in [SCRIPTS, CHATS, "github"] {
        assert!(!connections.get(id).on, "{id} starts off");
        assert!(connections.get(id).devices.is_empty());
        assert!(!connections.sees(id, "phone"));
    }
}

#[test]
fn switching_on_takes_the_devices_known_now() {
    let mut connection = Connection::default();
    switch(&mut connection, true, &known(&["phone", "tablet"]));
    assert!(connection.on);
    assert_eq!(connection.devices, ["phone", "tablet"]);
}

#[test]
fn a_device_added_later_is_in_no_list() {
    let mut connections = Connections::default();
    switch(connections.get_mut(SCRIPTS), true, &known(&["phone"]));
    assert!(connections.sees(SCRIPTS, "phone"));
    assert!(!connections.sees(SCRIPTS, "new-phone"));
    assert_eq!(connections.get(SCRIPTS).devices, ["phone"]);
}

#[test]
fn switching_on_while_on_keeps_the_list_and_switching_off_stops_it() {
    let mut connection = Connection::default();
    switch(&mut connection, true, &known(&["phone"]));
    set_device(
        &mut connection,
        "tablet",
        false,
        &known(&["phone", "tablet"]),
    );
    switch(&mut connection, true, &known(&["phone", "tablet", "watch"]));
    assert_eq!(
        connection.devices,
        ["phone"],
        "a connection that is on keeps its list"
    );

    switch(
        &mut connection,
        false,
        &known(&["phone", "tablet", "watch"]),
    );
    assert!(!connection.on);
    assert!(!connection.on && connection.devices == ["phone"]);
}

#[test]
fn switching_on_again_takes_the_devices_known_then() {
    let mut connection = Connection::default();
    switch(&mut connection, true, &known(&["phone"]));
    switch(&mut connection, false, &known(&["phone"]));
    switch(&mut connection, true, &known(&["phone", "watch"]));
    assert_eq!(connection.devices, ["phone", "watch"]);
}

#[test]
fn a_list_has_no_repeats() {
    let mut connection = Connection::default();
    switch(&mut connection, true, &known(&["phone", "phone"]));
    assert_eq!(connection.devices, ["phone"]);
}

#[test]
fn a_device_is_put_in_only_when_known_and_taken_out_at_once() {
    let mut connection = Connection::default();
    switch(&mut connection, true, &known(&["phone"]));
    set_device(&mut connection, "ghost", true, &known(&["phone"]));
    assert_eq!(
        connection.devices,
        ["phone"],
        "an unknown device is not put in"
    );
    set_device(&mut connection, "phone", false, &known(&["phone"]));
    assert!(connection.devices.is_empty());
    set_device(&mut connection, "phone", true, &known(&["phone"]));
    assert_eq!(connection.devices, ["phone"]);
}

#[test]
fn a_removed_device_leaves_every_list() {
    let mut connections = Connections::default();
    switch(
        connections.get_mut(SCRIPTS),
        true,
        &known(&["phone", "tablet"]),
    );
    switch(
        connections.get_mut(CHATS),
        true,
        &known(&["phone", "tablet"]),
    );
    forget_device(&mut connections, "phone");
    assert_eq!(connections.get(SCRIPTS).devices, ["tablet"]);
    assert_eq!(connections.get(CHATS).devices, ["tablet"]);
    assert!(!connections.sees(SCRIPTS, "phone"));
}

#[test]
fn an_alert_reaches_a_device_only_while_on_and_listed() {
    let mut connections = Connections::default();
    switch(connections.get_mut(SCRIPTS), true, &known(&["phone"]));
    assert!(connections.sees(SCRIPTS, "phone"));
    assert!(!connections.sees(SCRIPTS, "tablet"));
    connections.get_mut(SCRIPTS).on = false;
    assert!(!connections.sees(SCRIPTS, "phone"));
}

#[test]
fn every_choice_is_on_until_it_is_kept_off() {
    let mut connection = Connection::default();
    assert!(connection.choice("claude-code.waits"));
    connection
        .choices
        .insert("claude-code.done".to_string(), false);
    assert!(!connection.choice("claude-code.done"));
    assert!(connection.choice("claude-code.waits"));
}

#[test]
fn a_chat_choice_is_named_by_its_program_and_word() {
    assert_eq!(chat_choice("Claude Code", "waits"), "claude-code.waits");
    assert_eq!(chat_choice("OpenCode", "failed"), "opencode.failed");
    assert_eq!(chat_choice("Antigravity", "done"), "antigravity.done");
}
