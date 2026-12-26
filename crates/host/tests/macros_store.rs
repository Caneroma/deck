use std::path::{Path, PathBuf};
use std::time::Duration;

use deck_host::macros::places::Place;
use deck_host::macros::tiles::Size;
use deck_host::macros::{
    MacroDefinition, MacroError, MacroRegistry, MacroService, MacroSettings, MacroStore,
};
use deck_protocol::{MacroList, MacroRun, MacroRunState};
use tokio::sync::watch;

const STARTER_PAIR: &str = r#"
[[macros]]
id = "alpha"
label = "Alpha"
command = "sh"
args = ["-c", "printf alpha"]

[[macros]]
id = "beta"
label = "Beta"
kind = "url"
url = "https://example.com/docs?token=query-secret"
"#;

fn definition(fields: &str) -> MacroDefinition {
    let text = format!("[[macros]]\n{fields}\n");
    MacroRegistry::from_toml(&text)
        .expect("valid test macro")
        .macros()[0]
        .clone()
}

fn echo_macro(id: &str, label: &str, text: &str) -> MacroDefinition {
    definition(&format!(
        "id = \"{id}\"\nlabel = \"{label}\"\ncommand = \"sh\"\nargs = [\"-c\", \"printf {text}\"]"
    ))
}

struct Fixture {
    _dir: tempfile::TempDir,
    path: PathBuf,
    service: MacroService,
    store: MacroStore,
}

fn fixture(initial: &str) -> Fixture {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("macros.toml");
    std::fs::write(&path, initial).expect("write initial file");
    let registry = MacroRegistry::load(&path).expect("initial file loads");
    let service = MacroService::new(registry, MacroSettings::default());
    let store = MacroStore::new(path.clone(), service.clone());
    Fixture {
        _dir: dir,
        path,
        service,
        store,
    }
}

fn ids(definitions: &[MacroDefinition]) -> Vec<&str> {
    definitions.iter().map(|d| d.id.as_str()).collect()
}

