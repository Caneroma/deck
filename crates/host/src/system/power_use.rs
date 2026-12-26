//! The PC's power on Linux: the watts of the processor and of a graphics card,
//! and the battery of a PC that has one of its own.
//!
//! Read from sysfs only. The roots are parameters, so the tests use temporary
//! folders. A desktop has no battery, and nothing about one is reported for it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use deck_protocol::{BatteryReading, BatteryState, PowerReadings};

use super::linux::{POWER_MAX_WATTS, POWER_MIN_WATTS, read_trimmed};

/// The battery is read at most this often.
const BATTERY_EVERY: Duration = Duration::from_secs(5);
/// Time left is only worked out from at least this much power.
const MIN_WATTS_FOR_TIME_LEFT: f64 = 0.5;
/// More time left than this is not believed.
const MAX_SECONDS_LEFT: f64 = 24.0 * 3600.0;
/// The drivers count in micro units: micro-watts, micro-amp-hours, micro-volts.
const MICRO: f64 = 1_000_000.0;

/// The power readings of one sample.
///
/// `graphics_asleep` is the state of the NVIDIA card as the caller found it, and
/// `nvidia_watts` its draw when it was asked. NVIDIA wins over a card of the AMD
/// driver when both exist, as it does for the load.
pub fn power_readings(
    hwmon_root: &Path,
    battery: &mut BatteryReader,
    now: Instant,
    graphics_asleep: bool,
    nvidia_watts: Option<f64>,
) -> PowerReadings {
    let (processor_watts, own_card_watts) = amd_watts(hwmon_root);
    let graphics_watts = if graphics_asleep {
        None
    } else {
        nvidia_watts.or(own_card_watts)
    };
    PowerReadings {
        processor_watts,
        graphics_watts,
        graphics_asleep,
        battery: battery.read(now),
    }
}

/// The watts of the processor (a chip with its graphics built in) and of a graphics
/// card of its own, from the sensors of the `amdgpu` driver. The first chip of each
/// kind that gives a plausible reading is used.
pub fn amd_watts(hwmon_root: &Path) -> (Option<f64>, Option<f64>) {
    let mut processor = None;
    let mut own_card = None;
    for dir in sorted_dirs(hwmon_root) {
        if read_trimmed(&dir.join("name")).as_deref() != Some("amdgpu") {
            continue;
        }
        let Some(watts) = hwmon_watts(&dir) else {
            continue;
        };
        if built_in(&dir.join("device")) {
            processor.get_or_insert(watts);
        } else {
            own_card.get_or_insert(watts);
        }
    }
    (processor, own_card)
}

fn hwmon_watts(dir: &Path) -> Option<f64> {
    let micro =
        read_f64(&dir.join("power1_average")).or_else(|| read_f64(&dir.join("power1_input")))?;
    plausible(micro / MICRO)
}

/// A chip is built into the processor when another function of the same PCI slot is a
/// processing controller (class `0x1080…`). Such a chip reports the watts of the whole
/// chip. A card of its own has no such neighbour.
fn built_in(device: &Path) -> bool {
    let Ok(real) = fs::canonicalize(device) else {
        return false;
    };
    let Some(name) = real.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let Some((slot, _function)) = name.rsplit_once('.') else {
        return false;
    };
    let Some(bus) = real.parent() else {
        return false;
    };
    let Ok(entries) = fs::read_dir(bus) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let other = entry.file_name();
        let Some(other) = other.to_str() else {
            return false;
        };
        other != name
            && other
                .rsplit_once('.')
                .is_some_and(|(other_slot, _)| other_slot == slot)
            && read_trimmed(&entry.path().join("class"))
                .is_some_and(|class| class.starts_with("0x1080"))
    })
}

/// The battery of the PC, read at most every five seconds. A call in between gives the
/// reading of the last read, so a reading is never older than the interval.
pub struct BatteryReader {
    root: PathBuf,
    last: Option<(Instant, Option<BatteryReading>)>,
}

impl BatteryReader {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            last: None,
        }
    }

    pub fn read(&mut self, now: Instant) -> Option<BatteryReading> {
        if let Some((at, reading)) = &self.last
            && now.saturating_duration_since(*at) < BATTERY_EVERY
        {
            return *reading;
        }
        let reading = read_battery(&self.root);
        self.last = Some((now, reading));
        reading
    }
}

