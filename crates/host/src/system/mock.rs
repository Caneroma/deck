//! Deterministic system telemetry source for `--dev` and tests.

use async_trait::async_trait;
use deck_protocol::{
    BatteryReading, BatteryState, DiskUsage, HardwareSensor, PowerReadings, SensorKind,
    SystemSnapshot, WakeTarget,
};

use super::{SystemError, SystemSource, now_ms};

const GIB: u64 = 1024 * 1024 * 1024;
const MEMORY_TOTAL_BYTES: u64 = 32 * GIB;
const MEMORY_USED_BYTES: u64 = 10_200_547_328;
const DISK_TOTAL_BYTES: u64 = 512 * GIB;
const DISK_USED_BYTES: u64 = 256 * GIB;

pub struct MockSystemSource {
    tick: u64,
}

impl MockSystemSource {
    pub fn new() -> Self {
        Self { tick: 0 }
    }
}

impl Default for MockSystemSource {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl SystemSource for MockSystemSource {
    async fn sample(&mut self) -> Result<SystemSnapshot, SystemError> {
        let tick = self.tick;
        self.tick = self.tick.wrapping_add(1);

        let cpu_usage_percent = 24.0 + ((tick * 7) % 30) as f64;
        let jitter = (tick % 10) as f64;

        Ok(SystemSnapshot {
            timestamp_ms: now_ms(),
            hostname: "deck-dev".into(),
            os_name: "Deck Dev Mock".into(),
            uptime_secs: 86_400 + tick,
            cpu_usage_percent,
            memory_used_bytes: MEMORY_USED_BYTES,
            memory_total_bytes: MEMORY_TOTAL_BYTES,
            gpu_usage_percent: Some(33.0),
            gpu_memory_used_bytes: None,
            gpu_memory_total_bytes: None,
            net_rx_bytes_per_sec: 125_000.0 + jitter * 1_000.0,
            net_tx_bytes_per_sec: 42_000.0 + jitter * 500.0,
            sensors: vec![
                HardwareSensor {
                    id: "mock-cpu-package".into(),
                    label: "CPU Package".into(),
                    group: "CPU".into(),
                    kind: SensorKind::TemperatureC as i32,
                    value: 52.3,
                },
                HardwareSensor {
                    id: "mock-gpu-core".into(),
                    label: "GPU Core".into(),
                    group: "GPU".into(),
                    kind: SensorKind::TemperatureC as i32,
                    value: 61.0,
                },
                HardwareSensor {
                    id: "mock-cpu-fan".into(),
                    label: "CPU Fan".into(),
                    group: "CPU".into(),
                    kind: SensorKind::FanRpm as i32,
                    value: 1200.0,
                },
            ],
            disks: vec![DiskUsage {
                mount: "/".into(),
                total_bytes: DISK_TOTAL_BYTES,
                used_bytes: DISK_USED_BYTES,
            }],
            wake_targets: vec![WakeTarget {
                mac: "02:00:00:00:00:01".into(),
                broadcast: "192.168.1.255".into(),
            }],
            // A laptop on battery, with steady made-up numbers.
            power: Some(PowerReadings {
                processor_watts: Some(14.0),
                graphics_watts: None,
                graphics_asleep: false,
                battery: Some(BatteryReading {
                    percent: 62.0,
                    state: BatteryState::Discharging as i32,
                    watts: Some(18.0),
                    seconds_left: Some(4_800),
                    health_percent: Some(88.0),
                }),
            }),
        })
    }
}
