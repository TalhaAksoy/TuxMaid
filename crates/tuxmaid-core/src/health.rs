//! Hardware and system health warnings derived from measured values only.
//!
//! Every warning is traceable to a reading and a stated threshold. Temperature warnings use the
//! driver's own `max`/`crit` thresholds; TuxMaid does not invent a "too hot" number for hardware
//! it does not know. Nothing here produces an aggregate "health score".

use tuxmaid_linux::power::PowerSnapshot;
use tuxmaid_linux::procfs::MemInfo;
use tuxmaid_linux::sensors::SensorSnapshot;
use tuxmaid_linux::storage::FilesystemUsage;
use tuxmaid_linux::udisks::{DriveHealth, DriveSmart};

/// Filesystem fill level that is worth a warning.
pub const FILESYSTEM_WARNING_FRACTION: f32 = 0.90;
/// Filesystem fill level at which writes are likely to fail soon.
pub const FILESYSTEM_CRITICAL_FRACTION: f32 = 0.97;
/// Battery full-charge capacity below this share of design capacity is reported.
pub const BATTERY_WEAR_PERCENT: f32 = 80.0;
/// Available memory below this share of total, together with heavy swap use, is memory pressure.
pub const MEMORY_PRESSURE_AVAILABLE_FRACTION: f32 = 0.10;
pub const MEMORY_PRESSURE_SWAP_FRACTION: f32 = 0.50;
/// NVMe "percentage used" (vendor endurance estimate) at which wear is reported.
pub const NVME_WEAR_PERCENT: u8 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

#[derive(Clone, Debug, PartialEq)]
pub enum HealthWarning {
    FilesystemNearlyFull {
        mount_point: String,
        used_fraction: f32,
        severity: Severity,
    },
    TemperatureAtThreshold {
        chip: String,
        label: String,
        celsius: f32,
        threshold: f32,
    },
    BatteryWorn {
        battery: String,
        health_percent: f32,
    },
    MemoryPressure {
        available_fraction: f32,
        swap_used_fraction: f32,
    },
    /// The drive itself raised a critical warning or a failing SMART assessment.
    DriveFailing { drive: String, reasons: Vec<String> },
    /// Media/data-integrity errors or reallocated (bad) sectors were recorded.
    DriveErrors { drive: String, count: u64 },
    /// Available spare at or below the vendor's threshold.
    DriveSpareLow {
        drive: String,
        spare: u8,
        threshold: u8,
    },
    /// Vendor endurance estimate at or above `NVME_WEAR_PERCENT`.
    DriveWorn { drive: String, percent_used: u8 },
}

impl HealthWarning {
    pub fn severity(&self) -> Severity {
        match self {
            Self::FilesystemNearlyFull { severity, .. } => *severity,
            Self::TemperatureAtThreshold { .. } => Severity::Critical,
            Self::BatteryWorn { .. } => Severity::Info,
            Self::MemoryPressure { .. } => Severity::Warning,
            Self::DriveFailing { .. } | Self::DriveSpareLow { .. } => Severity::Critical,
            Self::DriveErrors { .. } | Self::DriveWorn { .. } => Severity::Warning,
        }
    }
}

/// Everything the warnings are derived from. Each part is optional: a missing input produces no
/// warning, never a guessed one.
#[derive(Clone, Copy, Default)]
pub struct HealthInputs<'a> {
    pub filesystems: &'a [FilesystemUsage],
    pub sensors: Option<&'a SensorSnapshot>,
    pub power: Option<&'a PowerSnapshot>,
    pub memory: Option<&'a MemInfo>,
    pub drives: &'a [DriveHealth],
}

