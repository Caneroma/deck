//! The timer tile: `kind = "timer"` (1 by 1). It is read, checked, written back the
//! same, told to a device as a control of its own, and never run. A timer keeps no
//! command, icon, confirm, keys or press of its own: what it does is in `timers`.

use deck_protocol::Control;

use super::service::MacroService;
use super::tiles::{Size, size_of, sizes_for};
use super::{MacroKind, MacroRegistry, MacroSettings};

fn timer(body: &str) -> String {
    format!("[[macros]]\nid = \"tea\"\nlabel = \"Tea\"\nkind = \"timer\"\n{body}")
}

fn error_of(text: &str) -> String {
    MacroRegistry::from_toml(text)
        .expect_err("the file is refused")
        .to_string()
}

#[test]
fn a_timer_reads_as_one_tile_and_a_device_gets_a_timer_control() {
    let registry = MacroRegistry::from_toml(&timer("")).expect("valid macros");
    let definition = registry.get("tea").expect("button");
    assert_eq!(definition.kind, MacroKind::Timer);
    assert_eq!(sizes_for(definition), [Size::new(1, 1)]);
    assert_eq!(size_of(definition), Size::new(1, 1));

    let metadata = &registry.metadata()[0];
    assert_eq!(metadata.control, Control::Timer as i32);
    assert_eq!(Control::Timer as i32, 6);
    assert!(!metadata.is_switch);
    assert!(!metadata.blind);
    assert!(!metadata.stoppable);
    assert!(metadata.limits_of.is_empty());
    assert!(metadata.choices.is_empty());
}

#[test]
fn a_timer_takes_only_its_size_so_a_written_other_size_falls_back_to_one_by_one() {
    let registry = MacroRegistry::from_toml(&timer("[macros.place]\nat = [0, 0]\nsize = [2, 2]\n"))
        .expect("valid macros");
    let definition = registry.get("tea").expect("button");
    assert_eq!(size_of(definition), Size::new(1, 1));
}

#[test]
fn a_timer_takes_no_command_keys_icon_device_hold_or_confirm() {
    let fields = [
        "command = \"app\"\n",
        "args = [\"x\"]\n",
        "keys = [\"a\"]\n",
        "url = \"https://example.com\"\n",
        "device = \"out\"\n",
        "hold = true\n",
        "timeout_secs = 5\n",
        "icon = \":timer\"\n",
        "limits = \"claude\"\n",
    ];
    for body in fields {
        let problem = error_of(&timer(body));
        assert!(problem.contains("not valid"), "{body}: {problem}");
    }
    let confirm = error_of(&timer("confirm = true\n"));
    assert!(confirm.contains("confirm"), "{confirm}");
}

#[test]
fn a_timer_keeps_its_label_group_color_and_place_and_writes_back_the_same() {
    let text = timer("group = \"Kitchen\"\ncolor = \"#AC93FF\"\n[macros.place]\nat = [3, 1]\n");
    let registry = MacroRegistry::from_toml(&text).expect("valid macros");
    let written = registry.to_toml();
    assert!(written.contains("kind = \"timer\""), "{written}");
    let again = MacroRegistry::from_toml(&written).expect("the written file loads");
    assert_eq!(again.macros(), registry.macros());
    let tea = again.get("tea").expect("timer");
    assert_eq!(tea.group, "Kitchen");
    assert_eq!(tea.color, "#AC93FF");
}

#[test]
fn a_run_of_a_timer_is_refused_like_a_tile() {
    let service = MacroService::new(
        MacroRegistry::from_toml(&timer("")).expect("valid macros"),
        MacroSettings::default(),
    );
    let refused = service.run("tea", false).expect_err("a timer is not run");
    assert!(refused.to_string().contains("not run"), "{refused}");
}
