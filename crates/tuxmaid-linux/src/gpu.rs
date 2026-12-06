//! GPU discovery and capability-based metric providers.
//!
//! GPUs are found through DRM (`/sys/class/drm/cardN/device`), never by vendor guesses. Each
//! vendor driver exposes different data:
//!
//! - **AMD (`amdgpu`)**: `gpu_busy_percent`, `mem_info_vram_used/total` and an hwmon temperature
//!   in sysfs.
//! - **Intel (`i915`/`xe`)**: current/actual GT frequency in sysfs. Utilization needs the i915 PMU
//!   (perf events), which TuxMaid does not read; it is reported as unavailable, not estimated.
//! - **NVIDIA (proprietary driver)**: utilization, temperature and VRAM through `nvidia-smi`.
//!
//! # Not waking a sleeping discrete GPU
//!
//! A runtime-suspended GPU wakes up when its driver is asked for data: `nvidia-smi` and NVML open
//! the device, and amdgpu's sysfs attributes take a runtime-PM reference. TuxMaid therefore reads
//! `power/runtime_status` first — a PM-core attribute that never resumes the device — and queries
//! nothing while it says `suspended`. The check and the query are separate steps, so a GPU that
//! suspends in the instant between them can still be woken once; the next sample sees it suspended
//! again and stops querying.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::command::{run, CommandSpec};

const SYS_DRM: &str = "/sys/class/drm";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Other(u16),
}

impl GpuVendor {
    pub fn from_pci_id(id: u16) -> Self {
        match id {
            0x10de => Self::Nvidia,
            0x1002 | 0x1022 => Self::Amd,
            0x8086 => Self::Intel,
            other => Self::Other(other),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Other(_) => "Other",
        }
    }
}

/// Runtime power state of a PCI device (`power/runtime_status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimePower {
    Active,
    Suspended,
    Suspending,
    Resuming,
    /// Runtime PM is not enabled for the device; it is always powered.
    Unsupported,
    Unknown,
}

impl RuntimePower {
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "active" => Self::Active,
            "suspended" => Self::Suspended,
            "suspending" => Self::Suspending,
            "resuming" => Self::Resuming,
            "unsupported" => Self::Unsupported,
            _ => Self::Unknown,
        }
    }

    /// Whether the device may be queried without waking it.
    pub fn is_awake(self) -> bool {
        matches!(self, Self::Active | Self::Unsupported)
    }
}

/// One DRM GPU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuDevice {
    /// `card0`, `card1`, …
    pub card: String,
    /// The PCI device directory in sysfs.
    pub device_dir: PathBuf,
    /// PCI address such as `0000:01:00.0`.
    pub pci_address: Option<String>,
    pub vendor: GpuVendor,
    pub device_id: Option<u16>,
    /// Kernel driver name (`amdgpu`, `i915`, `xe`, `nvidia`, `nouveau`).
    pub driver: Option<String>,
    /// The firmware chose this GPU for the boot console (usually the one driving the panel).
    pub boot_vga: bool,
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

fn parse_hex_u16(raw: &str) -> Option<u16> {
    u16::from_str_radix(raw.trim().trim_start_matches("0x"), 16).ok()
}

/// Enumerate GPUs below a DRM class directory (`/sys/class/drm` in production).
pub fn enumerate_in(drm_root: &Path) -> Vec<GpuDevice> {
    let Ok(entries) = std::fs::read_dir(drm_root) else {
        return Vec::new();
    };
    let mut devices: Vec<GpuDevice> = entries
        .flatten()
        .filter_map(|entry| {
            let card = entry.file_name().to_string_lossy().to_string();
            let number = card.strip_prefix("card")?;
            if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let device_dir = entry.path().join("device");
            let vendor_id =
                read_trimmed(&device_dir.join("vendor")).and_then(|v| parse_hex_u16(&v))?;
            let device_id =
                read_trimmed(&device_dir.join("device")).and_then(|v| parse_hex_u16(&v));
            let driver = std::fs::read_link(device_dir.join("driver"))
                .ok()
                .and_then(|target| target.file_name().map(|n| n.to_string_lossy().to_string()));
            let pci_address = std::fs::canonicalize(&device_dir)
                .ok()
                .and_then(|real| real.file_name().map(|n| n.to_string_lossy().to_string()))
                .filter(|name| name.contains(':'));
            let boot_vga = read_trimmed(&device_dir.join("boot_vga")).as_deref() == Some("1");
            Some(GpuDevice {
                card,
                device_dir,
                pci_address,
                vendor: GpuVendor::from_pci_id(vendor_id),
                device_id,
                driver,
                boot_vga,
            })
        })
        .collect();
    devices.sort_by(|a, b| a.card.cmp(&b.card));
    devices
}

