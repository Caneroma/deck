use std::collections::BTreeMap;
use std::path::Path;

use deck_protocol::{Control, Macro};
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use super::MacroError;
use super::few::{self, FewSpec};
use super::icon::valid_icon;
use super::keys_to::{self, KeysTo};
use super::level::{self, LevelHow, LevelOf, LevelSpec};
use super::places::{self, Placed};
use super::script::{Interpreter, MAX_SCRIPT_BYTES};
use super::switch::{self, Press, Switch, When};
use super::writer::write_definitions;
use crate::input::validate_key;
use crate::usage;

pub(super) const DEFAULT_COLOR: &str = "#5EEAD4";
/// A program's button was once given this limit whether it was wanted or not,
/// so for a program it still says nothing.
pub(super) const PROGRAM_UNSET_SECS: u64 = 30;
const MAX_ID_LEN: usize = 64;
pub(super) const MAX_LABEL_CHARS: usize = 48;
const MAX_TIMEOUT_SECS: u64 = 3600;
const MAX_HOTKEY_ENTRIES: usize = 5;
const MAX_URL_BYTES: usize = 2048;

const ALLOWED_FIELDS: [&str; 27] = [
    "id",
    "label",
    "description",
    "group",
    "icon",
    "color",
    "confirm",
    "kind",
    "command",
    "args",
    "cwd",
    "timeout_secs",
    "env",
    "keys",
    "url",
    "interpreter",
    "script",
    "site_icon",
    "device",
    "switch",
    "hold",
    "to",
    "of",
    "level",
    "few",
    "place",
    "limits",
];

/// What a macro does when it runs. `Command` is the default and runs an
/// explicit argv array; `Hotkey` presses a key chord; `Url` opens a web link;
/// `Script` runs script text with an interpreter; `Mic` and `Sound` mute and
/// unmute a microphone or the sound output; `Lock` and `Sleep` lock the PC or
/// put it to sleep.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MacroKind {
    #[default]
    Command,
    Hotkey,
    Url,
    Script,
    Mic,
    Sound,
    Lock,
    Sleep,
    Level,
    /// A button that chooses one of a few outputs of the sound system.
    Few,
    /// The Music tile: the music bar's cover, title and buttons, 4 by 2.
    Music,
    /// The AI limits tile: a provider's periods, 2 by 1. It only shows.
    Limits,
    /// The timer tile: 1 by 1. Set, stopped and rung by the PC's timers, never run.
    Timer,
}

impl MacroKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Hotkey => "hotkey",
            Self::Url => "url",
            Self::Script => "script",
            Self::Mic => "mic",
            Self::Sound => "sound",
            Self::Lock => "lock",
            Self::Sleep => "sleep",
            Self::Level => "level",
            Self::Few => "few",
            Self::Music => "music",
            Self::Limits => "limits",
            Self::Timer => "timer",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacroDefinition {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub kind: MacroKind,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    /// The limit of a run in seconds, as written in the file; 0: none is.
    #[serde(default)]
    pub timeout_secs: u64,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Hotkey chord: zero or more modifiers followed by one key name.
    #[serde(default)]
    pub keys: Vec<String>,
    /// Web link for `Url` macros. Only http and https are accepted.
    #[serde(default)]
    pub url: String,
    /// Interpreter for `Script` macros.
    #[serde(default)]
    pub interpreter: Option<Interpreter>,
    /// Script text for `Script` macros, 1 to 16384 bytes.
    #[serde(default)]
    pub script: String,
    /// Hash of the site icon stored under `macro-icons`, 16 hex characters.
    /// Set by saving a web macro's site icon; any kind may have one.
    #[serde(default)]
    pub site_icon: Option<String>,
    /// The microphone or output of a `Mic` or `Sound` button; none: the one
    /// the PC uses now.
    #[serde(default)]
    pub device: Option<String>,
    /// Makes the button one that stays on or off, or gives a mic or sound
    /// button words of its own.
    #[serde(default)]
    pub switch: Option<Switch>,
    /// A `Hotkey` button keeps its keys down while a finger is on it.
    #[serde(default)]
    pub hold: bool,
    /// A `Hotkey` button brings this program forward before it presses its keys.
    #[serde(default)]
    pub to: Option<KeysTo>,
    /// A `Mic` button mutes only the recordings of this program; none: the PC's
    /// own microphone.
    #[serde(default)]
    pub of: Option<KeysTo>,
    /// The table `[macros.level]` of a `Level` button: what it sets.
    #[serde(default)]
    pub level: Option<LevelSpec>,
    /// The table `[macros.few]` of a `Few` button: the outputs it chooses from.
    #[serde(default)]
    pub few: Option<FewSpec>,
    /// The provider whose AI limits a `Limits` button shows: `claude`, ...
    #[serde(default)]
    pub limits: Option<String>,
    /// The table `[macros.place]`: where the button was put in the phone's and
    /// the tablet's grid.
    #[serde(skip)]
    pub place: Placed,
}