/// One battery of the system, in micro units (energy in micro-watt-hours, power in watts).
#[derive(Default)]
struct Cell {
    now: Option<f64>,
    full: Option<f64>,
    design: Option<f64>,
    percent: f64,
    watts: Option<f64>,
    status: String,
}

/// The batteries of the system, added up into one reading. None when there is none.
fn read_battery(root: &Path) -> Option<BatteryReading> {
    let cells: Vec<Cell> = sorted_dirs(root)
        .iter()
        .filter_map(|dir| read_cell(dir))
        .collect();
    if cells.is_empty() {
        return None;
    }

    let energy_known = cells
        .iter()
        .all(|cell| cell.now.is_some() && cell.full.is_some());
    let now_total = energy_known.then(|| cells.iter().filter_map(|cell| cell.now).sum::<f64>());
    let full_total = energy_known.then(|| cells.iter().filter_map(|cell| cell.full).sum::<f64>());
    let percent = match (now_total, full_total) {
        (Some(now), Some(full)) if full > 0.0 => now / full * 100.0,
        _ => cells.iter().map(|cell| cell.percent).sum::<f64>() / cells.len() as f64,
    }
    .clamp(0.0, 100.0);

    let watts = if cells.iter().all(|cell| cell.watts.is_some()) {
        plausible(cells.iter().filter_map(|cell| cell.watts).sum())
    } else {
        None
    };
    let state = state_of(&cells);

    let seconds_left = match (state, watts, now_total) {
        (BatteryState::Discharging, Some(watts), Some(now)) if watts >= MIN_WATTS_FOR_TIME_LEFT => {
            let seconds = now / MICRO / watts * 3600.0;
            (seconds.is_finite() && seconds <= MAX_SECONDS_LEFT).then_some(seconds as u64)
        }
        _ => None,
    };

    let health_known = cells.iter().all(|cell| {
        cell.full.is_some_and(|full| full > 0.0) && cell.design.is_some_and(|design| design > 0.0)
    });
    let health_percent = health_known.then(|| {
        let full: f64 = cells.iter().filter_map(|cell| cell.full).sum();
        let design: f64 = cells.iter().filter_map(|cell| cell.design).sum();
        (full / design * 100.0).min(100.0)
    });

    Some(BatteryReading {
        percent,
        state: state as i32,
        watts,
        seconds_left,
        health_percent,
    })
}

/// A battery counts when it is a battery of the system (no `scope` other than `System`)
/// and present. A mouse, a headset or a UPS does not.
fn read_cell(dir: &Path) -> Option<Cell> {
    if read_trimmed(&dir.join("type")).as_deref() != Some("Battery") {
        return None;
    }
    if read_trimmed(&dir.join("scope")).is_some_and(|scope| scope != "System") {
        return None;
    }
    if read_trimmed(&dir.join("present")).as_deref() == Some("0") {
        return None;
    }

    let volts = read_f64(&dir.join("voltage_now")).map(|micro| micro / MICRO);
    // Energy in micro-watt-hours: given directly, or as charge (µAh) times voltage.
    let energy = |energy_file: &str, charge_file: &str| {
        read_f64(&dir.join(energy_file)).or_else(|| {
            read_f64(&dir.join(charge_file))
                .zip(volts)
                .map(|(charge, volts)| charge * volts)
        })
    };
    let now = energy("energy_now", "charge_now");
    let full = energy("energy_full", "charge_full");
    let design = energy("energy_full_design", "charge_full_design");

    let percent = match (now, full) {
        (Some(now), Some(full)) if full > 0.0 => now / full * 100.0,
        _ => read_f64(&dir.join("capacity"))?,
    };

    // Watts: given directly, or as current (µA) times voltage (µV = µW).
    let watts = read_f64(&dir.join("power_now"))
        .map(|micro| micro / MICRO)
        .or_else(|| {
            read_f64(&dir.join("current_now"))
                .zip(volts)
                .map(|(current, volts)| current * volts / MICRO)
        })
        .map(f64::abs);

    Some(Cell {
        now,
        full,
        design,
        percent: percent.clamp(0.0, 100.0),
        watts,
        status: read_trimmed(&dir.join("status")).unwrap_or_default(),
    })
}

/// Discharging wins over charging, charging over full; anything else is idle.
fn state_of(cells: &[Cell]) -> BatteryState {
    let any = |word: &str| cells.iter().any(|cell| cell.status == word);
    if any("Discharging") {
        BatteryState::Discharging
    } else if any("Charging") {
        BatteryState::Charging
    } else if any("Full") {
        BatteryState::Full
    } else {
        BatteryState::Idle
    }
}

