use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use deck_protocol::{UsageGroup, UsageWindow, WindowKind, WindowStatus};
use reqwest::StatusCode;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use super::{
    ProviderReading, UsageAdapter, UsageFetchError, clamp_percent, http_client, parse_retry_after,
    parse_rfc3339_ms,
};

pub(crate) const DEFAULT_USAGE_URL: &str = "https://opencode.ai/inference/go/v1/usage";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyOrigin {
    Env,
    Store,
    Fixed,
}

struct ResolvedKey {
    key: String,
    origin: KeyOrigin,
}

enum KeySource {
    Env(String),
    Auto {
        api_key_env: String,
        credentials_db: Option<PathBuf>,
    },
    Fixed(String),
}

/// The id this provider gives itself: the AI limits button names it.
pub const PROVIDER_ID: &str = "opencode";

impl KeySource {
    fn missing_message(&self) -> String {
        match self {
            KeySource::Env(name) => {
                format!("OpenCode Go API key is not set. Set {name} on the host.")
            }
            KeySource::Auto { api_key_env, .. } => format!(
                "OpenCode Go API key is unavailable. Set {api_key_env} on the host or sign in to OpenCode Go."
            ),
            KeySource::Fixed(_) => "OpenCode Go API key is not set. Set the configured OpenCode Go API key on the host.".into(),
        }
    }

    fn rejected_message(&self, origin: KeyOrigin) -> String {
        match self {
            KeySource::Env(name) => {
                format!("OpenCode Go key was rejected. Update {name} on the host.")
            }
            KeySource::Auto { api_key_env, .. } => match origin {
                KeyOrigin::Store => format!(
                    "OpenCode Go key was rejected. Sign in to OpenCode Go again or update {api_key_env} on the host."
                ),
                _ => format!("OpenCode Go key was rejected. Update {api_key_env} on the host."),
            },
            KeySource::Fixed(_) => "Configured OpenCode Go API key was rejected.".into(),
        }
    }

    fn resolve_key_with_env(
        &self,
        env_value: Option<&str>,
        default_db: Option<&Path>,
    ) -> Result<ResolvedKey, UsageFetchError> {
        match self {
            KeySource::Env(_) => {
                let key = env_value.map(str::trim).filter(|value| !value.is_empty());
                match key {
                    Some(key) => Ok(ResolvedKey {
                        key: key.to_string(),
                        origin: KeyOrigin::Env,
                    }),
                    None => Err(UsageFetchError::AuthRequired(self.missing_message())),
                }
            }
            KeySource::Auto { credentials_db, .. } => {
                if let Some(key) = env_value.map(str::trim).filter(|value| !value.is_empty()) {
                    return Ok(ResolvedKey {
                        key: key.to_string(),
                        origin: KeyOrigin::Env,
                    });
                }
                let db_path = credentials_db.as_deref().or(default_db);
                match db_path.and_then(read_store_key) {
                    Some(key) => Ok(ResolvedKey {
                        key,
                        origin: KeyOrigin::Store,
                    }),
                    None => Err(UsageFetchError::AuthRequired(self.missing_message())),
                }
            }
            KeySource::Fixed(configured) => {
                let key = configured.trim();
                if key.is_empty() {
                    Err(UsageFetchError::AuthRequired(self.missing_message()))
                } else {
                    Ok(ResolvedKey {
                        key: key.to_string(),
                        origin: KeyOrigin::Fixed,
                    })
                }
            }
        }
    }
}

/// Where OpenCode keeps its database, for usage and for the AI chats alike: the
/// `OPENCODE_DB` path when it is set, else `opencode.db` in the data folder from
/// `XDG_DATA_HOME`, else in `~/.local/share`. A blank value counts as not set.
pub fn database_path(
    opencode_db: Option<&std::ffi::OsStr>,
    xdg_data_home: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    fn set(value: Option<&std::ffi::OsStr>) -> Option<&std::ffi::OsStr> {
        value.filter(|value| !value.to_string_lossy().trim().is_empty())
    }
    if let Some(path) = set(opencode_db) {
        return Some(PathBuf::from(path));
    }
    if let Some(data) = set(xdg_data_home) {
        return Some(PathBuf::from(data).join("opencode").join("opencode.db"));
    }
    home.map(|home| {
        home.join(".local")
            .join("share")
            .join("opencode")
            .join("opencode.db")
    })
}