fn default_color() -> String {
    DEFAULT_COLOR.to_string()
}

impl MacroDefinition {
    /// What the state of this button is read from; none: it is no switch.
    pub fn read_from(&self) -> Option<When> {
        let device = self.device.clone();
        match self.kind {
            MacroKind::Mic => Some(When::Mic { device }),
            MacroKind::Sound => Some(When::Sound { device }),
            _ => self.switch.as_ref().and_then(|switch| switch.when.clone()),
        }
    }

    /// The press a button does now: its press for off when it is on and has one
    /// of its own, else its own press.
    pub fn press_now(&self, on: bool) -> MacroDefinition {
        let mut press = self.clone();
        let Some(off) = self
            .switch
            .as_ref()
            .and_then(|switch| switch.off_press.as_ref())
            .filter(|_| on)
        else {
            return press;
        };
        press.keys.clear();
        press.command.clear();
        press.args.clear();
        press.interpreter = None;
        press.script.clear();
        match off {
            Press::Keys(keys) => {
                press.kind = MacroKind::Hotkey;
                press.keys = keys.clone();
            }
            Press::Command { command, args } => {
                press.kind = MacroKind::Command;
                press.command = command.clone();
                press.args = args.clone();
            }
            Press::Script {
                interpreter,
                script,
            } => {
                press.kind = MacroKind::Script;
                press.interpreter = Some(*interpreter);
                press.script = script.clone();
            }
        }
        press
    }

    /// Wire metadata for phones. Deliberately omits command, args, cwd, env and
    /// everything about devices and programs a state is read from.
    pub fn metadata(&self) -> Macro {
        let way = self.read_from();
        let (mut on_word, mut off_word) = way.as_ref().map_or(("", ""), When::words);
        if let Some(switch) = self.switch.as_ref().filter(|_| way.is_some()) {
            if !switch.on.is_empty() {
                on_word = &switch.on;
            }
            if !switch.off.is_empty() {
                off_word = &switch.off;
            }
        }
        Macro {
            // Where it stands depends on its deck: `places::tell` writes it.
            place: None,
            phone_place: None,
            tablet_place: None,
            wide: 0,
            high: 0,
            is_switch: way.is_some(),
            on_word: on_word.to_string(),
            off_word: off_word.to_string(),
            warn_when_off: way.as_ref().is_some_and(When::mutes),
            holds_keys: self.hold,
            stoppable: self.kind == MacroKind::Script,
            id: self.id.clone(),
            label: self.label.clone(),
            description: self.description.clone(),
            group: self.group.clone(),
            icon: self.icon.clone(),
            color: self.color.clone(),
            confirm: self.confirm,
            icon_hash: self.site_icon.clone().unwrap_or_default(),
            control: self.control() as i32,
            blind: self.blind(),
            choices: self.few.as_ref().map_or_else(Vec::new, few::choices),
            limits_of: self.limits.clone().unwrap_or_default(),
        }
    }

    /// What the control of this button is for a device: a level is a wheel or a
    /// slider, and a button is pressed.
    pub fn control(&self) -> Control {
        if self.few.is_some() {
            return Control::OneOfAFew;
        }
        match self.kind {
            MacroKind::Music => return Control::Music,
            MacroKind::Limits => return Control::Limits,
            MacroKind::Timer => return Control::Timer,
            _ => {}
        }
        match self.level.as_ref() {
            Some(spec) => match (spec.of, spec.how) {
                (_, LevelHow::Slider) => Control::Slider,
                (_, LevelHow::Wheel) => Control::Wheel,
            },
            None => Control::Button,
        }
    }

