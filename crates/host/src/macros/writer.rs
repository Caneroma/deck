//! Writes a macro catalog as `macros.toml` text. Only non-default fields are
//! written, so the file stays short and reads back to the same definitions.

use toml::Value;

use super::MacroDefinition;
use super::few;
use super::keys_to::KeysTo;
use super::level;
use super::places;
use super::registry::{DEFAULT_COLOR, MacroKind};
use super::switch;

const FILE_HEADER: &str = "# DrawerDeck macros.\n\
# Saved by DrawerDeck on this PC. Connected phones and tablets see each macro's\n\
# label, description, group, icon, and color. They never see its keys, URL,\n\
# command, arguments, working directory, or environment.\n";

pub(super) fn write_definitions(definitions: &[MacroDefinition]) -> String {
    let mut out = String::from(FILE_HEADER);
    for definition in definitions {
        out.push_str("\n[[macros]]\n");
        write_definition(&mut out, definition);
    }
    out
}

fn write_definition(out: &mut String, definition: &MacroDefinition) {
    push_line(out, "id", &quote(&definition.id));
    push_line(out, "label", &quote(&definition.label));
    push_text(out, "description", &definition.description);
    push_text(out, "group", &definition.group);
    push_text(out, "icon", &definition.icon);
    if definition.color != DEFAULT_COLOR {
        push_line(out, "color", &quote(&definition.color));
    }
    if definition.confirm {
        out.push_str("confirm = true\n");
    }
    if let Some(hash) = definition
        .site_icon
        .as_deref()
        .filter(|hash| !hash.is_empty())
    {
        push_line(out, "site_icon", &quote(hash));
    }
    if definition.kind != MacroKind::Command {
        push_line(out, "kind", &quote(definition.kind.as_str()));
    }
    push_text(out, "command", &definition.command);
    if !definition.args.is_empty() {
        let items = definition.args.iter().cloned().map(Value::String).collect();
        push_line(out, "args", &Value::Array(items).to_string());
    }
    if let Some(cwd) = &definition.cwd {
        push_line(out, "cwd", &quote(cwd));
    }
    if definition.timeout_secs != 0 {
        push_line(out, "timeout_secs", &definition.timeout_secs.to_string());
    }
    if !definition.keys.is_empty() {
        let items = definition.keys.iter().cloned().map(Value::String).collect();
        push_line(out, "keys", &Value::Array(items).to_string());
    }
    if definition.hold {
        out.push_str("hold = true\n");
    }
    push_text(out, "url", &definition.url);
    if let Some(interpreter) = definition.interpreter {
        push_line(out, "interpreter", &quote(interpreter.as_str()));
    }
    push_text(out, "script", &definition.script);
    if let Some(device) = &definition.device {
        push_line(out, "device", &quote(device));
    }
    if let Some(provider) = &definition.limits {
        push_line(out, "limits", &quote(provider));
    }
    if !definition.env.is_empty() {
        out.push_str("\n[macros.env]\n");
        for (key, value) in &definition.env {
            push_line(out, &env_key(key), &quote(value));
        }
    }
    if let Some(table) = &definition.switch {
        out.push_str("\n[macros.switch]\n");
        for (key, value) in switch::lines(table) {
            push_line(out, key, &value.to_string());
        }
    }
    if let Some(to) = &definition.to {
        push_program(out, "to", to);
    }
    if let Some(of) = &definition.of {
        push_program(out, "of", of);
    }
    if let Some(spec) = &definition.level {
        out.push_str("\n[macros.level]\n");
        for (key, value) in level::lines(spec) {
            push_line(out, key, &value);
        }
    }
    if !definition.place.is_empty() {
        out.push_str("\n[macros.place]\n");
        for (key, value) in places::lines(&definition.place) {
            push_line(out, key, &value);
        }
    }
    if let Some(spec) = &definition.few {
        out.push_str("\n[macros.few]\n");
        push_line(out, "outputs", &few::outputs_text(spec));
    }
}

/// The table `[macros.<field>]` of a program: its command, then its arguments when it has any.
fn push_program(out: &mut String, field: &str, program: &KeysTo) {
    out.push_str(&format!("\n[macros.{field}]\n"));
    push_line(out, "command", &quote(&program.command));
    if !program.args.is_empty() {
        let items = program.args.iter().cloned().map(Value::String).collect();
        push_line(out, "args", &Value::Array(items).to_string());
    }
}

fn push_text(out: &mut String, key: &str, value: &str) {
    if !value.is_empty() {
        push_line(out, key, &quote(value));
    }
}

fn push_line(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push_str(" = ");
    out.push_str(value);
    out.push('\n');
}

fn quote(value: &str) -> String {
    Value::String(value.to_string()).to_string()
}

/// Bare TOML keys are written as-is. Anything else is quoted.
fn env_key(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if bare { key.to_string() } else { quote(key) }
}

#[cfg(test)]
mod tests {
    use crate::macros::MacroRegistry;

    #[test]
    fn the_header_names_the_app_as_drawerdeck() {
        let text = super::write_definitions(&[]);
        assert!(text.starts_with("# DrawerDeck macros.\n"), "{text}");
        assert!(text.contains("# Saved by DrawerDeck on this PC."), "{text}");
        assert!(!text.contains("Open Deck"), "{text}");
    }

    #[test]
    fn a_picture_name_and_a_symbol_are_written_and_read_back_unchanged() {
        let registry = MacroRegistry::from_toml(
            r#"
[[macros]]
id = "video"
label = "Video"
icon = ":youtube-logo"
command = "firefox"

[[macros]]
id = "terminal"
label = "Terminal"
icon = ">_"
command = "konsole"
"#,
        )
        .expect("valid macros");
        let text = registry.to_toml();
        assert!(text.contains("icon = \":youtube-logo\""), "{text}");
        let again = MacroRegistry::from_toml(&text).expect("written file loads");
        let icons: Vec<&str> = again.macros().iter().map(|m| m.icon.as_str()).collect();
        assert_eq!(icons, [":youtube-logo", ">_"]);
    }
}
