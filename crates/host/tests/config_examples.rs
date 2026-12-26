use std::path::Path;

use deck_host::config::HostConfig;
use deck_host::macros::{MacroKind, MacroRegistry};

#[test]
fn config_example_parses_with_expected_values_and_defaults() {
    let path = Path::new("../../examples/config.example.toml");
    let text = std::fs::read_to_string(path).expect("read config example");
    let config: HostConfig = toml::from_str(&text).expect("config example parses");

    assert_eq!(config.host.name.as_deref(), Some("DrawerDeck"));
    assert_eq!(config.host.bind, "0.0.0.0:47653");
    assert!(config.host.advertised_addrs.is_empty());
    assert_eq!(config.host.pairing_ttl_secs, 300);
    assert!(!config.host.dev);

    assert!(config.usage.claude.enabled);
    assert_eq!(config.usage.claude.poll_secs, 300);
    assert_eq!(config.usage.claude.credentials_path, None);
    assert_eq!(config.usage.claude.api_url, None);

    assert!(config.usage.opencode.enabled);
    assert_eq!(config.usage.opencode.poll_secs, 120);
    assert_eq!(config.usage.opencode.api_key_env, "OPENCODE_API_KEY");
    assert_eq!(config.usage.opencode.credentials_db, None);
    assert_eq!(config.usage.opencode.usage_url, None);

    assert!(config.usage.antigravity.enabled);
    assert_eq!(config.usage.antigravity.poll_secs, 180);
    assert_eq!(config.usage.manual_cooldown_secs, 60);
    assert_eq!(config.usage.idle_retry_secs, 600);
    assert_eq!(config.usage.max_backoff_secs, 1800);
    assert_eq!(config.usage.antigravity.command, "agy");

    assert_eq!(config.system.sample_interval_ms, 1000);
    assert_eq!(config.system.lhm_url, None);

    assert!(config.web.enabled);

    // The example matches the built-in defaults for these host/usage/system settings
    // (host.name is intentionally set in the example, unlike the default None).
    let defaults = HostConfig::default();
    assert_eq!(config.host.bind, defaults.host.bind);
    assert_eq!(config.host.pairing_ttl_secs, defaults.host.pairing_ttl_secs);
    assert_eq!(
        config.usage.claude.poll_secs,
        defaults.usage.claude.poll_secs
    );
    assert_eq!(
        config.usage.opencode.poll_secs,
        defaults.usage.opencode.poll_secs
    );
    assert_eq!(
        config.usage.antigravity.poll_secs,
        defaults.usage.antigravity.poll_secs
    );
    assert_eq!(
        config.system.sample_interval_ms,
        defaults.system.sample_interval_ms
    );
}

#[test]
fn macros_example_loads_and_validates() {
    let path = Path::new("../../examples/macros.example.toml");
    let registry = MacroRegistry::load(path).expect("macros example loads");
    let text = std::fs::read_to_string(path).expect("macros example reads");
    assert!(text.starts_with("# DrawerDeck macros example.\n"), "{text}");
    assert!(!text.contains("Open Deck"));

    assert_eq!(registry.macros().len(), 5);

    let hello = registry.get("echo_hello").expect("echo_hello macro");
    assert_eq!(hello.label, "Echo Hello");
    assert_eq!(hello.group, "Examples");
    assert_eq!(hello.color, "#5EEAD4");
    assert!(!hello.confirm);
    assert_eq!(hello.command, "cmd");
    assert_eq!(hello.args, vec!["/C", "echo hello"]);
    assert_eq!(hello.timeout_secs, 10);
    assert!(hello.env.is_empty());

    let confirmed = registry
        .get("echo_confirmed")
        .expect("echo_confirmed macro");
    assert!(confirmed.confirm);
    assert_eq!(confirmed.timeout_secs, 15);
    assert_eq!(
        confirmed.env.get("DECK_EXAMPLE").map(String::as_str),
        Some("1")
    );

    let notepad = registry.get("open_notepad").expect("open_notepad macro");
    assert_eq!(notepad.command, "notepad.exe");
    assert!(notepad.args.is_empty());
    assert_eq!(notepad.timeout_secs, 30);
    assert!(!notepad.confirm);

    let task_manager = registry.get("task_manager").expect("task_manager macro");
    assert_eq!(task_manager.kind, MacroKind::Hotkey);
    assert_eq!(task_manager.keys, vec!["ctrl", "shift", "escape"]);
    assert!(task_manager.command.is_empty());

    let docs = registry.get("open_docs").expect("open_docs macro");
    assert_eq!(docs.kind, MacroKind::Url);
    assert_eq!(docs.url, "https://example.com/docs");
    assert!(docs.keys.is_empty());

    // Phone-facing metadata keeps labels and ids but has no command fields.
    let metadata = registry.metadata();
    let ids: Vec<&str> = metadata.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "echo_hello",
            "echo_confirmed",
            "open_notepad",
            "task_manager",
            "open_docs"
        ]
    );
    assert_eq!(metadata[1].label, "Echo Confirmed");
    assert!(metadata[1].confirm);
}

/// The two tiles that only show are commented out in the example, as the level and the
/// one of a few are. Uncommented, they load and say what they are.
#[test]
fn macros_example_tiles_load_when_uncommented() {
    let path = Path::new("../../examples/macros.example.toml");
    let text = std::fs::read_to_string(path).expect("macros example reads");
    let start = text
        .find("# [[macros]]\n# id = \"now_playing\"")
        .expect("the tiles are in the example");
    let uncommented: String = text[start..]
        .lines()
        .map(|line| {
            line.strip_prefix("# ")
                .or(line.strip_prefix('#'))
                .unwrap_or(line)
        })
        .map(|line| format!("{line}\n"))
        .collect();
    let registry = MacroRegistry::from_toml(&uncommented).expect("the tiles load");
    assert_eq!(registry.macros().len(), 2);

    let music = registry.get("now_playing").expect("music tile");
    assert_eq!(music.kind, MacroKind::Music);
    assert!(music.command.is_empty());

    let limits = registry.get("claude_limits").expect("limits tile");
    assert_eq!(limits.kind, MacroKind::Limits);
    assert_eq!(limits.limits.as_deref(), Some("claude"));
}