    /// A level of keys has no number a device can show.
    pub fn blind(&self) -> bool {
        self.level
            .as_ref()
            .is_some_and(|spec| spec.of == LevelOf::Keys)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MacroRegistry {
    macros: Vec<MacroDefinition>,
}

impl MacroRegistry {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn from_toml(text: &str) -> Result<Self, MacroError> {
        let value: Value = toml::from_str(text)
            .map_err(|error| MacroError::InvalidConfig(parse_error_message(text, &error)))?;
        let table = value.as_table().ok_or_else(|| {
            MacroError::InvalidConfig("macros configuration must be a TOML table".to_string())
        })?;

        for key in table.keys() {
            if key != "macros" {
                return Err(MacroError::InvalidConfig(format!(
                    "unknown top-level key '{key}'"
                )));
            }
        }

        let Some(macros_value) = table.get("macros") else {
            return Ok(Self::empty());
        };
        let entries = macros_value.as_array().ok_or_else(|| {
            MacroError::InvalidConfig("'macros' must be an array of tables".to_string())
        })?;

        let mut definitions = Vec::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            let table = entry.as_table().ok_or_else(|| {
                MacroError::InvalidConfig(format!("macro[{index}]: expected a table"))
            })?;
            definitions.push(parse_definition(index, table)?);
        }
        Self::from_definitions(definitions)
    }

    /// Validates every definition with the same rules as `from_toml`, including
    /// unique ids. Labels are trimmed. Nothing is kept when one definition fails.
    pub fn from_definitions(definitions: Vec<MacroDefinition>) -> Result<Self, MacroError> {
        let mut macros: Vec<MacroDefinition> = Vec::with_capacity(definitions.len());
        for (index, definition) in definitions.into_iter().enumerate() {
            let validated = validate_definition(index, definition)?;
            if macros.iter().any(|existing| existing.id == validated.id) {
                return Err(MacroError::InvalidConfig(format!(
                    "macro[{index}] (id '{}'): duplicate macro id",
                    validated.id
                )));
            }
            macros.push(validated);
        }
        Ok(Self { macros })
    }

    /// The file text for this registry: a header comment, then one `[[macros]]`
    /// table per definition. Fields at their default value are left out, and the
    /// text parses back to the same registry with `from_toml`.
    pub fn to_toml(&self) -> String {
        write_definitions(&self.macros)
    }

    pub fn load(path: &Path) -> Result<Self, MacroError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_toml(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::empty()),
            Err(error) => Err(MacroError::InvalidConfig(format!(
                "failed to read macros file {}: {error}",
                path.display()
            ))),
        }
    }

    pub fn macros(&self) -> &[MacroDefinition] {
        &self.macros
    }

    pub fn get(&self, id: &str) -> Option<&MacroDefinition> {
        self.macros.iter().find(|definition| definition.id == id)
    }

    /// Metadata for every macro, with no command, args, cwd, or env.
    pub fn metadata(&self) -> Vec<Macro> {
        let mut told: Vec<Macro> = self.macros.iter().map(MacroDefinition::metadata).collect();
        places::tell(&self.macros, &mut told);
        told
    }
}

fn parse_error_message(text: &str, error: &toml::de::Error) -> String {
    let Some(span) = error.span() else {
        return "failed to parse macros TOML".to_string();
    };
    let mut offset = span.start.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let line = text[..offset].bytes().filter(|&byte| byte == b'\n').count() + 1;
    let line_start = text[..offset]
        .rfind('\n')
        .map_or(0, |position| position + 1);
    let column = text[line_start..offset].chars().count() + 1;
    format!("failed to parse macros TOML at line {line}, column {column}")
}

struct MacroContext<'a> {
    index: usize,
    id: Option<&'a str>,
}

impl MacroContext<'_> {
    fn error(&self, problem: &str) -> MacroError {
        match self.id {
            Some(id) if !id.is_empty() => {
                MacroError::InvalidConfig(format!("macro[{}] (id '{id}'): {problem}", self.index))
            }
            _ => MacroError::InvalidConfig(format!("macro[{}]: {problem}", self.index)),
        }
    }
}

