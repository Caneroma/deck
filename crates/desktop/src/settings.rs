//! Desktop window settings stored as `desktop.json` in the data directory.
//!
//! Loading is tolerant: a missing or unreadable file gives the defaults, and so
//! does a file that is not valid JSON. Saving writes a temporary file next to
//! the target and renames it into place, so a crash never leaves a half-written
//! settings file behind.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use deck_host::config::HostConfig;

use crate::buttons::model::EmptyDeck;
use crate::switches::CHATS_START_ON;

pub const SETTINGS_FILE_NAME: &str = "desktop.json";
/// Section shown when the file names none or an unknown one.
pub const DEFAULT_SECTION: &str = "connect";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopSettings {
    /// Closing the window minimises it and keeps the host running.
    pub keep_running_on_close: bool,
    /// Mirrors whether DrawerDeck is set to start when the user signs in.
    pub start_at_login: bool,
    /// Id of the section the window last showed. Unknown ids are mapped by the window.
    pub last_section: String,
    /// Whether DrawerDeck checks GitHub for a newer version about once a day.
    /// Nothing is installed without a click either way.
    pub auto_update_check: bool,
    /// The power buttons switch. `None` when the file has no such key: that is the
    /// first start with this version, and the phones' rights decide the value then.
    pub power_buttons: Option<bool>,
    /// The first notice that closing the window only hides it has been read: it is
    /// not shown again after that.
    pub kept_running_told: bool,
    /// The decks without a button, which the file of the buttons does not know.
    pub empty_decks: Vec<EmptyDeck>,
    /// How many buttons the way has added so far. The first few get a tip under
    /// the title; a file from an older version has none, which counts as 0.
    pub buttons_made: u32,
    /// The AI chats switch: whether the phones may see the title and state of the
    /// chats. Off at first, and a file without the key is off.
    pub ai_chats: bool,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            keep_running_on_close: true,
            start_at_login: false,
            last_section: DEFAULT_SECTION.to_string(),
            auto_update_check: true,
            power_buttons: None,
            kept_running_told: false,
            empty_decks: Vec::new(),
            buttons_made: 0,
            ai_chats: CHATS_START_ON,
        }
    }
}

pub fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SETTINGS_FILE_NAME)
}

/// Read the settings. Anything missing, unreadable or invalid yields defaults,
/// and unknown keys are ignored. Each key falls back on its own, so one bad
/// value does not reset the other. A `theme_id` key from an earlier version is ignored.
pub fn load(data_dir: &Path) -> DesktopSettings {
    let defaults = DesktopSettings::default();
    let Some(value) = fs::read_to_string(settings_path(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return defaults;
    };
    let flag =
        |key: &str, default: bool| value.get(key).and_then(Value::as_bool).unwrap_or(default);
    DesktopSettings {
        keep_running_on_close: flag("keep_running_on_close", defaults.keep_running_on_close),
        start_at_login: flag("start_at_login", defaults.start_at_login),
        last_section: value
            .get("last_section")
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_SECTION)
            .to_string(),
        auto_update_check: flag("auto_update_check", defaults.auto_update_check),
        power_buttons: value.get("power_buttons").and_then(Value::as_bool),
        kept_running_told: flag("kept_running_told", defaults.kept_running_told),
        empty_decks: empty_decks(value.get("empty_decks")),
        buttons_made: value
            .get("buttons_made")
            .and_then(Value::as_u64)
            .map_or(0, |made| u32::try_from(made).unwrap_or(u32::MAX)),
        ai_chats: flag("ai_chats", defaults.ai_chats),
    }
}

/// The most decks without a button that are kept.
const MOST_EMPTY_DECKS: usize = 200;

/// The stored decks without a button: each one needs a name of its own; one
/// without a place stands last.
fn empty_decks(value: Option<&Value>) -> Vec<EmptyDeck> {
    let mut decks: Vec<EmptyDeck> = Vec::new();
    for entry in value.and_then(Value::as_array).into_iter().flatten() {
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if name.is_empty() || decks.iter().any(|deck| deck.name == name) {
            continue;
        }
        let place = entry
            .get("place")
            .and_then(Value::as_u64)
            .map_or(usize::MAX, |place| {
                usize::try_from(place).unwrap_or(usize::MAX)
            });
        decks.push(EmptyDeck {
            name: name.to_string(),
            place,
        });
        if decks.len() == MOST_EMPTY_DECKS {
            break;
        }
    }
    decks
}

/// Browsers may always open the web app on this PC: the browser page is part of
/// the app, so the host is built with it on whatever `desktop.json` says.
pub fn apply_web_switch(_settings: &DesktopSettings, config: &mut HostConfig) {
    config.web.enabled = true;
}

