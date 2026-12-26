//! `connections.toml`: a missing file is everything off; what is saved comes back as it
//! was; keys this version does not know stay; a broken file is kept aside with every
//! connection off; a save that fails changes nothing.

use super::{ConnectionsStore, FILE_NAME};
use crate::connections::rules::switch;
use crate::connections::{CHATS, Connections, SCRIPTS};

fn path_in(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join(FILE_NAME)
}

fn switch_on(connections: &mut Connections, id: &str, devices: &[&str]) {
    let known: Vec<String> = devices.iter().map(|d| (*d).to_string()).collect();
    switch(connections.get_mut(id), true, &known);
}

#[test]
fn a_missing_file_means_everything_off_and_the_first_change_writes_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(dir.path());
    let store = ConnectionsStore::load(Some(path.clone()));
    assert!(!store.current().get(SCRIPTS).on);
    assert!(!path.exists(), "nothing is written before a change");

    store
        .update(|connections| switch_on(connections, SCRIPTS, &["phone"]))
        .expect("saved");
    assert!(path.exists());
    let again = ConnectionsStore::load(Some(path));
    assert!(again.current().sees(SCRIPTS, "phone"));
}

#[test]
fn what_is_saved_comes_back_as_it_was() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(dir.path());
    let store = ConnectionsStore::load(Some(path.clone()));
    store
        .update(|connections| {
            switch_on(connections, SCRIPTS, &["phone", "tablet"]);
            connections
                .get_mut(CHATS)
                .choices
                .insert("claude-code.done".to_string(), false);
        })
        .expect("saved");
    let before = store.current();
    let reloaded = ConnectionsStore::load(Some(path));
    assert_eq!(reloaded.current(), before);
}

#[test]
fn keys_this_version_does_not_know_are_kept() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(dir.path());
    std::fs::write(
        &path,
        "note = \"kept\"\n\n[connections.scripts]\non = false\ndevices = []\nfuture = 7\n",
    )
    .expect("written");
    let store = ConnectionsStore::load(Some(path.clone()));
    store
        .update(|connections| switch_on(connections, SCRIPTS, &["phone"]))
        .expect("saved");
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(text.contains("note = \"kept\""), "{text}");
    assert!(text.contains("future = 7"), "{text}");
    assert!(text.contains("on = true"), "{text}");
}

#[test]
fn a_broken_file_is_kept_aside_and_every_connection_is_off() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(dir.path());
    std::fs::write(&path, "[connections\nbroken = \n").expect("written");
    let store = ConnectionsStore::load(Some(path.clone()));
    assert_eq!(store.current(), Connections::default());
    assert!(!path.exists(), "the broken file is moved away");
    let aside =
        std::fs::read_to_string(dir.path().join("connections.toml.broken")).expect("kept aside");
    assert!(aside.contains("broken ="));
}

#[test]
fn a_value_of_the_wrong_type_counts_as_broken() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(dir.path());
    std::fs::write(&path, "[connections.scripts]\non = \"yes\"\n").expect("written");
    let store = ConnectionsStore::load(Some(path.clone()));
    assert!(!store.current().get(SCRIPTS).on);
    assert!(dir.path().join("connections.toml.broken").exists());
}

#[cfg(unix)]
#[test]
fn a_saved_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(dir.path());
    let store = ConnectionsStore::load(Some(path.clone()));
    store
        .update(|connections| switch_on(connections, SCRIPTS, &["phone"]))
        .expect("saved");
    let mode = std::fs::metadata(&path)
        .expect("metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_save_that_fails_changes_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    // A file where the folder should be: the save cannot make its folder.
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "x").expect("written");
    let store = ConnectionsStore::load(Some(blocker.join(FILE_NAME)));
    let before = store.current();
    let result = store.update(|connections| switch_on(connections, SCRIPTS, &["phone"]));
    assert!(result.is_err());
    assert_eq!(store.current(), before);
    assert!(!store.current().get(SCRIPTS).on);
}

#[test]
fn with_no_path_nothing_is_written() {
    let store = ConnectionsStore::load(None);
    store
        .update(|connections| switch_on(connections, SCRIPTS, &["phone"]))
        .expect("kept in memory");
    assert!(store.current().sees(SCRIPTS, "phone"));
}

#[test]
fn chats_keep_only_their_choices_in_the_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = path_in(dir.path());
    std::fs::write(
        &path,
        "[connections.chats]\non = true\ndevices = [\"phone\"]\n[connections.chats.choices]\n\"claude-code.done\" = false\n",
    )
    .expect("written");
    let store = ConnectionsStore::load(Some(path.clone()));
    store
        .update(|connections| {
            connections
                .get_mut(CHATS)
                .choices
                .insert("opencode.waits".to_string(), false);
        })
        .expect("saved");
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(!text.contains("on = true"), "{text}");
    assert!(!text.contains("devices"), "{text}");
    assert!(text.contains("\"claude-code.done\" = false"), "{text}");
    assert!(text.contains("\"opencode.waits\" = false"), "{text}");
    assert!(!store.current().get(CHATS).on);
}