pub fn enumerate() -> Vec<GpuDevice> {
    enumerate_in(Path::new(SYS_DRM))
}

pub fn runtime_power(device: &GpuDevice) -> RuntimePower {
    read_trimmed(&device.device_dir.join("power/runtime_status"))
        .map(|raw| RuntimePower::parse(&raw))
        .unwrap_or(RuntimePower::Unknown)
}

/// A hybrid system whose display runs on a non-NVIDIA GPU while an NVIDIA GPU sleeps on demand.
///
/// On such a system TuxMaid's own renderer must not open the NVIDIA device just by enumerating
/// adapters, or the discrete GPU would stay awake for as long as the window is open.
pub fn is_hybrid_with_offload_nvidia(devices: &[GpuDevice]) -> bool {
    let primary_is_other = devices
        .iter()
        .any(|d| d.boot_vga && d.vendor != GpuVendor::Nvidia);
    let nvidia_secondary = devices
        .iter()
        .any(|d| !d.boot_vga && d.vendor == GpuVendor::Nvidia);
    primary_is_other && nvidia_secondary
}

/// One sample of GPU metrics. Every field is optional: `None` means the driver does not expose the
/// value (or the GPU sleeps), never zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GpuSample {
    pub utilization_percent: Option<f32>,
    pub temperature_c: Option<f32>,
    pub vram_used_bytes: Option<u64>,
    pub vram_total_bytes: Option<u64>,
    pub core_clock_mhz: Option<u32>,
    pub power_watts: Option<f32>,
    pub name: Option<String>,
}

/// The outcome of asking for a sample.
#[derive(Clone, Debug, PartialEq)]
pub enum GpuReading {
    /// The GPU is runtime-suspended; nothing was queried.
    Asleep,
    Sample(GpuSample),
    /// The provider for this driver is not available (tool missing, unsupported driver).
    Unavailable(String),
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trimmed(path)?.parse().ok()
}

/// The first `temp*_input` of the device's hwmon, in °C.
fn hwmon_temperature(device_dir: &Path) -> Option<f32> {
    let hwmon_root = device_dir.join("hwmon");
    let entries = std::fs::read_dir(hwmon_root).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        for name in ["temp1_input", "temp2_input"] {
            if let Some(milli) = read_u64(&dir.join(name)) {
                return Some(milli as f32 / 1000.0);
            }
        }
    }
    None
}

/// AMD sample from sysfs. Call only when the device is awake.
pub fn amd_sample(device_dir: &Path) -> GpuSample {
    GpuSample {
        utilization_percent: read_u64(&device_dir.join("gpu_busy_percent")).map(|v| v as f32),
        temperature_c: hwmon_temperature(device_dir),
        vram_used_bytes: read_u64(&device_dir.join("mem_info_vram_used")),
        vram_total_bytes: read_u64(&device_dir.join("mem_info_vram_total")),
        core_clock_mhz: None,
        power_watts: None,
        name: None,
    }
}