fn parse_definition(index: usize, table: &Table) -> Result<MacroDefinition, MacroError> {
    let raw_id = match table.get("id") {
        None => None,
        Some(Value::String(id)) => Some(id.as_str()),
        Some(_) => {
            return Err(MacroError::InvalidConfig(format!(
                "macro[{index}]: field 'id' must be a string"
            )));
        }
    };
    let context = MacroContext {
        index,
        id: raw_id.filter(|id| !id.is_empty()),
    };

    for key in table.keys() {
        if !ALLOWED_FIELDS.contains(&key.as_str()) {
            return Err(context.error(&format!("unknown field '{key}'")));
        }
    }

    let id = match raw_id {
        Some(id) => id.to_string(),
        None => return Err(context.error("id is required")),
    };
    let kind = match table.get("kind") {
        None => MacroKind::Command,
        Some(Value::String(value)) => match value.as_str() {
            "command" => MacroKind::Command,
            "hotkey" => MacroKind::Hotkey,
            "url" => MacroKind::Url,
            "script" => MacroKind::Script,
            "mic" => MacroKind::Mic,
            "sound" => MacroKind::Sound,
            "lock" => MacroKind::Lock,
            "sleep" => MacroKind::Sleep,
            "level" => MacroKind::Level,
            "few" => MacroKind::Few,
            "music" => MacroKind::Music,
            "limits" => MacroKind::Limits,
            "timer" => MacroKind::Timer,
            "restart" | "poweroff" | "shutdown" => {
                return Err(context.error(
                    "a button can lock or put the PC to sleep; restart and turn off are not available as buttons",
                ));
            }
            _ => {
                return Err(context.error(
                    "field 'kind' must be mic, sound, lock, sleep, level, few, music, limits, timer, command, hotkey, url, or script",
                ));
            }
        },
        Some(_) => return Err(context.error("field 'kind' must be a string")),
    };
    for field in kind_forbidden_fields(kind) {
        if table.contains_key(*field) {
            return Err(context.error(&format!(
                "field '{field}' is not valid for kind '{}'",
                kind.as_str()
            )));
        }
    }
    let label = string_field(table, "label", "", &context)?;
    let description = string_field(table, "description", "", &context)?;
    let group = string_field(table, "group", "", &context)?;
    let icon = string_field(table, "icon", "", &context)?;
    let color = string_field(table, "color", DEFAULT_COLOR, &context)?;
    let confirm = match table.get("confirm") {
        None => false,
        Some(Value::Boolean(value)) => *value,
        Some(_) => return Err(context.error("field 'confirm' must be a boolean")),
    };
    let keys = match table.get("keys") {
        None => Vec::new(),
        Some(Value::Array(items)) => {
            let mut keys = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(key) => keys.push(key.clone()),
                    _ => return Err(context.error("field 'keys' must be an array of strings")),
                }
            }
            keys
        }
        Some(_) => return Err(context.error("field 'keys' must be an array of strings")),
    };
    let url = string_field(table, "url", "", &context)?;
    let interpreter = match table.get("interpreter") {
        None => None,
        Some(Value::String(value)) => Some(Interpreter::parse(value).ok_or_else(|| {
            context.error(
                "field 'interpreter' must be sh, bash, python, powershell, cmd, or autohotkey",
            )
        })?),
        Some(_) => return Err(context.error("field 'interpreter' must be a string")),
    };
    let script = string_field(table, "script", "", &context)?;
    let site_icon = match table.get("site_icon") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(context.error("field 'site_icon' must be a string")),
    };
    let device = match table.get("device") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(context.error("field 'device' must be a string")),
    };
    let switch = match table.get("switch") {
        None => None,
        Some(Value::Table(entries)) => {
            Some(switch::parse(entries).map_err(|problem| context.error(&problem))?)
        }
        Some(_) => return Err(context.error("field 'switch' must be a table")),
    };
    let to = match table.get("to") {
        None => None,
        Some(Value::Table(entries)) => {
            Some(keys_to::parse(entries, "to").map_err(|problem| context.error(&problem))?)
        }
        Some(_) => return Err(context.error("field 'to' must be a table")),
    };
    let of = match table.get("of") {
        None => None,
        Some(Value::Table(entries)) => {
            Some(keys_to::parse(entries, "of").map_err(|problem| context.error(&problem))?)
        }
        Some(_) => return Err(context.error("field 'of' must be a table")),
    };
    let level = match table.get("level") {
        None => None,
        Some(Value::Table(entries)) => {
            Some(level::parse(entries).map_err(|problem| context.error(&problem))?)
        }
        Some(_) => return Err(context.error("field 'level' must be a table")),
    };
    let few = match table.get("few") {
        None => None,
        Some(Value::Table(entries)) => {
            Some(few::parse(entries).map_err(|problem| context.error(&problem))?)
        }
        Some(_) => return Err(context.error("field 'few' must be a table")),
    };
    let limits = match table.get("limits") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(context.error("field 'limits' must be a string")),
    };
    let command = string_field(table, "command", "", &context)?;
    let args = match table.get("args") {
        None => Vec::new(),
        Some(Value::Array(items)) => {
            let mut args = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(arg) => args.push(arg.clone()),
                    _ => return Err(context.error("field 'args' must be an array of strings")),
                }
            }
            args
        }
        Some(_) => return Err(context.error("field 'args' must be an array of strings")),
    };
    let cwd = match table.get("cwd") {
        None => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(context.error("field 'cwd' must be a string")),
    };
    let timeout_secs = match table.get("timeout_secs") {
        None => 0,
        Some(Value::Integer(value)) => {
            if *value < 1 || *value > MAX_TIMEOUT_SECS as i64 {
                return Err(context.error(&format!("timeout_secs must be 1..={MAX_TIMEOUT_SECS}")));
            }
            *value as u64
        }
        Some(_) => {
            return Err(context.error("field 'timeout_secs' must be an integer"));
        }
    };
    let env = match table.get("env") {
        None => BTreeMap::new(),
        Some(Value::Table(entries)) => {
            let mut env = BTreeMap::new();
            for (key, value) in entries {
                match value {
                    Value::String(value) => {
                        env.insert(key.clone(), value.clone());
                    }
                    _ => return Err(context.error("field 'env' must map strings to strings")),
                }
            }
            env
        }
        Some(_) => return Err(context.error("field 'env' must map strings to strings")),
    };

    let place = match table.get("place") {
        None => Placed::default(),
        Some(Value::Table(entries)) => {
            places::parse(entries).map_err(|problem| context.error(&problem))?
        }
        Some(_) => return Err(context.error("field 'place' must be a table")),
    };

    let hold = match table.get("hold") {
        None => false,
        Some(Value::Boolean(value)) => *value,
        Some(_) => return Err(context.error("field 'hold' must be a boolean")),
    };

    Ok(MacroDefinition {
        id,
        label,
        description,
        group,
        icon,
        color,
        confirm,
        kind,
        command,
        args,
        cwd,
        timeout_secs,
        env,
        keys,
        url,
        interpreter,
        script,
        site_icon,
        device,
        switch,
        hold,
        to,
        of,
        level,
        few,
        limits,
        place,
    })
}