pub fn warnings(inputs: HealthInputs<'_>) -> Vec<HealthWarning> {
    let mut out = Vec::new();
    for fs in inputs.filesystems {
        if fs.read_only {
            continue;
        }
        let used = fs.used_fraction();
        let severity = if used >= FILESYSTEM_CRITICAL_FRACTION {
            Severity::Critical
        } else if used >= FILESYSTEM_WARNING_FRACTION {
            Severity::Warning
        } else {
            continue;
        };
        out.push(HealthWarning::FilesystemNearlyFull {
            mount_point: fs.mount_point.to_string_lossy().into_owned(),
            used_fraction: used,
            severity,
        });
    }
    if let Some(sensors) = inputs.sensors {
        for reading in &sensors.temperatures {
            if !reading.is_alarming() {
                continue;
            }
            let threshold = [reading.high, reading.critical]
                .into_iter()
                .flatten()
                .filter(|t| *t > 0.0 && reading.celsius >= *t)
                .fold(f32::MIN, f32::max);
            out.push(HealthWarning::TemperatureAtThreshold {
                chip: reading.chip.clone(),
                label: reading.label.clone(),
                celsius: reading.celsius,
                threshold,
            });
        }
    }
    if let Some(power) = inputs.power {
        for battery in &power.batteries {
            if let Some(health) = battery.health_percent {
                if health < BATTERY_WEAR_PERCENT {
                    out.push(HealthWarning::BatteryWorn {
                        battery: battery.name.clone(),
                        health_percent: health,
                    });
                }
            }
        }
    }
    if let Some(memory) = inputs.memory {
        if let Some(available) = memory.available {
            if memory.total > 0 && memory.swap_total > 0 {
                let available_fraction = available as f32 / memory.total as f32;
                let swap_used_fraction = memory.swap_used() as f32 / memory.swap_total as f32;
                if available_fraction < MEMORY_PRESSURE_AVAILABLE_FRACTION
                    && swap_used_fraction > MEMORY_PRESSURE_SWAP_FRACTION
                {
                    out.push(HealthWarning::MemoryPressure {
                        available_fraction,
                        swap_used_fraction,
                    });
                }
            }
        }
    }
    for drive in inputs.drives {
        let name = drive.model.clone().unwrap_or_else(|| {
            drive
                .object_path
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string()
        });
        match &drive.smart {
            DriveSmart::Nvme(nvme) => {
                if !nvme.critical_warnings.is_empty() {
                    out.push(HealthWarning::DriveFailing {
                        drive: name.clone(),
                        reasons: nvme.critical_warnings.clone(),
                    });
                }
                if let Some(errors) = nvme.media_errors.filter(|e| *e > 0) {
                    out.push(HealthWarning::DriveErrors {
                        drive: name.clone(),
                        count: errors,
                    });
                }
                if let (Some(spare), Some(threshold)) = (nvme.available_spare, nvme.spare_threshold)
                {
                    if threshold > 0 && spare <= threshold {
                        out.push(HealthWarning::DriveSpareLow {
                            drive: name.clone(),
                            spare,
                            threshold,
                        });
                    }
                }
                if let Some(used) = nvme.percent_used.filter(|u| *u >= NVME_WEAR_PERCENT) {
                    out.push(HealthWarning::DriveWorn {
                        drive: name.clone(),
                        percent_used: used,
                    });
                }
            }
            DriveSmart::Ata(ata) => {
                if ata.failing == Some(true) {
                    out.push(HealthWarning::DriveFailing {
                        drive: name.clone(),
                        reasons: vec!["smart-failing".into()],
                    });
                }
                if let Some(bad) = ata.bad_sectors.filter(|b| *b > 0) {
                    out.push(HealthWarning::DriveErrors {
                        drive: name.clone(),
                        count: bad as u64,
                    });
                }
            }
            DriveSmart::None => {}
        }
    }
    out.sort_by_key(|w| std::cmp::Reverse(w.severity()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuxmaid_linux::power::BatteryInfo;
    use tuxmaid_linux::sensors::TemperatureReading;

    fn fs(mount: &str, total: u64, free: u64, available: u64) -> FilesystemUsage {
        FilesystemUsage {
            mount_point: mount.into(),
            source: "/dev/x".into(),
            fs_type: "ext4".into(),
            total_bytes: total,
            available_bytes: available,
            free_bytes: free,
            read_only: false,
        }
    }

    #[test]
    fn filesystem_thresholds_produce_graded_warnings() {
        let list = [
            fs("/", 100, 50, 50),
            fs("/home", 100, 8, 8),
            fs("/data", 100, 2, 2),
        ];
        let found = warnings(HealthInputs {
            filesystems: &list,
            ..Default::default()
        });
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].severity(), Severity::Critical);
        assert!(
            matches!(&found[1], HealthWarning::FilesystemNearlyFull { mount_point, .. } if mount_point == "/home")
        );
    }

    #[test]
    fn temperatures_without_driver_thresholds_never_warn() {
        let sensors = SensorSnapshot {
            temperatures: vec![TemperatureReading {
                chip: "acpitz".into(),
                label: "temp1".into(),
                celsius: 105.0,
                high: None,
                critical: None,
            }],
            fans: Vec::new(),
        };
        assert!(warnings(HealthInputs {
            sensors: Some(&sensors),
            ..Default::default()
        })
        .is_empty());
    }

    #[test]
    fn a_reading_at_its_driver_threshold_is_critical() {
        let sensors = SensorSnapshot {
            temperatures: vec![TemperatureReading {
                chip: "coretemp".into(),
                label: "Package id 0".into(),
                celsius: 100.0,
                high: Some(100.0),
                critical: Some(100.0),
            }],
            fans: Vec::new(),
        };
        let found = warnings(HealthInputs {
            sensors: Some(&sensors),
            ..Default::default()
        });
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity(), Severity::Critical);
    }

    #[test]
    fn battery_wear_needs_a_measured_health() {
        let power = PowerSnapshot {
            batteries: vec![
                BatteryInfo {
                    name: "BAT0".into(),
                    health_percent: Some(72.0),
                    ..Default::default()
                },
                BatteryInfo {
                    name: "BAT1".into(),
                    health_percent: None,
                    ..Default::default()
                },
            ],
            on_ac: None,
        };
        let found = warnings(HealthInputs {
            power: Some(&power),
            ..Default::default()
        });
        assert_eq!(
            found,
            vec![HealthWarning::BatteryWorn {
                battery: "BAT0".into(),
                health_percent: 72.0
            }]
        );
    }

    #[test]
    fn nvme_warnings_come_only_from_the_drive_report() {
        use tuxmaid_linux::udisks::NvmeHealth;
        let drive = |nvme: NvmeHealth| DriveHealth {
            object_path: "/org/freedesktop/UDisks2/drives/x".into(),
            model: Some("Disk".into()),
            revision: None,
            size_bytes: None,
            rotation_rate: Some(0),
            connection_bus: None,
            removable: false,
            smart: DriveSmart::Nvme(nvme),
            smart_updated: None,
        };
        let healthy = [drive(NvmeHealth {
            percent_used: Some(7),
            available_spare: Some(100),
            spare_threshold: Some(5),
            media_errors: Some(0),
            ..Default::default()
        })];
        assert!(warnings(HealthInputs {
            drives: &healthy,
            ..Default::default()
        })
        .is_empty());
        let failing = [drive(NvmeHealth {
            critical_warnings: vec!["spare".into()],
            available_spare: Some(4),
            spare_threshold: Some(5),
            media_errors: Some(3),
            percent_used: Some(95),
            ..Default::default()
        })];
        let found = warnings(HealthInputs {
            drives: &failing,
            ..Default::default()
        });
        assert_eq!(found.len(), 4);
        assert_eq!(found[0].severity(), Severity::Critical);
    }

    #[test]
    fn memory_pressure_needs_low_available_and_heavy_swap() {
        let mut memory = MemInfo {
            total: 1000,
            available: Some(50),
            swap_total: 1000,
            swap_free: 300,
            ..Default::default()
        };
        assert_eq!(
            warnings(HealthInputs {
                memory: Some(&memory),
                ..Default::default()
            })
            .len(),
            1
        );
        memory.swap_free = 900;
        assert!(warnings(HealthInputs {
            memory: Some(&memory),
            ..Default::default()
        })
        .is_empty());
    }
}
