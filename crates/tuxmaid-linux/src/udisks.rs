//! Disk health from UDisks2 over D-Bus, read with systemd's `busctl --json`.
//!
//! UDisks2 exposes SMART data to unprivileged users: NVMe health through
//! `org.freedesktop.UDisks2.NVMe.Controller` (properties and `SmartGetAttributes`) and ATA health
//! through `org.freedesktop.UDisks2.Drive.Ata`. Reading needs no authorization.
//!
//! The only action is [`start_short_selftest`]: the drive's own short self-test, which reads but
//! never writes user data. UDisks2 asks polkit (`org.freedesktop.udisks2.nvme-smart-selftest` /
//! `…ata-smart-selftest`, administrator authentication by default) before it starts one.
//!
//! The NVMe path is verified against captured output of real drives. The ATA path follows the
//! documented UDisks2 property names but has not been run against real SATA hardware yet.
//!
//! NVMe "percentage used" is the vendor's estimate of consumed rated endurance; it can exceed 100.
//! TuxMaid reports it as-is and derives "remaining endurance" only as `100 - min(used, 100)`,
//! labelled as an estimate. No universal health percentage is invented for any drive.

use serde_json::{Map, Value};
use std::time::Duration;

use crate::command::{run, CommandSpec};

const SERVICE: &str = "org.freedesktop.UDisks2";
const DRIVES_PREFIX: &str = "/org/freedesktop/UDisks2/drives/";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NvmeHealth {
    pub critical_warnings: Vec<String>,
    pub power_on_hours: Option<u64>,
    pub temperature_c: Option<f32>,
    pub warning_temperature_c: Option<f32>,
    pub critical_temperature_c: Option<f32>,
    /// Vendor estimate of rated endurance consumed, in percent (may exceed 100).
    pub percent_used: Option<u8>,
    pub available_spare: Option<u8>,
    pub spare_threshold: Option<u8>,
    pub data_read_bytes: Option<u64>,
    pub data_written_bytes: Option<u64>,
    pub power_cycles: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub media_errors: Option<u64>,
    pub error_log_entries: Option<u64>,
    pub selftest_status: Option<String>,
}