fn disk_ids(path: &Path) -> Vec<String> {
    MacroRegistry::load(path)
        .expect("disk file loads")
        .macros()
        .iter()
        .map(|d| d.id.clone())
        .collect()
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

async fn wait_terminal(rx: &mut watch::Receiver<MacroList>, run_id: &str) -> MacroRun {
    loop {
        let snapshot = rx.borrow_and_update().clone();
        if let Some(run) = snapshot.runs.iter().find(|run| run.run_id == run_id)
            && run.state != MacroRunState::Running as i32
        {
            return run.clone();
        }
        tokio::time::timeout(Duration::from_secs(5), rx.changed())
            .await
            .expect("run finished in time")
            .expect("catalog channel open");
    }
}

#[test]
fn to_toml_round_trips_every_kind_and_field() {
    let registry = MacroRegistry::from_toml(
        r##"
[[macros]]
id = "open-terminal"
label = "Terminal \"main\" \\ 1"
description = "Open a shell"
group = "Daily"
icon = ">_"
color = "#60A5FA"
confirm = true
command = "wt.exe"
args = ["-d", "."]
cwd = 'C:\Users\me'
timeout_secs = 45
env = { MODE = "fast", "SPACED KEY" = "value" }

[[macros]]
id = "play"
label = "Play"
kind = "hotkey"
keys = ["ctrl", "play_pause"]

[[macros]]
id = "docs"
label = "Docs"
kind = "url"
url = "https://example.com/a?b=c"
"##,
    )
    .expect("valid source");

    let text = registry.to_toml();
    assert!(text.starts_with('#'), "header comment first: {text}");
    let reloaded = MacroRegistry::from_toml(&text).expect("written file parses");
    assert_eq!(reloaded, registry);
}

#[test]
fn to_toml_leaves_out_default_fields() {
    let registry =
        MacroRegistry::from_definitions(vec![echo_macro("plain", "Plain", "x")]).expect("valid");
    let text = registry.to_toml();
    assert!(text.contains("[[macros]]"));
    assert!(text.contains("id = \"plain\""));
    assert!(!text.contains("color ="), "default color omitted: {text}");
    assert!(
        !text.contains("timeout_secs"),
        "default timeout omitted: {text}"
    );
    assert!(!text.contains("confirm"), "default confirm omitted: {text}");
    assert!(!text.contains("kind ="), "default kind omitted: {text}");
    assert!(!text.contains("[macros.env]"), "empty env omitted: {text}");
}

#[test]
fn from_definitions_applies_every_rule_of_from_toml() {
    let valid = echo_macro("ok", "  Trimmed  ", "x");
    let registry = MacroRegistry::from_definitions(vec![valid.clone()]).expect("valid");
    assert_eq!(registry.macros()[0].label, "Trimmed");

    let duplicate = MacroRegistry::from_definitions(vec![valid.clone(), valid.clone()]);
    assert!(matches!(duplicate, Err(MacroError::InvalidConfig(m)) if m.contains("duplicate")));

    let mut empty_label = valid.clone();
    empty_label.label = "   ".into();
    assert!(MacroRegistry::from_definitions(vec![empty_label]).is_err());

    let mut bad_id = valid.clone();
    bad_id.id = "Has Spaces".into();
    assert!(MacroRegistry::from_definitions(vec![bad_id]).is_err());

    let mut bad_color = valid.clone();
    bad_color.color = "red".into();
    assert!(MacroRegistry::from_definitions(vec![bad_color]).is_err());

    let mut command_with_keys = valid.clone();
    command_with_keys.keys = vec!["mute".into()];
    let error = MacroRegistry::from_definitions(vec![command_with_keys]).unwrap_err();
    assert_eq!(
        error,
        MacroError::InvalidConfig(
            "macro[0] (id 'ok'): field 'keys' is not valid for kind 'command'".into()
        )
    );

    let mut bad_scheme = definition(
        "id = \"link\"\nlabel = \"Link\"\nkind = \"url\"\nurl = \"https://example.com\"",
    );
    bad_scheme.url = "ftp://example.com".into();
    assert!(MacroRegistry::from_definitions(vec![bad_scheme]).is_err());
}

#[test]
fn failed_save_leaves_disk_and_catalog_unchanged() {
    let fixture = fixture(STARTER_PAIR);
    let before_bytes = std::fs::read(&fixture.path).expect("read");
    let before_catalog = fixture.service.definitions();

    let mut invalid = echo_macro("gamma", "Gamma", "g");
    invalid.label = String::new();
    let error = fixture
        .store
        .upsert(invalid)
        .expect_err("invalid change refused");
    assert!(matches!(error, MacroError::InvalidConfig(_)), "{error:?}");

    assert!(matches!(
        fixture.store.reorder(&["alpha".into()]),
        Err(MacroError::InvalidConfig(_))
    ));

    assert_eq!(std::fs::read(&fixture.path).expect("read"), before_bytes);
    assert_eq!(fixture.service.definitions(), before_catalog);
    assert!(!sibling(&fixture.path, ".bak").exists());
    assert!(!sibling(&fixture.path, ".tmp").exists());
}

#[test]
fn save_writes_atomically_and_keeps_one_backup() {
    let fixture = fixture(STARTER_PAIR);
    let original = std::fs::read(&fixture.path).expect("read");

    fixture
        .store
        .upsert(echo_macro("gamma", "Gamma", "g"))
        .expect("first save");
    assert_eq!(
        std::fs::read(sibling(&fixture.path, ".bak")).expect("backup exists"),
        original
    );
    assert!(!sibling(&fixture.path, ".tmp").exists());
    assert_eq!(disk_ids(&fixture.path), vec!["alpha", "beta", "gamma"]);

    let after_first = std::fs::read(&fixture.path).expect("read");
    fixture.store.remove("beta").expect("second save");
    assert_eq!(
        std::fs::read(sibling(&fixture.path, ".bak")).expect("backup exists"),
        after_first,
        "backup is overwritten, not accumulated"
    );
    assert_eq!(disk_ids(&fixture.path), vec!["alpha", "gamma"]);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&fixture.path)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn upsert_replaces_in_place_or_appends() {
    let fixture = fixture(STARTER_PAIR);
    fixture
        .store
        .upsert(echo_macro("alpha", "Alpha renamed", "a"))
        .expect("replace");
    fixture
        .store
        .upsert(echo_macro("delta", "Delta", "d"))
        .expect("append");
    let list = fixture.store.list();
    assert_eq!(ids(&list), vec!["alpha", "beta", "delta"]);
    assert_eq!(list[0].label, "Alpha renamed");
}

#[test]
fn remove_unknown_id_is_not_found() {
    let fixture = fixture(STARTER_PAIR);
    assert_eq!(
        fixture.store.remove("missing"),
        Err(MacroError::NotFound("missing".into()))
    );
}

#[test]
fn reorder_moves_macros_and_rejects_partial_or_unknown_lists() {
    let fixture = fixture(STARTER_PAIR);
    fixture
        .store
        .upsert(echo_macro("gamma", "Gamma", "g"))
        .expect("add");

    fixture
        .store
        .reorder(&["gamma".into(), "alpha".into(), "beta".into()])
        .expect("reorder");
    assert_eq!(ids(&fixture.store.list()), vec!["gamma", "alpha", "beta"]);
    assert_eq!(disk_ids(&fixture.path), vec!["gamma", "alpha", "beta"]);

    assert!(matches!(
        fixture.store.reorder(&["gamma".into(), "alpha".into()]),
        Err(MacroError::InvalidConfig(_))
    ));
    assert!(matches!(
        fixture
            .store
            .reorder(&["gamma".into(), "gamma".into(), "beta".into()]),
        Err(MacroError::InvalidConfig(_))
    ));
    assert_eq!(
        fixture
            .store
            .reorder(&["gamma".into(), "alpha".into(), "nope".into()]),
        Err(MacroError::NotFound("nope".into()))
    );
    assert_eq!(ids(&fixture.store.list()), vec!["gamma", "alpha", "beta"]);
}

#[test]
fn duplicate_gets_a_new_unique_id_and_copy_label() {
    let fixture = fixture(STARTER_PAIR);
    let first = fixture.store.duplicate("alpha").expect("first copy");
    let second = fixture.store.duplicate("alpha").expect("second copy");
    assert_ne!(first, "alpha");
    assert_ne!(first, second);
    assert!(first.starts_with("alpha-copy-"), "{first}");

    let list = fixture.store.list();
    assert_eq!(list[0].id, "alpha");
    assert_eq!(
        list[1].id, second,
        "newest copy sits right after the source"
    );
    assert_eq!(list[2].id, first);
    assert_eq!(list[1].label, "Alpha copy");
    assert_eq!(list[1].command, "sh");
    assert_eq!(list[1].args, vec!["-c", "printf alpha"]);

    let long_label = "L".repeat(48);
    fixture
        .store
        .upsert(echo_macro("long", &long_label, "l"))
        .expect("48 character label allowed");
    let copy = fixture
        .store
        .duplicate("long")
        .expect("copy of a long label");
    let copied = fixture
        .store
        .list()
        .into_iter()
        .find(|d| d.id == copy)
        .expect("copy listed");
    assert!(copied.label.ends_with(" copy"));
    assert!(copied.label.chars().count() <= 48);

    assert_eq!(
        fixture.store.duplicate("missing"),
        Err(MacroError::NotFound("missing".into()))
    );
}

#[test]
fn new_id_is_a_valid_lowercase_id_and_differs_per_call() {
    let valid = |id: &str| {
        !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let a = MacroStore::new_id("Open Docs!");
    let b = MacroStore::new_id("Open Docs!");
    assert!(a.starts_with("open-docs-"), "{a}");
    assert!(valid(&a), "{a}");
    assert_ne!(a, b);
    assert!(valid(&MacroStore::new_id("")));
    assert!(valid(&MacroStore::new_id("Ünïcode 😀")));
    assert!(valid(&MacroStore::new_id(&"x".repeat(300))));
}

#[tokio::test]
async fn watchers_receive_the_new_catalog_and_keep_runs() {
    let fixture = fixture(STARTER_PAIR);
    let mut rx = fixture.service.subscribe();
    let ack = fixture.service.run("alpha", false).expect("run accepted");
    wait_terminal(&mut rx, &ack.run_id).await;

    fixture
        .store
        .upsert(echo_macro("gamma", "Gamma", "g"))
        .expect("save");
    assert!(rx.has_changed().expect("channel open"));
    let seen = rx.borrow_and_update().clone();
    assert!(seen.macros.iter().any(|m| m.id == "gamma"));
    assert_eq!(seen.runs.len(), 1, "recent runs are kept");
    assert_eq!(seen.runs[0].run_id, ack.run_id);
}

#[tokio::test]
async fn freshly_added_macro_runs() {
    let fixture = fixture(STARTER_PAIR);
    // A program's output is not read: what it did shows in a file.
    let made = fixture.path.with_file_name("fresh-ran");
    let text = format!("x > {}", made.display());
    fixture
        .store
        .upsert(echo_macro("fresh", "Fresh", &text))
        .expect("save");
    let mut rx = fixture.service.subscribe();
    let ack = fixture.service.run("fresh", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert_eq!(std::fs::read_to_string(made).expect("it ran"), "x");
}

#[tokio::test]
async fn removed_macro_keeps_running_to_its_end() {
    let fixture = fixture(STARTER_PAIR);
    let made = fixture.path.with_file_name("slow-ran");
    fixture
        .store
        .upsert(definition(&format!(
            "id = \"slow\"\nlabel = \"Slow\"\ncommand = \"sh\"\nargs = [\"-c\", \"sleep 0.3; printf done > {}\"]",
            made.display()
        )))
        .expect("save");
    let mut rx = fixture.service.subscribe();
    let ack = fixture.service.run("slow", false).expect("run accepted");
    fixture.store.remove("slow").expect("remove while running");
    assert!(fixture.service.run("slow", false).is_err());

    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert_eq!(std::fs::read_to_string(made).expect("it ran"), "done");
}

#[test]
fn catalog_metadata_never_carries_command_data() {
    let fixture = fixture(STARTER_PAIR);
    fixture
        .store
        .upsert(definition(
            "id = \"secret\"\nlabel = \"Secret\"\ncommand = \"sh\"\nargs = [\"-c\", \"echo ARG-SECRET\"]\ncwd = \"/CWD-SECRET\"\nenv = { TOKEN = \"ENV-SECRET\" }",
        ))
        .expect("save");
    let catalog = format!("{:?}", fixture.service.catalog().macros);
    assert!(catalog.contains("Secret"));
    for secret in [
        "ARG-SECRET",
        "CWD-SECRET",
        "ENV-SECRET",
        "echo",
        "query-secret",
    ] {
        assert!(!catalog.contains(secret), "leaked {secret}");
    }
}

#[test]
fn reload_publishes_hand_edits_and_refuses_broken_ones() {
    let fixture = fixture(STARTER_PAIR);
    std::fs::write(
        &fixture.path,
        "[[macros]]\nid = \"hand\"\nlabel = \"Hand edit\"\ncommand = \"sh\"\nargs = [\"-c\", \"true\"]\n",
    )
    .expect("hand edit");
    fixture.store.reload_from_file().expect("reload");
    assert_eq!(ids(&fixture.store.list()), vec!["hand"]);

    std::fs::write(&fixture.path, "[[macros]\nbroken").expect("broken edit");
    assert!(matches!(
        fixture.store.reload_from_file(),
        Err(MacroError::InvalidConfig(_))
    ));
    assert_eq!(ids(&fixture.store.list()), vec!["hand"]);
}

const PAGED: &str = r#"
[[macros]]
id = "a1"
label = "A1"
group = "Work"
command = "sh"
args = ["-c", "true"]

[[macros]]
id = "b1"
label = "B1"
group = "Games"
command = "sh"
args = ["-c", "true"]

[[macros]]
id = "a2"
label = "A2"
group = "Work"
command = "sh"
args = ["-c", "true"]

[[macros]]
id = "loose"
label = "Loose"
command = "sh"
args = ["-c", "true"]
"#;

fn groups(definitions: &[MacroDefinition]) -> Vec<&str> {
    definitions.iter().map(|d| d.group.as_str()).collect()
}

#[test]
fn rename_group_gives_every_button_of_the_group_the_new_name() {
    let fixture = fixture(PAGED);
    fixture
        .store
        .rename_group("Work", "Office")
        .expect("rename");
    assert_eq!(
        groups(&fixture.store.list()),
        ["Office", "Games", "Office", ""]
    );
    let on_disk = MacroRegistry::load(&fixture.path).expect("disk file loads");
    assert_eq!(groups(on_disk.macros()), ["Office", "Games", "Office", ""]);
    // one write: the backup is the file as it was before this change
    assert_eq!(
        std::fs::read_to_string(sibling(&fixture.path, ".bak")).expect("backup"),
        PAGED
    );
}

#[test]
fn rename_group_refuses_an_unknown_group_and_leaves_the_file_alone() {
    let fixture = fixture(PAGED);
    assert_eq!(
        fixture.store.rename_group("Nope", "Office"),
        Err(MacroError::NotFound("Nope".into()))
    );
    assert_eq!(std::fs::read_to_string(&fixture.path).expect("file"), PAGED);
    assert!(!sibling(&fixture.path, ".bak").exists());
}

#[test]
fn rename_group_to_the_same_name_changes_nothing() {
    let fixture = fixture(PAGED);
    fixture
        .store
        .rename_group("Work", "Work")
        .expect("same name");
    assert_eq!(std::fs::read_to_string(&fixture.path).expect("file"), PAGED);
    assert!(!sibling(&fixture.path, ".bak").exists());
}

#[test]
fn move_group_before_moves_its_buttons_together_in_front_of_another_group() {
    let fixture = fixture(PAGED);
    fixture
        .store
        .move_group_before("Games", Some("Work"))
        .expect("move");
    assert_eq!(ids(&fixture.store.list()), ["b1", "a1", "a2", "loose"]);
    assert_eq!(disk_ids(&fixture.path), ["b1", "a1", "a2", "loose"]);
}

#[test]
fn move_group_before_none_moves_the_group_to_the_end() {
    let fixture = fixture(PAGED);
    fixture
        .store
        .move_group_before("Work", None)
        .expect("move to end");
    assert_eq!(ids(&fixture.store.list()), ["b1", "loose", "a1", "a2"]);
}

#[test]
fn move_group_before_refuses_unknown_groups_and_moving_before_itself_is_a_no_op() {
    let fixture = fixture(PAGED);
    assert_eq!(
        fixture.store.move_group_before("Nope", None),
        Err(MacroError::NotFound("Nope".into()))
    );
    assert_eq!(
        fixture.store.move_group_before("Work", Some("Nope")),
        Err(MacroError::NotFound("Nope".into()))
    );
    fixture
        .store
        .move_group_before("Work", Some("Work"))
        .expect("same group");
    assert_eq!(ids(&fixture.store.list()), ["a1", "b1", "a2", "loose"]);
    assert_eq!(std::fs::read_to_string(&fixture.path).expect("file"), PAGED);
}

#[test]
fn restore_puts_deleted_buttons_back_at_their_old_places_in_one_write() {
    let fixture = fixture(PAGED);
    let before = fixture.store.list();
    fixture.store.remove("a1").expect("remove first");
    fixture.store.remove("a2").expect("remove third");
    assert_eq!(ids(&fixture.store.list()), ["b1", "loose"]);

    fixture
        .store
        .restore(vec![(2, before[2].clone()), (0, before[0].clone())])
        .expect("restore");
    assert_eq!(ids(&fixture.store.list()), ["a1", "b1", "a2", "loose"]);
    assert_eq!(disk_ids(&fixture.path), ["a1", "b1", "a2", "loose"]);
    // one write for both buttons: the backup is the file before the restore
    assert_eq!(disk_ids(&sibling(&fixture.path, ".bak")), ["b1", "loose"]);
}

#[test]
fn restore_refuses_a_button_whose_id_is_in_use_and_keeps_the_file() {
    let fixture = fixture(PAGED);
    let before = fixture.store.list();
    let result = fixture.store.restore(vec![(0, before[1].clone())]);
    assert!(matches!(result, Err(MacroError::InvalidConfig(_))));
    assert_eq!(ids(&fixture.store.list()), ["a1", "b1", "a2", "loose"]);
    assert_eq!(std::fs::read_to_string(&fixture.path).expect("file"), PAGED);
}

#[test]
fn remove_many_deletes_every_listed_button_in_one_write() {
    let fixture = fixture(PAGED);
    fixture
        .store
        .remove_many(&["a1", "a2"])
        .expect("removed together");
    assert_eq!(ids(&fixture.store.list()), ["b1", "loose"]);
    assert_eq!(disk_ids(&fixture.path), ["b1", "loose"]);
    // one write: the backup is the file as it was before the removal
    assert_eq!(
        std::fs::read_to_string(sibling(&fixture.path, ".bak")).expect("backup"),
        PAGED
    );
}

#[test]
fn remove_many_with_an_unknown_id_changes_nothing() {
    let fixture = fixture(PAGED);
    let result = fixture.store.remove_many(&["a1", "nope"]);
    assert!(matches!(result, Err(MacroError::NotFound(_))));
    assert_eq!(ids(&fixture.store.list()), ["a1", "b1", "a2", "loose"]);
    assert_eq!(std::fs::read_to_string(&fixture.path).expect("file"), PAGED);
}

#[test]
fn remove_many_of_nothing_writes_nothing() {
    let fixture = fixture(PAGED);
    fixture.store.remove_many(&[]).expect("nothing to remove");
    assert_eq!(std::fs::read_to_string(&fixture.path).expect("file"), PAGED);
    assert!(!sibling(&fixture.path, ".bak").exists());
}

#[test]
fn remove_many_publishes_the_new_catalog_once_for_the_devices() {
    let fixture = fixture(PAGED);
    let mut rx = fixture.service.subscribe();
    rx.borrow_and_update();
    fixture
        .store
        .remove_many(&["a1", "b1"])
        .expect("removed together");
    assert!(rx.has_changed().expect("channel open"), "devices are told");
    let published: Vec<String> = rx
        .borrow_and_update()
        .macros
        .iter()
        .map(|m| m.id.clone())
        .collect();
    assert_eq!(published, ["a2", "loose"]);
    assert!(
        !rx.has_changed().expect("channel open"),
        "told once, not per button"
    );
}

#[test]
fn remove_many_that_cannot_be_written_changes_neither_the_file_nor_the_catalog() {
    let fixture = fixture(PAGED);
    // A directory where the temporary file goes makes the write fail.
    std::fs::create_dir(sibling(&fixture.path, ".tmp")).expect("block temp file");
    let before = fixture.service.definitions();
    let result = fixture.store.remove_many(&["a1", "b1"]);
    assert!(
        matches!(result, Err(MacroError::InvalidConfig(_))),
        "{result:?}"
    );
    assert_eq!(std::fs::read_to_string(&fixture.path).expect("file"), PAGED);
    assert_eq!(fixture.service.definitions(), before);
}

/// Old places only, as the owner's file has them: nothing of the tile form yet.
const OLD_PLACES: &str = r#"
[[macros]]
id = "a1"
label = "A1"
group = "Work"
command = "sh"
args = ["-c", "printf a1"]
[macros.place]
phone = [0, 1]

[[macros]]
id = "b1"
label = "B1"
group = "Work"
command = "sh"
args = ["-c", "printf b1"]

[[macros]]
id = "wheel"
label = "Wheel"
group = "Work"
kind = "level"
[macros.level]
of = "pc"
how = "wheel"
"#;

fn tile(id: &str, at: (u32, u32), size: (u32, u32)) -> (String, Place, Size) {
    (
        id.to_string(),
        Place::new(at.0, at.1),
        Size::new(size.0, size.1),
    )
}

fn copy_before_tiles(path: &Path) -> PathBuf {
    path.with_file_name("macros-before-tiles.toml")
}

#[test]
fn set_tiles_writes_each_place_and_only_a_size_that_is_not_the_normal_one() {
    let fixture = fixture(OLD_PLACES);
    fixture
        .store
        .set_tiles(&[
            tile("a1", (0, 0), (1, 1)),
            tile("b1", (1, 0), (2, 2)),
            tile("wheel", (2, 0), (2, 1)),
        ])
        .expect("tiles written");
    let read = MacroRegistry::load(&fixture.path).expect("file loads");
    let placed: Vec<_> = read
        .macros()
        .iter()
        .map(|d| (d.id.as_str(), d.place.at, d.place.size, d.place.phone))
        .collect();
    assert_eq!(
        placed,
        [
            ("a1", Some(Place::new(0, 0)), None, None),
            ("b1", Some(Place::new(1, 0)), Some(Size::new(2, 2)), None),
            ("wheel", Some(Place::new(2, 0)), None, None),
        ]
    );
    let text = std::fs::read_to_string(&fixture.path).expect("file");
    assert_eq!(text.matches("size = ").count(), 1, "{text}");
    assert!(!text.contains("phone = "), "{text}");
}

#[test]
fn set_tiles_takes_the_old_places_of_every_button_of_the_deck_and_keeps_the_others() {
    const TWO_DECKS: &str = r#"
[[macros]]
id = "a1"
label = "A1"
group = "Work"
command = "sh"
args = ["-c", "printf a1"]
[macros.place]
phone = [0, 1]
tablet = [0, 2]

[[macros]]
id = "b1"
label = "B1"
group = "Work"
command = "sh"
args = ["-c", "printf b1"]
[macros.place]
tablet = [3, 3]

[[macros]]
id = "home"
label = "Home"
group = "Home"
command = "sh"
args = ["-c", "printf home"]
[macros.place]
phone = [1, 0]
tablet = [1, 1]
"#;
    let fixture = fixture(TWO_DECKS);
    fixture
        .store
        .set_tiles(&[tile("a1", (0, 0), (1, 1)), tile("b1", (1, 0), (1, 1))])
        .expect("tiles written");
    let read = MacroRegistry::load(&fixture.path).expect("file loads");
    let places: Vec<_> = read
        .macros()
        .iter()
        .map(|d| (d.id.as_str(), d.place.phone, d.place.tablet))
        .collect();
    assert_eq!(
        places,
        [
            ("a1", None, None),
            ("b1", None, None),
            ("home", Some(Place::new(1, 0)), Some(Place::new(1, 1))),
        ],
        "the deck written to loses its old places in the same write; another deck keeps them"
    );
    assert_eq!(
        std::fs::read_to_string(copy_before_tiles(&fixture.path)).expect("copy"),
        TWO_DECKS,
        "the kept copy has the old places"
    );
}

#[test]
fn set_tiles_refuses_an_unknown_id_or_a_size_the_button_does_not_have_and_writes_nothing() {
    let fixture = fixture(OLD_PLACES);
    let unknown = fixture
        .store
        .set_tiles(&[tile("a1", (0, 0), (1, 1)), tile("nope", (1, 0), (1, 1))]);
    assert!(matches!(unknown, Err(MacroError::NotFound(_))));
    let wrong_size = fixture.store.set_tiles(&[tile("wheel", (2, 0), (1, 1))]);
    assert!(matches!(wrong_size, Err(MacroError::InvalidConfig(_))));
    assert_eq!(
        std::fs::read_to_string(&fixture.path).expect("file"),
        OLD_PLACES
    );
    assert!(!copy_before_tiles(&fixture.path).exists());
    assert!(fixture.store.list().iter().all(|d| d.place.at.is_none()));
}

#[test]
fn the_first_tile_change_copies_the_file_once_to_macros_before_tiles() {
    let fixture = fixture(OLD_PLACES);
    fixture
        .store
        .set_tiles(&[tile("a1", (0, 0), (1, 1))])
        .expect("first change");
    let copy = copy_before_tiles(&fixture.path);
    assert_eq!(std::fs::read_to_string(&copy).expect("copy"), OLD_PLACES);
    fixture
        .store
        .set_tiles(&[tile("b1", (1, 0), (2, 2))])
        .expect("second change");
    assert_eq!(std::fs::read_to_string(&copy).expect("copy"), OLD_PLACES);
}

#[test]
fn an_existing_copy_before_tiles_is_never_written_over() {
    let fixture = fixture(OLD_PLACES);
    let copy = copy_before_tiles(&fixture.path);
    std::fs::write(&copy, "kept by hand\n").expect("write copy");
    fixture
        .store
        .set_tiles(&[tile("a1", (0, 0), (1, 1))])
        .expect("change");
    assert_eq!(
        std::fs::read_to_string(&copy).expect("copy"),
        "kept by hand\n"
    );
}

/// When the copy cannot be made, nothing is written and the error is told.
#[cfg(unix)]
#[test]
fn if_the_copy_cannot_be_made_nothing_is_written_and_the_error_is_told() {
    let fixture = fixture(OLD_PLACES);
    let elsewhere = fixture.path.with_file_name("nowhere.toml");
    std::os::unix::fs::symlink(&elsewhere, copy_before_tiles(&fixture.path)).expect("link");
    let result = fixture.store.set_tiles(&[tile("a1", (0, 0), (1, 1))]);
    assert!(matches!(result, Err(MacroError::InvalidConfig(_))));
    assert_eq!(
        std::fs::read_to_string(&fixture.path).expect("file"),
        OLD_PLACES
    );
    assert!(!elsewhere.exists(), "the link was not followed");
    assert!(fixture.store.list().iter().all(|d| d.place.at.is_none()));
}

/// Reading a file with old places never writes it.
#[test]
fn reading_a_file_with_old_places_writes_nothing() {
    let fixture = fixture(OLD_PLACES);
    let loaded = MacroRegistry::load(&fixture.path).expect("loads");
    assert_eq!(loaded.macros().len(), 3);
    fixture.store.reload_from_file().expect("reload");
    let _ = fixture.store.list();
    assert_eq!(
        std::fs::read_to_string(&fixture.path).expect("file"),
        OLD_PLACES
    );
    assert!(!copy_before_tiles(&fixture.path).exists());
    assert!(!sibling(&fixture.path, ".bak").exists());
}

/// A copy takes no place of what it copies, but keeps its size.
#[test]
fn a_copy_keeps_its_size_and_takes_no_place() {
    let fixture = fixture(OLD_PLACES);
    fixture
        .store
        .set_tiles(&[tile("b1", (1, 0), (2, 2))])
        .expect("tiles written");
    let copy_id = fixture.store.duplicate("b1").expect("copied");
    let copy = fixture
        .store
        .list()
        .into_iter()
        .find(|d| d.id == copy_id)
        .expect("copy listed");
    assert_eq!(copy.place.size, Some(Size::new(2, 2)));
    assert_eq!(copy.place.at, None);
    assert_eq!(copy.place.phone, None);
}
