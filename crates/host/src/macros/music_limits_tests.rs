//! The two tiles that only show: `kind = "music"` (4 by 2, the Music tile) and
//! `kind = "limits"` with `limits = "claude"` (2 by 1, the AI limits tile). Read,
//! checked, written back the same, told to a device as a control of their own,
//! and never run.

use deck_protocol::Control;

use super::service::MacroService;
use super::tiles::{Size, size_of, sizes_for};
use super::{MacroKind, MacroRegistry, MacroSettings};

fn music(body: &str) -> String {
    format!("[[macros]]\nid = \"now\"\nlabel = \"Now playing\"\nkind = \"music\"\n{body}")
}

fn limits(body: &str) -> String {
    format!("[[macros]]\nid = \"left\"\nlabel = \"AI limits\"\nkind = \"limits\"\n{body}")
}

fn error_of(text: &str) -> String {
    MacroRegistry::from_toml(text)
        .expect_err("the file is refused")
        .to_string()
}

#[test]
fn music_reads_as_a_tile_of_four_by_two_and_a_device_gets_a_music_control() {
    let registry = MacroRegistry::from_toml(&music("")).expect("valid macros");
    let definition = registry.get("now").expect("button");
    assert_eq!(definition.kind, MacroKind::Music);
    assert_eq!(sizes_for(definition), [Size::new(4, 2)]);
    assert_eq!(size_of(definition), Size::new(4, 2));

    let metadata = &registry.metadata()[0];
    assert_eq!(metadata.control, Control::Music as i32);
    assert!(!metadata.is_switch);
    assert!(!metadata.blind);
    assert!(metadata.limits_of.is_empty());
    assert!(metadata.choices.is_empty());
}

#[test]
fn music_takes_only_its_size_so_a_written_other_size_falls_back_to_four_by_two() {
    let registry = MacroRegistry::from_toml(&music("[macros.place]\nat = [0, 0]\nsize = [2, 1]\n"))
        .expect("valid macros");
    let definition = registry.get("now").expect("button");
    assert_eq!(size_of(definition), Size::new(4, 2));
}

#[test]
fn limits_reads_claude_as_a_tile_of_two_by_one_and_a_device_gets_a_limits_control() {
    let registry =
        MacroRegistry::from_toml(&limits("limits = \"claude\"\n")).expect("valid macros");
    let definition = registry.get("left").expect("button");
    assert_eq!(definition.kind, MacroKind::Limits);
    assert_eq!(definition.limits.as_deref(), Some("claude"));
    assert_eq!(sizes_for(definition), [Size::new(2, 1)]);

    let metadata = &registry.metadata()[0];
    assert_eq!(metadata.control, Control::Limits as i32);
    assert_eq!(metadata.limits_of, "claude");
    assert!(!metadata.is_switch);
    assert!(!metadata.blind);
}

#[test]
fn limits_names_one_of_the_providers_the_usage_adapters_have() {
    for id in ["claude", "opencode", "antigravity"] {
        MacroRegistry::from_toml(&limits(&format!("limits = \"{id}\"\n")))
            .unwrap_or_else(|problem| panic!("{id} is a provider: {problem}"));
    }
    let unknown = error_of(&limits("limits = \"nobody\"\n"));
    assert!(unknown.contains("limits"), "{unknown}");
    assert!(
        unknown.contains("nobody") || unknown.contains("provider"),
        "{unknown}"
    );
}

#[test]
fn limits_needs_its_provider_and_a_string() {
    let missing = error_of(&limits(""));
    assert!(missing.contains("limits"), "{missing}");
    let not_text = error_of(&limits("limits = 3\n"));
    assert!(not_text.contains("'limits' must be a string"), "{not_text}");
}

#[test]
fn the_limits_field_belongs_to_limits_only() {
    let other =
        error_of("[[macros]]\nid = \"a\"\nlabel = \"A\"\ncommand = \"app\"\nlimits = \"claude\"\n");
    assert!(
        other.contains("'limits' is not valid for kind 'command'"),
        "{other}"
    );
}

#[test]
fn both_tiles_take_no_command_keys_switch_hold_device_or_confirm() {
    let fields = [
        "command = \"app\"\n",
        "args = [\"x\"]\n",
        "keys = [\"a\"]\n",
        "url = \"https://example.com\"\n",
        "device = \"out\"\n",
        "hold = true\n",
        "timeout_secs = 5\n",
    ];
    for body in fields {
        for text in [music(body), limits(&format!("limits = \"claude\"\n{body}"))] {
            let problem = error_of(&text);
            assert!(problem.contains("not valid"), "{body}: {problem}");
        }
    }
    let confirm = error_of(&music("confirm = true\n"));
    assert!(confirm.contains("confirm"), "{confirm}");
    let confirm = error_of(&limits("limits = \"claude\"\nconfirm = true\n"));
    assert!(confirm.contains("confirm"), "{confirm}");
}

#[test]
fn a_tile_keeps_its_label_group_color_and_place_and_writes_back_the_same() {
    let text = "[[macros]]\n\
id = \"now\"\n\
label = \"Now playing\"\n\
kind = \"music\"\n\
group = \"Watch\"\n\
color = \"#AC93FF\"\n\
[macros.place]\n\
at = [0, 0]\n\
\n\
[[macros]]\n\
id = \"left\"\n\
label = \"AI limits\"\n\
kind = \"limits\"\n\
limits = \"claude\"\n\
[macros.place]\n\
at = [2, 4]\n\
size = [2, 1]\n";
    let registry = MacroRegistry::from_toml(text).expect("valid macros");
    let written = registry.to_toml();
    assert!(written.contains("kind = \"music\""), "{written}");
    assert!(written.contains("kind = \"limits\""), "{written}");
    assert!(written.contains("limits = \"claude\""), "{written}");
    let again = MacroRegistry::from_toml(&written).expect("the written file loads");
    assert_eq!(again.macros(), registry.macros());
    let now = again.get("now").expect("music");
    assert_eq!(now.group, "Watch");
    assert_eq!(now.color, "#AC93FF");
}

#[test]
fn a_run_of_a_tile_is_refused_like_a_level() {
    let text = format!("{}\n{}", music(""), limits("limits = \"claude\"\n"));
    let service = MacroService::new(
        MacroRegistry::from_toml(&text).expect("valid macros"),
        MacroSettings::default(),
    );
    for id in ["now", "left"] {
        let refused = service.run(id, false).expect_err("a tile is not run");
        assert!(refused.to_string().contains("not run"), "{id}: {refused}");
    }
}
