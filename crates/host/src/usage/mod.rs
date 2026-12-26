//! Usage adapters, scheduler, cache, and watch stream.

pub mod antigravity;
pub mod claude;
pub mod mock;
pub mod opencode;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use deck_protocol::{ProviderUsage, UsageGroup, UsageSnapshot, UsageState};
use prost::Message;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::watchers::{WatcherCount, new_watcher_count};

pub use crate::watchers::WatcherGuard;
pub use antigravity::AntigravityAdapter;
pub use claude::ClaudeAdapter;
pub use mock::MockUsageAdapter;
pub use opencode::OpenCodeAdapter;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Default poll intervals, in seconds.
pub const DEFAULT_CLAUDE_POLL_SECS: u64 = 300;
pub const DEFAULT_OPENCODE_POLL_SECS: u64 = 120;
pub const DEFAULT_ANTIGRAVITY_POLL_SECS: u64 = 180;
/// Lowest poll intervals a config file can request; smaller values are raised to these.
pub const CLAUDE_MIN_POLL_SECS: u64 = 120;
pub const OPENCODE_MIN_POLL_SECS: u64 = 30;
pub const ANTIGRAVITY_MIN_POLL_SECS: u64 = 60;
/// Defaults and minimums for the `[usage]` timing settings, in seconds.
pub const DEFAULT_MANUAL_COOLDOWN_SECS: u64 = 60;
pub const MANUAL_COOLDOWN_MIN_SECS: u64 = 30;
pub const DEFAULT_IDLE_RETRY_SECS: u64 = 600;
pub const IDLE_RETRY_MIN_SECS: u64 = 120;
pub const DEFAULT_MAX_BACKOFF_SECS: u64 = 1800;
pub const MAX_BACKOFF_MIN_SECS: u64 = 300;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeConfig {
    pub enabled: bool,
    pub poll_secs: u64,
    pub credentials_path: Option<PathBuf>,
    pub api_url: Option<String>,
}

impl Default for ClaudeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            poll_secs: DEFAULT_CLAUDE_POLL_SECS,
            credentials_path: None,
            api_url: None,
        }
    }
}

impl ClaudeConfig {
    /// Configured poll interval, raised to the Claude minimum.
    pub fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.poll_secs.max(CLAUDE_MIN_POLL_SECS))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenCodeConfig {
    pub enabled: bool,
    pub poll_secs: u64,
    pub api_key_env: String,
    pub credentials_db: Option<PathBuf>,
    pub usage_url: Option<String>,
}

impl Default for OpenCodeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            poll_secs: DEFAULT_OPENCODE_POLL_SECS,
            api_key_env: "OPENCODE_API_KEY".into(),
            credentials_db: None,
            usage_url: None,
        }
    }
}

impl OpenCodeConfig {
    /// Configured poll interval, raised to the OpenCode Go minimum.
    pub fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.poll_secs.max(OPENCODE_MIN_POLL_SECS))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AntigravityConfig {
    pub enabled: bool,
    pub poll_secs: u64,
    pub command: String,
}

impl Default for AntigravityConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            poll_secs: DEFAULT_ANTIGRAVITY_POLL_SECS,
            command: "agy".into(),
        }
    }
}

impl AntigravityConfig {
    /// Configured poll interval, raised to the Antigravity minimum.
    pub fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.poll_secs.max(ANTIGRAVITY_MIN_POLL_SECS))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageConfig {
    pub claude: ClaudeConfig,
    pub opencode: OpenCodeConfig,
    pub antigravity: AntigravityConfig,
    /// Seconds between two manual refreshes of one provider. Raised to 30 at least.
    pub manual_cooldown_secs: u64,
    /// Seconds before a provider that is not signed in or not installed is retried. Raised to 120 at least.
    pub idle_retry_secs: u64,
    /// Upper bound for rate-limit and error backoff, in seconds. Raised to 300 at least.
    pub max_backoff_secs: u64,
}

impl Default for UsageConfig {
    fn default() -> Self {
        Self {
            claude: ClaudeConfig::default(),
            opencode: OpenCodeConfig::default(),
            antigravity: AntigravityConfig::default(),
            manual_cooldown_secs: DEFAULT_MANUAL_COOLDOWN_SECS,
            idle_retry_secs: DEFAULT_IDLE_RETRY_SECS,
            max_backoff_secs: DEFAULT_MAX_BACKOFF_SECS,
        }
    }
}

