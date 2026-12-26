//! Native Linux hardware sensors: read-only `/sys/class/hwmon` sampling and
//! best-effort first-GPU telemetry from the local `nvidia-smi` CLI.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use deck_protocol::{HardwareSensor, SensorKind};
use tokio::process::Command;

pub const MAX_SENSORS: usize = 64;
pub const NVIDIA_TIMEOUT: Duration = Duration::from_millis(700);
const NVIDIA_QUERY_ARGS: [&str; 2] = [
    "--query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.total,power.draw",
    "--format=csv,noheader,nounits",
];
const MIB: u64 = 1024 * 1024;
/// Watts outside this range are not believed: the reading is left out.
pub const POWER_MIN_WATTS: f64 = 0.1;
pub const POWER_MAX_WATTS: f64 = 1000.0;

#[derive(Debug, Clone, PartialEq)]
pub struct NvidiaGpuInfo {
    pub temp_c: Option<f64>,
    pub utilization_percent: Option<f64>,
    pub memory_used_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    /// Power the card draws now, in watts; empty when the driver does not say.
    pub power_watts: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChipDomain {
    Cpu,
    Gpu,
    Storage,
    Fans,
    Wifi,
    Motherboard,
    Other,
}

impl ChipDomain {
    fn group(self, kind: SensorKind) -> &'static str {
        match self {
            ChipDomain::Cpu => "CPU",
            ChipDomain::Gpu => "GPU",
            ChipDomain::Storage => "Storage",
            ChipDomain::Fans => "Fans",
            ChipDomain::Wifi => "Wi-Fi",
            ChipDomain::Motherboard => "Motherboard",
            ChipDomain::Other => {
                if kind == SensorKind::FanRpm {
                    "Fans"
                } else {
                    "Other"
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HwmonKind {
    TemperatureC,
    FanRpm,
    PowerW,
    VoltageV,
    ClockMhz,
}

impl HwmonKind {
    fn sensor_kind(self) -> SensorKind {
        match self {
            HwmonKind::TemperatureC => SensorKind::TemperatureC,
            HwmonKind::FanRpm => SensorKind::FanRpm,
            HwmonKind::PowerW => SensorKind::PowerW,
            HwmonKind::VoltageV => SensorKind::VoltageV,
            HwmonKind::ClockMhz => SensorKind::ClockMhz,
        }
    }
}

/// Read temperature, fan, and (when plausible) power/voltage/clock sensors
/// from a sysfs hwmon root such as `/sys/class/hwmon`.
///
/// Directories are visited in sorted order and files within each directory in
/// sorted order so sensor ids and ordering are deterministic. Unreadable,
/// invalid, non-finite, negative, or implausible readings are skipped.
pub fn read_hwmon_sensors_from(root: &Path) -> Vec<HardwareSensor> {
    let mut sensors = Vec::new();
    let mut used_ids = HashSet::new();

    let Ok(read_dir) = fs::read_dir(root) else {
        return sensors;
    };
    let mut dirs: Vec<(String, std::path::PathBuf)> = read_dir
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !name.starts_with("hwmon") {
                return None;
            }
            let path = entry.path();
            path.is_dir().then_some((name, path))
        })
        .collect();
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    for (_dir_name, dir) in dirs {
        let Some(chip_name) = read_trimmed(&dir.join("name")) else {
            continue;
        };
        let chip_name = sanitize_text(&chip_name);
        if chip_name.is_empty() {
            continue;
        }
        let domain = classify_chip(&chip_name);

        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        files.sort();

        for file_name in files {
            if sensors.len() >= MAX_SENSORS {
                return sensors;
            }
            let Some((kind, token)) = classify_hwmon_file(&file_name) else {
                continue;
            };
            let Some(raw_value) = read_number(&dir.join(&file_name)) else {
                continue;
            };
            let Some(value) = plausible_value(kind, raw_value) else {
                continue;
            };
            let raw_label = read_trimmed(&dir.join(format!("{token}_label")));
            let raw_label = raw_label.as_deref().map(sanitize_text);
            let raw_label = raw_label.as_deref().filter(|label| !label.is_empty());

            let label = sensor_label(&chip_name, domain, kind, &token, raw_label);
            let id = unique_id(
                format!("linux:hwmon:{}:{}", chip_name, token),
                &mut used_ids,
            );
            sensors.push(HardwareSensor {
                id,
                label,
                group: domain.group(kind.sensor_kind()).to_string(),
                kind: kind.sensor_kind() as i32,
                value,
            });
        }
    }

    sensors
}

/// Run `command` (normally `nvidia-smi`) once with a short timeout and parse the first GPU.
///
/// Missing binary, non-zero exit, timeout, invalid UTF-8 output, or malformed
/// CSV all return `None` without logging raw output.
pub async fn read_nvidia_gpu_from(command: &str) -> Option<NvidiaGpuInfo> {
    read_nvidia_gpu_with(command, &NVIDIA_QUERY_ARGS, NVIDIA_TIMEOUT).await
}

pub async fn read_nvidia_gpu_with(
    command: &str,
    args: &[&str],
    timeout: Duration,
) -> Option<NvidiaGpuInfo> {
    let mut process = Command::new(command);
    process
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let child = process.spawn().ok()?;
    let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => output,
        _ => return None,
    };
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    parse_nvidia_smi_csv(&stdout)
}

/// Parse `nvidia-smi --query-gpu=... --format=csv,noheader,nounits` output.
///
/// Returns the first non-empty line with at least one valid field; `[N/A]`,
/// `[Not Supported]`, non-numeric tokens, and out-of-range values are ignored
/// per field. Memory bytes are populated only when both used and total are
/// valid. Malformed output returns `None`.
pub fn parse_nvidia_smi_csv(output: &str) -> Option<NvidiaGpuInfo> {
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        // Four fields from earlier drivers; a fifth one is the power draw.
        if fields.len() != 4 && fields.len() != 5 {
            continue;
        }

        let temp_c = parse_finite(fields[0]).filter(|value| (0.0..=150.0).contains(value));
        let utilization_percent =
            parse_finite(fields[1]).filter(|value| (0.0..=100.0).contains(value));
        let (memory_used_bytes, memory_total_bytes) = parse_nvidia_memory(fields[2], fields[3]);
        let power_watts = fields
            .get(4)
            .and_then(|text| parse_finite(text))
            .filter(|watts| (POWER_MIN_WATTS..=POWER_MAX_WATTS).contains(watts));

        if temp_c.is_none()
            && utilization_percent.is_none()
            && memory_used_bytes.is_none()
            && memory_total_bytes.is_none()
        {
            continue;
        }
        return Some(NvidiaGpuInfo {
            temp_c,
            utilization_percent,
            memory_used_bytes,
            memory_total_bytes,
            power_watts,
        });
    }
    None
}

/// Build the hardware sensor entry for the NVIDIA GPU temperature, if present.
pub fn nvidia_temp_sensor(gpu: &NvidiaGpuInfo) -> Option<HardwareSensor> {
    let temp_c = gpu.temp_c?;
    Some(HardwareSensor {
        id: "linux:nvidia:temp".to_string(),
        label: "GPU Core".to_string(),
        group: "GPU".to_string(),
        kind: SensorKind::TemperatureC as i32,
        value: temp_c,
    })
}

fn parse_nvidia_memory(used: &str, total: &str) -> (Option<u64>, Option<u64>) {
    let Some(used_mib) = parse_finite(used).filter(|value| (0.0..=1_048_576.0).contains(value))
    else {
        return (None, None);
    };
    let Some(total_mib) = parse_finite(total).filter(|value| (0.0..=1_048_576.0).contains(value))
    else {
        return (None, None);
    };
    if total_mib <= 0.0 || used_mib > total_mib {
        return (None, None);
    }
    let used_bytes = (used_mib * MIB as f64).round() as u64;
    let total_bytes = (total_mib * MIB as f64).round() as u64;
    (Some(used_bytes), Some(total_bytes))
}

fn parse_finite(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let value = trimmed.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn classify_chip(chip: &str) -> ChipDomain {
    let lower = chip.trim().to_ascii_lowercase();
    match lower.as_str() {
        "k10temp" | "coretemp" | "zenpower" | "cpu_thermal" | "cpu-thermal" | "soc_thermal"
        | "soc-thermal" => ChipDomain::Cpu,
        "amdgpu" | "radeon" | "nouveau" | "i915" | "xe" | "nvidia" => ChipDomain::Gpu,
        "nvme" | "drivetemp" => ChipDomain::Storage,
        "asus" | "thinkpad" | "thinkpad_acpi" | "dell_smm" | "f71882fg" | "applesmc" => {
            ChipDomain::Fans
        }
        "acpitz" | "spd5118" => ChipDomain::Motherboard,
        _ if lower.starts_with("nct")
            || lower.starts_with("it8")
            || lower.starts_with("w83")
            || lower.starts_with("f71")
            || lower.starts_with("asus") =>
        {
            ChipDomain::Fans
        }
        _ if lower.starts_with("mt79")
            || lower.starts_with("iwl")
            || lower.starts_with("ath")
            || lower.starts_with("rtw")
            || lower.starts_with("rtl")
            || lower.contains("wifi") =>
        {
            ChipDomain::Wifi
        }
        _ if lower.starts_with("ucsi") => ChipDomain::Motherboard,
        _ => ChipDomain::Other,
    }
}

fn classify_hwmon_file(file_name: &str) -> Option<(HwmonKind, String)> {
    let (stem, suffix) = file_name.rsplit_once('_')?;
    let kind = match suffix {
        "input" => {
            if is_prefix_indexed(stem, "temp") {
                HwmonKind::TemperatureC
            } else if is_prefix_indexed(stem, "fan") {
                HwmonKind::FanRpm
            } else if is_prefix_indexed(stem, "in") {
                HwmonKind::VoltageV
            } else if is_prefix_indexed(stem, "freq") {
                HwmonKind::ClockMhz
            } else {
                return None;
            }
        }
        "average" if is_prefix_indexed(stem, "power") => HwmonKind::PowerW,
        _ => return None,
    };
    Some((kind, stem.to_string()))
}

fn is_prefix_indexed(value: &str, prefix: &str) -> bool {
    let Some(rest) = value.strip_prefix(prefix) else {
        return false;
    };
    !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit())
}

fn plausible_value(kind: HwmonKind, raw: f64) -> Option<f64> {
    if !raw.is_finite() {
        return None;
    }
    let value = match kind {
        HwmonKind::TemperatureC => raw / 1000.0,
        HwmonKind::FanRpm => raw,
        HwmonKind::PowerW => raw / 1_000_000.0,
        HwmonKind::VoltageV => raw / 1000.0,
        HwmonKind::ClockMhz => raw / 1_000_000.0,
    };
    if !value.is_finite() {
        return None;
    }
    let plausible = match kind {
        HwmonKind::TemperatureC => (0.0..=150.0).contains(&value),
        HwmonKind::FanRpm => (0.0..=100_000.0).contains(&value),
        HwmonKind::PowerW => value > 0.0 && value <= 2_000.0,
        HwmonKind::VoltageV => value > 0.0 && value <= 30.0,
        HwmonKind::ClockMhz => value > 0.0 && value <= 20_000.0,
    };
    plausible.then_some(value)
}

fn sensor_label(
    chip: &str,
    domain: ChipDomain,
    kind: HwmonKind,
    token: &str,
    raw_label: Option<&str>,
) -> String {
    let raw = raw_label
        .map(humanize_label)
        .filter(|label| !label.is_empty());
    match kind {
        HwmonKind::TemperatureC => temp_label(chip, domain, token, raw.as_deref()),
        HwmonKind::FanRpm => fan_label(domain, token, raw.as_deref()),
        _ => other_label(chip, domain, token, raw.as_deref()),
    }
}

fn temp_label(chip: &str, domain: ChipDomain, token: &str, raw: Option<&str>) -> String {
    let lower = chip.to_ascii_lowercase();
    let index = token
        .strip_prefix("temp")
        .and_then(|rest| rest.parse::<u32>().ok())
        .unwrap_or(1);
    match domain {
        ChipDomain::Cpu => match raw {
            Some(raw) => with_prefix("CPU", raw),
            None => match lower.as_str() {
                "k10temp" => "CPU Tctl".to_string(),
                "coretemp" if index <= 1 => "CPU Package".to_string(),
                "coretemp" => format!("CPU Core {}", index.saturating_sub(1)),
                _ => "CPU Temp".to_string(),
            },
        },
        ChipDomain::Gpu => match raw {
            Some(raw) => with_prefix("GPU", raw),
            None => "GPU Temp".to_string(),
        },
        ChipDomain::Storage => match raw {
            Some(raw) if lower.starts_with("nvme") => format!("NVMe {raw}"),
            Some(raw) => format!("Drive {raw}"),
            None if lower.starts_with("nvme") => "NVMe Temp".to_string(),
            None => "Drive Temp".to_string(),
        },
        ChipDomain::Fans => match raw {
            Some(raw) => format!("{} {raw}", humanize_label(chip)),
            None => format!("{} {token}", humanize_label(chip)),
        },
        ChipDomain::Wifi => match raw {
            Some(raw) => format!("Wi-Fi {raw}"),
            None => "Wi-Fi temp".to_string(),
        },
        ChipDomain::Motherboard => match lower.as_str() {
            "acpitz" => raw
                .map(|raw| format!("ACPI {raw}"))
                .unwrap_or_else(|| "ACPI temp".to_string()),
            "spd5118" => raw
                .map(|raw| format!("RAM {raw}"))
                .unwrap_or_else(|| "RAM temp".to_string()),
            _ => other_label(chip, domain, token, raw),
        },
        ChipDomain::Other => other_label(chip, domain, token, raw),
    }
}

fn fan_label(domain: ChipDomain, token: &str, raw: Option<&str>) -> String {
    if let Some(raw) = raw {
        return raw.to_string();
    }
    let index = token
        .strip_prefix("fan")
        .and_then(|rest| rest.parse::<u32>().ok())
        .unwrap_or(1);
    match domain {
        ChipDomain::Cpu => format!("CPU fan {index}"),
        ChipDomain::Gpu => format!("GPU fan {index}"),
        _ => format!("Fan {index}"),
    }
}

fn other_label(chip: &str, domain: ChipDomain, token: &str, raw: Option<&str>) -> String {
    let suffix = raw.unwrap_or(token);
    match domain {
        ChipDomain::Cpu => with_prefix("CPU", suffix),
        ChipDomain::Gpu => with_prefix("GPU", suffix),
        _ => format!("{} {suffix}", humanize_label(chip)),
    }
}

fn with_prefix(prefix: &str, label: &str) -> String {
    let upper = label.to_ascii_uppercase();
    if upper == prefix || upper.starts_with(&format!("{prefix} ")) {
        label.to_string()
    } else {
        format!("{prefix} {label}")
    }
}

fn humanize_label(raw: &str) -> String {
    let replaced: String = raw
        .chars()
        .map(|ch| if ch == '_' || ch == '-' { ' ' } else { ch })
        .collect();
    replaced
        .split_whitespace()
        .map(|word| match word.to_ascii_lowercase().as_str() {
            "cpu" => "CPU".to_string(),
            "gpu" => "GPU".to_string(),
            "nvme" => "NVMe".to_string(),
            "acpi" => "ACPI".to_string(),
            _ => word.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn read_trimmed(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn read_number(path: &Path) -> Option<f64> {
    let text = read_trimmed(path)?;
    parse_finite(&text)
}

fn sanitize_text(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_control())
        .take(64)
        .collect::<String>()
        .trim()
        .to_string()
}

fn unique_id(base: String, used: &mut HashSet<String>) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    for suffix in 2u32.. {
        let candidate = format!("{base}#{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("u32 suffix space exhausted")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, contents: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
        fs::write(path, contents).expect("write fixture file");
    }

    fn build_laptop_hwmon(root: &Path) {
        write_file(&root.join("hwmon0/name"), "k10temp\n");
        write_file(&root.join("hwmon0/temp1_input"), "49750\n");

        write_file(&root.join("hwmon1/name"), "amdgpu\n");
        write_file(&root.join("hwmon1/temp1_input"), "47000\n");
        write_file(&root.join("hwmon1/temp1_label"), "edge\n");

        write_file(&root.join("hwmon2/name"), "nvme\n");
        write_file(&root.join("hwmon2/temp1_input"), "39850\n");
        write_file(&root.join("hwmon2/temp1_label"), "Composite\n");
        write_file(&root.join("hwmon2/temp2_input"), "51850\n");
        write_file(&root.join("hwmon2/temp2_label"), "Sensor 1\n");

        write_file(&root.join("hwmon3/name"), "asus\n");
        write_file(&root.join("hwmon3/fan1_input"), "0\n");
        write_file(&root.join("hwmon3/fan1_label"), "cpu_fan\n");
        write_file(&root.join("hwmon3/fan2_input"), "2700\n");
        write_file(&root.join("hwmon3/fan2_label"), "gpu_fan\n");

        write_file(&root.join("hwmon4/name"), "acpitz\n");
        write_file(&root.join("hwmon4/temp1_input"), "40000\n");

        write_file(&root.join("hwmon5/name"), "spd5118\n");
        write_file(&root.join("hwmon5/temp1_input"), "38500\n");

        write_file(&root.join("hwmon6/name"), "mt7921_phy0\n");
        write_file(&root.join("hwmon6/temp1_input"), "45000\n");

        // Malformed, negative, out-of-range, and invalid UTF-8 readings.
        write_file(&root.join("hwmon7/name"), "boguschip\n");
        write_file(&root.join("hwmon7/temp1_input"), "not-a-number\n");
        write_file(&root.join("hwmon7/temp2_input"), "-5000\n");
        write_file(&root.join("hwmon7/temp3_input"), "999000\n");
        write_file(&root.join("hwmon7/temp4_input"), "NaN\n");
        write_file(&root.join("hwmon7/fan1_input"), "-10\n");
        write_file(&root.join("hwmon7/fan2_input"), "200000\n");
        fs::write(root.join("hwmon7/temp5_input"), [0xff, 0xfe, 0xfd]).expect("write invalid utf8");

        // Missing name and non-hwmon entries are ignored.
        write_file(&root.join("hwmon8/temp1_input"), "42000\n");
        write_file(&root.join("not_hwmon/name"), "k10temp\n");
        write_file(&root.join("not_hwmon/temp1_input"), "42000\n");
    }

    #[test]
    fn reads_hwmon_sensors_matching_laptop_layout() {
        let dir = tempfile::tempdir().expect("temp dir");
        build_laptop_hwmon(dir.path());
        let sensors = read_hwmon_sensors_from(dir.path());

        let cpu = sensors
            .iter()
            .find(|s| s.id == "linux:hwmon:k10temp:temp1")
            .expect("k10temp sensor");
        assert_eq!(cpu.label, "CPU Tctl");
        assert_eq!(cpu.group, "CPU");
        assert_eq!(cpu.kind, SensorKind::TemperatureC as i32);
        assert!((cpu.value - 49.75).abs() < 1e-9);
        assert!(cpu.label.to_uppercase().contains("CPU"));
        assert!(cpu.label.to_uppercase().contains("TCTL"));

        let gpu = sensors
            .iter()
            .find(|s| s.id == "linux:hwmon:amdgpu:temp1")
            .expect("amdgpu sensor");
        assert_eq!(gpu.label, "GPU edge");
        assert_eq!(gpu.group, "GPU");
        assert!((gpu.value - 47.0).abs() < 1e-9);
        assert!(gpu.label.contains("GPU"));

        let nvme_composite = sensors
            .iter()
            .find(|s| s.label == "NVMe Composite")
            .expect("nvme composite");
        assert_eq!(nvme_composite.group, "Storage");
        assert!((nvme_composite.value - 39.85).abs() < 1e-9);
        let nvme_sensor1 = sensors
            .iter()
            .find(|s| s.label == "NVMe Sensor 1")
            .expect("nvme sensor 1");
        assert_eq!(nvme_sensor1.group, "Storage");
        assert!((nvme_sensor1.value - 51.85).abs() < 1e-9);

        let cpu_fan = sensors
            .iter()
            .find(|s| s.label == "CPU fan")
            .expect("cpu fan");
        assert_eq!(cpu_fan.kind, SensorKind::FanRpm as i32);
        assert_eq!(cpu_fan.group, "Fans");
        assert_eq!(cpu_fan.value, 0.0);
        let gpu_fan = sensors
            .iter()
            .find(|s| s.label == "GPU fan")
            .expect("gpu fan");
        assert_eq!(gpu_fan.kind, SensorKind::FanRpm as i32);
        assert_eq!(gpu_fan.value, 2700.0);

        let acpi = sensors
            .iter()
            .find(|s| s.label == "ACPI temp")
            .expect("acpi temp");
        assert_eq!(acpi.group, "Motherboard");
        assert!((acpi.value - 40.0).abs() < 1e-9);
        let ram = sensors
            .iter()
            .find(|s| s.label == "RAM temp")
            .expect("ram temp");
        assert_eq!(ram.group, "Motherboard");
        let wifi = sensors
            .iter()
            .find(|s| s.label == "Wi-Fi temp")
            .expect("wifi temp");
        assert_eq!(wifi.group, "Wi-Fi");

        assert_eq!(sensors.len(), 9);

        let mut ids: Vec<&str> = sensors.iter().map(|s| s.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), sensors.len(), "sensor ids must be unique");
        for sensor in &sensors {
            assert!(!sensor.id.is_empty());
            assert!(!sensor.label.is_empty());
            assert!(!sensor.group.is_empty());
            assert!(sensor.value.is_finite());
        }

        let again = read_hwmon_sensors_from(dir.path());
        let first_ids: Vec<&str> = sensors.iter().map(|s| s.id.as_str()).collect();
        let second_ids: Vec<&str> = again.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(first_ids, second_ids, "ordering must be deterministic");
        assert_eq!(sensors, again);
    }

    #[test]
    fn hwmon_handles_missing_root_and_empty_dirs() {
        assert!(read_hwmon_sensors_from(Path::new("/nonexistent/deck/hwmon")).is_empty());
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(read_hwmon_sensors_from(dir.path()).is_empty());
    }

    #[test]
    fn hwmon_maps_power_voltage_clock_and_caps_count() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        write_file(&root.join("hwmon0/name"), "amdgpu\n");
        write_file(&root.join("hwmon0/power1_average"), "35000000\n");
        write_file(&root.join("hwmon0/power1_label"), "PPT\n");
        write_file(&root.join("hwmon0/in0_input"), "12000\n");
        write_file(&root.join("hwmon0/freq1_input"), "2500000000\n");
        write_file(&root.join("hwmon0/in1_input"), "0\n");
        let sensors = read_hwmon_sensors_from(root);
        assert_eq!(sensors.len(), 3);
        let power = sensors
            .iter()
            .find(|s| s.kind == SensorKind::PowerW as i32)
            .expect("power");
        assert!((power.value - 35.0).abs() < 1e-9);
        assert_eq!(power.label, "GPU PPT");
        let voltage = sensors
            .iter()
            .find(|s| s.kind == SensorKind::VoltageV as i32)
            .expect("voltage");
        assert!((voltage.value - 12.0).abs() < 1e-9);
        let clock = sensors
            .iter()
            .find(|s| s.kind == SensorKind::ClockMhz as i32)
            .expect("clock");
        assert!((clock.value - 2500.0).abs() < 1e-9);

        let many = tempfile::tempdir().expect("temp dir");
        for index in 0..70 {
            let chip = many.path().join(format!("hwmon{index}"));
            write_file(&chip.join("name"), "k10temp\n");
            write_file(&chip.join("temp1_input"), "45000\n");
        }
        let capped = read_hwmon_sensors_from(many.path());
        assert_eq!(capped.len(), MAX_SENSORS);
        let mut ids: Vec<&str> = capped.iter().map(|s| s.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), MAX_SENSORS);
    }

    #[test]
    fn nvidia_csv_parses_first_gpu() {
        let gpu = parse_nvidia_smi_csv("48.03, 0, 37, 6144\n").expect("nvidia csv");
        assert_eq!(gpu.temp_c, Some(48.03));
        assert_eq!(gpu.utilization_percent, Some(0.0));
        assert_eq!(gpu.memory_used_bytes, Some(37 * 1024 * 1024));
        assert_eq!(gpu.memory_total_bytes, Some(6144 * 1024 * 1024));

        let sensor = nvidia_temp_sensor(&gpu).expect("nvidia temp sensor");
        assert_eq!(sensor.id, "linux:nvidia:temp");
        assert_eq!(sensor.label, "GPU Core");
        assert_eq!(sensor.group, "GPU");
        assert_eq!(sensor.kind, SensorKind::TemperatureC as i32);
        assert!((sensor.value - 48.03).abs() < 1e-9);
        assert!(sensor.label.contains("GPU") && sensor.label.to_uppercase().contains("CORE"));

        let multi =
            parse_nvidia_smi_csv("50.0, 10, 100, 1024\n60.0, 20, 200, 2048\n").expect("multi gpu");
        assert_eq!(multi.temp_c, Some(50.0));
        assert_eq!(multi.utilization_percent, Some(10.0));
        assert_eq!(multi.memory_used_bytes, Some(100 * 1024 * 1024));
        assert_eq!(multi.memory_total_bytes, Some(1024 * 1024 * 1024));

        let after_malformed =
            parse_nvidia_smi_csv("\ngarbage\nN/A, N/A, N/A, N/A\n51.5, 15, 50, 512\n")
                .expect("first valid line");
        assert_eq!(after_malformed.temp_c, Some(51.5));
        assert_eq!(after_malformed.utilization_percent, Some(15.0));
    }

    #[test]
    fn nvidia_csv_handles_na_garbage_and_invalid_fields() {
        assert!(parse_nvidia_smi_csv("[N/A], [N/A], [N/A], [N/A]\n").is_none());
        assert!(
            parse_nvidia_smi_csv(
                "[Not Supported], [Not Supported], [Not Supported], [Not Supported]\n"
            )
            .is_none()
        );
        assert!(parse_nvidia_smi_csv("garbage\nnot, a, gpu, line\n").is_none());
        assert!(parse_nvidia_smi_csv("").is_none());
        assert!(parse_nvidia_smi_csv("48.03, 0, 37\n").is_none());

        let partial = parse_nvidia_smi_csv("55.0, [N/A], [N/A], 8192\n").expect("partial");
        assert_eq!(partial.temp_c, Some(55.0));
        assert_eq!(partial.utilization_percent, None);
        assert_eq!(partial.memory_used_bytes, None);
        assert_eq!(partial.memory_total_bytes, None);

        // Out-of-range values are ignored per field.
        let invalid_fields = parse_nvidia_smi_csv("999, 120, 900, 6144\n").expect("valid mem");
        assert_eq!(invalid_fields.temp_c, None);
        assert_eq!(invalid_fields.utilization_percent, None);
        assert_eq!(invalid_fields.memory_used_bytes, Some(900 * 1024 * 1024));
        assert_eq!(invalid_fields.memory_total_bytes, Some(6144 * 1024 * 1024));

        let bad_mem = parse_nvidia_smi_csv("48.0, 5, 7000, 6144\n").expect("temp util");
        assert_eq!(bad_mem.memory_used_bytes, None);
        assert_eq!(bad_mem.memory_total_bytes, None);
    }

    #[test]
    fn a_gpu_line_with_power_draw_gives_the_watts() {
        let gpu = parse_nvidia_smi_csv("48.03, 0, 37, 6144, 23.45\n").expect("nvidia csv");
        assert_eq!(gpu.power_watts, Some(23.45));
        assert_eq!(gpu.temp_c, Some(48.03));
        assert_eq!(gpu.memory_total_bytes, Some(6144 * MIB));
    }

    #[test]
    fn a_gpu_line_without_power_draw_still_gives_the_rest() {
        let older = parse_nvidia_smi_csv("48.03, 0, 37, 6144\n").expect("four fields");
        assert_eq!(older.power_watts, None);
        assert_eq!(older.temp_c, Some(48.03));

        let not_known = parse_nvidia_smi_csv("48.03, 7, 37, 6144, [N/A]\n").expect("n/a power");
        assert_eq!(not_known.power_watts, None);
        assert_eq!(not_known.utilization_percent, Some(7.0));
        assert_eq!(not_known.memory_used_bytes, Some(37 * MIB));
    }

    #[test]
    fn a_power_draw_outside_the_plausible_range_is_left_out() {
        let too_big = parse_nvidia_smi_csv("48.03, 0, 37, 6144, 5000\n").expect("temp");
        assert_eq!(too_big.power_watts, None);
        assert_eq!(too_big.temp_c, Some(48.03));
        let too_small = parse_nvidia_smi_csv("48.03, 0, 37, 6144, 0.05\n").expect("temp");
        assert_eq!(too_small.power_watts, None);
    }

    #[tokio::test]
    async fn nvidia_command_success_failure_and_timeout_are_best_effort() {
        let parsed = read_nvidia_gpu_with("echo", &["48.03, 0, 37, 6144"], Duration::from_secs(1))
            .await
            .expect("echo output parses");
        assert_eq!(parsed.temp_c, Some(48.03));
        assert_eq!(parsed.utilization_percent, Some(0.0));

        assert!(
            read_nvidia_gpu_with(
                "deck-definitely-missing-nvidia-smi",
                &NVIDIA_QUERY_ARGS,
                Duration::from_millis(200),
            )
            .await
            .is_none()
        );
        assert!(
            read_nvidia_gpu_with("false", &[], Duration::from_millis(200))
                .await
                .is_none()
        );
        assert!(
            read_nvidia_gpu_with("echo", &["garbage"], Duration::from_millis(200))
                .await
                .is_none()
        );

        let started = std::time::Instant::now();
        assert!(
            read_nvidia_gpu_with("sleep", &["5"], Duration::from_millis(50))
                .await
                .is_none()
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