fn default_credentials_db() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("OPENCODE_DB")
        && !path.trim().is_empty()
    {
        return Some(PathBuf::from(path));
    }
    if let Ok(data_home) = std::env::var("XDG_DATA_HOME")
        && !data_home.trim().is_empty()
    {
        return Some(
            PathBuf::from(data_home)
                .join("opencode")
                .join("opencode.db"),
        );
    }
    dirs::home_dir().map(|home| {
        home.join(".local")
            .join("share")
            .join("opencode")
            .join("opencode.db")
    })
}

fn read_store_key(db_path: &Path) -> Option<String> {
    if !db_path.is_file() {
        return None;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(db_path, flags).ok()?;
    let _ = connection.busy_timeout(Duration::from_millis(250));
    let mut statement = connection
        .prepare(
            "SELECT value FROM credential WHERE integration_id = 'opencode-go' AND active = 1 ORDER BY time_updated DESC LIMIT 1",
        )
        .ok()?;
    let mut rows = statement.query([]).ok()?;
    let row = rows.next().ok()??;
    let value: String = row.get(0).ok()?;
    let parsed: Value = serde_json::from_str(&value).ok()?;
    let key = parsed.as_object()?.get("key")?.as_str()?.trim();
    if key.is_empty() {
        None
    } else {
        Some(key.to_string())
    }
}

pub struct OpenCodeAdapter {
    key_source: KeySource,
    usage_url: String,
    poll_interval: Duration,
    client: reqwest::Client,
}

impl OpenCodeAdapter {
    pub fn from_env(api_key_env: String, usage_url: String, poll_interval: Duration) -> Self {
        Self {
            key_source: KeySource::Env(api_key_env),
            usage_url,
            poll_interval,
            client: http_client(),
        }
    }

    pub fn from_config(
        api_key_env: String,
        credentials_db: Option<PathBuf>,
        usage_url: String,
        poll_interval: Duration,
    ) -> Self {
        Self {
            key_source: KeySource::Auto {
                api_key_env,
                credentials_db,
            },
            usage_url,
            poll_interval,
            client: http_client(),
        }
    }

    pub fn with_key(api_key: String, usage_url: String, poll_interval: Duration) -> Self {
        Self {
            key_source: KeySource::Fixed(api_key),
            usage_url,
            poll_interval,
            client: http_client(),
        }
    }

    fn resolve_key(&self) -> Result<ResolvedKey, UsageFetchError> {
        let (env_value, default_db) = match &self.key_source {
            KeySource::Env(name) => (std::env::var(name).ok(), None),
            KeySource::Auto { api_key_env, .. } => {
                (std::env::var(api_key_env).ok(), default_credentials_db())
            }
            KeySource::Fixed(_) => (None, None),
        };
        self.key_source
            .resolve_key_with_env(env_value.as_deref(), default_db.as_deref())
    }
}

#[async_trait]
impl UsageAdapter for OpenCodeAdapter {
    fn provider_id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        "OpenCode Go"
    }

    fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    async fn fetch(&self) -> Result<ProviderReading, UsageFetchError> {
        let resolved = self.resolve_key()?;
        let response = self
            .client
            .get(&self.usage_url)
            .bearer_auth(&resolved.key)
            .header(reqwest::header::USER_AGENT, "deck-host/0.1")
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    UsageFetchError::Transient("OpenCode Go usage request timed out.".into())
                } else {
                    UsageFetchError::Transient("OpenCode Go usage request failed.".into())
                }
            })?;

        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(UsageFetchError::AuthRequired(
                self.key_source.rejected_message(resolved.origin),
            ));
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(UsageFetchError::RateLimited {
                message: "OpenCode Go usage is rate limited. Try again later.".into(),
                retry_after: parse_retry_after(response.headers()),
            });
        }
        if !status.is_success() {
            return Err(UsageFetchError::Transient(format!(
                "OpenCode Go usage request failed with HTTP {}.",
                status.as_u16()
            )));
        }
        let bytes = response.bytes().await.map_err(|_| {
            UsageFetchError::Transient("OpenCode Go usage response could not be read.".into())
        })?;
        parse_response(&bytes)
    }
}