impl NvmeHealth {
    /// `100 - min(percent_used, 100)`; an estimate derived from the vendor's figure.
    pub fn remaining_endurance_estimate(&self) -> Option<u8> {
        self.percent_used.map(|used| 100 - used.min(100))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AtaHealth {
    pub smart_supported: bool,
    pub smart_enabled: bool,
    /// The drive's own SMART overall assessment says it is failing.
    pub failing: Option<bool>,
    pub power_on_hours: Option<u64>,
    pub temperature_c: Option<f32>,
    pub bad_sectors: Option<i64>,
    pub attributes_failing: Option<i32>,
    pub attributes_failed_in_past: Option<i32>,
    pub selftest_status: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DriveSmart {
    Nvme(NvmeHealth),
    Ata(AtaHealth),
    /// The drive has no SMART interface in UDisks2 (USB bridges, virtual disks, …).
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DriveHealth {
    pub object_path: String,
    pub model: Option<String>,
    pub revision: Option<String>,
    pub size_bytes: Option<u64>,
    /// RPM for spinning disks, 0 for non-rotating, `None` when unknown (-1).
    pub rotation_rate: Option<i32>,
    pub connection_bus: Option<String>,
    pub removable: bool,
    pub smart: DriveSmart,
    /// Seconds since the epoch of UDisks2's last SMART refresh.
    pub smart_updated: Option<u64>,
}

/// The direct drive objects of a `busctl --list tree` listing.
pub fn parse_drive_paths(listing: &str) -> Vec<String> {
    listing
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.strip_prefix(DRIVES_PREFIX)
                .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
        })
        .map(str::to_string)
        .collect()
}

/// The `a{sv}` dictionary of a `busctl --json=short call … GetAll` (or any `a{sv}` reply).
pub fn parse_dictionary(json: &str) -> Option<Map<String, Value>> {
    let value: Value = serde_json::from_str(json.trim()).ok()?;
    match value.get("data")? {
        Value::Array(items) => items.first()?.as_object().cloned(),
        Value::Object(map) => Some(map.clone()),
        _ => None,
    }
}

fn data<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    map.get(key)?.get("data")
}

fn string(map: &Map<String, Value>, key: &str) -> Option<String> {
    data(map, key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn unsigned(map: &Map<String, Value>, key: &str) -> Option<u64> {
    data(map, key)?.as_u64()
}

fn signed(map: &Map<String, Value>, key: &str) -> Option<i64> {
    data(map, key)?.as_i64()
}

fn boolean(map: &Map<String, Value>, key: &str) -> Option<bool> {
    data(map, key)?.as_bool()
}

/// UDisks2 reports temperatures in Kelvin; 0 means "not available".
fn kelvin_to_celsius(kelvin: Option<f64>) -> Option<f32> {
    kelvin.filter(|k| *k > 0.0).map(|k| (k - 273.15) as f32)
}

fn float(map: &Map<String, Value>, key: &str) -> Option<f64> {
    data(map, key)?.as_f64()
}

/// Build NVMe health from the controller properties and `SmartGetAttributes`.
pub fn nvme_health(
    controller: &Map<String, Value>,
    attributes: Option<&Map<String, Value>>,
) -> NvmeHealth {
    let empty = Map::new();
    let attrs = attributes.unwrap_or(&empty);
    let byte = |key: &str| unsigned(attrs, key).and_then(|v| u8::try_from(v).ok());
    NvmeHealth {
        critical_warnings: data(controller, "SmartCriticalWarning")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        power_on_hours: unsigned(controller, "SmartPowerOnHours"),
        temperature_c: kelvin_to_celsius(float(controller, "SmartTemperature")),
        warning_temperature_c: kelvin_to_celsius(float(attrs, "wctemp")),
        critical_temperature_c: kelvin_to_celsius(float(attrs, "cctemp")),
        percent_used: byte("percent_used"),
        available_spare: byte("avail_spare"),
        spare_threshold: byte("spare_thresh"),
        data_read_bytes: unsigned(attrs, "total_data_read"),
        data_written_bytes: unsigned(attrs, "total_data_written"),
        power_cycles: unsigned(attrs, "power_cycles"),
        unsafe_shutdowns: unsigned(attrs, "unsafe_shutdowns"),
        media_errors: unsigned(attrs, "media_errors"),
        error_log_entries: unsigned(attrs, "num_err_log_entries"),
        selftest_status: string(controller, "SmartSelftestStatus"),
    }
}

fn gate<T>(readable: bool, value: Option<T>) -> Option<T> {
    if readable {
        value
    } else {
        None
    }
}

/// Build ATA health from the `Drive.Ata` properties.
pub fn ata_health(ata: &Map<String, Value>) -> AtaHealth {
    let supported = boolean(ata, "SmartSupported").unwrap_or(false);
    let enabled = boolean(ata, "SmartEnabled").unwrap_or(false);
    let updated = unsigned(ata, "SmartUpdated").unwrap_or(0) > 0;
    // Values are only meaningful once UDisks2 has read SMART at least once.
    let readable = supported && enabled && updated;
    AtaHealth {
        smart_supported: supported,
        smart_enabled: enabled,
        failing: gate(readable, boolean(ata, "SmartFailing")),
        power_on_hours: gate(
            readable,
            unsigned(ata, "SmartPowerOnSeconds").map(|s| s / 3600),
        ),
        temperature_c: gate(readable, kelvin_to_celsius(float(ata, "SmartTemperature"))),
        bad_sectors: gate(readable, signed(ata, "SmartNumBadSectors")).filter(|v| *v >= 0),
        attributes_failing: gate(
            readable,
            signed(ata, "SmartNumAttributesFailing").and_then(|v| i32::try_from(v).ok()),
        )
        .filter(|v| *v >= 0),
        attributes_failed_in_past: gate(
            readable,
            signed(ata, "SmartNumAttributesFailedInThePast").and_then(|v| i32::try_from(v).ok()),
        )
        .filter(|v| *v >= 0),
        selftest_status: gate(readable, string(ata, "SmartSelftestStatus")),
    }
}

/// Assemble one drive from its `Drive` properties and SMART interface.
pub fn drive_health(
    object_path: &str,
    drive: &Map<String, Value>,
    smart: DriveSmart,
) -> DriveHealth {
    let smart_updated = None;
    DriveHealth {
        object_path: object_path.to_string(),
        model: string(drive, "Model"),
        revision: string(drive, "Revision"),
        size_bytes: unsigned(drive, "Size").filter(|s| *s > 0),
        rotation_rate: signed(drive, "RotationRate")
            .and_then(|v| i32::try_from(v).ok())
            .filter(|v| *v >= 0),
        connection_bus: string(drive, "ConnectionBus"),
        removable: boolean(drive, "Removable").unwrap_or(false),
        smart,
        smart_updated,
    }
}

fn busctl(args: &[&str]) -> Result<String, String> {
    let spec = CommandSpec::system("busctl")
        .ok_or_else(|| "busctl is not installed".to_string())?
        .args(args)
        .timeout(Duration::from_secs(10))
        .output_limit(1024 * 1024);
    let output = run(&spec).map_err(|error| error.to_string())?;
    if output.success() {
        Ok(output.stdout)
    } else {
        Err(output.stderr.trim().to_string())
    }
}

fn get_all(path: &str, interface: &str) -> Option<Map<String, Value>> {
    busctl(&[
        "--system",
        "--json=short",
        "call",
        SERVICE,
        path,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        "s",
        interface,
    ])
    .ok()
    .and_then(|json| parse_dictionary(&json))
}

/// The UDisks2 interface that carries a drive's SMART methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartInterface {
    Nvme,
    Ata,
}

impl SmartInterface {
    fn name(self) -> &'static str {
        match self {
            Self::Nvme => "org.freedesktop.UDisks2.NVMe.Controller",
            Self::Ata => "org.freedesktop.UDisks2.Drive.Ata",
        }
    }
}

/// A drive object path as UDisks2 names it: the drives prefix and one component of
/// `[A-Za-z0-9_]`. Anything else is never passed to busctl.
pub fn valid_drive_path(path: &str) -> bool {
    path.strip_prefix(DRIVES_PREFIX).is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Self-test state as the drive reports it: UDisks2's status word and, while a test runs, the
/// percentage left (`None` when the drive does not report one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelftestState {
    pub status: String,
    pub percent_remaining: Option<i32>,
}

impl SelftestState {
    pub fn running(&self) -> bool {
        self.status == "inprogress"
    }
}

pub fn parse_selftest_state(properties: &Map<String, Value>) -> Option<SelftestState> {
    Some(SelftestState {
        status: string(properties, "SmartSelftestStatus")?,
        percent_remaining: properties
            .get("SmartSelftestPercentRemaining")
            .and_then(|v| v.get("data"))
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .filter(|v| *v >= 0),
    })
}

/// The current self-test state of a drive.
pub fn selftest_state(path: &str, interface: SmartInterface) -> Result<SelftestState, String> {
    if !valid_drive_path(path) {
        return Err(format!("not a UDisks2 drive path: {path}"));
    }
    get_all(path, interface.name())
        .and_then(|properties| parse_selftest_state(&properties))
        .ok_or_else(|| "the drive reports no self-test state".to_string())
}

/// Ask the drive to run its short self-test. UDisks2 checks polkit first; with no authorization
/// agent, or when the user cancels, nothing starts and the call fails.
pub fn start_short_selftest(path: &str, interface: SmartInterface) -> Result<(), String> {
    if !valid_drive_path(path) {
        return Err(format!("not a UDisks2 drive path: {path}"));
    }
    let spec = CommandSpec::system("busctl")
        .ok_or_else(|| "busctl is not installed".to_string())?
        .args([
            "--system",
            "--allow-interactive-authorization=yes",
            "--timeout=120",
            "call",
            SERVICE,
            path,
            interface.name(),
            "SmartSelftestStart",
            "sa{sv}",
            "short",
            "0",
        ])
        .timeout(Duration::from_secs(130))
        .output_limit(64 * 1024);
    let output = run(&spec).map_err(|error| error.to_string())?;
    if output.success() {
        Ok(())
    } else {
        Err(output.stderr.trim().to_string())
    }
}

/// Read every drive UDisks2 knows, with its SMART health. Errors when UDisks2 or busctl is
/// unavailable, so the caller can say so instead of showing an empty list.
pub fn read_drives() -> Result<Vec<DriveHealth>, String> {
    let listing = busctl(&["--system", "--list", "tree", SERVICE])?;
    let mut drives = Vec::new();
    for path in parse_drive_paths(&listing) {
        let Some(drive) = get_all(&path, "org.freedesktop.UDisks2.Drive") else {
            continue;
        };
        let (smart, updated) =
            if let Some(controller) = get_all(&path, "org.freedesktop.UDisks2.NVMe.Controller") {
                let attributes = busctl(&[
                    "--system",
                    "--json=short",
                    "call",
                    SERVICE,
                    &path,
                    "org.freedesktop.UDisks2.NVMe.Controller",
                    "SmartGetAttributes",
                    "a{sv}",
                    "0",
                ])
                .ok()
                .and_then(|json| parse_dictionary(&json));
                (
                    DriveSmart::Nvme(nvme_health(&controller, attributes.as_ref())),
                    unsigned(&controller, "SmartUpdated"),
                )
            } else if let Some(ata) = get_all(&path, "org.freedesktop.UDisks2.Drive.Ata") {
                (
                    DriveSmart::Ata(ata_health(&ata)),
                    unsigned(&ata, "SmartUpdated"),
                )
            } else {
                (DriveSmart::None, None)
            };
        let mut health = drive_health(&path, &drive, smart);
        health.smart_updated = updated.filter(|t| *t > 0);
        drives.push(health);
    }
    Ok(drives)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/udisks/");

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{FIXTURES}{name}")).expect("fixture")
    }

