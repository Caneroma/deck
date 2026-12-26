use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use deck_host::input::InputError;
use deck_host::macros::starter::{STARTER_TEMPLATE, create_macros_file_if_missing};
use deck_host::macros::{
    Interpreter, MacroActions, MacroError, MacroKind, MacroRegistry, MacroService, MacroSettings,
    available_interpreters,
};
use deck_protocol::{Macro, MacroList, MacroRun, MacroRunState, Modifier};
use prost::Message as _;
use tokio::sync::watch;

const VALID_TOML: &str = r##"
[[macros]]
id = "open_terminal"
label = "  Open Terminal  "
description = "Open Windows Terminal"
group = "Daily"
icon = ">_"
color = "#5EEAD4"
confirm = false
command = "wt.exe"
args = ["-d", "."]
cwd = 'C:\Users\me'
timeout_secs = 30
env = { SECRET_TOKEN = "super-secret-env-value" }

[[macros]]
id = "second-macro_2"
label = "Second"
command = "echo"
"##;

fn invalid_message(toml: &str) -> String {
    match MacroRegistry::from_toml(toml) {
        Err(MacroError::InvalidConfig(message)) => message,
        other => panic!("expected InvalidConfig, got {other:?}"),
    }
}

fn single_macro(extra: &str) -> String {
    format!("[[macros]]\nid = \"demo\"\nlabel = \"Demo\"\ncommand = \"echo\"\n{extra}\n")
}

#[test]
fn registry_parses_valid_macros_and_applies_defaults() {
    let registry = MacroRegistry::from_toml(VALID_TOML).expect("valid macros file");
    assert_eq!(registry.macros().len(), 2);

    let first = registry.get("open_terminal").expect("first macro");
    assert_eq!(first.id, "open_terminal");
    assert_eq!(first.label, "Open Terminal");
    assert_eq!(first.description, "Open Windows Terminal");
    assert_eq!(first.group, "Daily");
    assert_eq!(first.icon, ">_");
    assert_eq!(first.color, "#5EEAD4");
    assert!(!first.confirm);
    assert_eq!(first.command, "wt.exe");
    assert_eq!(first.args, vec!["-d", "."]);
    assert_eq!(first.cwd.as_deref(), Some(r"C:\Users\me"));
    assert_eq!(first.timeout_secs, 30);
    assert_eq!(
        first.env,
        BTreeMap::from([(
            "SECRET_TOKEN".to_string(),
            "super-secret-env-value".to_string()
        )])
    );

    let second = registry.get("second-macro_2").expect("second macro");
    assert_eq!(second.label, "Second");
    assert_eq!(second.description, "");
    assert_eq!(second.group, "");
    assert_eq!(second.icon, "");
    assert_eq!(second.color, "#5EEAD4");
    assert!(!second.confirm);
    assert_eq!(second.command, "echo");
    assert!(second.args.is_empty());
    assert_eq!(second.cwd, None);
    // Not written: no limit.
    assert_eq!(second.timeout_secs, 0);
    assert!(second.env.is_empty());
    assert!(registry.get("missing").is_none());

    assert!(registry.macros()[1].label == "Second");
}

#[test]
fn registry_empty_and_missing_file() {
    let empty = MacroRegistry::empty();
    assert!(empty.macros().is_empty());

    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("does-not-exist.toml");
    let loaded = MacroRegistry::load(&missing).expect("missing file is empty");
    assert!(loaded.macros().is_empty());

    let path = dir.path().join("macros.toml");
    std::fs::write(&path, VALID_TOML).expect("write macros");
    let loaded = MacroRegistry::load(&path).expect("valid file loads");
    assert_eq!(loaded.macros().len(), 2);
}

#[test]
fn registry_rejects_duplicate_ids_with_index() {
    let message = invalid_message(
        r#"
[[macros]]
id = "dup"
label = "One"
command = "true"

[[macros]]
id = "dup"
label = "Two"
command = "true"
"#,
    );
    assert!(message.contains("dup"), "message: {message}");
    assert!(message.contains("[1]"), "message: {message}");
}

#[test]
fn registry_rejects_bad_ids() {
    let long_id = "a".repeat(65);
    for bad in ["Bad", "has space", "bad.dot", "bad/slash", long_id.as_str()] {
        let toml = format!("[[macros]]\nid = \"{bad}\"\nlabel = \"Demo\"\ncommand = \"echo\"\n");
        let message = invalid_message(&toml);
        assert!(message.contains("[0]"), "message: {message}");
        assert!(message.contains(bad), "message: {message}");
    }

    let missing = invalid_message("[[macros]]\nlabel = \"Demo\"\ncommand = \"echo\"\n");
    assert!(missing.contains("[0]"), "message: {missing}");

    let valid = MacroRegistry::from_toml(
        "[[macros]]\nid = \"a-b_c9\"\nlabel = \"Demo\"\ncommand = \"echo\"\n",
    )
    .expect("allowed id characters");
    assert_eq!(valid.macros()[0].id, "a-b_c9");

    let max_len = "a".repeat(64);
    let valid = MacroRegistry::from_toml(&format!(
        "[[macros]]\nid = \"{max_len}\"\nlabel = \"Demo\"\ncommand = \"echo\"\n"
    ))
    .expect("64-char id allowed");
    assert_eq!(valid.macros()[0].id, max_len);
}

#[test]
fn registry_rejects_empty_and_oversized_labels() {
    for label in ["", "   "] {
        let toml = format!("[[macros]]\nid = \"demo\"\nlabel = \"{label}\"\ncommand = \"echo\"\n");
        let message = invalid_message(&toml);
        assert!(message.contains("[0]"), "message: {message}");
        assert!(message.contains("demo"), "message: {message}");
    }

    let message = invalid_message("[[macros]]\nid = \"demo\"\ncommand = \"echo\"\n");
    assert!(message.contains("[0]"), "message: {message}");
    assert!(message.contains("demo"), "message: {message}");

    let too_long = "x".repeat(49);
    let message = invalid_message(
        "[[macros]]\nid = \"demo\"\nlabel = \"{{label}}\"\ncommand = \"echo\"\n"
            .replace("{{label}}", &too_long)
            .as_str(),
    );
    assert!(message.contains("[0]"), "message: {message}");
    assert!(message.contains("demo"), "message: {message}");

    let max = "x".repeat(48);
    let toml = format!("[[macros]]\nid = \"demo\"\nlabel = \"{max}\"\ncommand = \"echo\"\n");
    let valid = MacroRegistry::from_toml(&toml).expect("48-char label allowed");
    assert_eq!(valid.macros()[0].label.chars().count(), 48);
}

#[test]
fn registry_rejects_bad_colors() {
    for color in ["red", "#12345", "#1234567", "#12345G", "5EEAD4"] {
        let message = invalid_message(&single_macro(&format!("color = \"{color}\"")));
        assert!(message.contains("[0]"), "message: {message}");
        assert!(message.contains("demo"), "message: {message}");
    }

    let valid = single_macro("color = \"#aBcDeF\"");
    assert!(MacroRegistry::from_toml(&valid).is_ok());
}

#[test]
fn registry_rejects_out_of_range_timeouts() {
    for timeout in [0u64, 3601] {
        let message = invalid_message(&single_macro(&format!("timeout_secs = {timeout}")));
        assert!(message.contains("[0]"), "message: {message}");
        assert!(message.contains("demo"), "message: {message}");
    }

    assert!(MacroRegistry::from_toml(&single_macro("timeout_secs = 1")).is_ok());
    assert!(MacroRegistry::from_toml(&single_macro("timeout_secs = 3600")).is_ok());
}