impl UsageConfig {
    pub fn build_adapters(&self) -> Vec<Box<dyn UsageAdapter>> {
        let mut adapters: Vec<Box<dyn UsageAdapter>> = Vec::new();
        if self.claude.enabled {
            adapters.push(Box::new(ClaudeAdapter::from_config(&self.claude)));
        }
        if self.opencode.enabled {
            let usage_url = self
                .opencode
                .usage_url
                .clone()
                .unwrap_or_else(|| opencode::DEFAULT_USAGE_URL.to_string());
            adapters.push(Box::new(OpenCodeAdapter::from_config(
                self.opencode.api_key_env.clone(),
                self.opencode.credentials_db.clone(),
                usage_url,
                self.opencode.poll_interval(),
            )));
        }
        if self.antigravity.enabled {
            adapters.push(Box::new(AntigravityAdapter::new(
                self.antigravity.command.clone(),
                self.antigravity.poll_interval(),
            )));
        }
        adapters
    }

    /// Scheduler settings with every timing value clamped to its minimum.
    pub fn settings(&self) -> UsageSettings {
        UsageSettings {
            manual_cooldown: Duration::from_secs(
                self.manual_cooldown_secs.max(MANUAL_COOLDOWN_MIN_SECS),
            ),
            idle_retry: Duration::from_secs(self.idle_retry_secs.max(IDLE_RETRY_MIN_SECS)),
            max_backoff: Duration::from_secs(self.max_backoff_secs.max(MAX_BACKOFF_MIN_SECS)),
            jitter: random_unit,
        }
    }

    pub fn dev_adapters() -> Vec<Box<dyn UsageAdapter>> {
        mock::dev_adapters()
    }
}

/// The providers whose AI limits are read, by the id each one gives itself
/// (`UsageAdapter::provider_id`). A button of the AI limits tile names one of them.
pub const PROVIDER_IDS: [&str; 3] = [
    claude::PROVIDER_ID,
    opencode::PROVIDER_ID,
    antigravity::PROVIDER_ID,
];