/// Fields that only make sense for other kinds. Presence in the file is an error.
fn kind_forbidden_fields(kind: MacroKind) -> &'static [&'static str] {
    match kind {
        MacroKind::Level => &[
            "few",
            "limits",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "url",
            "interpreter",
            "script",
            "device",
            "hold",
            "switch",
            "to",
            "of",
            "timeout_secs",
        ],
        MacroKind::Few => &[
            "level",
            "limits",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "url",
            "interpreter",
            "script",
            "device",
            "hold",
            "switch",
            "to",
            "of",
            "timeout_secs",
        ],
        MacroKind::Command => &[
            "level",
            "few",
            "limits",
            "keys",
            "url",
            "interpreter",
            "script",
            "device",
            "hold",
            "to",
            "of",
        ],
        MacroKind::Hotkey => &[
            "level",
            "few",
            "limits",
            "command",
            "args",
            "cwd",
            "env",
            "url",
            "interpreter",
            "script",
            "device",
            "of",
        ],
        MacroKind::Url => &[
            "level",
            "few",
            "limits",
            "hold",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "interpreter",
            "script",
            "device",
            "to",
            "of",
        ],
        MacroKind::Script => &[
            "level", "few", "limits", "command", "args", "cwd", "env", "keys", "url", "device",
            "hold", "to", "of",
        ],
        MacroKind::Mic => &[
            "level",
            "few",
            "limits",
            "hold",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "url",
            "interpreter",
            "script",
            "to",
        ],
        MacroKind::Sound => &[
            "level",
            "few",
            "limits",
            "hold",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "url",
            "interpreter",
            "script",
            "to",
            "of",
        ],
        MacroKind::Music => &[
            "level",
            "few",
            "limits",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "url",
            "interpreter",
            "script",
            "device",
            "hold",
            "switch",
            "to",
            "of",
            "timeout_secs",
        ],
        MacroKind::Limits => &[
            "level",
            "few",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "url",
            "interpreter",
            "script",
            "device",
            "hold",
            "switch",
            "to",
            "of",
            "timeout_secs",
        ],
        MacroKind::Timer => &[
            "level",
            "few",
            "limits",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "url",
            "interpreter",
            "script",
            "icon",
            "device",
            "hold",
            "switch",
            "to",
            "of",
            "timeout_secs",
        ],
        MacroKind::Lock | MacroKind::Sleep => &[
            "level",
            "few",
            "limits",
            "hold",
            "command",
            "args",
            "cwd",
            "env",
            "keys",
            "url",
            "interpreter",
            "script",
            "device",
            "switch",
            "to",
            "of",
        ],
    }
}

