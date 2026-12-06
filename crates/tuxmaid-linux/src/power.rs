//! Batteries and AC adapters from `/sys/class/power_supply`.
//!
//! Battery health is reported as full-charge capacity divided by design capacity only when the
//! driver exposes both in the same unit (energy in µWh or charge in µAh). Otherwise it is `None`;
//! TuxMaid never guesses a health percentage.

use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryInfo {
    pub name: String,
    /// `Charging`, `Discharging`, `Full`, `Not charging`, `Unknown`.
    pub status: Option<String>,
    pub capacity_percent: Option<u8>,
    /// Full-charge capacity as a percentage of design capacity.
    pub health_percent: Option<f32>,
    pub cycle_count: Option<u32>,
    /// Instantaneous power draw or charge rate in watts.
    pub power_watts: Option<f32>,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub technology: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerSnapshot {
    pub batteries: Vec<BatteryInfo>,
    /// Whether any mains adapter reports `online=1`; `None` without an adapter entry.
    pub on_ac: Option<bool>,
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trimmed(path)?.parse().ok()
}

fn ratio(full: Option<u64>, design: Option<u64>) -> Option<f32> {
    match (full, design) {
        (Some(full), Some(design)) if design > 0 && full > 0 => {
            Some((full as f64 / design as f64 * 100.0) as f32)
        }
        _ => None,
    }
}

fn read_battery(dir: &Path, name: String) -> BatteryInfo {
    let health = ratio(
        read_u64(&dir.join("energy_full")),
        read_u64(&dir.join("energy_full_design")),
    )
    .or_else(|| {
        ratio(
            read_u64(&dir.join("charge_full")),
            read_u64(&dir.join("charge_full_design")),
        )
    });
    let power = read_u64(&dir.join("power_now"))
        .map(|uw| uw as f32 / 1_000_000.0)
        .or_else(|| {
            match (
                read_u64(&dir.join("current_now")),
                read_u64(&dir.join("voltage_now")),
            ) {
                (Some(ua), Some(uv)) => Some((ua as f64 * uv as f64 / 1e12) as f32),
                _ => None,
            }
        });
    BatteryInfo {
        name,
        status: read_trimmed(&dir.join("status")),
        capacity_percent: read_u64(&dir.join("capacity")).map(|v| v.min(100) as u8),
        health_percent: health,
        // Some firmware reports 0 cycles when it does not count them.
        cycle_count: read_u64(&dir.join("cycle_count"))
            .filter(|c| *c > 0)
            .map(|c| c as u32),
        power_watts: power.filter(|w| *w > 0.0),
        manufacturer: read_trimmed(&dir.join("manufacturer")),
        model: read_trimmed(&dir.join("model_name")),
        technology: read_trimmed(&dir.join("technology")),
    }
}

pub fn read_in(root: &Path) -> PowerSnapshot {
    let mut snapshot = PowerSnapshot::default();
    let Ok(entries) = std::fs::read_dir(root) else {
        return snapshot;
    };
    let mut dirs: Vec<_> = entries.flatten().collect();
    dirs.sort_by_key(|e| e.file_name());
    for entry in dirs {
        let dir = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        match read_trimmed(&dir.join("type")).as_deref() {
            Some("Battery") => {
                // Peripheral batteries (mice, headsets) report `scope=Device`.
                if read_trimmed(&dir.join("scope")).as_deref() == Some("Device") {
                    continue;
                }
                snapshot.batteries.push(read_battery(&dir, name));
            }
            Some("Mains") => {
                let online = read_u64(&dir.join("online")) == Some(1);
                snapshot.on_ac = Some(snapshot.on_ac.unwrap_or(false) || online);
            }
            _ => {}
        }
    }
    snapshot
}

pub fn read() -> PowerSnapshot {
    read_in(Path::new("/sys/class/power_supply"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn supply(root: &Path, name: &str, files: &[(&str, &str)]) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        for (file, value) in files {
            fs::write(dir.join(file), format!("{value}\n")).unwrap();
        }
    }

    #[test]
    fn energy_based_battery_health_and_power() {
        let dir = tempfile::tempdir().unwrap();
        supply(
            dir.path(),
            "BAT0",
            &[
                ("type", "Battery"),
                ("status", "Discharging"),
                ("capacity", "76"),
                ("energy_full", "45600000"),
                ("energy_full_design", "57000000"),
                ("power_now", "9500000"),
                ("cycle_count", "312"),
            ],
        );
        supply(dir.path(), "AC", &[("type", "Mains"), ("online", "0")]);
        let snapshot = read_in(dir.path());
        let battery = &snapshot.batteries[0];
        assert_eq!(battery.capacity_percent, Some(76));
        assert_eq!(battery.health_percent.map(|h| h.round()), Some(80.0));
        assert_eq!(battery.power_watts, Some(9.5));
        assert_eq!(battery.cycle_count, Some(312));
        assert_eq!(snapshot.on_ac, Some(false));
    }

    #[test]
    fn health_is_unknown_without_a_design_capacity() {
        let dir = tempfile::tempdir().unwrap();
        supply(
            dir.path(),
            "BAT1",
            &[
                ("type", "Battery"),
                ("charge_full", "4000000"),
                ("cycle_count", "0"),
            ],
        );
        let battery = &read_in(dir.path()).batteries[0];
        assert_eq!(battery.health_percent, None);
        assert_eq!(battery.cycle_count, None, "0 cycles means not counted");
    }

    #[test]
    fn peripheral_batteries_are_not_system_batteries() {
        let dir = tempfile::tempdir().unwrap();
        supply(
            dir.path(),
            "hidpp_battery_0",
            &[("type", "Battery"), ("scope", "Device"), ("capacity", "40")],
        );
        assert!(read_in(dir.path()).batteries.is_empty());
    }
}