#[async_trait]
pub trait UsageAdapter: Send + Sync {
    fn provider_id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn poll_interval(&self) -> Duration;
    async fn fetch(&self) -> Result<ProviderReading, UsageFetchError>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderReading {
    pub plan: String,
    pub groups: Vec<UsageGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UsageFetchError {
    #[error("{0}")]
    AuthRequired(String),

    #[error("{0}")]
    Unavailable(String),

    #[error("{message}")]
    RateLimited {
        message: String,
        retry_after: Option<Duration>,
    },

    #[error("{0}")]
    Transient(String),
}

impl UsageFetchError {
    pub fn message(&self) -> &str {
        match self {
            Self::AuthRequired(message)
            | Self::Unavailable(message)
            | Self::RateLimited { message, .. }
            | Self::Transient(message) => message,
        }
    }
}

/// Scheduler timing. `jitter` returns a value in 0.0..=1.0 and is injectable so tests stay deterministic.
#[derive(Debug, Clone)]
pub struct UsageSettings {
    pub manual_cooldown: Duration,
    pub idle_retry: Duration,
    pub max_backoff: Duration,
    pub jitter: fn() -> f64,
}

impl Default for UsageSettings {
    fn default() -> Self {
        Self {
            manual_cooldown: Duration::from_secs(DEFAULT_MANUAL_COOLDOWN_SECS),
            idle_retry: Duration::from_secs(DEFAULT_IDLE_RETRY_SECS),
            max_backoff: Duration::from_secs(DEFAULT_MAX_BACKOFF_SECS),
            jitter: random_unit,
        }
    }
}

fn random_unit() -> f64 {
    rand::random::<f64>()
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UsageError {
    #[error("provider not found: {0}")]
    ProviderNotFound(String),

    #[error("rate limited; retry after {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },

    #[error("fetch failed: {0}")]
    FetchFailed(String),

    #[error("internal error: {0}")]
    Internal(String),
}

struct Shared {
    tx: watch::Sender<UsageSnapshot>,
    /// Number of connections currently watching the usage stream.
    watchers: WatcherCount,
    core: tokio::sync::Mutex<CoreState>,
    cache_path: Option<PathBuf>,
    settings: UsageSettings,
}

struct CoreState {
    providers: Vec<ProviderUsage>,
    last_fetched_at_ms: u64,
}

struct ProviderHandle {
    id: &'static str,
    cmd_tx: mpsc::Sender<Command>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefreshScope {
    /// One named provider: a backoff answers with the remaining time.
    Single,
    /// Every provider: backoff and not-available providers are skipped.
    All,
}

struct Command {
    scope: RefreshScope,
    reply: oneshot::Sender<ManualReply>,
}

enum ManualReply {
    Fetched(Result<(), UsageFetchError>),
    Cooldown { retry_after_secs: u64 },
    Backoff { retry_after_secs: u64 },
    Skipped,
}

/// Consecutive error counters that drive backoff. Reset on success.
#[derive(Debug, Default)]
struct Penalty {
    failures: u32,
    rate_limits: u32,
}

struct ServiceInner {
    shared: Arc<Shared>,
    handles: Vec<ProviderHandle>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

impl Drop for ServiceInner {
    fn drop(&mut self) {
        if let Ok(tasks) = self.tasks.lock() {
            for task in tasks.iter() {
                task.abort();
            }
        }
    }
}

#[derive(Clone)]
pub struct UsageService {
    inner: Arc<ServiceInner>,
}

impl UsageService {
    pub async fn start(
        adapters: Vec<Box<dyn UsageAdapter>>,
        cache_path: Option<PathBuf>,
        settings: UsageSettings,
    ) -> Self {
        let now = now_ms();
        let cached = cache_path.as_deref().and_then(load_cache);
        let providers: Vec<ProviderUsage> = adapters
            .iter()
            .map(|adapter| {
                let id = adapter.provider_id();
                let entry = cached
                    .as_ref()
                    .and_then(|snapshot| snapshot.providers.iter().find(|p| p.id == id));
                initial_provider(adapter.as_ref(), entry, now)
            })
            .collect();

        let snapshot = UsageSnapshot {
            fetched_at_ms: now,
            providers: providers.clone(),
        };
        let (tx, _initial_rx) = watch::channel(snapshot);
        let watchers = new_watcher_count();
        let shared = Arc::new(Shared {
            tx,
            watchers,
            core: tokio::sync::Mutex::new(CoreState {
                providers,
                last_fetched_at_ms: now,
            }),
            cache_path,
            settings,
        });

        let mut handles = Vec::with_capacity(adapters.len());
        let mut tasks = Vec::with_capacity(adapters.len());
        for (index, adapter) in adapters.into_iter().enumerate() {
            let (cmd_tx, cmd_rx) = mpsc::channel(8);
            handles.push(ProviderHandle {
                id: adapter.provider_id(),
                cmd_tx,
            });
            let task_shared = shared.clone();
            tasks.push(tokio::spawn(run_provider(
                task_shared,
                index,
                adapter,
                cmd_rx,
            )));
        }

        Self {
            inner: Arc::new(ServiceInner {
                shared,
                handles,
                tasks: Mutex::new(tasks),
            }),
        }
    }

    pub fn snapshot(&self) -> UsageSnapshot {
        self.inner.shared.tx.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<UsageSnapshot> {
        self.inner.shared.tx.subscribe()
    }

    /// Mark one connection as watching the usage stream. Scheduled polls run only
    /// while at least one guard is alive.
    pub fn watcher_guard(&self) -> WatcherGuard {
        WatcherGuard::acquire(&self.inner.shared.watchers)
    }

    /// Number of live watcher guards.
    pub fn watcher_count(&self) -> usize {
        *self.inner.shared.watchers.borrow()
    }

    pub async fn refresh(&self, provider_id: Option<&str>) -> Result<(), UsageError> {
        match provider_id {
            Some(id) => {
                let handle = self
                    .inner
                    .handles
                    .iter()
                    .find(|handle| handle.id == id)
                    .ok_or_else(|| UsageError::ProviderNotFound(id.to_string()))?;
                let receiver = send_command(handle, RefreshScope::Single).await?;
                match receive_reply(receiver).await? {
                    ManualReply::Fetched(Ok(())) | ManualReply::Skipped => Ok(()),
                    ManualReply::Fetched(Err(error)) => {
                        Err(UsageError::FetchFailed(error.message().to_string()))
                    }
                    ManualReply::Cooldown { retry_after_secs }
                    | ManualReply::Backoff { retry_after_secs } => {
                        Err(UsageError::RateLimited { retry_after_secs })
                    }
                }
            }
            None => {
                let mut receivers = Vec::with_capacity(self.inner.handles.len());
                for handle in &self.inner.handles {
                    receivers.push(send_command(handle, RefreshScope::All).await?);
                }
                let mut cooling_down = 0usize;
                let mut longest_wait = 0u64;
                for receiver in receivers {
                    if let ManualReply::Cooldown { retry_after_secs } =
                        receive_reply(receiver).await?
                    {
                        cooling_down += 1;
                        longest_wait = longest_wait.max(retry_after_secs);
                    }
                }
                if !self.inner.handles.is_empty() && cooling_down == self.inner.handles.len() {
                    Err(UsageError::RateLimited {
                        retry_after_secs: longest_wait,
                    })
                } else {
                    Ok(())
                }
            }
        }
    }
}

async fn send_command(
    handle: &ProviderHandle,
    scope: RefreshScope,
) -> Result<oneshot::Receiver<ManualReply>, UsageError> {
    let (reply_tx, reply_rx) = oneshot::channel();
    handle
        .cmd_tx
        .send(Command {
            scope,
            reply: reply_tx,
        })
        .await
        .map_err(|_| UsageError::Internal("usage provider task stopped".to_string()))?;
    Ok(reply_rx)
}

async fn receive_reply(
    receiver: oneshot::Receiver<ManualReply>,
) -> Result<ManualReply, UsageError> {
    receiver
        .await
        .map_err(|_| UsageError::Internal("usage provider task stopped".to_string()))
}

/// Build the published state for one provider from the cache at startup.
///
/// The cached `next_refresh_at_ms` is honoured: a failure keeps its penalty
/// window, and a successful reading younger than the poll interval stays fresh.
fn initial_provider(
    adapter: &dyn UsageAdapter,
    cached: Option<&ProviderUsage>,
    now: u64,
) -> ProviderUsage {
    let id = adapter.provider_id();
    let display_name = adapter.display_name().to_string();
    let Some(entry) = cached else {
        return waiting_for_first_refresh(id, display_name, now);
    };
    // A failure without windows may come from an older build, so it is asked again at once.
    let failed = entry.state == UsageState::Error as i32
        || entry.state == UsageState::Unavailable as i32
        || entry.state == UsageState::AuthRequired as i32;
    if failed && !has_windows(entry) {
        return waiting_for_first_refresh(id, display_name, now);
    }
    if entry.state == UsageState::Ok as i32 {
        let fresh_until = if entry.updated_at_ms > 0 {
            entry
                .updated_at_ms
                .saturating_add(duration_ms(adapter.poll_interval()))
        } else {
            0
        };
        let next = entry.next_refresh_at_ms.max(fresh_until);
        let (state, message, next_refresh_at_ms) = if next > now {
            (UsageState::Ok, String::new(), next)
        } else {
            (UsageState::Stale, "Cached data; refreshing".into(), now)
        };
        return ProviderUsage {
            id: id.to_string(),
            display_name,
            state: state as i32,
            message,
            groups: entry.groups.clone(),
            updated_at_ms: entry.updated_at_ms,
            next_refresh_at_ms,
            plan: entry.plan.clone(),
        };
    }
    let state = if entry.state == UsageState::Unspecified as i32 {
        UsageState::Stale as i32
    } else {
        entry.state
    };
    ProviderUsage {
        id: id.to_string(),
        display_name,
        state,
        message: entry.message.clone(),
        groups: entry.groups.clone(),
        updated_at_ms: entry.updated_at_ms,
        next_refresh_at_ms: entry.next_refresh_at_ms,
        plan: entry.plan.clone(),
    }
}

fn waiting_for_first_refresh(id: &str, display_name: String, now: u64) -> ProviderUsage {
    ProviderUsage {
        id: id.to_string(),
        display_name,
        state: UsageState::Stale as i32,
        message: "Waiting for first refresh".into(),
        groups: Vec::new(),
        updated_at_ms: 0,
        next_refresh_at_ms: now,
        plan: String::new(),
    }
}

async fn run_provider(
    shared: Arc<Shared>,
    index: usize,
    adapter: Box<dyn UsageAdapter>,
    mut cmd_rx: mpsc::Receiver<Command>,
) {
    let mut watchers = shared.watchers.subscribe();
    let mut penalty = Penalty::default();
    let mut last_manual: Option<Instant> = None;

    loop {
        // Demand gate: without a watcher only manual refreshes are served.
        if *watchers.borrow() == 0 {
            tokio::select! {
                maybe_command = cmd_rx.recv() => {
                    let Some(command) = maybe_command else {
                        break;
                    };
                    serve_manual(&shared, index, adapter.as_ref(), &mut penalty, &mut last_manual, command).await;
                }
                changed = watchers.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
            }
            continue;
        }

        let due_ms = provider_usage(&shared, index).await.next_refresh_at_ms;
        let wait = Duration::from_millis(due_ms.saturating_sub(now_ms()));
        tokio::select! {
            maybe_command = cmd_rx.recv() => {
                let Some(command) = maybe_command else {
                    break;
                };
                serve_manual(&shared, index, adapter.as_ref(), &mut penalty, &mut last_manual, command).await;
            }
            _ = tokio::time::sleep(wait) => {
                let _ = fetch_and_apply(&shared, index, adapter.as_ref(), &mut penalty).await;
            }
            changed = watchers.changed() => {
                if changed.is_err() {
                    break;
                }
            }
        }
    }
}

async fn serve_manual(
    shared: &Shared,
    index: usize,
    adapter: &dyn UsageAdapter,
    penalty: &mut Penalty,
    last_manual: &mut Option<Instant>,
    command: Command,
) {
    let reply = manual_refresh(shared, index, adapter, penalty, last_manual, command.scope).await;
    let _ = command.reply.send(reply);
}

async fn manual_refresh(
    shared: &Shared,
    index: usize,
    adapter: &dyn UsageAdapter,
    penalty: &mut Penalty,
    last_manual: &mut Option<Instant>,
    scope: RefreshScope,
) -> ManualReply {
    let cooldown = shared.settings.manual_cooldown;
    if let Some(last) = *last_manual {
        let elapsed = last.elapsed();
        if elapsed < cooldown {
            return ManualReply::Cooldown {
                retry_after_secs: ceil_secs(cooldown - elapsed),
            };
        }
    }

    let usage = provider_usage(shared, index).await;
    let now = now_ms();
    let idle = is_idle(&usage);
    let backing_off =
        usage.state != UsageState::Ok as i32 && usage.next_refresh_at_ms > now && !idle;
    match scope {
        RefreshScope::Single if backing_off => {
            return ManualReply::Backoff {
                retry_after_secs: ceil_secs(Duration::from_millis(usage.next_refresh_at_ms - now)),
            };
        }
        RefreshScope::All if backing_off || idle => return ManualReply::Skipped,
        _ => {}
    }

    *last_manual = Some(Instant::now());
    ManualReply::Fetched(fetch_and_apply(shared, index, adapter, penalty).await)
}

async fn fetch_and_apply(
    shared: &Shared,
    index: usize,
    adapter: &dyn UsageAdapter,
    penalty: &mut Penalty,
) -> Result<(), UsageFetchError> {
    let poll = adapter.poll_interval();
    match adapter.fetch().await {
        Ok(reading) => {
            *penalty = Penalty::default();
            let updated_at_ms = now_ms();
            let next_refresh_at_ms = updated_at_ms.saturating_add(duration_ms(poll));
            publish_provider(shared, index, move |usage| {
                usage.state = UsageState::Ok as i32;
                usage.message.clear();
                usage.groups = reading.groups;
                usage.plan = reading.plan;
                usage.updated_at_ms = updated_at_ms;
                usage.next_refresh_at_ms = next_refresh_at_ms;
            })
            .await;
            Ok(())
        }
        Err(error) => {
            penalty.failures = penalty.failures.saturating_add(1);
            let has_windows = has_windows(&provider_usage(shared, index).await);
            let delay = if !has_windows
                && matches!(
                    error,
                    UsageFetchError::AuthRequired(_) | UsageFetchError::Unavailable(_)
                ) {
                shared.settings.idle_retry
            } else if let UsageFetchError::RateLimited { retry_after, .. } = &error {
                penalty.rate_limits = penalty.rate_limits.saturating_add(1);
                rate_limit_backoff(
                    poll,
                    *retry_after,
                    penalty.rate_limits,
                    shared.settings.max_backoff,
                    (shared.settings.jitter)(),
                )
            } else {
                transient_backoff(poll, penalty.failures, shared.settings.max_backoff)
            };
            let next_refresh_at_ms = now_ms().saturating_add(duration_ms(delay));
            let message = error.message().to_string();
            let state_without_windows = match &error {
                UsageFetchError::AuthRequired(_) => UsageState::AuthRequired,
                UsageFetchError::Unavailable(_) => UsageState::Unavailable,
                UsageFetchError::RateLimited { .. } | UsageFetchError::Transient(_) => {
                    UsageState::Error
                }
            };
            publish_provider(shared, index, move |usage| {
                let has_windows = usage.groups.iter().any(|group| !group.windows.is_empty());
                usage.state = if has_windows {
                    UsageState::Stale as i32
                } else {
                    state_without_windows as i32
                };
                usage.message = message;
                usage.next_refresh_at_ms = next_refresh_at_ms;
            })
            .await;
            Err(error)
        }
    }
}

/// Backoff after `failures` consecutive non-rate-limit errors: the poll
/// interval doubled per failure, capped at `max_backoff`.
fn transient_backoff(poll: Duration, failures: u32, max_backoff: Duration) -> Duration {
    let mut doubling = poll;
    for _ in 0..failures.min(16) {
        doubling = doubling.saturating_mul(2);
    }
    doubling.min(max_backoff)
}

/// Backoff after the `streak`-th consecutive rate limit: the larger of
/// Retry-After and twice the poll interval, doubled per extra rate limit, with
/// up to 10 percent jitter, capped at `max_backoff`.
fn rate_limit_backoff(
    poll: Duration,
    retry_after: Option<Duration>,
    streak: u32,
    max_backoff: Duration,
    jitter: f64,
) -> Duration {
    let floor = retry_after
        .unwrap_or(Duration::ZERO)
        .max(poll.saturating_mul(2));
    let doublings = streak.saturating_sub(1).min(16);
    let base = floor.saturating_mul(1u32 << doublings);
    let jitter = if jitter.is_finite() {
        jitter.clamp(0.0, 1.0)
    } else {
        0.0
    };
    base.mul_f64(1.0 + 0.10 * jitter).min(max_backoff)
}

/// A provider is not available when it has no windows and the host reports
/// it as not installed or not signed in.
fn is_idle(usage: &ProviderUsage) -> bool {
    (usage.state == UsageState::AuthRequired as i32
        || usage.state == UsageState::Unavailable as i32)
        && !has_windows(usage)
}

fn has_windows(usage: &ProviderUsage) -> bool {
    usage.groups.iter().any(|group| !group.windows.is_empty())
}

async fn provider_usage(shared: &Shared, index: usize) -> ProviderUsage {
    let core = shared.core.lock().await;
    core.providers.get(index).cloned().unwrap_or_default()
}

async fn publish_provider(shared: &Shared, index: usize, mutate: impl FnOnce(&mut ProviderUsage)) {
    let mut core = shared.core.lock().await;
    if let Some(usage) = core.providers.get_mut(index) {
        mutate(usage);
    }
    let now = now_ms();
    let fetched_at_ms = now.max(core.last_fetched_at_ms.saturating_add(1));
    core.last_fetched_at_ms = fetched_at_ms;
    let snapshot = UsageSnapshot {
        fetched_at_ms,
        providers: core.providers.clone(),
    };
    if let Some(path) = &shared.cache_path {
        let _ = persist_cache(path, &snapshot).await;
    }
    shared.tx.send_replace(snapshot);
}

fn load_cache(path: &Path) -> Option<UsageSnapshot> {
    let bytes = std::fs::read(path).ok()?;
    UsageSnapshot::decode(bytes.as_slice()).ok()
}

async fn persist_cache(path: &Path, snapshot: &UsageSnapshot) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut temp = path.as_os_str().to_os_string();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let bytes = snapshot.encode_to_vec();
    tokio::fs::write(&temp, bytes).await?;
    tokio::fs::rename(&temp, path).await?;
    Ok(())
}

fn duration_ms(duration: Duration) -> u64 {
    duration.as_millis().min(u64::MAX as u128) as u64
}

/// Whole seconds, rounded up, and never less than one.
fn ceil_secs(duration: Duration) -> u64 {
    duration.as_secs_f64().ceil().max(1.0) as u64
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

pub(crate) fn parse_rfc3339_ms(value: &str) -> u64 {
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
        .ok()
        .and_then(|parsed| {
            let nanos = parsed.unix_timestamp_nanos();
            if nanos <= 0 {
                None
            } else {
                Some((nanos / 1_000_000).min(u64::MAX as i128) as u64)
            }
        })
        .unwrap_or(0)
}

pub(crate) fn clamp_percent(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 100.0)
    }
}

pub(crate) fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("valid HTTP client configuration")
}

pub(crate) fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    let seconds = raw.trim().parse::<u64>().ok()?;
    Some(Duration::from_secs(seconds.min(300)))
}