fn string_field(
    table: &Table,
    key: &str,
    default: &str,
    context: &MacroContext<'_>,
) -> Result<String, MacroError> {
    match table.get(key) {
        None => Ok(default.to_string()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(context.error(&format!("field '{key}' must be a string"))),
    }
}

fn validate_definition(
    index: usize,
    mut definition: MacroDefinition,
) -> Result<MacroDefinition, MacroError> {
    let raw_id = definition.id.as_str();
    if raw_id.is_empty() {
        return Err(invalid(index, "", "id is required"));
    }
    if !valid_id(raw_id) {
        return Err(invalid(index, raw_id, "id must match [a-z0-9_-]{1,64}"));
    }

    let label = definition.label.trim().to_string();
    let label_chars = label.chars().count();
    if label_chars == 0 || label_chars > MAX_LABEL_CHARS {
        return Err(invalid(
            index,
            raw_id,
            &format!("label must be 1..={MAX_LABEL_CHARS} characters after trimming"),
        ));
    }
    definition.label = label;

    if !valid_color(&definition.color) {
        return Err(invalid(index, raw_id, "color must match #RRGGBB"));
    }

    match definition.site_icon.take() {
        None => {}
        Some(hash) if hash.is_empty() => {}
        Some(hash) if is_hex_icon_hash(&hash) => {
            definition.site_icon = Some(hash.to_ascii_lowercase());
        }
        Some(_) => {
            return Err(invalid(
                index,
                raw_id,
                "site_icon must be 16 hexadecimal characters",
            ));
        }
    }

    if !valid_icon(&definition.icon) {
        return Err(invalid(
            index,
            raw_id,
            "icon must be at most 4 characters, or : and a picture name such as :youtube-logo",
        ));
    }

    if let Some(field) = field_for_other_kind(&definition) {
        return Err(invalid(
            index,
            raw_id,
            &format!(
                "field '{field}' is not valid for kind '{}'",
                definition.kind.as_str()
            ),
        ));
    }

    if definition.kind == MacroKind::Level && definition.confirm {
        return Err(invalid(
            index,
            raw_id,
            "a level button cannot ask first: remove 'confirm'",
        ));
    }
    if definition.kind == MacroKind::Few && definition.confirm {
        return Err(invalid(
            index,
            raw_id,
            "a button that picks an output cannot ask first: remove 'confirm'",
        ));
    }
    if matches!(
        definition.kind,
        MacroKind::Music | MacroKind::Limits | MacroKind::Timer
    ) && definition.confirm
    {
        return Err(invalid(
            index,
            raw_id,
            "a tile cannot ask first: remove 'confirm'",
        ));
    }
    if definition.hold && definition.confirm {
        return Err(invalid(
            index,
            raw_id,
            "a button that holds its keys cannot ask first: remove 'hold' or 'confirm'",
        ));
    }

    if definition.timeout_secs > MAX_TIMEOUT_SECS {
        return Err(invalid(
            index,
            raw_id,
            &format!("timeout_secs must be 1..={MAX_TIMEOUT_SECS}"),
        ));
    }

    match definition.kind {
        MacroKind::Command => {
            if definition.command.trim().is_empty() {
                return Err(invalid(index, raw_id, "command is required"));
            }
        }
        MacroKind::Hotkey => {
            if let Err(problem) = validate_hotkey(&definition.keys) {
                return Err(invalid(index, raw_id, &problem));
            }
        }
        MacroKind::Url => {
            if let Err(problem) = validate_url(&definition.url) {
                return Err(invalid(index, raw_id, &problem));
            }
        }
        MacroKind::Script => {
            if let Err(problem) = validate_script(definition.interpreter, &definition.script) {
                return Err(invalid(index, raw_id, &problem));
            }
        }
        MacroKind::Mic | MacroKind::Sound => {
            if let Some(device) = &definition.device {
                switch::check_device(device).map_err(|problem| invalid(index, raw_id, problem))?;
            }
        }
        // Nothing to check: a lock or a sleep takes no words of its own.
        MacroKind::Lock | MacroKind::Sleep => {}
        // The Music tile reads the music bar's player: nothing to check here.
        MacroKind::Music => {}
        // A timer's length and name come from the device that sets it, not from the file.
        MacroKind::Timer => {}
        MacroKind::Limits => match &definition.limits {
            Some(provider) if usage::PROVIDER_IDS.contains(&provider.as_str()) => {}
            Some(_) => {
                return Err(invalid(
                    index,
                    raw_id,
                    &format!(
                        "field 'limits' must be a provider: {}",
                        usage::PROVIDER_IDS.join(", ")
                    ),
                ));
            }
            None => {
                return Err(invalid(
                    index,
                    raw_id,
                    "field 'limits' is required for kind 'limits'",
                ));
            }
        },
        MacroKind::Level => match &definition.level {
            Some(spec) => {
                // The table is checked again here, for a definition made in code.
                level::check(spec).map_err(|problem| invalid(index, raw_id, &problem))?;
            }
            None => {
                return Err(invalid(
                    index,
                    raw_id,
                    "the table [macros.level] is required for kind 'level'",
                ));
            }
        },
        MacroKind::Few => match &definition.few {
            // Checked again here, for a definition made in code.
            Some(spec) => few::check(spec).map_err(|problem| invalid(index, raw_id, &problem))?,
            None => {
                return Err(invalid(
                    index,
                    raw_id,
                    "the table [macros.few] is required for kind 'few'",
                ));
            }
        },
    }

    if let Some(to) = &definition.to {
        keys_to::check(to, "to").map_err(|problem| invalid(index, raw_id, &problem))?;
    }
    if let Some(of) = &definition.of {
        keys_to::check(of, "of").map_err(|problem| invalid(index, raw_id, &problem))?;
        if definition.device.is_some() {
            return Err(invalid(
                index,
                raw_id,
                "field 'device' is not valid with 'of': a microphone of a program has no device",
            ));
        }
    }

    if let Some(table) = definition.switch.take() {
        let table = switch::check(table).map_err(|problem| invalid(index, raw_id, &problem))?;
        let own = matches!(definition.kind, MacroKind::Mic | MacroKind::Sound);
        match (own, &table.when) {
            (true, Some(_)) => {
                return Err(invalid(
                    index,
                    raw_id,
                    "field 'switch.when' is not valid here: a mic or sound button's state is its own",
                ));
            }
            (false, None) => {
                return Err(invalid(index, raw_id, "field 'switch.when' is required"));
            }
            (true, None) if table.off_press.is_some() => {
                return Err(invalid(
                    index,
                    raw_id,
                    "field 'switch.off_*' is not valid here: a mic or sound button's press is its mute",
                ));
            }
            _ => {}
        }
        // A table that says nothing is not kept, so that it is not written.
        definition.switch = (table != Switch::default()).then_some(table);
    }

    Ok(definition)
}

/// A field that is set on a definition but belongs to another kind.
fn field_for_other_kind(definition: &MacroDefinition) -> Option<&'static str> {
    kind_forbidden_fields(definition.kind)
        .iter()
        .copied()
        .find(|field| match *field {
            "command" => !definition.command.is_empty(),
            "args" => !definition.args.is_empty(),
            "cwd" => definition.cwd.is_some(),
            "env" => !definition.env.is_empty(),
            "keys" => !definition.keys.is_empty(),
            "url" => !definition.url.is_empty(),
            "interpreter" => definition.interpreter.is_some(),
            "script" => !definition.script.is_empty(),
            "device" => definition.device.is_some(),
            "switch" => definition.switch.is_some(),
            "hold" => definition.hold,
            "to" => definition.to.is_some(),
            "of" => definition.of.is_some(),
            "level" => definition.level.is_some(),
            "few" => definition.few.is_some(),
            "limits" => definition.limits.is_some(),
            _ => false,
        })
}