#[test]
fn registry_rejects_missing_or_empty_command_without_leaking_env() {
    let secret = "do-not-leak-this-env-value";

    let missing =
        format!("[[macros]]\nid = \"demo\"\nlabel = \"Demo\"\nenv = {{ TOKEN = \"{secret}\" }}\n");
    let message = invalid_message(&missing);
    assert!(message.contains("[0]"), "message: {message}");
    assert!(message.contains("demo"), "message: {message}");
    assert!(message.contains("command"), "message: {message}");
    assert!(!message.contains(secret), "message leaked env: {message}");

    for command in ["", "   "] {
        let toml = format!(
            "[[macros]]\nid = \"demo\"\nlabel = \"Demo\"\ncommand = \"{command}\"\nenv = {{ TOKEN = \"{secret}\" }}\n"
        );
        let message = invalid_message(&toml);
        assert!(message.contains("[0]"), "message: {message}");
        assert!(!message.contains(secret), "message leaked env: {message}");
    }
}

#[test]
fn registry_type_errors_name_macro_without_echoing_scalar_values() {
    let numeric = "[[macros]]\nid = \"demo\"\nlabel = \"Demo\"\ncommand = \"echo\"\nenv = { TOKEN = 12345 }\n";
    let message = invalid_message(numeric);
    assert!(message.contains("[0]"), "message: {message}");
    assert!(message.contains("demo"), "message: {message}");
    assert!(message.contains("env"), "message: {message}");
    assert!(!message.contains("12345"), "message leaked env: {message}");

    let sentinel = "SENTINEL-9f3a7c";
    let cases = [
        (format!("timeout_secs = \"{sentinel}\""), "timeout_secs"),
        (format!("confirm = \"{sentinel}\""), "confirm"),
        (format!("args = [[\"{sentinel}\"]]"), "args"),
        ("cwd = 987654321".to_string(), "cwd"),
        (format!("env = \"{sentinel}\""), "env"),
        (format!("env = {{ TOKEN = [\"{sentinel}\"] }}"), "env"),
        (format!("description = [\"{sentinel}\"]"), "description"),
    ];
    for (field, field_name) in cases {
        let toml =
            format!("[[macros]]\nid = \"demo\"\nlabel = \"Demo\"\ncommand = \"echo\"\n{field}\n");
        let message = invalid_message(&toml);
        assert!(message.contains("[0]"), "message: {message}");
        assert!(message.contains("demo"), "message: {message}");
        assert!(message.contains(field_name), "message: {message}");
        assert!(
            !message.contains(sentinel),
            "message leaked value: {message}"
        );
        assert!(
            !message.contains("987654321"),
            "message leaked value: {message}"
        );
    }

    let malformed = format!(
        "[[macros]]\nid = \"demo\"\nlabel = \"Demo\"\ncommand = \"echo\"\nenv = {{ TOKEN = {sentinel} }}\n"
    );
    let message = invalid_message(&malformed);
    assert!(
        !message.contains(sentinel),
        "message leaked value: {message}"
    );
    assert!(!message.is_empty());
}

#[test]
fn registry_rejects_invalid_toml_and_invalid_loaded_file() {
    let message = invalid_message("[[macros]]\nid = ");
    assert!(!message.is_empty());

    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("bad.toml");
    std::fs::write(&path, "not = [valid").expect("write bad file");
    match MacroRegistry::load(&path) {
        Err(MacroError::InvalidConfig(message)) => assert!(!message.is_empty()),
        other => panic!("expected InvalidConfig, got {other:?}"),
    }
}

#[test]
fn registry_metadata_omits_command_data() {
    let registry = MacroRegistry::from_toml(VALID_TOML).expect("valid macros file");
    let metadata = registry.metadata();
    assert_eq!(metadata.len(), 2);
    assert_eq!(metadata[0].id, "open_terminal");
    assert_eq!(metadata[0].label, "Open Terminal");
    assert_eq!(metadata[0].description, "Open Windows Terminal");
    assert_eq!(metadata[0].group, "Daily");
    assert_eq!(metadata[0].icon, ">_");
    assert_eq!(metadata[0].color, "#5EEAD4");
    assert!(!metadata[0].confirm);

    let rendered = format!("{metadata:?}");
    for secret in [
        "wt.exe",
        "SECRET_TOKEN",
        "super-secret-env-value",
        r"C:\Users\me",
    ] {
        assert!(
            !rendered.contains(secret),
            "metadata leaked {secret}: {rendered}"
        );
    }
}

#[test]
fn macro_settings_defaults() {
    let settings = MacroSettings::default();
    assert_eq!(settings.max_concurrent, 4);
    assert_eq!(settings.max_recent_runs, 20);
    assert_eq!(settings.output_tail_bytes, 8192);
}

fn service_with(toml: &str, settings: MacroSettings) -> MacroService {
    let registry = MacroRegistry::from_toml(toml).expect("valid macros");
    MacroService::new(registry, settings)
}

async fn wait_terminal(rx: &mut watch::Receiver<MacroList>, run_id: &str) -> MacroRun {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            {
                let catalog = rx.borrow_and_update().clone();
                if let Some(run) = catalog.runs.iter().find(|run| run.run_id == run_id)
                    && run.state != MacroRunState::Running as i32
                {
                    return run.clone();
                }
            }
            rx.changed().await.expect("watch channel closed");
        }
    })
    .await
    .expect("timed out waiting for macro run")
}

#[test]
fn service_catalog_metadata_excludes_command_data() {
    let service = service_with(VALID_TOML, MacroSettings::default());
    let catalog = service.catalog();
    assert_eq!(catalog.macros.len(), 2);
    assert!(catalog.runs.is_empty());
    assert_eq!(catalog.macros[0].id, "open_terminal");
    assert_eq!(catalog.macros[0].label, "Open Terminal");
    assert_eq!(catalog.macros[0].description, "Open Windows Terminal");
    assert_eq!(catalog.macros[0].group, "Daily");
    assert_eq!(catalog.macros[0].icon, ">_");
    assert_eq!(catalog.macros[0].color, "#5EEAD4");
    assert!(!catalog.macros[0].confirm);

    let encoded = catalog.encode_to_vec();
    for secret in [
        "wt.exe",
        "SECRET_TOKEN",
        "super-secret-env-value",
        r"C:\Users\me",
    ] {
        assert!(
            !encoded
                .windows(secret.len())
                .any(|window| window == secret.as_bytes()),
            "encoded catalog leaked {secret}"
        );
        assert!(
            !format!("{catalog:?}").contains(secret),
            "debug catalog leaked {secret}"
        );
    }
}

