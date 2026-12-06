//! Temperature and fan sensors from hwmon (`/sys/class/hwmon`).
//!
//! Values are reported exactly as the driver exposes them. A missing sensor is absent from the
//! list; nothing is estimated. Thresholds (`temp*_max`, `temp*_crit`) are reported only when the
//! driver provides them.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct TemperatureReading {
    /// hwmon chip name (`coretemp`, `k10temp`, `nvme`, `amdgpu`, `acpitz`, …).
    pub chip: String,
    /// `temp*_label` when present, otherwise `tempN`.
    pub label: String,
    pub celsius: f32,
    pub high: Option<f32>,
    pub critical: Option<f32>,
}

impl TemperatureReading {
    /// Whether the reading is at or above the driver's own high or critical threshold.
    pub fn is_alarming(&self) -> bool {
        self.high
            .is_some_and(|high| high > 0.0 && self.celsius >= high)
            || self
                .critical
                .is_some_and(|crit| crit > 0.0 && self.celsius >= crit)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FanReading {
    pub chip: String,
    pub label: String,
    pub rpm: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SensorSnapshot {
    pub temperatures: Vec<TemperatureReading>,
    pub fans: Vec<FanReading>,
}

impl SensorSnapshot {
    /// The CPU package temperature, from the chip that reports it on this platform.
    pub fn cpu_package(&self) -> Option<&TemperatureReading> {
        let by = |chip: &str, labels: &[&str]| {
            self.temperatures.iter().find(|t| {
                t.chip == chip && (labels.is_empty() || labels.iter().any(|l| t.label == *l))
            })
        };
        by("coretemp", &["Package id 0"])
            .or_else(|| by("k10temp", &["Tctl", "Tdie"]))
            .or_else(|| by("zenpower", &["Tdie", "Tctl"]))
            .or_else(|| by("cpu_thermal", &[]))
            .or_else(|| by("coretemp", &[]))
            .or_else(|| by("k10temp", &[]))
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

/// A driver threshold in °C, or `None` when it is not a real limit. NVMe reports an unset
/// threshold as 0xFFFF K (65261.85 °C); no sensor has a meaningful limit outside -60…300 °C.
fn read_threshold(path: &Path) -> Option<f32> {
    read_milli(path).filter(|celsius| (-60.0..=300.0).contains(celsius))
}

fn read_milli(path: &Path) -> Option<f32> {
    read_trimmed(path)?
        .parse::<i64>()
        .ok()
        .map(|v| v as f32 / 1000.0)
}

/// Read every hwmon chip below `root` (`/sys/class/hwmon` in production).
pub fn read_in(root: &Path) -> SensorSnapshot {
    let mut snapshot = SensorSnapshot::default();
    let Ok(entries) = std::fs::read_dir(root) else {
        return snapshot;
    };
    let mut chips: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    chips.sort();
    for chip_dir in chips {
        let chip = read_trimmed(&chip_dir.join("name")).unwrap_or_else(|| "unknown".into());
        let Ok(files) = std::fs::read_dir(&chip_dir) else {
            continue;
        };
        let mut names: Vec<String> = files
            .flatten()
            .map(|f| f.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        for name in names {
            if let Some(index) = name
                .strip_prefix("temp")
                .and_then(|rest| rest.strip_suffix("_input"))
            {
                let Some(celsius) = read_milli(&chip_dir.join(&name)) else {
                    continue;
                };
                let label = read_trimmed(&chip_dir.join(format!("temp{index}_label")))
                    .unwrap_or_else(|| format!("temp{index}"));
                snapshot.temperatures.push(TemperatureReading {
                    chip: chip.clone(),
                    label,
                    celsius,
                    high: read_threshold(&chip_dir.join(format!("temp{index}_max"))),
                    critical: read_threshold(&chip_dir.join(format!("temp{index}_crit"))),
                });
            } else if let Some(index) = name
                .strip_prefix("fan")
                .and_then(|rest| rest.strip_suffix("_input"))
            {
                let Some(rpm) = read_trimmed(&chip_dir.join(&name)).and_then(|v| v.parse().ok())
                else {
                    continue;
                };
                let label = read_trimmed(&chip_dir.join(format!("fan{index}_label")))
                    .unwrap_or_else(|| format!("fan{index}"));
                snapshot.fans.push(FanReading {
                    chip: chip.clone(),
                    label,
                    rpm,
                });
            }
        }
    }
    snapshot
}

pub fn read() -> SensorSnapshot {
    read_in(Path::new("/sys/class/hwmon"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn chip(root: &Path, dir: &str, name: &str, files: &[(&str, &str)]) {
        let path = root.join(dir);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("name"), format!("{name}\n")).unwrap();
        for (file, value) in files {
            fs::write(path.join(file), format!("{value}\n")).unwrap();
        }
    }

    #[test]
    fn coretemp_package_and_thresholds_are_read() {
        let dir = tempfile::tempdir().unwrap();
        chip(
            dir.path(),
            "hwmon4",
            "coretemp",
            &[
                ("temp1_input", "61000"),
                ("temp1_label", "Package id 0"),
                ("temp1_max", "100000"),
                ("temp1_crit", "100000"),
                ("temp2_input", "55000"),
                ("temp2_label", "Core 0"),
            ],
        );
        chip(dir.path(), "hwmon2", "nvme", &[("temp1_input", "38850")]);
        let snapshot = read_in(dir.path());
        assert_eq!(snapshot.temperatures.len(), 3);
        let package = snapshot.cpu_package().expect("package");
        assert_eq!(package.celsius, 61.0);
        assert_eq!(package.high, Some(100.0));
        assert!(!package.is_alarming());
    }

    #[test]
    fn an_unset_nvme_threshold_is_not_reported_as_a_limit() {
        let dir = tempfile::tempdir().unwrap();
        // Captured from a Samsung 980 PRO: Sensor 1 has no threshold set (0xFFFF K).
        chip(
            dir.path(),
            "hwmon4",
            "nvme",
            &[
                ("temp1_input", "40850"),
                ("temp1_label", "Composite"),
                ("temp1_max", "81850"),
                ("temp1_crit", "84850"),
                ("temp2_input", "39850"),
                ("temp2_label", "Sensor 1"),
                ("temp2_max", "65261850"),
            ],
        );
        let snapshot = read_in(dir.path());
        let by = |label: &str| {
            snapshot
                .temperatures
                .iter()
                .find(|t| t.label == label)
                .unwrap()
        };
        assert_eq!(by("Composite").high, Some(81.85));
        assert_eq!(by("Composite").critical, Some(84.85));
        assert_eq!(
            by("Sensor 1").high,
            None,
            "an unset threshold is not a limit"
        );
    }

    #[test]
    fn amd_tctl_is_the_package_temperature() {
        let dir = tempfile::tempdir().unwrap();
        chip(
            dir.path(),
            "hwmon1",
            "k10temp",
            &[("temp1_input", "72500"), ("temp1_label", "Tctl")],
        );
        let snapshot = read_in(dir.path());
        assert_eq!(snapshot.cpu_package().map(|t| t.celsius), Some(72.5));
    }

    #[test]
    fn a_reading_at_its_critical_threshold_is_alarming() {
        let reading = TemperatureReading {
            chip: "x".into(),
            label: "y".into(),
            celsius: 95.0,
            high: None,
            critical: Some(95.0),
        };
        assert!(reading.is_alarming());
    }

    #[test]
    fn fans_are_read() {
        let dir = tempfile::tempdir().unwrap();
        chip(dir.path(), "hwmon7", "thinkpad", &[("fan1_input", "2300")]);
        let snapshot = read_in(dir.path());
        assert_eq!(snapshot.fans[0].rpm, 2300);
        assert_eq!(snapshot.fans[0].label, "fan1");
    }
}