pub(super) fn validate_hotkey(keys: &[String]) -> Result<(), String> {
    let Some((last, modifiers)) = keys.split_last() else {
        return Err(format!("keys must have 1..={MAX_HOTKEY_ENTRIES} entries"));
    };
    if keys.len() > MAX_HOTKEY_ENTRIES {
        return Err(format!("keys must have 1..={MAX_HOTKEY_ENTRIES} entries"));
    }

    let mut seen: Vec<&str> = Vec::with_capacity(modifiers.len());
    for (position, key) in modifiers.iter().enumerate() {
        if !is_modifier(key) {
            return Err(format!(
                "keys entry {} must be ctrl, alt, shift, or meta",
                position + 1
            ));
        }
        if seen.contains(&key.as_str()) {
            return Err(format!("keys entry {} repeats a modifier", position + 1));
        }
        seen.push(key);
    }

    if is_modifier(last) {
        return Err("the last keys entry must be a key name, not a modifier".to_string());
    }
    if !validate_key(last) {
        return Err(format!(
            "keys entry {} is not a supported key name",
            keys.len()
        ));
    }
    Ok(())
}

/// Modifier names accepted in a hotkey chord, in the order the editor lists them.
pub const MODIFIER_NAMES: [&str; 4] = ["ctrl", "alt", "shift", "meta"];