/// Write the settings atomically. The file is owner-only on Unix.
pub fn save(data_dir: &Path, settings: &DesktopSettings) -> Result<(), String> {
    let describe = |error: std::io::Error| format!("couldn't save {SETTINGS_FILE_NAME}: {error}");
    let document = json!({
        "keep_running_on_close": settings.keep_running_on_close,
        "start_at_login": settings.start_at_login,
        "last_section": settings.last_section,
        "auto_update_check": settings.auto_update_check,
        "power_buttons": settings.power_buttons,
        "kept_running_told": settings.kept_running_told,
        "buttons_made": settings.buttons_made,
        "ai_chats": settings.ai_chats,
        "empty_decks": settings
            .empty_decks
            .iter()
            .map(|deck| json!({ "name": deck.name, "place": deck.place }))
            .collect::<Vec<_>>(),
    });
    let text = serde_json::to_string_pretty(&document)
        .map_err(|error| format!("couldn't encode {SETTINGS_FILE_NAME}: {error}"))?;
    fs::create_dir_all(data_dir).map_err(describe)?;

    let path = settings_path(data_dir);
    let temp_path = path.with_file_name(format!("{SETTINGS_FILE_NAME}.tmp"));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    {
        let mut file = options.open(&temp_path).map_err(describe)?;
        file.write_all(text.as_bytes()).map_err(describe)?;
        file.sync_all().map_err(describe)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temp_path, fs::Permissions::from_mode(0o600)).map_err(describe)?;
    }
    fs::rename(&temp_path, &path).map_err(describe)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_running_and_do_not_start_at_login() {
        let defaults = DesktopSettings::default();
        assert!(defaults.keep_running_on_close);
        assert!(!defaults.start_at_login);
    }

    #[test]
    fn missing_file_loads_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(load(dir.path()), DesktopSettings::default());
    }

    #[test]
    fn the_buttons_made_are_kept_and_a_file_without_them_counts_none() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(
            settings_path(dir.path()),
            r#"{"keep_running_on_close": false}"#,
        )
        .expect("written");
        assert_eq!(load(dir.path()).buttons_made, 0);
        let settings = DesktopSettings {
            buttons_made: 3,
            ..DesktopSettings::default()
        };
        save(dir.path(), &settings).expect("save");
        assert_eq!(load(dir.path()).buttons_made, 3);
        let text = fs::read_to_string(settings_path(dir.path())).expect("read");
        assert!(text.contains("\"buttons_made\": 3"), "{text}");
    }

    #[test]
    fn round_trip_keeps_both_values() {
        let dir = tempfile::tempdir().expect("temp dir");
        let settings = DesktopSettings {
            keep_running_on_close: false,
            start_at_login: true,
            last_section: "macros".to_string(),
            auto_update_check: false,
            power_buttons: None,
            kept_running_told: false,
            empty_decks: Vec::new(),
            buttons_made: 0,
            ai_chats: false,
        };
        save(dir.path(), &settings).expect("save");
        assert_eq!(load(dir.path()), settings);
        assert!(!dir.path().join("desktop.json.tmp").exists());
    }

    #[test]
    fn power_buttons_are_undecided_until_a_value_is_stored() {
        assert_eq!(DesktopSettings::default().power_buttons, None);
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(load(dir.path()).power_buttons, None, "no file, no decision");
        fs::write(settings_path(dir.path()), r#"{"start_at_login": true}"#).expect("write");
        assert_eq!(load(dir.path()).power_buttons, None, "no key, no decision");
        let on = DesktopSettings {
            power_buttons: Some(true),
            kept_running_told: false,
            ..DesktopSettings::default()
        };
        save(dir.path(), &on).expect("save");
        assert_eq!(load(dir.path()).power_buttons, Some(true));
    }

    #[test]
    fn the_kept_running_notice_counts_as_read_once_stored() {
        assert!(!DesktopSettings::default().kept_running_told);
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(settings_path(dir.path()), r#"{"start_at_login": true}"#).expect("write");
        assert!(
            !load(dir.path()).kept_running_told,
            "an old file has not read it"
        );
        let read = DesktopSettings {
            kept_running_told: true,
            ..DesktopSettings::default()
        };
        save(dir.path(), &read).expect("save");
        assert!(load(dir.path()).kept_running_told);
    }

    #[test]
    fn automatic_update_checks_default_on_and_persist() {
        assert!(DesktopSettings::default().auto_update_check);
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(settings_path(dir.path()), r#"{"start_at_login": true}"#).expect("write");
        assert!(load(dir.path()).auto_update_check);
        let off = DesktopSettings {
            auto_update_check: false,
            power_buttons: None,
            kept_running_told: false,
            ..DesktopSettings::default()
        };
        save(dir.path(), &off).expect("save");
        assert!(!load(dir.path()).auto_update_check);
        let text = fs::read_to_string(settings_path(dir.path())).expect("read");
        assert!(text.contains("\"auto_update_check\": false"));
    }

    #[test]
    fn browsers_are_always_allowed_whatever_the_file_says() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(settings_path(dir.path()), r#"{"web_enabled": false}"#).expect("write");
        let mut config = deck_host::config::HostConfig::default();
        apply_web_switch(&load(dir.path()), &mut config);
        assert!(config.web.enabled, "a stored off is turned on");
    }

    #[test]
    fn save_creates_the_data_directory() {
        let dir = tempfile::tempdir().expect("temp dir");
        let nested = dir.path().join("nested").join("deck");
        save(&nested, &DesktopSettings::default()).expect("save");
        assert_eq!(load(&nested), DesktopSettings::default());
    }

    #[test]
    fn invalid_json_loads_defaults_without_error() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(settings_path(dir.path()), "{ not json").expect("write");
        assert_eq!(load(dir.path()), DesktopSettings::default());

        fs::write(
            settings_path(dir.path()),
            r#"{"keep_running_on_close": "maybe"}"#,
        )
        .expect("write");
        assert_eq!(load(dir.path()), DesktopSettings::default());
    }

    #[test]
    fn partial_json_fills_missing_keys_and_ignores_unknown_ones() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(
            settings_path(dir.path()),
            r#"{"start_at_login": true, "from_a_newer_version": 3}"#,
        )
        .expect("write");
        assert_eq!(
            load(dir.path()),
            DesktopSettings {
                keep_running_on_close: true,
                start_at_login: true,
                last_section: DEFAULT_SECTION.to_string(),
                auto_update_check: true,
                power_buttons: None,
                kept_running_told: false,
                empty_decks: Vec::new(),
                buttons_made: 0,
                ai_chats: false,
            }
        );

        fs::write(settings_path(dir.path()), "{}").expect("write");
        assert_eq!(load(dir.path()), DesktopSettings::default());
    }

    #[test]
    fn save_replaces_an_existing_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        save(
            dir.path(),
            &DesktopSettings {
                keep_running_on_close: false,
                start_at_login: false,
                last_section: DEFAULT_SECTION.to_string(),
                auto_update_check: true,
                power_buttons: None,
                kept_running_told: false,
                empty_decks: Vec::new(),
                buttons_made: 0,
                ai_chats: false,
            },
        )
        .expect("first save");
        save(
            dir.path(),
            &DesktopSettings {
                keep_running_on_close: true,
                start_at_login: true,
                last_section: DEFAULT_SECTION.to_string(),
                auto_update_check: true,
                power_buttons: None,
                kept_running_told: false,
                empty_decks: Vec::new(),
                buttons_made: 0,
                ai_chats: false,
            },
        )
        .expect("second save");
        assert_eq!(
            load(dir.path()),
            DesktopSettings {
                keep_running_on_close: true,
                start_at_login: true,
                last_section: DEFAULT_SECTION.to_string(),
                auto_update_check: true,
                power_buttons: None,
                kept_running_told: false,
                empty_decks: Vec::new(),
                buttons_made: 0,
                ai_chats: false,
            }
        );
    }

    /// A stored theme from an earlier version has no effect and does not stop the
    /// other keys from loading.
    #[test]
    fn a_stored_theme_is_ignored_without_an_error() {
        let dir = tempfile::tempdir().expect("temp dir");
        for text in [
            r#"{"theme_id": "rose-pine", "start_at_login": true}"#,
            r#"{"theme_id": "light", "start_at_login": true}"#,
            r#"{"theme_id": 7, "start_at_login": true}"#,
        ] {
            fs::write(settings_path(dir.path()), text).expect("write");
            let loaded = load(dir.path());
            assert!(loaded.start_at_login, "{text}");
            assert!(loaded.keep_running_on_close, "{text}");
        }
    }

    #[test]
    fn decks_without_buttons_are_kept_with_their_places_and_a_bad_entry_is_passed_over() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(
            load(dir.path()).empty_decks.is_empty(),
            "an old file has none"
        );
        let kept = DesktopSettings {
            empty_decks: vec![
                EmptyDeck {
                    name: "Music".into(),
                    place: 0,
                },
                EmptyDeck {
                    name: "Buttons".into(),
                    place: 3,
                },
            ],
            ..DesktopSettings::default()
        };
        save(dir.path(), &kept).expect("save");
        assert_eq!(load(dir.path()), kept);

        fs::write(
            settings_path(dir.path()),
            r#"{"empty_decks": [{"name": "A", "place": 1}, {"name": "", "place": 2},
                {"place": 3}, 7, {"name": "B"}, {"name": "A", "place": 9}]}"#,
        )
        .expect("write");
        let names: Vec<(String, usize)> = load(dir.path())
            .empty_decks
            .into_iter()
            .map(|d| (d.name, d.place))
            .collect();
        assert_eq!(names, [("A".to_string(), 1), ("B".to_string(), usize::MAX)]);
        fs::write(settings_path(dir.path()), r#"{"empty_decks": "no"}"#).expect("write");
        assert!(load(dir.path()).empty_decks.is_empty());
    }

    /// A file from before the AI chats switch: the switch is off, and every other
    /// value loads as it was written.
    #[test]
    fn an_old_file_without_the_chats_switch_loads_as_it_was_and_the_switch_is_off() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(
            settings_path(dir.path()),
            r#"{"keep_running_on_close": false, "start_at_login": true,
                "last_section": "devices", "auto_update_check": false,
                "power_buttons": true, "kept_running_told": true,
                "buttons_made": 4, "empty_decks": [{"name": "Music", "place": 1}]}"#,
        )
        .expect("write");
        let loaded = load(dir.path());
        assert!(!loaded.ai_chats, "no key, the switch is off");
        assert_eq!(
            loaded,
            DesktopSettings {
                keep_running_on_close: false,
                start_at_login: true,
                last_section: "devices".to_string(),
                auto_update_check: false,
                power_buttons: Some(true),
                kept_running_told: true,
                empty_decks: vec![EmptyDeck {
                    name: "Music".into(),
                    place: 1,
                }],
                buttons_made: 4,
                ai_chats: false,
            }
        );
    }

    /// Saving a file from before the switches keeps every older key with its value; the
    /// only new key is the chats switch. An old "deck_grid" is ignored and not written.
    #[test]
    fn saving_keeps_every_older_key_and_adds_only_the_new_one() {
        let dir = tempfile::tempdir().expect("temp dir");
        let old = r#"{"keep_running_on_close": false, "start_at_login": true,
            "last_section": "devices", "auto_update_check": false,
            "power_buttons": true, "kept_running_told": true,
            "buttons_made": 4, "empty_decks": [{"name": "Music", "place": 1}]}"#;
        fs::write(settings_path(dir.path()), old).expect("write");
        let loaded = load(dir.path());
        save(dir.path(), &loaded).expect("save");

        let before: Value = serde_json::from_str(old).expect("old file");
        let after: Value =
            serde_json::from_str(&fs::read_to_string(settings_path(dir.path())).expect("read"))
                .expect("saved file");
        for (key, value) in before.as_object().expect("object") {
            assert_eq!(after.get(key), Some(value), "{key} keeps its value");
        }
        assert_eq!(after.get("ai_chats"), Some(&Value::Bool(false)));
        assert_eq!(after.get("deck_grid"), None);
        assert_eq!(
            after.as_object().expect("object").len(),
            before.as_object().expect("object").len() + 1,
            "no other new key"
        );
    }

    #[test]
    fn a_stored_chats_switch_is_read_back_as_a_plain_boolean() {
        let dir = tempfile::tempdir().expect("temp dir");
        let on = DesktopSettings {
            ai_chats: true,
            ..DesktopSettings::default()
        };
        save(dir.path(), &on).expect("save");
        assert!(load(dir.path()).ai_chats);
        let text = fs::read_to_string(settings_path(dir.path())).expect("read");
        assert!(text.contains("\"ai_chats\": true"), "{text}");
    }

    /// A value of the wrong type is passed over; the other keys still load.
    #[test]
    fn a_chats_switch_that_is_not_a_boolean_is_off_and_the_rest_loads() {
        let dir = tempfile::tempdir().expect("temp dir");
        for text in [
            r#"{"ai_chats": "yes", "start_at_login": true}"#,
            r#"{"ai_chats": 1, "start_at_login": true}"#,
        ] {
            fs::write(settings_path(dir.path()), text).expect("write");
            let loaded = load(dir.path());
            assert!(!loaded.ai_chats, "{text}");
            assert!(loaded.start_at_login, "{text}");
        }
    }

    #[test]
    fn the_chats_switch_starts_off_and_is_undecided_by_the_power_buttons() {
        assert!(!DesktopSettings::default().ai_chats);
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(settings_path(dir.path()), r#"{"power_buttons": true}"#).expect("write");
        assert!(
            !load(dir.path()).ai_chats,
            "power on does not turn the chats on"
        );
    }

    #[cfg(unix)]
    #[test]
    fn saved_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("temp dir");
        save(dir.path(), &DesktopSettings::default()).expect("save");
        let mode = fs::metadata(settings_path(dir.path()))
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}