    #[test]
    fn only_well_formed_drive_paths_reach_busctl() {
        assert!(valid_drive_path(
            "/org/freedesktop/UDisks2/drives/KIOXIA_EXCERIA_G2_SSD_REDACTED"
        ));
        for bad in [
            "/org/freedesktop/UDisks2/drives/",
            "/org/freedesktop/UDisks2/block_devices/nvme0n1",
            "/org/freedesktop/UDisks2/drives/a/b",
            "/org/freedesktop/UDisks2/drives/x y",
            "--help",
        ] {
            assert!(!valid_drive_path(bad), "{bad}");
        }
    }

    #[test]
    fn selftest_state_parses_and_hides_the_unset_percentage() {
        let idle = parse_dictionary(
            r#"{"type":"(a{sv})","data":[{"SmartSelftestStatus":{"type":"s","data":"success"},"SmartSelftestPercentRemaining":{"type":"i","data":-1}}]}"#,
        )
        .unwrap();
        let state = parse_selftest_state(&idle).unwrap();
        assert_eq!(state.status, "success");
        assert_eq!(state.percent_remaining, None);
        assert!(!state.running());
        let running = parse_dictionary(
            r#"{"type":"(a{sv})","data":[{"SmartSelftestStatus":{"type":"s","data":"inprogress"},"SmartSelftestPercentRemaining":{"type":"i","data":70}}]}"#,
        )
        .unwrap();
        let state = parse_selftest_state(&running).unwrap();
        assert!(state.running());
        assert_eq!(state.percent_remaining, Some(70));
    }

