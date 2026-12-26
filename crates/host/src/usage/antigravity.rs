use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use async_trait::async_trait;
use deck_protocol::{UsageGroup, UsageWindow, WindowKind, WindowStatus};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt};

use super::{ProviderReading, UsageAdapter, UsageFetchError, clamp_percent, parse_rfc3339_ms};

const CHILD_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const ERROR_PREFIX_BYTES: usize = 4096;
const VERSION_TIMEOUT: Duration = Duration::from_secs(5);
const VERSION_OUTPUT_BYTES: usize = 256;
const MISSING_BINARY_MESSAGE: &str =
    "Antigravity CLI (agy) not found. Install Antigravity CLI 1.5.22+.";
const UNSUPPORTED_MARKERS: [&str; 5] = [
    "unexpected argument \"usage\"",
    "unrecognized subcommand",
    "unknown command",
    "unknown subcommand",
    "unrecognized command",
];
const SIGN_IN_MARKERS: [&str; 5] = [
    "login",
    "log in",
    "sign in",
    "not authenticated",
    "authenticate",
];
const SIGN_IN_MESSAGE: &str =
    "Sign in to Antigravity (run agy and complete sign-in), then check again.";

pub struct AntigravityAdapter {
    program: String,
    args: Vec<String>,
    poll_interval: Duration,
}

/// The id this provider gives itself: the AI limits button names it.
pub const PROVIDER_ID: &str = "antigravity";

impl AntigravityAdapter {
    pub fn new(command: String, poll_interval: Duration) -> Self {
        Self::with_args(
            command,
            vec!["usage".to_string(), "--json".to_string()],
            poll_interval,
        )
    }

    pub fn with_args(program: String, args: Vec<String>, poll_interval: Duration) -> Self {
        Self {
            program,
            args,
            poll_interval,
        }
    }
}

#[async_trait]
impl UsageAdapter for AntigravityAdapter {
    fn provider_id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        "Antigravity"
    }

    fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    async fn fetch(&self) -> Result<ProviderReading, UsageFetchError> {
        let mut command = tokio::process::Command::new(&self.program);
        command
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                UsageFetchError::Unavailable(MISSING_BINARY_MESSAGE.into())
            } else {
                UsageFetchError::Transient("Antigravity CLI could not be started.".into())
            }
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            UsageFetchError::Transient("Antigravity CLI output was unavailable.".into())
        })?;
        let stderr = child.stderr.take().ok_or_else(|| {
            UsageFetchError::Transient("Antigravity CLI output was unavailable.".into())
        })?;
        // Read stderr on its own task so the child never blocks on a full pipe.
        // Only the first bytes are kept; the rest is discarded.
        let stderr_task = tokio::spawn(read_bounded(stderr, ERROR_PREFIX_BYTES));

        let output = tokio::time::timeout(CHILD_TIMEOUT, async {
            let mut limited = stdout.take((MAX_OUTPUT_BYTES + 1) as u64);
            let mut buffer = Vec::new();
            if limited.read_to_end(&mut buffer).await.is_err() {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(UsageFetchError::Transient(
                    "Antigravity CLI output could not be read.".into(),
                ));
            }
            if buffer.len() > MAX_OUTPUT_BYTES {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(UsageFetchError::Transient(
                    "Antigravity CLI output was too large.".into(),
                ));
            }
            let status = match child.wait().await {
                Ok(status) => status,
                Err(_) => {
                    return Err(UsageFetchError::Transient(
                        "Antigravity CLI failed to run.".into(),
                    ));
                }
            };
            Ok((status, buffer))
        })
        .await;

        let (status, buffer) = match output {
            Ok(result) => result?,
            Err(_) => {
                return Err(UsageFetchError::Transient(
                    "Antigravity CLI timed out.".into(),
                ));
            }
        };
        if status.success() {
            return parse_response(&buffer);
        }
        let stderr_prefix = stderr_task.await.unwrap_or_default();
        Err(self.classify_failure(status, &buffer, &stderr_prefix).await)
    }
}

impl AntigravityAdapter {
    /// Map a non-zero exit to a user-actionable error. Captured output is only
    /// used to classify; it is never copied into the message.
    async fn classify_failure(
        &self,
        status: ExitStatus,
        stdout: &[u8],
        stderr: &[u8],
    ) -> UsageFetchError {
        let stdout_prefix = &stdout[..stdout.len().min(ERROR_PREFIX_BYTES)];
        let mut text = String::from_utf8_lossy(stdout_prefix).to_ascii_lowercase();
        text.push('\n');
        text.push_str(&String::from_utf8_lossy(stderr).to_ascii_lowercase());

        if UNSUPPORTED_MARKERS
            .iter()
            .any(|marker| text.contains(marker))
        {
            return UsageFetchError::Unavailable(match self.probe_version().await {
                Some(version) => format!(
                    "Antigravity CLI {version} cannot report usage. Update it to 1.5.22 or newer."
                ),
                None => {
                    "This Antigravity CLI cannot report usage. Update it to 1.5.22 or newer.".into()
                }
            });
        }
        if SIGN_IN_MARKERS.iter().any(|marker| text.contains(marker)) {
            return UsageFetchError::AuthRequired(SIGN_IN_MESSAGE.into());
        }
        match status.code() {
            Some(code) => UsageFetchError::Transient(format!(
                "Antigravity CLI could not read usage (exit code {code})."
            )),
            None => {
                UsageFetchError::Transient("Antigravity CLI stopped before reporting usage.".into())
            }
        }
    }