/// Intel sample from sysfs: the GT frequency of `cardN`. Utilization is not estimated.
pub fn intel_sample(card_dir: &Path, device_dir: &Path) -> GpuSample {
    let freq = read_u64(&card_dir.join("gt_act_freq_mhz"))
        .or_else(|| read_u64(&card_dir.join("gt_cur_freq_mhz")))
        .or_else(|| read_u64(&card_dir.join("device/tile0/gt0/freq0/act_freq")));
    GpuSample {
        core_clock_mhz: freq.map(|f| f as u32),
        temperature_c: hwmon_temperature(device_dir),
        ..GpuSample::default()
    }
}

/// Parse one CSV line of
/// `nvidia-smi --query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total,clocks.gr,power.draw --format=csv,noheader,nounits`.
/// `[N/A]` and `[Not Supported]` fields become `None`.
pub fn parse_nvidia_smi_line(line: &str) -> Option<GpuSample> {
    let fields: Vec<&str> = line.split(',').map(str::trim).collect();
    if fields.len() < 7 {
        return None;
    }
    let num = |s: &str| -> Option<f64> {
        if s.starts_with('[') || s.is_empty() {
            None
        } else {
            s.parse().ok()
        }
    };
    const MIB: u64 = 1024 * 1024;
    Some(GpuSample {
        name: Some(fields[0].to_string()).filter(|n| !n.is_empty()),
        utilization_percent: num(fields[1]).map(|v| v as f32),
        temperature_c: num(fields[2]).map(|v| v as f32),
        vram_used_bytes: num(fields[3]).map(|v| (v as u64) * MIB),
        vram_total_bytes: num(fields[4]).map(|v| (v as u64) * MIB),
        core_clock_mhz: num(fields[5]).map(|v| v as u32),
        power_watts: num(fields[6]).map(|v| v as f32),
    })
}

/// NVIDIA sample through `nvidia-smi`, for one PCI address. Call only when the device is awake.
pub fn nvidia_sample(pci_address: &str) -> GpuReading {
    let Some(spec) = CommandSpec::system("nvidia-smi") else {
        return GpuReading::Unavailable("nvidia-smi is not installed".into());
    };
    let spec = spec
        .arg("--query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total,clocks.gr,power.draw")
        .arg("--format=csv,noheader,nounits")
        .arg(format!("--id={pci_address}"))
        .timeout(Duration::from_secs(5))
        .output_limit(16 * 1024);
    match run(&spec) {
        Ok(output) if output.success() => output
            .stdout
            .lines()
            .find_map(parse_nvidia_smi_line)
            .map(GpuReading::Sample)
            .unwrap_or_else(|| GpuReading::Unavailable("unexpected nvidia-smi output".into())),
        Ok(output) => GpuReading::Unavailable(output.stderr.trim().to_string()),
        Err(error) => GpuReading::Unavailable(error.to_string()),
    }
}