    #[test]
    fn only_direct_drive_objects_are_listed() {
        let paths = parse_drive_paths(&fixture("tree_list.txt"));
        assert_eq!(paths.len(), 2);
        assert!(paths.iter().all(|p| p.starts_with(DRIVES_PREFIX)));
    }

    #[test]
    fn captured_nvme_controller_and_attributes_parse() {
        let controller = parse_dictionary(&fixture("nvme_getall.json")).expect("controller");
        let attributes = parse_dictionary(&fixture("nvme_smart_attributes.json")).expect("attrs");
        let health = nvme_health(&controller, Some(&attributes));
        assert!(health.critical_warnings.is_empty());
        assert_eq!(health.power_on_hours, Some(3521));
        assert_eq!(health.temperature_c.map(|t| t.round()), Some(28.0));
        assert_eq!(health.warning_temperature_c.map(|t| t.round()), Some(72.0));
        assert_eq!(health.percent_used, Some(7));
        assert_eq!(health.remaining_endurance_estimate(), Some(93));
        assert_eq!(health.available_spare, Some(100));
        assert_eq!(health.spare_threshold, Some(5));
        assert_eq!(health.data_written_bytes, Some(14_477_344_768_000));
        assert_eq!(health.media_errors, Some(0));
        assert_eq!(health.unsafe_shutdowns, Some(160));
        assert_eq!(health.selftest_status.as_deref(), Some("success"));
    }