fn parse_response(bytes: &[u8]) -> Result<ProviderReading, UsageFetchError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| {
        UsageFetchError::Transient("OpenCode Go usage response was malformed.".into())
    })?;
    let object = value.as_object().ok_or_else(|| {
        UsageFetchError::Transient("OpenCode Go usage response was malformed.".into())
    })?;
    let usage = object
        .get("usage")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            UsageFetchError::Transient("OpenCode Go usage response was malformed.".into())
        })?;

    let plan = object
        .get("plan")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|plan| !plan.is_empty())
        .unwrap_or("")
        .to_string();
    let top_status = usage
        .get("status")
        .and_then(Value::as_str)
        .or_else(|| object.get("status").and_then(Value::as_str));

    let mut windows = Vec::new();
    for (key, label, kind) in [
        ("rolling", "5-hour", WindowKind::FiveHour),
        ("weekly", "Weekly", WindowKind::Weekly),
        ("monthly", "Monthly", WindowKind::Monthly),
    ] {
        let Some(entry) = usage.get(key).and_then(Value::as_object) else {
            continue;
        };
        let Some(percent) = entry.get("percent").and_then(Value::as_f64) else {
            continue;
        };
        let used_percent = clamp_percent(percent);
        let status_text = entry.get("status").and_then(Value::as_str).or(top_status);
        let status = if matches!(status_text, Some("rate-limited") | Some("rate_limited"))
            || used_percent >= 100.0
        {
            WindowStatus::LimitReached
        } else {
            WindowStatus::Ok
        };
        windows.push(UsageWindow {
            id: key.to_string(),
            label: label.to_string(),
            kind: kind as i32,
            used_percent,
            resets_at_ms: parse_reset_ms(entry),
            status: status as i32,
        });
    }

    if windows.is_empty() {
        return Err(UsageFetchError::Transient(
            "OpenCode Go usage response did not contain usage windows.".into(),
        ));
    }

    Ok(ProviderReading {
        plan,
        groups: vec![UsageGroup {
            id: "opencode".into(),
            label: "OpenCode Go".into(),
            windows,
        }],
    })
}