/// Sample one GPU through the provider that matches its driver, without waking it.
pub fn sample(device: &GpuDevice) -> GpuReading {
    if !runtime_power(device).is_awake() {
        return GpuReading::Asleep;
    }
    let card_dir = device
        .device_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    match (device.vendor, device.driver.as_deref()) {
        (GpuVendor::Amd, Some("amdgpu")) => GpuReading::Sample(amd_sample(&device.device_dir)),
        (GpuVendor::Intel, Some("i915" | "xe")) => {
            GpuReading::Sample(intel_sample(&card_dir, &device.device_dir))
        }
        (GpuVendor::Nvidia, Some("nvidia")) => match device.pci_address.as_deref() {
            Some(address) => nvidia_sample(address),
            None => GpuReading::Unavailable("PCI address unknown".into()),
        },
        (_, driver) => GpuReading::Unavailable(format!(
            "no metrics provider for driver {}",
            driver.unwrap_or("none")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fake_card(root: &Path, card: &str, vendor: &str, boot_vga: &str, status: &str) -> PathBuf {
        let device = root.join(format!("{card}-pci"));
        fs::create_dir_all(device.join("power")).unwrap();
        fs::write(device.join("vendor"), format!("{vendor}\n")).unwrap();
        fs::write(device.join("device"), "0x1234\n").unwrap();
        fs::write(device.join("boot_vga"), format!("{boot_vga}\n")).unwrap();
        fs::write(device.join("power/runtime_status"), format!("{status}\n")).unwrap();
        let card_dir = root.join("drm").join(card);
        fs::create_dir_all(&card_dir).unwrap();
        std::os::unix::fs::symlink(&device, card_dir.join("device")).unwrap();
        device
    }

    #[test]
    fn enumeration_reads_vendor_boot_vga_and_skips_connectors() {
        let dir = tempfile::tempdir().unwrap();
        fake_card(dir.path(), "card0", "0x8086", "1", "active");
        fake_card(dir.path(), "card1", "0x10de", "0", "suspended");
        fs::create_dir_all(dir.path().join("drm/card1-HDMI-A-1")).unwrap();
        let devices = enumerate_in(&dir.path().join("drm"));
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].vendor, GpuVendor::Intel);
        assert!(devices[0].boot_vga);
        assert_eq!(devices[1].vendor, GpuVendor::Nvidia);
        assert!(is_hybrid_with_offload_nvidia(&devices));
    }

    #[test]
    fn a_suspended_gpu_is_never_queried() {
        let dir = tempfile::tempdir().unwrap();
        let device_dir = fake_card(dir.path(), "card1", "0x1002", "0", "suspended");
        // If the provider read these, the sample would contain them.
        fs::write(device_dir.join("gpu_busy_percent"), "99\n").unwrap();
        let devices = enumerate_in(&dir.path().join("drm"));
        assert_eq!(sample(&devices[0]), GpuReading::Asleep);
    }

    #[test]
    fn amd_metrics_come_from_sysfs_when_awake() {
        let dir = tempfile::tempdir().unwrap();
        let device_dir = fake_card(dir.path(), "card0", "0x1002", "1", "active");
        fs::write(device_dir.join("gpu_busy_percent"), "37\n").unwrap();
        fs::write(device_dir.join("mem_info_vram_used"), "1048576\n").unwrap();
        fs::write(device_dir.join("mem_info_vram_total"), "8589934592\n").unwrap();
        fs::create_dir_all(device_dir.join("hwmon/hwmon3")).unwrap();
        fs::write(device_dir.join("hwmon/hwmon3/temp1_input"), "54000\n").unwrap();
        let sample = amd_sample(&device_dir);
        assert_eq!(sample.utilization_percent, Some(37.0));
        assert_eq!(sample.vram_used_bytes, Some(1_048_576));
        assert_eq!(sample.vram_total_bytes, Some(8_589_934_592));
        assert_eq!(sample.temperature_c, Some(54.0));
    }

    #[test]
    fn nvidia_smi_csv_parses_and_unsupported_fields_are_none() {
        let line = "NVIDIA GeForce RTX 4060 Laptop GPU, 12, 48, 512, 8188, 1530, [N/A]";
        let sample = parse_nvidia_smi_line(line).expect("parses");
        assert_eq!(sample.utilization_percent, Some(12.0));
        assert_eq!(sample.temperature_c, Some(48.0));
        assert_eq!(sample.vram_used_bytes, Some(512 * 1024 * 1024));
        assert_eq!(sample.core_clock_mhz, Some(1530));
        assert_eq!(sample.power_watts, None);
        assert_eq!(parse_nvidia_smi_line("garbage"), None);
    }

    #[test]
    fn a_single_gpu_system_is_not_hybrid() {
        let dir = tempfile::tempdir().unwrap();
        fake_card(dir.path(), "card0", "0x10de", "1", "active");
        let devices = enumerate_in(&dir.path().join("drm"));
        assert!(!is_hybrid_with_offload_nvidia(&devices));
    }

    #[test]
    fn runtime_status_parsing_is_strict() {
        assert!(RuntimePower::parse("active\n").is_awake());
        assert!(RuntimePower::parse("unsupported").is_awake());
        assert!(!RuntimePower::parse("suspended").is_awake());
        assert!(!RuntimePower::parse("resuming").is_awake());
        assert!(!RuntimePower::parse("garbage").is_awake());
    }
}
