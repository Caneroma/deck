use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use deck_protocol::{UsageGroup, UsageWindow, WindowKind, WindowStatus};
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::Value;

use super::{
    ClaudeConfig, ProviderReading, UsageAdapter, UsageFetchError, clamp_percent, http_client,
    parse_retry_after, parse_rfc3339_ms,
};

pub(crate) const DEFAULT_API_URL: &str = "https://api.anthropic.com/api/oauth/usage";

pub struct ClaudeAdapter {
    credentials_path: PathBuf,
    api_url: String,
    poll_interval: Duration,
    client: reqwest::Client,
}

/// The id this provider gives itself: the AI limits button names it.
pub const PROVIDER_ID: &str = "claude";

impl ClaudeAdapter {
    pub fn new(credentials_path: PathBuf, api_url: String, poll_interval: Duration) -> Self {
        Self {
            credentials_path,
            api_url,
            poll_interval,
            client: http_client(),
        }
    }

    pub fn from_config(config: &ClaudeConfig) -> Self {
        let credentials_path = config
            .credentials_path
            .clone()
            .unwrap_or_else(default_credentials_path);
        let api_url = config
            .api_url
            .clone()
            .unwrap_or_else(|| DEFAULT_API_URL.to_string());
        Self::new(credentials_path, api_url, config.poll_interval())
    }
}

fn default_credentials_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        let dir = PathBuf::from(dir);
        if !dir.as_os_str().is_empty() {
            return dir.join(".credentials.json");
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        if !home.as_os_str().is_empty() {
            return home.join(".claude").join(".credentials.json");
        }
    }
    PathBuf::from(".claude").join(".credentials.json")
}

#[derive(Deserialize)]
struct CredentialsFile {
    #[serde(rename = "claudeAiOauth")]
    claude_ai_oauth: Option<OAuthBlock>,
}

#[derive(Deserialize)]
struct OAuthBlock {
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
    #[serde(rename = "subscriptionType")]
    subscription_type: Option<String>,
}

#[async_trait]
impl UsageAdapter for ClaudeAdapter {
    fn provider_id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        "Claude"
    }

    fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    async fn fetch(&self) -> Result<ProviderReading, UsageFetchError> {
        let raw = match tokio::fs::read_to_string(&self.credentials_path).await {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(UsageFetchError::AuthRequired(
                    "Claude credentials not found. Open Claude Code to sign in.".into(),
                ));
            }
            Err(_) => {
                return Err(UsageFetchError::AuthRequired(
                    "Claude credentials could not be read. Open Claude Code to sign in again."
                        .into(),
                ));
            }
        };
        let credentials: CredentialsFile = serde_json::from_str(&raw).map_err(|_| {
            UsageFetchError::AuthRequired(
                "Claude credentials file is invalid. Open Claude Code to sign in again.".into(),
            )
        })?;
        let oauth = credentials.claude_ai_oauth;
        let token = oauth
            .as_ref()
            .and_then(|block| block.access_token.as_deref())
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                UsageFetchError::AuthRequired(
                    "Claude credentials are missing an access token. Open Claude Code to sign in."
                        .into(),
                )
            })?
            .to_string();
        let subscription_type = oauth
            .and_then(|block| block.subscription_type)
            .filter(|plan| !plan.trim().is_empty());

        let response = self
            .client
            .get(&self.api_url)
            .bearer_auth(&token)
            .header("anthropic-beta", "oauth-2025-04-20")
            .header(reqwest::header::USER_AGENT, "deck-host/0.1")
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    UsageFetchError::Transient("Claude usage request timed out.".into())
                } else {
                    UsageFetchError::Transient("Claude usage request failed.".into())
                }
            })?;

        let status = response.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(UsageFetchError::AuthRequired(
                "Claude login expired. Open Claude Code to refresh.".into(),
            ));
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(UsageFetchError::RateLimited {
                message: "Claude usage is rate limited. Try again later.".into(),
                retry_after: parse_retry_after(response.headers()),
            });
        }
        if !status.is_success() {
            return Err(UsageFetchError::Transient(format!(
                "Claude usage request failed with HTTP {}.",
                status.as_u16()
            )));
        }
        let bytes = response.bytes().await.map_err(|_| {
            UsageFetchError::Transient("Claude usage response could not be read.".into())
        })?;
        parse_response(&bytes, subscription_type)
    }
}

fn parse_response(
    bytes: &[u8],
    subscription_type: Option<String>,
) -> Result<ProviderReading, UsageFetchError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| UsageFetchError::Transient("Claude usage response was malformed.".into()))?;
    let object = value
        .as_object()
        .ok_or_else(|| UsageFetchError::Transient("Claude usage response was malformed.".into()))?;

    let plan = object
        .get("plan")
        .and_then(Value::as_str)
        .or_else(|| object.get("subscription_type").and_then(Value::as_str))
        .map(str::trim)
        .filter(|plan| !plan.is_empty())
        .map(str::to_string)
        .or(subscription_type)
        .unwrap_or_default();

    let mut windows = Vec::new();
    if let Some(window) = parse_window(
        "five_hour",
        "5-hour",
        WindowKind::FiveHour,
        object.get("five_hour"),
    ) {
        windows.push(window);
    }
    if let Some(window) = parse_window(
        "seven_day",
        "Weekly",
        WindowKind::Weekly,
        object.get("seven_day"),
    ) {
        windows.push(window);
    }

    let mut extra_keys: Vec<&String> = object
        .keys()
        .filter(|key| key.starts_with("seven_day_"))
        .collect();
    extra_keys.sort();
    for key in extra_keys {
        let Some(suffix) = key.strip_prefix("seven_day_") else {
            continue;
        };
        if suffix.is_empty() {
            continue;
        }
        let Some(entry) = object.get(key) else {
            continue;
        };
        if !entry.is_object() || entry.get("utilization").and_then(Value::as_f64).is_none() {
            continue;
        }
        let label = suffix_label(suffix);
        if let Some(window) = parse_window(key, &label, WindowKind::Weekly, Some(entry)) {
            windows.push(window);
        }
    }

    if windows.is_empty() {
        return Err(UsageFetchError::Transient(
            "Claude usage response did not contain usage windows.".into(),
        ));
    }

    Ok(ProviderReading {
        plan,
        groups: vec![UsageGroup {
            id: "claude".into(),
            label: "Claude".into(),
            windows,
        }],
    })
}

fn parse_window(
    id: &str,
    label: &str,
    kind: WindowKind,
    value: Option<&Value>,
) -> Option<UsageWindow> {
    let object = value?.as_object()?;
    let utilization = object.get("utilization")?.as_f64()?;
    let used_percent = clamp_percent(utilization);
    let resets_at_ms = object
        .get("resets_at")
        .and_then(Value::as_str)
        .map(parse_rfc3339_ms)
        .unwrap_or(0);
    let status = if used_percent >= 100.0 {
        WindowStatus::LimitReached
    } else {
        WindowStatus::Ok
    };
    Some(UsageWindow {
        id: id.to_string(),
        label: label.to_string(),
        kind: kind as i32,
        used_percent,
        resets_at_ms,
        status: status as i32,
    })
}

fn suffix_label(suffix: &str) -> String {
    let parts: Vec<String> = suffix
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect();
    if parts.is_empty() {
        suffix.to_string()
    } else {
        parts.join(" ")
    }
}