#[test]
fn run_unknown_macro_returns_not_found() {
    let service = service_with("", MacroSettings::default());
    match service.run("missing", true) {
        Err(MacroError::NotFound(id)) => assert_eq!(id, "missing"),
        other => panic!("expected NotFound, got {other:?}"),
    }
    assert!(service.catalog().runs.is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn runs_successful_macro_and_updates_catalog() {
    let service = service_with(
        r#"
[[macros]]
id = "hello"
label = "Hello"
kind = "script"
interpreter = "sh"
script = 'printf hello'
"#,
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    assert!(rx.borrow_and_update().runs.is_empty());

    let ack = service.run("hello", false).expect("run accepted");
    let running = service.catalog();
    assert_eq!(running.runs.len(), 1);
    let run = &running.runs[0];
    assert_eq!(run.run_id, ack.run_id);
    assert_eq!(run.macro_id, "hello");
    assert_eq!(run.macro_label, "Hello");
    assert_eq!(run.state, MacroRunState::Running as i32);
    assert_eq!(run.exit_code, None);
    assert!(run.started_at_ms > 0);
    assert_eq!(run.finished_at_ms, 0);
    assert!(run.error.is_empty());

    rx.changed().await.expect("running update");
    let seen_running = rx.borrow_and_update().clone();
    assert_eq!(seen_running.runs[0].state, MacroRunState::Running as i32);

    rx.changed().await.expect("terminal update");
    let finished = rx.borrow_and_update().clone();
    let run = &finished.runs[0];
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert_eq!(run.exit_code, Some(0));
    assert!(
        run.output_tail.contains("hello"),
        "tail: {}",
        run.output_tail
    );
    assert!(run.error.is_empty());
    assert!(run.finished_at_ms >= run.started_at_ms);
    assert!(run.finished_at_ms > 0);
    assert_eq!(
        service.catalog().runs[0].state,
        MacroRunState::Succeeded as i32
    );
    assert!(!rx.has_changed().unwrap());
}

#[cfg(unix)]
#[tokio::test]
async fn runs_failing_macro_with_exit_code_and_stderr_tail() {
    let service = service_with(
        r#"
[[macros]]
id = "fails"
label = "Fails"
kind = "script"
interpreter = "sh"
script = 'printf oops >&2; exit 2'
"#,
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();
    let ack = service.run("fails", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert_eq!(run.exit_code, Some(2));
    assert!(
        run.output_tail.contains("oops"),
        "tail: {}",
        run.output_tail
    );
    assert!(!run.error.is_empty());
    assert!(run.finished_at_ms >= run.started_at_ms);
}

#[cfg(unix)]
#[tokio::test]
async fn nonexistent_command_fails_without_exit_code() {
    let service = service_with(
        r#"
[[macros]]
id = "missing"
label = "Missing"
command = "/definitely/not/a/real/deck-macro-command-xyz"
"#,
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();
    let ack = service.run("missing", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert_eq!(run.exit_code, None);
    assert!(!run.error.is_empty());
    assert!(run.output_tail.is_empty());
    assert!(run.finished_at_ms >= run.started_at_ms);
    assert!(run.finished_at_ms > 0);
}

#[cfg(unix)]
#[tokio::test]
async fn confirm_required_macro_requires_acknowledgement() {
    let service = service_with(
        r#"
[[macros]]
id = "guarded"
label = "Guarded"
confirm = true
command = "sh"
args = ["-c", "printf ok"]
"#,
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    match service.run("guarded", false) {
        Err(MacroError::ConfirmRequired) => {}
        other => panic!("expected ConfirmRequired, got {other:?}"),
    }
    assert!(service.catalog().runs.is_empty());
    assert!(!rx.has_changed().unwrap());

    let ack = service
        .run("guarded", true)
        .expect("confirmed run accepted");
    assert_eq!(service.catalog().runs.len(), 1);
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_second_run_of_same_macro_while_running() {
    let service = service_with(
        r#"
[[macros]]
id = "sleeper"
label = "Sleeper"
command = "sh"
args = ["-c", "sleep 1"]
timeout_secs = 5
"#,
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let first = service.run("sleeper", false).expect("first run accepted");
    match service.run("sleeper", false) {
        Err(MacroError::Busy) => {}
        other => panic!("expected Busy, got {other:?}"),
    }
    let catalog = service.catalog();
    assert_eq!(catalog.runs.len(), 1);
    assert_eq!(catalog.runs[0].run_id, first.run_id);
    assert_eq!(catalog.runs[0].state, MacroRunState::Running as i32);

    let run = wait_terminal(&mut rx, &first.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_run_above_max_concurrent() {
    let service = service_with(
        r#"
[[macros]]
id = "one"
label = "One"
kind = "script"
interpreter = "sh"
script = 'sleep 0.5'

[[macros]]
id = "two"
label = "Two"
kind = "script"
interpreter = "sh"
script = 'printf second'
"#,
        MacroSettings {
            max_concurrent: 1,
            ..MacroSettings::default()
        },
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let first = service.run("one", false).expect("first run accepted");
    match service.run("two", false) {
        Err(MacroError::Busy) => {}
        other => panic!("expected Busy, got {other:?}"),
    }
    let catalog = service.catalog();
    assert_eq!(catalog.runs.len(), 1);
    assert_eq!(catalog.runs[0].macro_id, "one");

    let run = wait_terminal(&mut rx, &first.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
}

#[cfg(unix)]
#[tokio::test]
async fn timeout_kills_process_tree_and_marks_timed_out() {
    let service = service_with(
        r#"
[[macros]]
id = "slow"
label = "Slow"
command = "sh"
args = ['-c', 'sleep 5 & wait']
timeout_secs = 1
"#,
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let started = Instant::now();
    let ack = service.run("slow", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    let elapsed = started.elapsed();

    assert_eq!(run.state, MacroRunState::TimedOut as i32);
    assert_eq!(run.exit_code, None);
    assert!(run.finished_at_ms > 0);
    assert!(run.finished_at_ms >= run.started_at_ms);
    assert!(!run.error.is_empty());
    assert!(elapsed < Duration::from_secs(3), "timeout took {elapsed:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn output_tail_is_bounded_and_keeps_ending_marker() {
    let service = service_with(
        r#"
[[macros]]
id = "chatty"
label = "Chatty"
kind = "script"
interpreter = "sh"
script = 'i=0; while [ $i -lt 900 ]; do printf 1234567890; i=$((i+1)); done; printf END_MARKER'
"#,
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();
    let ack = service.run("chatty", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert!(
        run.output_tail.len() <= 8192,
        "tail length {}",
        run.output_tail.len()
    );
    assert!(
        run.output_tail.ends_with("END_MARKER"),
        "tail: {}",
        run.output_tail
    );
}

#[cfg(unix)]
#[tokio::test]
async fn output_tail_honors_custom_byte_limit_and_utf8() {
    let service = service_with(
        r#"
[[macros]]
id = "unicode"
label = "Unicode"
kind = "script"
interpreter = "sh"
script = 'i=0; while [ $i -lt 40 ]; do printf "é"; i=$((i+1)); done; printf END'
"#,
        MacroSettings {
            output_tail_bytes: 32,
            ..MacroSettings::default()
        },
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();
    let ack = service.run("unicode", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert!(
        run.output_tail.len() <= 32,
        "tail length {}",
        run.output_tail.len()
    );
    assert!(
        run.output_tail.ends_with("END"),
        "tail: {}",
        run.output_tail
    );
}

#[cfg(unix)]
#[tokio::test]
async fn recent_runs_are_truncated_to_max_recent_runs() {
    let service = service_with(
        r#"
[[macros]]
id = "echo"
label = "Echo"
command = "sh"
args = ["-c", "printf run"]
"#,
        MacroSettings {
            max_recent_runs: 2,
            ..MacroSettings::default()
        },
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let mut run_ids = Vec::new();
    for _ in 0..3 {
        let ack = service.run("echo", false).expect("run accepted");
        let run = wait_terminal(&mut rx, &ack.run_id).await;
        assert_eq!(run.state, MacroRunState::Succeeded as i32);
        run_ids.push(ack.run_id);
    }

    let catalog = service.catalog();
    assert_eq!(catalog.runs.len(), 2);
    assert!(catalog.runs[0].started_at_ms >= catalog.runs[1].started_at_ms);
    assert!(
        !catalog.runs.iter().any(|run| run.run_id == run_ids[0]),
        "oldest run should have been evicted"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn watch_subscribers_observe_ordered_transitions_only() {
    let service = service_with(
        r#"
[[macros]]
id = "watched"
label = "Watched"
command = "sh"
args = ["-c", "sleep 0.1; printf hi"]
"#,
        MacroSettings::default(),
    );
    let mut rx1 = service.subscribe();
    let mut rx2 = service.subscribe();
    let initial1 = rx1.borrow_and_update().clone();
    let initial2 = rx2.borrow_and_update().clone();
    assert!(initial1.macros.len() == 1 && initial1.runs.is_empty());
    assert!(initial2.macros.len() == 1 && initial2.runs.is_empty());

    let ack = service.run("watched", false).expect("run accepted");

    rx1.changed().await.expect("rx1 running update");
    let first = rx1.borrow_and_update().clone();
    assert_eq!(first.runs[0].state, MacroRunState::Running as i32);
    rx2.changed().await.expect("rx2 running update");
    let second = rx2.borrow_and_update().clone();
    assert_eq!(second.runs[0].state, MacroRunState::Running as i32);

    rx1.changed().await.expect("rx1 terminal update");
    let first = rx1.borrow_and_update().clone();
    assert_eq!(first.runs[0].run_id, ack.run_id);
    assert_eq!(first.runs[0].state, MacroRunState::Succeeded as i32);
    rx2.changed().await.expect("rx2 terminal update");
    let second = rx2.borrow_and_update().clone();
    assert_eq!(second.runs[0].state, MacroRunState::Succeeded as i32);

    assert!(!rx1.has_changed().unwrap());
    assert!(!rx2.has_changed().unwrap());

    let late = service.subscribe();
    assert_eq!(late.borrow().runs[0].state, MacroRunState::Succeeded as i32);
}

/// Waits until `path` holds something, and returns it.
#[cfg(unix)]
async fn read_when_written(path: &std::path::Path) -> String {
    for _ in 0..400 {
        if let Ok(text) = std::fs::read_to_string(path)
            && text.ends_with('\n')
        {
            return text;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing was written to {}", path.display());
}

#[cfg(unix)]
fn program(id: &str, script: &str) -> String {
    format!(
        "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\ncommand = \"sh\"\nargs = [\"-c\", '{script}']\n"
    )
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_program_has_a_session_of_its_own_and_nothing_of_the_apps() {
    use std::os::fd::AsRawFd;
    let dir = tempfile::tempdir().expect("temp dir");
    let report = dir.path().join("report");
    // A handle of the app's that is not marked to be closed in a new program.
    let file = std::fs::File::create(dir.path().join("held")).expect("file");
    // SAFETY: dup only makes a new descriptor for an open file.
    let held = unsafe { libc::dup(file.as_raw_fd()) };
    assert!(held > 2);
    // The links are read before anything of the script's own is redirected.
    let script = format!(
        "a=$(readlink /proc/$$/fd/0); b=$(readlink /proc/$$/fd/1); c=$(readlink /proc/$$/fd/2); \
         {{ cut -d\" \" -f1,6 /proc/$$/stat; echo $a; echo $b; echo $c; \
         test -e /proc/$$/fd/{held} && echo inherited || echo closed; }} > {0}.part; mv {0}.part {0}",
        report.display()
    );
    let service = service_with(&program("own", &script), MacroSettings::default());
    service.run("own", false).expect("run accepted");
    let text = read_when_written(&report).await;
    // SAFETY: `held` is the descriptor made above and is closed once.
    unsafe { libc::close(held) };
    let lines: Vec<&str> = text.lines().collect();
    let (pid, session) = lines[0].split_once(' ').expect("pid and session");
    assert_eq!(pid, session, "it leads a session of its own");
    assert_eq!(lines[1..4], ["/dev/null"; 3]);
    assert_eq!(lines[4], "closed");
}

#[cfg(unix)]
#[test]
fn a_program_stays_open_and_can_print_after_the_app_is_gone() {
    let dir = tempfile::tempdir().expect("temp dir");
    let marker = dir.path().join("alive");
    let script = format!(
        "sleep 1; head -c 1000000 /dev/zero; head -c 1000000 /dev/zero >&2; echo yes > {}",
        marker.display()
    );
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let service = service_with(&program("stays", &script), MacroSettings::default());
    runtime.block_on(async {
        service.run("stays", false).expect("run accepted");
        tokio::time::sleep(Duration::from_millis(200)).await;
    });
    runtime.shutdown_timeout(Duration::from_millis(250));
    let written = tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(read_when_written(&marker));
    assert_eq!(written, "yes\n");
}

#[cfg(unix)]
#[tokio::test]
async fn closing_a_program_after_a_while_is_done_whatever_the_code() {
    let dir = tempfile::tempdir().expect("temp dir");
    let pid_file = dir.path().join("pid");
    let toml = program(
        "odd",
        &format!("echo $$ > {}; sleep 5.3; exit 7", pid_file.display()),
    ) + &program("crash", "sleep 5.3; kill -9 $$");
    let service = service_with(&toml, MacroSettings::default());
    let mut rx = service.subscribe();
    let odd = service.run("odd", false).expect("run accepted");
    let crash = service.run("crash", false).expect("run accepted");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        service
            .catalog()
            .runs
            .iter()
            .all(|run| run.state == MacroRunState::Running as i32),
        "both are open"
    );
    let pid = read_when_written(&pid_file).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let odd = wait_terminal(&mut rx, &odd.run_id).await;
    let crash = wait_terminal(&mut rx, &crash.run_id).await;
    assert_eq!(odd.state, MacroRunState::Succeeded as i32);
    assert_eq!(odd.exit_code, Some(7));
    assert!(odd.error.is_empty());
    assert_eq!(crash.state, MacroRunState::Succeeded as i32);
    assert!(crash.error.is_empty());
    // It has been waited for: no zombie is left.
    #[cfg(target_os = "linux")]
    assert!(!std::path::Path::new(&format!("/proc/{}", pid.trim())).exists());
    let _ = pid;
}

#[cfg(unix)]
#[tokio::test]
async fn a_program_that_closes_with_an_error_at_once_has_failed() {
    let toml = program("code", "exit 2") + &program("signal", "kill -9 $$");
    let service = service_with(&toml, MacroSettings::default());
    let mut rx = service.subscribe();
    let code = service.run("code", false).expect("run accepted");
    let signal = service.run("signal", false).expect("run accepted");
    let code = wait_terminal(&mut rx, &code.run_id).await;
    let signal = wait_terminal(&mut rx, &signal.run_id).await;
    assert_eq!(code.state, MacroRunState::Failed as i32);
    assert_eq!(code.exit_code, Some(2));
    assert_eq!(code.error, "exited with code 2");
    assert_eq!(signal.state, MacroRunState::Failed as i32);
    assert_eq!(signal.error, "process terminated by signal");
}

#[cfg(unix)]
#[tokio::test]
async fn open_programs_do_not_count_for_the_runs_allowed_together() {
    let mut toml = program("first", "sleep 1") + &program("second", "sleep 1");
    for id in ["script", "other"] {
        toml += &format!(
            "[[macros]]\nid = \"{id}\"\nlabel = \"{id}\"\nkind = \"script\"\n\
             interpreter = \"sh\"\nscript = \"sleep 0.5\"\n"
        );
    }
    let service = service_with(
        &toml,
        MacroSettings {
            max_concurrent: 1,
            ..MacroSettings::default()
        },
    );
    service.run("first", false).expect("a program");
    service.run("second", false).expect("a second program");
    service
        .run("script", false)
        .expect("one script beside them");
    assert!(matches!(service.run("other", false), Err(MacroError::Busy)));
    assert!(matches!(service.run("first", false), Err(MacroError::Busy)));
}

#[cfg(unix)]
#[tokio::test]
async fn open_programs_do_not_push_ended_runs_out_of_the_list() {
    let toml = program("open", "sleep 2") + &program("quick", "exit 0");
    let service = service_with(
        &toml,
        MacroSettings {
            max_recent_runs: 1,
            ..MacroSettings::default()
        },
    );
    let mut rx = service.subscribe();
    service.run("open", false).expect("run accepted");
    let quick = service.run("quick", false).expect("run accepted");
    let ended = wait_terminal(&mut rx, &quick.run_id).await;
    assert_eq!(ended.state, MacroRunState::Succeeded as i32);
    assert_eq!(service.catalog().runs.len(), 2);
}

#[cfg(unix)]
#[tokio::test]
async fn a_program_closed_after_later_runs_is_still_in_the_list() {
    let toml = program("open", "sleep 1") + &program("quick", "exit 0");
    let service = service_with(
        &toml,
        MacroSettings {
            max_recent_runs: 1,
            ..MacroSettings::default()
        },
    );
    let mut rx = service.subscribe();
    let open = service.run("open", false).expect("run accepted");
    let quick = service.run("quick", false).expect("run accepted");
    wait_terminal(&mut rx, &quick.run_id).await;
    let closed = wait_terminal(&mut rx, &open.run_id).await;
    assert_eq!(closed.state, MacroRunState::Succeeded as i32);
    assert_eq!(service.catalog().runs.len(), 1);
}

fn kind_macro(body: &str) -> String {
    format!("[[macros]]\nid = \"demo\"\nlabel = \"Demo\"\n{body}\n")
}

fn assert_valid(toml: &str) -> MacroRegistry {
    MacroRegistry::from_toml(toml).unwrap_or_else(|error| panic!("expected valid: {error}"))
}

#[test]
fn registry_accepts_each_kind() {
    let command = assert_valid(&kind_macro("command = \"echo\""));
    assert_eq!(command.macros()[0].kind, MacroKind::Command);

    let explicit = assert_valid(&kind_macro("kind = \"command\"\ncommand = \"echo\""));
    assert_eq!(explicit.macros()[0].kind, MacroKind::Command);

    for keys in [
        r#"["ctrl", "alt", "t"]"#,
        r#"["volume_up"]"#,
        r#"["ctrl", "shift", "escape"]"#,
        r#"["ctrl", "alt", "shift", "meta", "f12"]"#,
        r#"["meta", "a"]"#,
        r#"["mute"]"#,
    ] {
        let registry = assert_valid(&kind_macro(&format!("kind = \"hotkey\"\nkeys = {keys}")));
        assert_eq!(registry.macros()[0].kind, MacroKind::Hotkey, "keys {keys}");
    }

    let hotkey = assert_valid(&kind_macro(
        "kind = \"hotkey\"\nkeys = [\"ctrl\", \"t\"]\nconfirm = true\ntimeout_secs = 5\ncolor = \"#DAFA9C\"",
    ));
    assert_eq!(hotkey.macros()[0].keys, vec!["ctrl", "t"]);
    assert!(hotkey.macros()[0].confirm);
    assert_eq!(hotkey.macros()[0].timeout_secs, 5);

    for url in [
        "https://example.com",
        "http://example.com/",
        "HTTPS://Example.com/path?q=1#frag",
        "https://user:pass@example.com:8443/a",
        "https://127.0.0.1/",
    ] {
        let registry = assert_valid(&kind_macro(&format!("kind = \"url\"\nurl = \"{url}\"")));
        assert_eq!(registry.macros()[0].kind, MacroKind::Url, "url {url}");
        assert_eq!(registry.macros()[0].url, url);
    }

    let max_len = format!("https://{}", "a".repeat(2040));
    assert_eq!(max_len.len(), 2048);
    assert_valid(&kind_macro(&format!("kind = \"url\"\nurl = \"{max_len}\"")));
}

#[test]
fn registry_rejects_invalid_hotkeys() {
    let cases = [
        ("keys = []", "1..=5 entries"),
        ("", "keys must have 1..=5 entries"),
        (
            "keys = [\"ctrl\", \"alt\", \"shift\", \"meta\", \"a\", \"b\"]",
            "1..=5 entries",
        ),
        ("keys = [\"ctrl\"]", "not a modifier"),
        ("keys = [\"ctrl\", \"ctrl\", \"t\"]", "repeats a modifier"),
        ("keys = [\"ctrl\", \"bogus\"]", "not a supported key name"),
        ("keys = [\"ctrl\", \"T\"]", "not a supported key name"),
        (
            "keys = [\"Ctrl\", \"t\"]",
            "must be ctrl, alt, shift, or meta",
        ),
        (
            "keys = [\"t\", \"ctrl\"]",
            "must be ctrl, alt, shift, or meta",
        ),
        ("keys = \"ctrl\"", "must be an array of strings"),
        ("keys = [1]", "must be an array of strings"),
    ];
    for (keys, expected) in cases {
        let toml = kind_macro(&format!("kind = \"hotkey\"\n{keys}"));
        let message = invalid_message(&toml);
        assert!(message.contains("[0]"), "keys {keys}: {message}");
        assert!(message.contains("demo"), "keys {keys}: {message}");
        assert!(message.contains(expected), "keys {keys}: {message}");
    }
}

#[test]
fn registry_rejects_invalid_urls() {
    let too_long = format!("https://{}", "a".repeat(2041));
    let cases = [
        ("", "url is required"),
        (
            "ftp://example.com/file",
            "must start with http:// or https://",
        ),
        ("javascript:alert(1)", "must start with http:// or https://"),
        ("file:///etc/passwd", "must start with http:// or https://"),
        ("example.com", "must start with http:// or https://"),
        ("https://", "must include a host"),
        ("https:///path", "must include a host"),
        ("https://user@/path", "must include a host"),
        ("https://:443/", "must include a host"),
        ("https://example.com/a b", "spaces or control characters"),
        ("  https://example.com", "spaces or control characters"),
        ("https://example.com/\\n", "spaces or control characters"),
        ("https://exa\tmple.com", "spaces or control characters"),
        (too_long.as_str(), "at most 2048 bytes"),
    ];
    for (url, expected) in cases {
        let toml = kind_macro(&format!("kind = \"url\"\nurl = \"{url}\""));
        let message = invalid_message(&toml);
        assert!(message.contains("[0]"), "url {url:?}: {message}");
        assert!(message.contains(expected), "url {url:?}: {message}");
    }
    let missing = invalid_message(&kind_macro("kind = \"url\""));
    assert!(missing.contains("url is required"), "message: {missing}");
}

#[test]
fn registry_rejects_fields_that_belong_to_another_kind() {
    let cases = [
        (
            "kind = \"hotkey\"\nkeys = [\"t\"]\ncommand = \"echo\"",
            "command",
            "hotkey",
        ),
        (
            "kind = \"hotkey\"\nkeys = [\"t\"]\nargs = [\"x\"]",
            "args",
            "hotkey",
        ),
        (
            "kind = \"hotkey\"\nkeys = [\"t\"]\ncwd = \"/tmp\"",
            "cwd",
            "hotkey",
        ),
        (
            "kind = \"hotkey\"\nkeys = [\"t\"]\nenv = { A = \"b\" }",
            "env",
            "hotkey",
        ),
        (
            "kind = \"hotkey\"\nkeys = [\"t\"]\nurl = \"https://example.com\"",
            "url",
            "hotkey",
        ),
        (
            "kind = \"url\"\nurl = \"https://example.com\"\ncommand = \"echo\"",
            "command",
            "url",
        ),
        (
            "kind = \"url\"\nurl = \"https://example.com\"\nargs = []",
            "args",
            "url",
        ),
        (
            "kind = \"url\"\nurl = \"https://example.com\"\nkeys = [\"t\"]",
            "keys",
            "url",
        ),
        ("command = \"echo\"\nkeys = [\"t\"]", "keys", "command"),
        (
            "command = \"echo\"\nurl = \"https://example.com\"",
            "url",
            "command",
        ),
    ];
    for (body, field, kind) in cases {
        let message = invalid_message(&kind_macro(body));
        assert!(message.contains("[0]"), "body {body}: {message}");
        assert!(
            message.contains(&format!("field '{field}' is not valid for kind '{kind}'")),
            "body {body}: {message}"
        );
    }

    let unknown = invalid_message(&kind_macro("kind = \"shell\"\ncommand = \"echo\""));
    assert!(
        unknown.contains("command, hotkey, url, or script"),
        "message: {unknown}"
    );

    let typed = invalid_message(&kind_macro("kind = 7\ncommand = \"echo\""));
    assert!(
        typed.contains("field 'kind' must be a string"),
        "message: {typed}"
    );
}

#[test]
fn registry_keeps_command_rules_for_command_kind() {
    let message = invalid_message(&kind_macro("kind = \"command\""));
    assert!(
        message.contains("command is required"),
        "message: {message}"
    );
}

#[test]
fn hotkey_and_url_metadata_has_only_phone_fields() {
    let secret_url = "https://example.com/callback?token=SECRET-URL-TOKEN";
    let toml = format!(
        r##"
[[macros]]
id = "chord"
label = "Chord"
description = "Press a chord"
group = "Media"
icon = ">>"
color = "#DAFA9C"
confirm = true
kind = "hotkey"
keys = ["ctrl", "alt", "t"]

[[macros]]
id = "link"
label = "Link"
kind = "url"
url = "{secret_url}"
"##
    );
    let registry = MacroRegistry::from_toml(&toml).expect("valid hotkey and url macros");
    let metadata = registry.metadata();
    assert_eq!(
        metadata[0],
        Macro {
            id: "chord".to_string(),
            label: "Chord".to_string(),
            description: "Press a chord".to_string(),
            group: "Media".to_string(),
            icon: ">>".to_string(),
            color: "#DAFA9C".to_string(),
            confirm: true,
            // Every button is told its place and size, also in a deck nobody arranged.
            place: Some(deck_protocol::GridPlace { row: 0, column: 0 }),
            tablet_place: Some(deck_protocol::GridPlace { row: 0, column: 0 }),
            wide: 1,
            high: 1,
            ..Macro::default()
        }
    );
    assert_eq!(metadata[1].id, "link");
    assert_eq!(metadata[1].color, "#5EEAD4");

    let service = MacroService::new(registry, MacroSettings::default());
    let encoded = service.catalog().encode_to_vec();
    for secret in [
        "SECRET-URL-TOKEN",
        "example.com/callback",
        "ctrl",
        "https://",
    ] {
        assert!(
            !encoded
                .windows(secret.len())
                .any(|window| window == secret.as_bytes()),
            "encoded catalog leaked {secret}"
        );
        assert!(
            !format!("{metadata:?}").contains(secret),
            "metadata leaked {secret}"
        );
    }
}

#[derive(Default)]
struct FakeActions {
    presses: Mutex<Vec<(Vec<Modifier>, String)>>,
    opened: Mutex<Vec<String>>,
    fail_press: bool,
    opener_script: &'static str,
}

impl FakeActions {
    fn presses(&self) -> Vec<(Vec<Modifier>, String)> {
        self.presses.lock().expect("presses lock").clone()
    }
}

impl MacroActions for FakeActions {
    fn press_chord(&self, modifiers: &[Modifier], key: &str) -> Result<(), InputError> {
        self.presses
            .lock()
            .expect("presses lock")
            .push((modifiers.to_vec(), key.to_string()));
        if self.fail_press {
            Err(InputError::Unsupported("fake input".to_string()))
        } else {
            Ok(())
        }
    }

    fn open_url_command(&self, url: &str) -> (String, Vec<String>) {
        self.opened
            .lock()
            .expect("opened lock")
            .push(url.to_string());
        (
            "sh".to_string(),
            vec![
                "-c".to_string(),
                self.opener_script.to_string(),
                url.to_string(),
            ],
        )
    }
}

fn service_with_actions(
    toml: &str,
    settings: MacroSettings,
    actions: Arc<FakeActions>,
) -> MacroService {
    let registry = MacroRegistry::from_toml(toml).expect("valid macros");
    MacroService::with_actions(registry, settings, actions)
}

const CHORD_TOML: &str = r#"
[[macros]]
id = "chord"
label = "Chord"
kind = "hotkey"
keys = ["ctrl", "alt", "t"]

[[macros]]
id = "volume"
label = "Volume"
kind = "hotkey"
keys = ["volume_up"]
confirm = true
"#;

#[tokio::test]
async fn hotkey_run_presses_chord_and_reports_success() {
    let fake = Arc::new(FakeActions::default());
    let service = service_with_actions(CHORD_TOML, MacroSettings::default(), fake.clone());
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let ack = service.run("chord", false).expect("hotkey run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert_eq!(run.output_tail, "Pressed ctrl+alt+t");
    assert_eq!(run.exit_code, None);
    assert!(run.error.is_empty());
    assert!(run.finished_at_ms >= run.started_at_ms);

    assert_eq!(
        fake.presses(),
        vec![(vec![Modifier::Ctrl, Modifier::Alt], "t".to_string())]
    );
}

#[tokio::test]
async fn hotkey_run_reports_fixed_failure_when_input_fails() {
    let fake = Arc::new(FakeActions {
        fail_press: true,
        ..FakeActions::default()
    });
    let service = service_with_actions(CHORD_TOML, MacroSettings::default(), fake.clone());
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let ack = service.run("chord", false).expect("hotkey run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert_eq!(run.error, "Couldn't press the keys on this PC");
    assert!(run.output_tail.is_empty());
    assert_eq!(run.exit_code, None);
    assert_eq!(fake.presses().len(), 1);
}

#[tokio::test]
async fn hotkey_without_input_controller_reports_failure() {
    let service = MacroService::new(
        MacroRegistry::from_toml(CHORD_TOML).expect("valid macros"),
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let ack = service.run("chord", false).expect("hotkey run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert_eq!(run.error, "Couldn't press the keys on this PC");
}

#[tokio::test]
async fn hotkey_respects_confirm_and_busy_guard() {
    let fake = Arc::new(FakeActions::default());
    let service = service_with_actions(CHORD_TOML, MacroSettings::default(), fake.clone());
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    match service.run("volume", false) {
        Err(MacroError::ConfirmRequired) => {}
        other => panic!("expected ConfirmRequired, got {other:?}"),
    }
    assert!(service.catalog().runs.is_empty());
    assert!(fake.presses().is_empty());

    let first = service.run("chord", false).expect("first hotkey accepted");
    match service.run("chord", false) {
        Err(MacroError::Busy) => {}
        other => panic!("expected Busy, got {other:?}"),
    }
    let run = wait_terminal(&mut rx, &first.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert_eq!(fake.presses().len(), 1);

    let ack = service
        .run("volume", true)
        .expect("confirmed hotkey accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.output_tail, "Pressed volume_up");
}

#[tokio::test]
async fn hotkey_counts_against_max_concurrent() {
    let fake = Arc::new(FakeActions::default());
    let service = service_with_actions(
        CHORD_TOML,
        MacroSettings {
            max_concurrent: 1,
            ..MacroSettings::default()
        },
        fake.clone(),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let first = service.run("chord", false).expect("first hotkey accepted");
    match service.run("volume", true) {
        Err(MacroError::Busy) => {}
        other => panic!("expected Busy, got {other:?}"),
    }
    wait_terminal(&mut rx, &first.run_id).await;
}

#[cfg(unix)]
const URL_TOML: &str = r#"
[[macros]]
id = "docs"
label = "Docs"
kind = "url"
url = "https://user:SECRET-USER@example.com/docs?token=SECRET-QUERY#SECRET-FRAG"
"#;

#[cfg(unix)]
#[tokio::test]
async fn url_run_opens_link_without_echoing_path_or_query() {
    let fake = Arc::new(FakeActions {
        opener_script: "printf '%s' \"$0\" >&2; exit 0",
        ..FakeActions::default()
    });
    let service = service_with_actions(URL_TOML, MacroSettings::default(), fake.clone());
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let ack = service.run("docs", false).expect("url run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Succeeded as i32);
    assert_eq!(run.exit_code, Some(0));
    assert_eq!(run.output_tail, "Opened example.com");
    assert!(run.error.is_empty());
    assert_eq!(fake.opened.lock().expect("opened").len(), 1);

    let rendered = format!("{:?}", service.catalog());
    for secret in ["SECRET-USER", "SECRET-QUERY", "SECRET-FRAG", "token="] {
        assert!(!rendered.contains(secret), "catalog leaked {secret}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn url_run_reports_fixed_failure_and_drops_opener_output() {
    let fake = Arc::new(FakeActions {
        opener_script: "printf '%s' \"$0\" >&2; exit 3",
        ..FakeActions::default()
    });
    let service = service_with_actions(URL_TOML, MacroSettings::default(), fake);
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let ack = service.run("docs", false).expect("url run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert_eq!(run.exit_code, Some(3));
    assert_eq!(run.error, "Couldn't open the link on this PC");
    assert!(run.output_tail.is_empty());
    assert!(!format!("{run:?}").contains("SECRET-QUERY"));
}

#[cfg(unix)]
#[tokio::test]
async fn url_run_reports_fixed_failure_when_opener_is_missing() {
    let service = MacroService::with_actions(
        MacroRegistry::from_toml(URL_TOML).expect("valid macros"),
        MacroSettings::default(),
        Arc::new(MissingOpener),
    );
    let mut rx = service.subscribe();
    rx.borrow_and_update();

    let ack = service.run("docs", false).expect("url run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert_eq!(run.exit_code, None);
    assert_eq!(run.error, "Couldn't open the link on this PC");
}

/// An opener that is `script`, for a test that needs a path of its own in it.
#[cfg(target_os = "linux")]
fn opener(script: String) -> Arc<FakeActions> {
    Arc::new(FakeActions {
        opener_script: Box::leak(script.into_boxed_str()),
        ..FakeActions::default()
    })
}

/// The process's state and session as `/proc` says them, or None when it is gone.
#[cfg(target_os = "linux")]
fn process(pid: &str) -> Option<(String, String)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = stat.rsplit_once(") ")?.1.split(' ');
    let state = fields.next()?.to_string();
    let session = fields.nth(2)?.to_string();
    Some((state, session))
}

#[cfg(target_os = "linux")]
fn end_process(pid: &str) {
    // SAFETY: the pid is one that this test's opener wrote down.
    unsafe { libc::kill(pid.parse().expect("a pid"), libc::SIGKILL) };
}

/// The opener becomes the browser, as `xdg-open` does when none was open.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_browser_that_the_opener_became_is_left_open() {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("pid");
    let fake = opener(format!("echo $$ > {}; exec sleep 30", file.display()));
    // A limit written for a website closes no browser.
    let toml = format!("{URL_TOML}timeout_secs = 1\n");
    let service = service_with_actions(&toml, MacroSettings::default(), fake);
    let mut rx = service.subscribe();

    let started = Instant::now();
    let first = service.run("docs", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &first.run_id).await;
    assert!(started.elapsed() >= Duration::from_secs(3), "{run:?}");
    assert_eq!(run.state, MacroRunState::Succeeded as i32, "{run:?}");
    assert_eq!(run.exit_code, None);
    assert_eq!(run.output_tail, "Opened example.com");
    assert!(run.error.is_empty());

    let browser = read_when_written(&file).await.trim().to_string();
    let (state, session) = process(&browser).expect("still there");
    assert_ne!(state, "Z");
    assert_eq!(session, browser, "it leads a session of its own");

    // The button is ready again, and the page opens once more.
    std::fs::remove_file(&file).expect("removed");
    service.run("docs", false).expect("a second press");
    let again = read_when_written(&file).await.trim().to_string();
    assert_ne!(again, browser);

    // Closed later, it is waited for: no zombie stays.
    end_process(&browser);
    end_process(&again);
    for _ in 0..200 {
        if process(&browser).is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the ended browser was not waited for");
}

#[cfg(target_os = "linux")]
#[test]
fn a_browser_outlives_the_app() {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("pid");
    let fake = opener(format!("echo $$ > {}; exec sleep 30", file.display()));
    let service = service_with_actions(URL_TOML, MacroSettings::default(), fake);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let browser = runtime.block_on(async {
        service.run("docs", false).expect("run accepted");
        read_when_written(&file).await.trim().to_string()
    });
    // The app goes while it still waits for the opener.
    runtime.shutdown_timeout(Duration::from_millis(250));
    std::thread::sleep(Duration::from_millis(200));
    let state = process(&browser).map(|(state, _)| state);
    end_process(&browser);
    assert_eq!(state.as_deref(), Some("S"));
}

#[cfg(unix)]
struct MissingOpener;

#[cfg(unix)]
impl MacroActions for MissingOpener {
    fn press_chord(&self, _modifiers: &[Modifier], _key: &str) -> Result<(), InputError> {
        Err(InputError::Unsupported("unused".to_string()))
    }

    fn open_url_command(&self, _url: &str) -> (String, Vec<String>) {
        (
            "/definitely/not/a/real/deck-opener-xyz".to_string(),
            Vec::new(),
        )
    }
}

#[test]
fn starter_template_is_comment_only_and_loads_an_empty_catalog() {
    let registry = MacroRegistry::from_toml(STARTER_TEMPLATE).expect("starter template parses");
    assert!(registry.macros().is_empty());
    assert!(!STARTER_TEMPLATE.contains("[[macros]]"));
    assert!(STARTER_TEMPLATE.starts_with("# DrawerDeck macros.\n"));
    assert!(!STARTER_TEMPLATE.contains("Open Deck"));
    assert!(STARTER_TEMPLATE.contains("next start"));
}

#[test]
fn starter_template_written_to_temp_dir_loads_an_empty_catalog_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("nested").join("macros.toml");

    create_macros_file_if_missing(&path, STARTER_TEMPLATE).expect("starter file created");
    let loaded = MacroRegistry::load(&path).expect("starter file loads");
    assert!(loaded.macros().is_empty());
    assert!(loaded.metadata().is_empty());

    std::fs::write(&path, "# custom\n").expect("overwrite");
    create_macros_file_if_missing(&path, STARTER_TEMPLATE).expect("existing file kept");
    assert_eq!(std::fs::read_to_string(&path).expect("read"), "# custom\n");
}

fn script_macro(fields: &str) -> String {
    format!("[[macros]]\nid = \"script\"\nlabel = \"Script\"\nkind = \"script\"\n{fields}\n")
}

#[test]
fn registry_accepts_script_kind_and_round_trips_multi_line_text() {
    let script = "echo first\n# comment with \"quotes\" and \\ backslash\nprintf 'tab\\there'\n";
    let text = format!(
        "[[macros]]\nid = \"script\"\nlabel = \"Script\"\nkind = \"script\"\ninterpreter = \"sh\"\nscript = {}\n",
        toml::Value::String(script.to_string())
    );
    let registry = assert_valid(&text);
    let definition = &registry.macros()[0];
    assert_eq!(definition.kind, MacroKind::Script);
    assert_eq!(definition.interpreter, Some(Interpreter::Sh));
    assert_eq!(definition.script, script);

    let written = registry.to_toml();
    let reloaded = MacroRegistry::from_toml(&written).expect("written script macro parses");
    assert_eq!(reloaded, registry);
    assert_eq!(reloaded.macros()[0].script, script);
}

#[test]
fn registry_accepts_every_interpreter_name() {
    for name in ["sh", "bash", "python", "powershell", "cmd", "autohotkey"] {
        let text = script_macro(&format!("interpreter = \"{name}\"\nscript = \"x\""));
        assert_valid(&text);
    }
}

#[test]
fn registry_rejects_bad_script_macros() {
    let unknown = invalid_message(&script_macro("interpreter = \"zsh\"\nscript = \"x\""));
    assert!(unknown.contains("interpreter"), "{unknown}");

    let missing = invalid_message(&script_macro("script = \"x\""));
    assert!(missing.contains("interpreter is required"), "{missing}");

    let empty = invalid_message(&script_macro("interpreter = \"sh\"\nscript = \"  \\n \""));
    assert!(empty.contains("script is required"), "{empty}");

    let oversized = "x".repeat(16385);
    let too_long = invalid_message(&script_macro(&format!(
        "interpreter = \"sh\"\nscript = \"{oversized}\""
    )));
    assert!(
        too_long.contains("script must be at most 16384 bytes"),
        "{too_long}"
    );

    let exact = "x".repeat(16384);
    assert_valid(&script_macro(&format!(
        "interpreter = \"sh\"\nscript = \"{exact}\""
    )));

    let command_with_interpreter =
        invalid_message(&kind_macro("command = \"echo\"\ninterpreter = \"sh\""));
    assert!(
        command_with_interpreter.contains("'interpreter' is not valid for kind 'command'"),
        "{command_with_interpreter}"
    );

    let script_with_command = invalid_message(&script_macro(
        "interpreter = \"sh\"\nscript = \"x\"\ncommand = \"echo\"",
    ));
    assert!(
        script_with_command.contains("'command' is not valid for kind 'script'"),
        "{script_with_command}"
    );

    let url_with_script = invalid_message(&kind_macro(
        "kind = \"url\"\nurl = \"https://example.com\"\nscript = \"x\"",
    ));
    assert!(
        url_with_script.contains("'script' is not valid for kind 'url'"),
        "{url_with_script}"
    );
}

#[test]
fn script_metadata_never_carries_script_text_or_interpreter() {
    let registry = assert_valid(&script_macro(
        "interpreter = \"python\"\nscript = \"print('super-secret-script-text')\"",
    ));
    let rendered = format!("{:?}", registry.metadata());
    assert!(!rendered.contains("super-secret-script-text"), "{rendered}");
    assert!(!rendered.contains("python"), "{rendered}");
}

#[test]
fn available_interpreters_lists_every_interpreter_in_order() {
    let listed = available_interpreters();
    let names: Vec<Interpreter> = listed.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        [
            Interpreter::Sh,
            Interpreter::Bash,
            Interpreter::Python,
            Interpreter::Powershell,
            Interpreter::Cmd,
            Interpreter::Autohotkey,
        ]
    );
    #[cfg(not(windows))]
    for (name, found) in &listed {
        if matches!(name, Interpreter::Cmd | Interpreter::Autohotkey) {
            assert!(!found, "{name:?} is Windows only");
        }
    }
}

#[cfg(unix)]
fn sh_available() -> bool {
    std::process::Command::new("sh")
        .args(["-c", "exit 0"])
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(unix)]
fn script_run_file(run_id: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("{run_id}.sh"))
}

#[cfg(unix)]
#[tokio::test]
async fn script_run_succeeds_and_deletes_its_file() {
    if !sh_available() {
        eprintln!("sh is missing; skipping script run test");
        return;
    }
    let service = service_with(
        &script_macro("interpreter = \"sh\"\nscript = \"printf script-ok\\n\""),
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    let ack = service.run("script", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(
        run.state,
        MacroRunState::Succeeded as i32,
        "error: {}",
        run.error
    );
    assert_eq!(run.exit_code, Some(0));
    assert!(
        run.output_tail.contains("script-ok"),
        "tail: {}",
        run.output_tail
    );
    assert!(!script_run_file(&ack.run_id).exists());
}

#[cfg(unix)]
#[tokio::test]
async fn script_failure_reports_exit_code_and_deletes_its_file() {
    if !sh_available() {
        eprintln!("sh is missing; skipping script run test");
        return;
    }
    let service = service_with(
        &script_macro("interpreter = \"sh\"\nscript = \"echo oops >&2\\nexit 3\\n\""),
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    let ack = service.run("script", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert_eq!(run.exit_code, Some(3));
    assert!(!script_run_file(&ack.run_id).exists());
}

#[cfg(unix)]
#[tokio::test]
async fn script_timeout_kills_the_script_and_deletes_its_file() {
    if !sh_available() {
        eprintln!("sh is missing; skipping script run test");
        return;
    }
    let service = service_with(
        &script_macro("interpreter = \"sh\"\ntimeout_secs = 1\nscript = \"sleep 5\\n\""),
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    let ack = service.run("script", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::TimedOut as i32);
    assert!(!script_run_file(&ack.run_id).exists());
}

#[cfg(unix)]
#[tokio::test]
async fn script_with_missing_interpreter_reports_fixed_message() {
    let service = service_with(
        &script_macro("interpreter = \"cmd\"\nscript = \"echo hi\""),
        MacroSettings::default(),
    );
    let mut rx = service.subscribe();
    let ack = service.run("script", false).expect("run accepted");
    let run = wait_terminal(&mut rx, &ack.run_id).await;
    assert_eq!(run.state, MacroRunState::Failed as i32);
    assert_eq!(run.error, "Interpreter not found on this PC");
    assert!(run.output_tail.is_empty());
}

#[test]
fn registry_limits_icons_to_four_characters() {
    for icon in ["", "N", ">_", "🔊", "abcd"] {
        assert_valid(&single_macro(&format!("icon = \"{icon}\"")));
    }
    let long = invalid_message(&single_macro("icon = \"abcde\""));
    assert!(
        long.contains("icon must be at most 4 characters"),
        "message: {long}"
    );
    let emoji_long = invalid_message(&single_macro("icon = \"🔊🔊🔊🔊🔊\""));
    assert!(
        emoji_long.contains("icon must be at most 4 characters"),
        "{emoji_long}"
    );
}