    /// Run `<program> --version` and return the first version-like token, if any.
    async fn probe_version(&self) -> Option<String> {
        let mut command = tokio::process::Command::new(&self.program);
        command
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command.spawn().ok()?;
        let stdout = child.stdout.take()?;
        let (status, bytes) = tokio::time::timeout(VERSION_TIMEOUT, async {
            let bytes = read_bounded(stdout, VERSION_OUTPUT_BYTES).await;
            let status = child.wait().await.ok()?;
            Some((status, bytes))
        })
        .await
        .ok()??;
        if !status.success() {
            return None;
        }
        scan_version(&String::from_utf8_lossy(&bytes))
    }
}

/// Read up to `bound` bytes, keep them, and drain the rest until EOF so the
/// writer never blocks on a full pipe.
async fn read_bounded<R: AsyncRead + Unpin>(mut reader: R, bound: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let room = bound.saturating_sub(kept.len());
                kept.extend_from_slice(&chunk[..read.min(room)]);
            }
        }
    }
    kept
}

/// First `digits.digits.digits` run in `text`, e.g. `1.5.22` from `agy 1.5.22-beta`.
fn scan_version(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    for start in 0..bytes.len() {
        let at_run_start = start == 0 || !bytes[start - 1].is_ascii_digit();
        if at_run_start
            && bytes[start].is_ascii_digit()
            && let Some(end) = version_end(bytes, start)
        {
            return Some(text[start..end].to_string());
        }
    }
    None
}

fn version_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut pos = start;
    for part in 0..3 {
        let digits_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == digits_start {
            return None;
        }
        if part < 2 {
            if bytes.get(pos) != Some(&b'.') {
                return None;
            }
            pos += 1;
        }
    }
    Some(pos)
}

fn parse_response(bytes: &[u8]) -> Result<ProviderReading, UsageFetchError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| UsageFetchError::Transient("Antigravity CLI returned invalid JSON.".into()))?;
    let object = value.as_object().ok_or_else(|| {
        UsageFetchError::Transient("Antigravity CLI returned invalid JSON.".into())
    })?;
    if object.get("status").and_then(Value::as_str) != Some("SUCCESS") {
        return Err(UsageFetchError::Transient(
            "Antigravity CLI reported an unsuccessful usage query.".into(),
        ));
    }
    let command = object
        .get("command")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            UsageFetchError::Transient("Antigravity CLI response was malformed.".into())
        })?;
    if command.get("name").and_then(Value::as_str) != Some("usage") {
        return Err(UsageFetchError::Transient(
            "Antigravity CLI response was not a usage payload.".into(),
        ));
    }
    let data = command
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            UsageFetchError::Transient("Antigravity CLI response was malformed.".into())
        })?;
    let plan = data
        .get("plan")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|plan| !plan.is_empty())
        .unwrap_or("")
        .to_string();
    let groups = data
        .get("groups")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            UsageFetchError::Transient("Antigravity CLI returned no usage groups.".into())
        })?;

    let mut usage_groups = Vec::new();
    for (group_index, group_value) in groups.iter().enumerate() {
        let Some(group) = group_value.as_object() else {
            continue;
        };
        let Some(buckets) = group.get("buckets").and_then(Value::as_array) else {
            continue;
        };
        let name = group
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let raw_id = group
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string);
        let id = raw_id
            .clone()
            .or_else(|| name.as_deref().map(slugify))
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| format!("group-{group_index}"));
        let label = name
            .or(raw_id)
            .unwrap_or_else(|| format!("Group {}", group_index + 1));

        let mut windows = Vec::new();
        for (bucket_index, bucket_value) in buckets.iter().enumerate() {
            let Some(bucket) = bucket_value.as_object() else {
                continue;
            };
            if bucket.get("disabled").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(remaining) = bucket.get("remaining_fraction").and_then(Value::as_f64) else {
                continue;
            };
            if remaining.is_nan() {
                continue;
            }
            let remaining = remaining.clamp(0.0, 1.0);
            let used_percent = clamp_percent((1.0 - remaining) * 100.0);
            let window_text = bucket.get("window").and_then(Value::as_str).unwrap_or("");
            let (kind, label) = match window_text {
                "5h" => (WindowKind::FiveHour, "5-hour"),
                "weekly" => (WindowKind::Weekly, "Weekly"),
                other => (WindowKind::Other, other),
            };
            let window_id = bucket
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if window_text.is_empty() {
                        format!("window-{bucket_index}")
                    } else {
                        window_text.to_string()
                    }
                });
            let status = if remaining <= 0.0 {
                WindowStatus::LimitReached
            } else {
                WindowStatus::Ok
            };
            let resets_at_ms = bucket
                .get("reset_time")
                .and_then(Value::as_str)
                .map(parse_rfc3339_ms)
                .unwrap_or(0);
            windows.push(UsageWindow {
                id: window_id,
                label: label.to_string(),
                kind: kind as i32,
                used_percent,
                resets_at_ms,
                status: status as i32,
            });
        }
        if !windows.is_empty() {
            usage_groups.push(UsageGroup { id, label, windows });
        }
    }

    if usage_groups.is_empty() {
        return Err(UsageFetchError::Transient(
            "Antigravity CLI returned no usage windows.".into(),
        ));
    }
    Ok(ProviderReading {
        plan,
        groups: usage_groups,
    })
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut previous_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            previous_dash = false;
        } else if !out.is_empty() && !previous_dash {
            out.push('-');
            previous_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}
