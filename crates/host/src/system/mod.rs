//! System telemetry sampling, LibreHardwareMonitor sensor parsing, and watch stream.

pub mod lhm;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod mock;
#[cfg(target_os = "linux")]
mod nvidia;
#[cfg(target_os = "linux")]
mod power_use;
pub mod wake;

#[cfg(target_os = "linux")]
use nvidia::{NvidiaTurns, Turn};
#[cfg(target_os = "linux")]
use power_use::BatteryReader;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use deck_protocol::{DiskUsage, SystemSnapshot};
use serde::{Deserialize, Serialize};
use sysinfo::{Disks, MINIMUM_CPU_UPDATE_INTERVAL, Networks, System};
use thiserror::Error;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::watchers::{WatcherCount, WatcherGuard, new_watcher_count};

pub use mock::MockSystemSource;

const LHM_TIMEOUT: Duration = Duration::from_secs(2);
/// Disks, wake targets and the host and OS names change rarely: read them at most this often.
const SLOW_EVERY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemConfig {
    pub sample_interval_ms: u64,
    pub lhm_url: Option<String>,
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            sample_interval_ms: 1000,
            lhm_url: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SystemError {
    #[error("system sampling failed: {0}")]
    Sampling(String),
}

#[async_trait]
pub trait SystemSource: Send {
    async fn sample(&mut self) -> Result<SystemSnapshot, SystemError>;

    /// Called when the first watcher comes after a pause, before the first sample.
    fn resume(&mut self) {}
}

pub struct SystemService {
    tx: watch::Sender<Option<SystemSnapshot>>,
    watchers: WatcherCount,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl SystemService {
    pub fn start(source: Box<dyn SystemSource>, interval: Duration) -> std::sync::Arc<Self> {
        let (tx, _initial_rx) = watch::channel(None);
        let loop_tx = tx.clone();
        let watchers = new_watcher_count();
        let mut watch_rx = watchers.subscribe();
        let interval = if interval.is_zero() {
            Duration::from_millis(1)
        } else {
            interval
        };
        let task = tokio::spawn(async move {
            let mut source = source;
            loop {
                // Idle until somebody watches: no sampling, no process starts.
                loop {
                    if *watch_rx.borrow_and_update() > 0 {
                        break;
                    }
                    if watch_rx.changed().await.is_err() {
                        return;
                    }
                }
                source.resume();

                // The first tick of an interval completes at once: the first
                // watcher gets a snapshot without waiting.
                let mut ticker = tokio::time::interval(interval);
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tokio::select! {
                        biased;
                        changed = watch_rx.changed() => {
                            if changed.is_err() {
                                return;
                            }
                            if *watch_rx.borrow_and_update() == 0 {
                                // No stale reading may look new after a pause.
                                loop_tx.send_replace(None);
                                break;
                            }
                        }
                        _ = ticker.tick() => match source.sample().await {
                            Ok(mut snapshot) => {
                                snapshot.timestamp_ms = now_ms();
                                loop_tx.send_replace(Some(snapshot));
                            }
                            Err(error) => {
                                tracing::warn!(%error, "system sample failed; keeping previous snapshot");
                            }
                        },
                    }
                }
            }
        });

        std::sync::Arc::new(Self {
            tx,
            watchers,
            task: Mutex::new(Some(task)),
        })
    }

    pub fn latest(&self) -> Option<SystemSnapshot> {
        self.tx.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<SystemSnapshot>> {
        self.tx.subscribe()
    }

    /// Mark one connection as watching the system. Readings run while at least
    /// one guard is alive.
    pub fn watcher_guard(&self) -> WatcherGuard {
        WatcherGuard::acquire(&self.watchers)
    }

    pub fn watcher_count(&self) -> usize {
        *self.watchers.borrow()
    }
}

impl Drop for SystemService {
    fn drop(&mut self) {
        if let Ok(mut task) = self.task.lock()
            && let Some(handle) = task.take()
        {
            handle.abort();
        }
    }
}

/// The readings that change rarely, kept between samples.
#[derive(Clone)]
struct SlowReadings {
    read_at: Instant,
    hostname: String,
    os_name: String,
    disks: Vec<DiskUsage>,
    wake_targets: Vec<deck_protocol::WakeTarget>,
}

pub struct NativeSystemSource {
    lhm_url: Option<String>,
    system: System,
    networks: Networks,
    disks: Disks,
    slow: Option<SlowReadings>,
    #[cfg(test)]
    slow_reads: usize,
    last_network: Option<(Instant, u64, u64)>,
    last_cpu_refresh: Instant,
    client: Option<reqwest::Client>,
    #[cfg(target_os = "linux")]
    hwmon_root: PathBuf,
    #[cfg(target_os = "linux")]
    enable_nvidia_smi: bool,
    #[cfg(target_os = "linux")]
    net_root: PathBuf,
    #[cfg(target_os = "linux")]
    pci_root: PathBuf,
    #[cfg(target_os = "linux")]
    nvidia_command: String,
    #[cfg(target_os = "linux")]
    nvidia: NvidiaTurns,
    #[cfg(target_os = "linux")]
    nvidia_last: Option<linux::NvidiaGpuInfo>,
    #[cfg(target_os = "linux")]
    battery: BatteryReader,
    wake_targets_override: Option<Vec<deck_protocol::WakeTarget>>,
}

impl NativeSystemSource {
    pub fn new(lhm_url: Option<String>) -> Self {
        let mut system = System::new_all();
        system.refresh_cpu_usage();
        let networks = Networks::new_with_refreshed_list();
        let disks = Disks::new_with_refreshed_list();
        let client = reqwest::Client::builder()
            .timeout(LHM_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok();
        Self {
            lhm_url: lhm_url
                .map(|url| url.trim().to_string())
                .filter(|url| !url.is_empty()),
            system,
            networks,
            disks,
            slow: None,
            #[cfg(test)]
            slow_reads: 0,
            last_network: None,
            last_cpu_refresh: Instant::now(),
            client,
            #[cfg(target_os = "linux")]
            hwmon_root: PathBuf::from("/sys/class/hwmon"),
            #[cfg(target_os = "linux")]
            enable_nvidia_smi: true,
            #[cfg(target_os = "linux")]
            net_root: PathBuf::from("/sys/class/net"),
            #[cfg(target_os = "linux")]
            pci_root: PathBuf::from("/sys/bus/pci/devices"),
            #[cfg(target_os = "linux")]
            nvidia_command: "nvidia-smi".to_string(),
            #[cfg(target_os = "linux")]
            nvidia: NvidiaTurns::default(),
            #[cfg(target_os = "linux")]
            nvidia_last: None,
            #[cfg(target_os = "linux")]
            battery: BatteryReader::new("/sys/class/power_supply"),
            wake_targets_override: None,
        }
    }

    /// Override Linux sensor inputs (hwmon directory and `nvidia-smi` toggle).
    /// Production uses `/sys/class/hwmon` and enables `nvidia-smi`; tests use
    /// this to stay deterministic without reading real host sensors.
    #[cfg(target_os = "linux")]
    pub fn with_linux_sources(
        mut self,
        hwmon_root: impl Into<PathBuf>,
        enable_nvidia_smi: bool,
    ) -> Self {
        self.hwmon_root = hwmon_root.into();
        self.enable_nvidia_smi = enable_nvidia_smi;
        self
    }

    /// Override the Linux sysfs network root used to read interface MAC addresses.
    #[cfg(target_os = "linux")]
    pub fn with_linux_net_root(mut self, net_root: impl Into<PathBuf>) -> Self {
        self.net_root = net_root.into();
        self
    }

    /// Override the sysfs PCI devices folder where the NVIDIA card is looked for.
    #[cfg(target_os = "linux")]
    pub fn with_linux_pci_root(mut self, pci_root: impl Into<PathBuf>) -> Self {
        self.pci_root = pci_root.into();
        self
    }

    /// Override the sysfs power supply folder where the battery is looked for.
    #[cfg(target_os = "linux")]
    pub fn with_linux_power_root(mut self, power_root: impl Into<PathBuf>) -> Self {
        self.battery = BatteryReader::new(power_root);
        self
    }

    /// Override the program that answers the GPU questions (`nvidia-smi` by default).
    #[cfg(target_os = "linux")]
    pub fn with_linux_nvidia_command(mut self, command: impl Into<String>) -> Self {
        self.nvidia_command = command.into();
        self
    }

    /// Override the collected wake targets. Tests use this to keep snapshots deterministic.
    pub fn with_wake_targets(mut self, targets: Vec<deck_protocol::WakeTarget>) -> Self {
        self.wake_targets_override = Some(targets);
        self
    }
}

#[async_trait]
impl SystemSource for NativeSystemSource {
    fn resume(&mut self) {
        // Refresh now so that the first reading after a pause covers the last
        // interval only, not the whole pause.
        self.system.refresh_cpu_usage();
        self.last_cpu_refresh = Instant::now();
        self.networks.refresh(true);
        self.last_network = None;
        #[cfg(target_os = "linux")]
        self.nvidia.resume();
    }

    async fn sample(&mut self) -> Result<SystemSnapshot, SystemError> {
        let wait = MINIMUM_CPU_UPDATE_INTERVAL.saturating_sub(self.last_cpu_refresh.elapsed());
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
        self.system.refresh_cpu_usage();
        self.last_cpu_refresh = Instant::now();
        self.system.refresh_memory();
        self.networks.refresh(true);

        let cpu_usage_percent = clamp_percent(f64::from(self.system.global_cpu_usage()));
        let memory_total_bytes = self.system.total_memory();
        let memory_used_bytes = memory_total_bytes.saturating_sub(self.system.available_memory());

        let (rx_total, tx_total) = network_totals(&self.networks);
        let now = Instant::now();
        let (net_rx_bytes_per_sec, net_tx_bytes_per_sec) = match self.last_network {
            Some((previous_at, previous_rx, previous_tx)) => {
                let elapsed = now.duration_since(previous_at).as_secs_f64();
                let rx_rate = rate(previous_rx, rx_total, elapsed);
                let tx_rate = rate(previous_tx, tx_total, elapsed);
                (rx_rate, tx_rate)
            }
            None => (0.0, 0.0),
        };
        self.last_network = Some((now, rx_total, tx_total));

        let slow = self.slow_readings(now);

        let mut sensors = Vec::new();
        #[cfg(target_os = "linux")]
        let (gpu_usage_percent, gpu_memory_used_bytes, gpu_memory_total_bytes, power) = {
            let mut gpu_usage_percent = None;
            let mut gpu_memory_used_bytes = None;
            let mut gpu_memory_total_bytes = None;
            let mut graphics_asleep = false;
            let mut nvidia_watts = None;
            if self.enable_nvidia_smi {
                let sleep = nvidia::card_sleep(&self.pci_root);
                match self.nvidia.next(Instant::now(), sleep) {
                    Turn::Ask => {
                        self.nvidia_last = linux::read_nvidia_gpu_from(&self.nvidia_command).await;
                        self.nvidia
                            .answered(Instant::now(), self.nvidia_last.as_ref());
                    }
                    Turn::Keep => {}
                    Turn::Asleep => {
                        // Never woken for a question: the card is idle and shows no memory or heat.
                        self.nvidia_last = None;
                        gpu_usage_percent = Some(0.0);
                        graphics_asleep = true;
                    }
                }
                if let Some(nvidia) = &self.nvidia_last {
                    if let Some(sensor) = linux::nvidia_temp_sensor(nvidia) {
                        sensors.push(sensor);
                    }
                    gpu_usage_percent = nvidia.utilization_percent;
                    gpu_memory_used_bytes = nvidia.memory_used_bytes;
                    gpu_memory_total_bytes = nvidia.memory_total_bytes;
                    nvidia_watts = nvidia.power_watts;
                }
            }
            let remaining = linux::MAX_SENSORS.saturating_sub(sensors.len());
            sensors.extend(
                linux::read_hwmon_sensors_from(&self.hwmon_root)
                    .into_iter()
                    .take(remaining),
            );
            let power = power_use::power_readings(
                &self.hwmon_root,
                &mut self.battery,
                Instant::now(),
                graphics_asleep,
                nvidia_watts,
            );
            (
                gpu_usage_percent,
                gpu_memory_used_bytes,
                gpu_memory_total_bytes,
                Some(power),
            )
        };
        // Windows reads no power for now: the snapshot has no power readings there.
        #[cfg(not(target_os = "linux"))]
        let (gpu_usage_percent, gpu_memory_used_bytes, gpu_memory_total_bytes, power): (
            Option<f64>,
            Option<u64>,
            Option<u64>,
            Option<deck_protocol::PowerReadings>,
        ) = (None, None, None, None);

        if let (Some(url), Some(client)) = (&self.lhm_url, &self.client) {
            match fetch_lhm(client, url).await {
                Ok(value) => {
                    #[cfg(target_os = "linux")]
                    {
                        let remaining = linux::MAX_SENSORS.saturating_sub(sensors.len());
                        sensors.extend(lhm::parse_lhm_data(&value).into_iter().take(remaining));
                    }
                    #[cfg(not(target_os = "linux"))]
                    {
                        sensors = lhm::parse_lhm_data(&value);
                    }
                }
                Err(error) => {
                    tracing::debug!(url = %url, error = %error, "LHM fetch failed; continuing without sensors");
                }
            }
        }

        Ok(SystemSnapshot {
            timestamp_ms: now_ms(),
            hostname: slow.hostname,
            os_name: slow.os_name,
            uptime_secs: System::uptime(),
            cpu_usage_percent,
            memory_used_bytes,
            memory_total_bytes,
            gpu_usage_percent,
            gpu_memory_used_bytes,
            gpu_memory_total_bytes,
            net_rx_bytes_per_sec,
            net_tx_bytes_per_sec,
            sensors,
            disks: slow.disks,
            wake_targets: slow.wake_targets,
            power,
        })
    }
}

impl NativeSystemSource {
    /// The slow readings, read again only once `SLOW_EVERY` has passed since the last read.
    fn slow_readings(&mut self, now: Instant) -> SlowReadings {
        if let Some(cached) = &self.slow
            && now.saturating_duration_since(cached.read_at) < SLOW_EVERY
        {
            return cached.clone();
        }
        #[cfg(test)]
        {
            self.slow_reads += 1;
        }

        self.disks.refresh(true);
        let disks = self
            .disks
            .list()
            .iter()
            .filter_map(|disk| {
                let total_bytes = disk.total_space();
                if total_bytes == 0 {
                    return None;
                }
                let used_bytes = total_bytes.saturating_sub(disk.available_space());
                Some(DiskUsage {
                    mount: disk.mount_point().display().to_string(),
                    total_bytes,
                    used_bytes,
                })
            })
            .collect();
        let hostname = System::host_name()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "unknown".to_string());
        let os_name = System::long_os_version()
            .or_else(System::os_version)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Unknown OS".to_string());
        let wake_targets = match &self.wake_targets_override {
            Some(targets) => targets.clone(),
            None => {
                #[cfg(target_os = "linux")]
                {
                    wake::collect_linux_wake_targets(&self.net_root)
                }
                #[cfg(not(target_os = "linux"))]
                {
                    wake::collect_wake_targets()
                }
            }
        };

        let readings = SlowReadings {
            read_at: now,
            hostname,
            os_name,
            disks,
            wake_targets,
        };
        self.slow = Some(readings.clone());
        readings
    }
}

async fn fetch_lhm(client: &reqwest::Client, url: &str) -> Result<serde_json::Value, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("unexpected HTTP status {}", response.status()));
    }
    let bytes = response.bytes().await.map_err(|error| error.to_string())?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