    #[test]
    fn captured_drive_properties_parse() {
        let drive = parse_dictionary(&fixture("drive_getall.json")).expect("drive");
        let health = drive_health("/x", &drive, DriveSmart::None);
        assert_eq!(health.model.as_deref(), Some("KIOXIA-EXCERIA G2 SSD"));
        assert_eq!(health.revision.as_deref(), Some("ECFA17.1"));
        assert_eq!(health.size_bytes, Some(1_000_204_886_016));
        assert_eq!(health.rotation_rate, Some(0));
    }

    #[test]
    fn percent_used_above_100_never_underflows_remaining_endurance() {
        let health = NvmeHealth {
            percent_used: Some(140),
            ..Default::default()
        };
        assert_eq!(health.remaining_endurance_estimate(), Some(0));
    }

    #[test]
    fn ata_values_are_hidden_until_smart_was_read() {
        let json = r#"{"type":"a{sv}","data":[{"SmartSupported":{"type":"b","data":true},"SmartEnabled":{"type":"b","data":true},"SmartUpdated":{"type":"t","data":0},"SmartFailing":{"type":"b","data":false},"SmartTemperature":{"type":"d","data":0},"SmartNumBadSectors":{"type":"x","data":-1}}]}"#;
        let health = ata_health(&parse_dictionary(json).unwrap());
        assert!(health.smart_supported);
        assert_eq!(health.failing, None);
        assert_eq!(health.temperature_c, None);
    }

    #[test]
    fn ata_failing_and_bad_sectors_are_reported_once_read() {
        let json = r#"{"type":"a{sv}","data":[{"SmartSupported":{"type":"b","data":true},"SmartEnabled":{"type":"b","data":true},"SmartUpdated":{"type":"t","data":1796555271},"SmartFailing":{"type":"b","data":true},"SmartPowerOnSeconds":{"type":"t","data":7200},"SmartTemperature":{"type":"d","data":313.15},"SmartNumBadSectors":{"type":"x","data":12}}]}"#;
        let health = ata_health(&parse_dictionary(json).unwrap());
        assert_eq!(health.failing, Some(true));
        assert_eq!(health.power_on_hours, Some(2));
        assert_eq!(health.temperature_c.map(|t| t.round()), Some(40.0));
        assert_eq!(health.bad_sectors, Some(12));
    }

    #[test]
    fn a_missing_interface_reply_is_not_a_dictionary() {
        assert_eq!(parse_dictionary("Call failed: No such interface"), None);
    }
}