fn plausible(watts: f64) -> Option<f64> {
    (POWER_MIN_WATTS..=POWER_MAX_WATTS)
        .contains(&watts)
        .then_some(watts)
}

fn read_f64(path: &Path) -> Option<f64> {
    read_trimmed(path)?
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// The entries of a folder that are folders, in name order.
fn sorted_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(read_dir) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = read_dir
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("create folders");
        fs::write(path, text).expect("write fixture file");
    }

    /// A battery folder with the given files (`type` and `present` are added unless given).
    fn battery(root: &Path, name: &str, files: &[(&str, &str)]) {
        let dir = root.join(name);
        if !files.iter().any(|(file, _)| *file == "type") {
            write(&dir.join("type"), "Battery\n");
        }
        for (file, text) in files {
            write(&dir.join(file), &format!("{text}\n"));
        }
    }

    /// A PCI function with its class code, in the bus folder `devices`.
    fn pci_function(devices: &Path, address: &str, class: &str) -> PathBuf {
        let dir = devices.join(address);
        write(&dir.join("class"), &format!("{class}\n"));
        dir
    }

    /// An `amdgpu` hwmon folder whose card is the PCI function `device`.
    fn amd_chip(hwmon: &Path, number: usize, device: &Path, files: &[(&str, &str)]) {
        let dir = hwmon.join(format!("hwmon{number}"));
        write(&dir.join("name"), "amdgpu\n");
        symlink(device, dir.join("device")).expect("device link");
        for (file, text) in files {
            write(&dir.join(file), &format!("{text}\n"));
        }
    }

    #[test]
    fn the_built_in_graphics_report_the_processor() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let devices = tmp.path().join("devices");
        let hwmon = tmp.path().join("hwmon");
        let chip = pci_function(&devices, "0000:c4:00.0", "0x030000");
        pci_function(&devices, "0000:c4:00.6", "0x108000");
        amd_chip(&hwmon, 0, &chip, &[("power1_average", "14500000")]);

        assert_eq!(amd_watts(&hwmon), (Some(14.5), None));
    }

    #[test]
    fn a_card_of_its_own_reports_the_graphics() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let devices = tmp.path().join("devices");
        let hwmon = tmp.path().join("hwmon");
        let card = pci_function(&devices, "0000:01:00.0", "0x030000");
        pci_function(&devices, "0000:01:00.1", "0x040300");
        amd_chip(&hwmon, 0, &card, &[("power1_input", "85000000")]);

        assert_eq!(amd_watts(&hwmon), (None, Some(85.0)));
    }

    #[test]
    fn the_average_power_is_read_before_the_instant_one() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let devices = tmp.path().join("devices");
        let hwmon = tmp.path().join("hwmon");
        let card = pci_function(&devices, "0000:01:00.0", "0x030000");
        amd_chip(
            &hwmon,
            0,
            &card,
            &[("power1_average", "30000000"), ("power1_input", "99000000")],
        );

        assert_eq!(amd_watts(&hwmon), (None, Some(30.0)));
    }

    #[test]
    fn the_first_built_in_chip_is_the_processor() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let devices = tmp.path().join("devices");
        let hwmon = tmp.path().join("hwmon");
        let chip = pci_function(&devices, "0000:c4:00.0", "0x030000");
        pci_function(&devices, "0000:c4:00.6", "0x108000");
        amd_chip(&hwmon, 0, &chip, &[("power1_average", "14500000")]);
        amd_chip(&hwmon, 1, &chip, &[("power1_average", "9000000")]);

        assert_eq!(amd_watts(&hwmon), (Some(14.5), None));
    }

    #[test]
    fn a_power_reading_outside_the_plausible_range_is_left_out() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let devices = tmp.path().join("devices");
        let hwmon = tmp.path().join("hwmon");
        let card = pci_function(&devices, "0000:01:00.0", "0x030000");
        amd_chip(&hwmon, 0, &card, &[("power1_average", "2000000000")]);
        assert_eq!(amd_watts(&hwmon), (None, None));

        let tiny = tmp.path().join("tiny");
        amd_chip(&tiny, 0, &card, &[("power1_average", "50000")]);
        assert_eq!(amd_watts(&tiny), (None, None));
    }

    #[test]
    fn nvidia_watts_win_when_both_cards_report() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let devices = tmp.path().join("devices");
        let hwmon = tmp.path().join("hwmon");
        let card = pci_function(&devices, "0000:01:00.0", "0x030000");
        amd_chip(&hwmon, 0, &card, &[("power1_input", "20000000")]);
        let mut battery_reader = BatteryReader::new(tmp.path().join("no-battery"));

        let readings = power_readings(
            &hwmon,
            &mut battery_reader,
            Instant::now(),
            false,
            Some(35.0),
        );
        assert_eq!(readings.graphics_watts, Some(35.0));
        assert!(!readings.graphics_asleep);
    }

    #[test]
    fn a_sleeping_card_has_no_graphics_watts() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let devices = tmp.path().join("devices");
        let hwmon = tmp.path().join("hwmon");
        let card = pci_function(&devices, "0000:01:00.0", "0x030000");
        amd_chip(&hwmon, 0, &card, &[("power1_input", "20000000")]);
        let mut battery_reader = BatteryReader::new(tmp.path().join("no-battery"));

        let readings = power_readings(&hwmon, &mut battery_reader, Instant::now(), true, Some(9.0));
        assert_eq!(readings.graphics_watts, None);
        assert!(readings.graphics_asleep);
    }

    #[test]
    fn a_pc_without_sensors_or_battery_reports_no_watts() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let mut battery_reader = BatteryReader::new(tmp.path().join("missing"));

        let readings = power_readings(
            &tmp.path().join("missing-hwmon"),
            &mut battery_reader,
            Instant::now(),
            false,
            None,
        );
        assert_eq!(readings, PowerReadings::default());
    }

    #[test]
    fn a_desktop_has_no_battery() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(&supply, "AC", &[("type", "Mains"), ("online", "1")]);

        assert_eq!(read_battery(&supply), None);
        assert_eq!(read_battery(&tmp.path().join("missing")), None);
    }

    #[test]
    fn a_mouse_battery_does_not_make_a_laptop() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "hidpp_battery_0",
            &[
                ("scope", "Device"),
                ("capacity", "80"),
                ("status", "Discharging"),
            ],
        );

        assert_eq!(read_battery(&supply), None);
    }

    #[test]
    fn a_ups_does_not_make_a_laptop() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "ups0",
            &[("type", "UPS"), ("capacity", "100"), ("status", "Charging")],
        );

        assert_eq!(read_battery(&supply), None);
    }

    #[test]
    fn an_absent_battery_does_not_count() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(&supply, "BAT1", &[("present", "0"), ("capacity", "50")]);

        assert_eq!(read_battery(&supply), None);
    }

    #[test]
    fn two_batteries_count_as_one() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "BAT0",
            &[
                ("status", "Discharging"),
                ("energy_now", "20000000"),
                ("energy_full", "40000000"),
                ("power_now", "18000000"),
            ],
        );
        battery(
            &supply,
            "BAT1",
            &[
                ("status", "Discharging"),
                ("energy_now", "30000000"),
                ("energy_full", "60000000"),
                ("power_now", "3000000"),
            ],
        );

        let reading = read_battery(&supply).expect("one reading for both");
        assert_eq!(reading.percent, 50.0);
        assert_eq!(reading.watts, Some(21.0));
        assert_eq!(reading.state, BatteryState::Discharging as i32);
        // 50 Wh left at 21 W: 50 / 21 hours, cut to whole seconds.
        assert_eq!(reading.seconds_left, Some(8_571));
    }

    #[test]
    fn a_battery_given_as_charge_and_current_is_converted() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "BAT0",
            &[
                ("status", "Discharging"),
                ("voltage_now", "12000000"),
                ("charge_now", "3000000"),
                ("charge_full", "6000000"),
                ("charge_full_design", "7500000"),
                ("current_now", "1500000"),
            ],
        );

        let reading = read_battery(&supply).expect("battery");
        assert_eq!(reading.percent, 50.0);
        assert_eq!(reading.watts, Some(18.0));
        assert_eq!(reading.seconds_left, Some(7_200));
        let health = reading.health_percent.expect("health");
        assert!((health - 80.0).abs() < 1e-6, "health was {health}");
    }

    #[test]
    fn the_capacity_is_used_when_the_energy_is_missing() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(&supply, "BAT0", &[("status", "Full"), ("capacity", "73")]);

        let reading = read_battery(&supply).expect("battery");
        assert_eq!(reading.percent, 73.0);
        assert_eq!(reading.watts, None);
        assert_eq!(reading.health_percent, None);
    }

    #[test]
    fn the_status_words_become_the_state() {
        let cases = [
            ("Charging", BatteryState::Charging),
            ("Discharging", BatteryState::Discharging),
            ("Full", BatteryState::Full),
            ("Not charging", BatteryState::Idle),
            ("Unknown", BatteryState::Idle),
        ];
        for (status, expected) in cases {
            let tmp = tempfile::tempdir().expect("temp dir");
            let supply = tmp.path().join("supply");
            battery(&supply, "BAT0", &[("status", status), ("capacity", "50")]);

            let reading = read_battery(&supply).expect("battery");
            assert_eq!(reading.state, expected as i32, "status {status}");
        }
    }

    #[test]
    fn a_negative_power_counts_as_positive_and_a_tiny_one_is_empty() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "BAT0",
            &[
                ("status", "Charging"),
                ("capacity", "50"),
                ("power_now", "-18000000"),
            ],
        );
        assert_eq!(read_battery(&supply).expect("battery").watts, Some(18.0));

        battery(
            &supply,
            "BAT0",
            &[
                ("status", "Charging"),
                ("capacity", "50"),
                ("power_now", "50000"),
            ],
        );
        assert_eq!(read_battery(&supply).expect("battery").watts, None);
    }

    #[test]
    fn the_time_left_is_only_shown_while_discharging_from_half_a_watt() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        let base = [("energy_now", "20000000"), ("energy_full", "40000000")];

        let mut charging = base.to_vec();
        charging.extend([("status", "Charging"), ("power_now", "18000000")]);
        battery(&supply, "BAT0", &charging);
        assert_eq!(read_battery(&supply).expect("battery").seconds_left, None);

        let mut slow = base.to_vec();
        slow.extend([("status", "Discharging"), ("power_now", "400000")]);
        battery(&supply, "BAT0", &slow);
        assert_eq!(read_battery(&supply).expect("battery").seconds_left, None);

        let mut enough = base.to_vec();
        enough.extend([("status", "Discharging"), ("power_now", "2000000")]);
        battery(&supply, "BAT0", &enough);
        // 20 Wh left at 2 W: ten hours.
        assert_eq!(
            read_battery(&supply).expect("battery").seconds_left,
            Some(36_000)
        );
    }

    #[test]
    fn a_time_left_of_more_than_a_day_is_left_out() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "BAT0",
            &[
                ("status", "Discharging"),
                ("energy_now", "50000000"),
                ("energy_full", "60000000"),
                ("power_now", "500000"),
            ],
        );

        assert_eq!(read_battery(&supply).expect("battery").seconds_left, None);
    }

    #[test]
    fn health_is_full_against_design_capped_at_100() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "BAT0",
            &[
                ("status", "Full"),
                ("energy_now", "40000000"),
                ("energy_full", "40000000"),
                ("energy_full_design", "50000000"),
            ],
        );
        assert_eq!(
            read_battery(&supply).expect("battery").health_percent,
            Some(80.0)
        );

        battery(
            &supply,
            "BAT0",
            &[
                ("energy_full", "55000000"),
                ("energy_full_design", "50000000"),
            ],
        );
        assert_eq!(
            read_battery(&supply).expect("battery").health_percent,
            Some(100.0)
        );
    }

    #[test]
    fn health_without_a_design_capacity_is_left_out() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "BAT0",
            &[
                ("status", "Full"),
                ("energy_now", "40000000"),
                ("energy_full", "40000000"),
                ("energy_full_design", "0"),
            ],
        );

        assert_eq!(read_battery(&supply).expect("battery").health_percent, None);
    }

    #[test]
    fn the_battery_is_read_at_most_every_five_seconds() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let supply = tmp.path().join("supply");
        battery(
            &supply,
            "BAT0",
            &[
                ("status", "Discharging"),
                ("energy_now", "20000000"),
                ("energy_full", "40000000"),
            ],
        );
        let mut reader = BatteryReader::new(&supply);
        let start = Instant::now();

        assert_eq!(reader.read(start).expect("battery").percent, 50.0);
        battery(&supply, "BAT0", &[("energy_now", "30000000")]);
        assert_eq!(
            reader
                .read(start + Duration::from_secs(1))
                .expect("battery")
                .percent,
            50.0
        );
        assert_eq!(
            reader
                .read(start + Duration::from_secs(5))
                .expect("battery")
                .percent,
            75.0
        );
    }
}