fn clamp_percent(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 100.0)
    } else {
        0.0
    }
}

fn network_totals(networks: &Networks) -> (u64, u64) {
    let mut rx = 0u64;
    let mut tx = 0u64;
    for (name, data) in networks.list() {
        if is_loopback_interface(name) {
            continue;
        }
        rx = rx.saturating_add(data.total_received());
        tx = tx.saturating_add(data.total_transmitted());
    }
    (rx, tx)
}

fn is_loopback_interface(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "lo" || lower.starts_with("lo:") || lower.starts_with("loopback")
}

fn rate(previous: u64, current: u64, elapsed_secs: f64) -> f64 {
    if elapsed_secs <= 0.0 {
        return 0.0;
    }
    match current.checked_sub(previous) {
        Some(delta) => (delta as f64 / elapsed_secs).max(0.0),
        None => 0.0,
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet_source() -> NativeSystemSource {
        let source = NativeSystemSource::new(None).with_wake_targets(Vec::new());
        #[cfg(target_os = "linux")]
        let source = source
            .with_linux_sources("/nonexistent/deck-test-hwmon", false)
            .with_linux_net_root("/nonexistent/deck-test-net");
        source
    }

    #[tokio::test]
    async fn samples_a_moment_apart_read_the_slow_part_once() {
        let mut source = quiet_source();
        source.sample().await.expect("first sample");
        source.sample().await.expect("second sample");
        assert_eq!(source.slow_reads, 1);
    }

    #[tokio::test]
    async fn the_slow_part_is_read_again_once_its_interval_has_passed() {
        let mut source = quiet_source();
        source.sample().await.expect("first sample");
        let cached = source.slow.as_mut().expect("slow readings are kept");
        cached.read_at = Instant::now()
            .checked_sub(SLOW_EVERY + Duration::from_secs(1))
            .expect("the process has run longer than that");
        source.sample().await.expect("second sample");
        assert_eq!(source.slow_reads, 2);
    }
}
