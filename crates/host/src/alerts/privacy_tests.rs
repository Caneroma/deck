//! What the alerts may hold and say: a source's name, a word for the matter, and the
//! name a device could see already (a chat's title, a button's name). Never output,
//! a command, a path, an error text, and nothing of it in a log. The checks read the
//! code above each file's test module and skip comments.

use deck_protocol::{MacroRun, MacroRunState};
use std::collections::HashMap;

const FILES: [(&str, &str); 4] = [
    ("book.rs", include_str!("book.rs")),
    ("chat_source.rs", include_str!("chat_source.rs")),
    ("button_source.rs", include_str!("button_source.rs")),
    ("service.rs", include_str!("service.rs")),
];

/// The code of a file: the lines before its test module, without comments.
fn code(text: &str) -> String {
    let before_tests = text.split("#[cfg(test)]").next().unwrap_or_default();
    before_tests
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn no_alert_code_reads_output_commands_paths_or_errors() {
    for (name, text) in FILES {
        let code = code(text);
        for word in [
            "output_tail",
            ".error",
            "error:",
            ".command",
            ".args",
            ".script",
            ".cwd",
            ".env",
            ".interpreter",
            "PathBuf",
        ] {
            assert!(!code.contains(word), "{name} reads {word}");
        }
    }
}

#[test]
fn no_alert_code_writes_a_log_line() {
    for (name, text) in FILES {
        let code = code(text);
        for macro_name in ["tracing::", "println!", "eprintln!", "log::"] {
            assert!(!code.contains(macro_name), "{name} logs with {macro_name}");
        }
    }
}

#[test]
fn an_alert_has_only_the_fields_the_protocol_sends() {
    let protocol = include_str!("../../../../protocol/deck/v1/deck.proto");
    let start = protocol.find("message Alert {").expect("the Alert message");
    let end = start + protocol[start..].find('}').expect("its end");
    let fields: Vec<&str> = protocol[start..end]
        .lines()
        .filter(|line| line.contains('='))
        .map(|line| line.split_whitespace().nth(1).unwrap_or_default())
        .collect();
    assert_eq!(
        fields,
        ["id", "source", "what", "name", "needs_you", "since_ms"]
    );
}

#[test]
fn a_failed_run_with_output_and_an_error_keeps_only_the_buttons_name() {
    use super::book::{Change, Right, What};
    use super::button_source::ButtonAlerts;
    use crate::alerts::Source;
    let mut source = ButtonAlerts::default();
    let watched = HashMap::from([("backup".to_string(), "Back up".to_string())]);
    source.look(
        &crate::alerts::button_source::ButtonInput {
            runs: Vec::new(),
            watched: watched.clone(),
        },
        0,
    );
    let run = MacroRun {
        run_id: "r1".to_string(),
        macro_id: "backup".to_string(),
        state: MacroRunState::Failed as i32,
        output_tail: "TOKEN=secret-value".to_string(),
        error: "/home/someone/private/path failed".to_string(),
        ..Default::default()
    };
    let changes = source.look(
        &crate::alerts::button_source::ButtonInput {
            runs: vec![run],
            watched: watched.clone(),
        },
        0,
    );
    assert_eq!(
        changes,
        [Change::Raise {
            key: "button:backup".to_string(),
            source: "Button".to_string(),
            what: What::Failed,
            name: "Back up".to_string(),
            right: Right::Buttons,
        }]
    );
    let text = format!("{changes:?}");
    assert!(
        !text.contains("secret") && !text.contains("private"),
        "{text}"
    );
}