fn parse_reset_ms(object: &serde_json::Map<String, Value>) -> u64 {
    for key in [
        "resets_at",
        "resetsAt",
        "reset_time",
        "resetTime",
        "reset_at",
        "resetAt",
    ] {
        let Some(value) = object.get(key) else {
            continue;
        };
        if let Some(text) = value.as_str() {
            let parsed = parse_rfc3339_ms(text);
            if parsed != 0 {
                return parsed;
            }
        } else if let Some(number) = value.as_f64()
            && number > 0.0
        {
            let millis = if number >= 1e12 {
                number
            } else {
                number * 1000.0
            };
            return millis.min(u64::MAX as f64) as u64;
        }
    }
    for key in ["resets_at_ms", "resetsAtMs", "reset_time_ms", "resetTimeMs"] {
        if let Some(number) = object.get(key).and_then(Value::as_f64)
            && number > 0.0
        {
            return number.min(u64::MAX as f64) as u64;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn database_path_rules_are_shared_and_blank_values_count_as_unset() {
        use std::ffi::OsStr;
        use std::path::Path;
        let home = Path::new("/made/up/home");
        assert_eq!(
            super::database_path(
                Some(OsStr::new("/made/o.db")),
                Some(OsStr::new("/x")),
                Some(home)
            ),
            Some(Path::new("/made/o.db").to_path_buf())
        );
        assert_eq!(
            super::database_path(Some(OsStr::new("  ")), Some(OsStr::new("/x")), Some(home)),
            Some(Path::new("/x/opencode/opencode.db").to_path_buf())
        );
        assert_eq!(
            super::database_path(None, Some(OsStr::new("")), Some(home)),
            Some(Path::new("/made/up/home/.local/share/opencode/opencode.db").to_path_buf())
        );
        assert_eq!(super::database_path(None, None, None), None);
    }

    use super::*;

    const STORE_KEY: &str = "store-key-SENTINEL-3f9a";
    const ENV_KEY: &str = "env-key-SENTINEL-7c21";

    fn create_db(path: &Path, rows: &[(&str, i64, bool, &str)]) {
        let connection = Connection::open(path).expect("open fixture db");
        connection
            .execute_batch(
                "CREATE TABLE credential (
                    id TEXT,
                    integration_id TEXT,
                    label TEXT,
                    value TEXT,
                    connector_id TEXT,
                    method_id TEXT,
                    active INTEGER,
                    time_created INTEGER,
                    time_updated INTEGER
                );",
            )
            .expect("create credential table");
        for (integration_id, updated, active, value) in rows {
            connection
                .execute(
                    "INSERT INTO credential (id, integration_id, label, value, connector_id, method_id, active, time_created, time_updated)
                     VALUES ('id', ?1, 'label', ?2, NULL, 'api', ?3, 1, ?4)",
                    rusqlite::params![integration_id, value, *active as i64, updated],
                )
                .expect("insert credential row");
        }
    }

    fn auto_source(api_key_env: &str, credentials_db: Option<PathBuf>) -> KeySource {
        KeySource::Auto {
            api_key_env: api_key_env.into(),
            credentials_db,
        }
    }

    #[test]
    fn auth_messages_reference_configured_env_or_use_generic_fixed_wording() {
        let env = KeySource::Env("CUSTOM_OPENCODE_KEY".into());
        assert_eq!(
            env.missing_message(),
            "OpenCode Go API key is not set. Set CUSTOM_OPENCODE_KEY on the host."
        );
        assert_eq!(
            env.rejected_message(KeyOrigin::Env),
            "OpenCode Go key was rejected. Update CUSTOM_OPENCODE_KEY on the host."
        );

        let auto = auto_source("CUSTOM_OPENCODE_KEY", None);
        assert_eq!(
            auto.missing_message(),
            "OpenCode Go API key is unavailable. Set CUSTOM_OPENCODE_KEY on the host or sign in to OpenCode Go."
        );
        assert_eq!(
            auto.rejected_message(KeyOrigin::Env),
            "OpenCode Go key was rejected. Update CUSTOM_OPENCODE_KEY on the host."
        );
        assert_eq!(
            auto.rejected_message(KeyOrigin::Store),
            "OpenCode Go key was rejected. Sign in to OpenCode Go again or update CUSTOM_OPENCODE_KEY on the host."
        );

        let fixed = KeySource::Fixed("dummy-key".into());
        assert_eq!(
            fixed.missing_message(),
            "OpenCode Go API key is not set. Set the configured OpenCode Go API key on the host."
        );
        assert_eq!(
            fixed.rejected_message(KeyOrigin::Fixed),
            "Configured OpenCode Go API key was rejected."
        );
        assert!(
            !fixed
                .rejected_message(KeyOrigin::Fixed)
                .contains("dummy-key")
        );
    }

    #[test]
    fn auto_resolves_store_key_when_env_missing_or_blank() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = dir.path().join("opencode.db");
        let value = format!(r#"{{"type":"api","key":"{STORE_KEY}"}}"#);
        create_db(&db, &[("opencode-go", 10, true, &value)]);

        let source = auto_source("CUSTOM_OPENCODE_KEY", None);
        for env_value in [None, Some(""), Some("   ")] {
            let resolved = source
                .resolve_key_with_env(env_value, Some(&db))
                .expect("store key resolves");
            assert_eq!(resolved.key, STORE_KEY);
            assert_eq!(resolved.origin, KeyOrigin::Store);
        }

        // Configured path wins over the default discovery path.
        let override_source = auto_source("CUSTOM_OPENCODE_KEY", Some(db.clone()));
        let resolved = override_source
            .resolve_key_with_env(None, Some(Path::new("/nonexistent/default.db")))
            .expect("configured db resolves");
        assert_eq!(resolved.key, STORE_KEY);
        assert_eq!(resolved.origin, KeyOrigin::Store);
    }

    #[test]
    fn env_key_takes_precedence_over_store_key() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = dir.path().join("opencode.db");
        let value = format!(r#"{{"type":"api","key":"{STORE_KEY}"}}"#);
        create_db(&db, &[("opencode-go", 10, true, &value)]);

        let source = auto_source("CUSTOM_OPENCODE_KEY", Some(db.clone()));
        let resolved = source
            .resolve_key_with_env(Some(&format!("  {ENV_KEY}  ")), Some(&db))
            .expect("env key resolves");
        assert_eq!(resolved.key, ENV_KEY);
        assert_eq!(resolved.origin, KeyOrigin::Env);
    }

    #[test]
    fn inactive_and_other_provider_rows_are_ignored() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = dir.path().join("opencode.db");
        let go_value = format!(r#"{{"type":"api","key":"{STORE_KEY}"}}"#);
        create_db(
            &db,
            &[
                ("opencode-go", 99, false, &go_value),
                (
                    "opencode",
                    100,
                    true,
                    r#"{"type":"api","key":"other-SENTINEL"}"#,
                ),
            ],
        );

        let source = auto_source("CUSTOM_OPENCODE_KEY", Some(db.clone()));
        let error = source
            .resolve_key_with_env(None, Some(&db))
            .err()
            .expect("no active opencode-go row");
        match error {
            UsageFetchError::AuthRequired(message) => {
                assert_eq!(
                    message,
                    "OpenCode Go API key is unavailable. Set CUSTOM_OPENCODE_KEY on the host or sign in to OpenCode Go."
                );
                assert!(!message.contains("SENTINEL"));
            }
            other => panic!("expected AuthRequired, got {other:?}"),
        }
    }

    #[test]
    fn latest_updated_active_row_wins() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = dir.path().join("opencode.db");
        let older = r#"{"type":"api","key":"older-key-SENTINEL"}"#.to_string();
        let newer = format!(r#"{{"type":"api","key":"{STORE_KEY}"}}"#);
        create_db(
            &db,
            &[
                ("opencode-go", 50, true, &older),
                ("opencode-go", 75, true, &newer),
                ("opencode-go", 60, true, &older),
            ],
        );

        let source = auto_source("CUSTOM_OPENCODE_KEY", Some(db.clone()));
        let resolved = source
            .resolve_key_with_env(None, Some(&db))
            .expect("latest row resolves");
        assert_eq!(resolved.key, STORE_KEY);
        assert_eq!(resolved.origin, KeyOrigin::Store);
    }

    #[test]
    fn invalid_or_missing_db_yields_unavailable_auth_required_without_leaking() {
        let dir = tempfile::tempdir().expect("temp dir");
        let source = auto_source("CUSTOM_OPENCODE_KEY", None);
        let expected = "OpenCode Go API key is unavailable. Set CUSTOM_OPENCODE_KEY on the host or sign in to OpenCode Go.";

        let missing = dir.path().join("missing.db");
        assert!(source.resolve_key_with_env(None, Some(&missing)).is_err());

        let corrupt = dir.path().join("corrupt.db");
        std::fs::write(&corrupt, b"not a sqlite database SENTINEL").expect("write corrupt db");
        let error = source
            .resolve_key_with_env(None, Some(&corrupt))
            .err()
            .expect("corrupt db has no key");
        assert_eq!(error, UsageFetchError::AuthRequired(expected.into()));

        let no_table = dir.path().join("no-table.db");
        Connection::open(&no_table)
            .expect("open db")
            .execute_batch("CREATE TABLE other (id TEXT);")
            .expect("create unrelated table");
        assert!(source.resolve_key_with_env(None, Some(&no_table)).is_err());

        for value in [
            "not-json-SENTINEL",
            r#"{"type":"api"}"#,
            r#"{"type":"api","key":"   "}"#,
            r#"{"type":"api","key":123}"#,
            r#"["key"]"#,
        ] {
            let db = dir.path().join(format!("bad-{}.db", value.len()));
            create_db(&db, &[("opencode-go", 10, true, value)]);
            let error = source
                .resolve_key_with_env(None, Some(&db))
                .err()
                .expect("invalid stored value has no key");
            match error {
                UsageFetchError::AuthRequired(message) => {
                    assert_eq!(message, expected);
                    assert!(!message.contains("SENTINEL"));
                    assert!(!message.contains("bad-"));
                }
                other => panic!("expected AuthRequired, got {other:?}"),
            }
        }

        let empty_table = dir.path().join("empty.db");
        create_db(&empty_table, &[]);
        assert!(
            source
                .resolve_key_with_env(None, Some(&empty_table))
                .is_err()
        );
    }

    #[test]
    fn resolved_store_and_env_rejection_messages_never_include_keys() {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = dir.path().join("opencode.db");
        let value = format!(r#"{{"type":"api","key":"{STORE_KEY}"}}"#);
        create_db(&db, &[("opencode-go", 28, true, &value)]);

        let source = auto_source("CUSTOM_OPENCODE_KEY", Some(db.clone()));
        let store = source
            .resolve_key_with_env(None, Some(&db))
            .expect("store key");
        assert_eq!(store.origin, KeyOrigin::Store);
        let store_rejected = source.rejected_message(store.origin);
        assert_eq!(
            store_rejected,
            "OpenCode Go key was rejected. Sign in to OpenCode Go again or update CUSTOM_OPENCODE_KEY on the host."
        );
        assert!(!store_rejected.contains(STORE_KEY));
        assert!(!store_rejected.contains("opencode.db"));

        let env = source
            .resolve_key_with_env(Some(ENV_KEY), Some(&db))
            .expect("env key");
        assert_eq!(env.origin, KeyOrigin::Env);
        let env_rejected = source.rejected_message(env.origin);
        assert_eq!(
            env_rejected,
            "OpenCode Go key was rejected. Update CUSTOM_OPENCODE_KEY on the host."
        );
        assert!(!env_rejected.contains(ENV_KEY));
    }
}