/// The modifier names a hotkey chord may start with.
pub fn accepted_modifier_names() -> &'static [&'static str] {
    &MODIFIER_NAMES
}

fn is_modifier(key: &str) -> bool {
    MODIFIER_NAMES.contains(&key)
}

pub(super) fn validate_script(
    interpreter: Option<Interpreter>,
    script: &str,
) -> Result<(), String> {
    if interpreter.is_none() {
        return Err("interpreter is required".to_string());
    }
    if script.trim().is_empty() {
        return Err("script is required".to_string());
    }
    if script.len() > MAX_SCRIPT_BYTES {
        return Err(format!("script must be at most {MAX_SCRIPT_BYTES} bytes"));
    }
    Ok(())
}

fn validate_url(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err("url is required".to_string());
    }
    if url.len() > MAX_URL_BYTES {
        return Err(format!("url must be at most {MAX_URL_BYTES} bytes"));
    }
    if url
        .bytes()
        .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return Err("url must not contain spaces or control characters".to_string());
    }
    let Some((scheme, _)) = url.split_once("://") else {
        return Err("url must start with http:// or https://".to_string());
    };
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return Err("url must start with http:// or https://".to_string());
    }
    if url_host(url).is_none() {
        return Err("url must include a host".to_string());
    }
    Ok(())
}

/// Host part of an http or https URL: no userinfo, path, query, or fragment.
/// Returns `None` when the URL has no scheme separator or the host is empty.
pub fn url_host(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    if host.is_empty() || host.starts_with(':') {
        return None;
    }
    Some(host)
}

fn invalid(index: usize, id: &str, problem: &str) -> MacroError {
    if id.is_empty() {
        MacroError::InvalidConfig(format!("macro[{index}]: {problem}"))
    } else {
        MacroError::InvalidConfig(format!("macro[{index}] (id '{id}'): {problem}"))
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn is_hex_icon_hash(value: &str) -> bool {
    value.len() == 16 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::{accepted_modifier_names, validate_hotkey};

    #[test]
    fn accepted_modifier_names_are_the_only_modifiers_a_chord_may_start_with() {
        assert_eq!(accepted_modifier_names(), ["ctrl", "alt", "shift", "meta"]);
        for name in accepted_modifier_names() {
            assert!(validate_hotkey(&[(*name).to_string(), "a".to_string()]).is_ok());
        }
        for name in ["super", "win", "cmd", "control", "Ctrl"] {
            assert!(validate_hotkey(&[name.to_string(), "a".to_string()]).is_err());
        }
    }
}
