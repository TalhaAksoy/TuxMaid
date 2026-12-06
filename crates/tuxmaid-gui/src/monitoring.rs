//! Live monitoring state for the Dashboard, System Monitor and Hardware & Health views.
//!
//! Sampling is driven by the visible tab: nothing is sampled while none of these views is on
//! screen. Histories are fixed-capacity ring buffers, so memory stays bounded however long the
//! window stays open. GPU metrics are sampled on their own, slower clock and only through providers
//! that check the device's runtime power state first.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use tuxmaid_linux::cpu::CpuIdentity;
use tuxmaid_linux::dmi::MachineIdentity;
use tuxmaid_linux::gpu::{GpuDevice, GpuReading};
use tuxmaid_linux::host::{KernelIdentity, OsRelease, SessionInfo};
use tuxmaid_linux::monitor::MonitorSample;
use tuxmaid_linux::power::PowerSnapshot;
use tuxmaid_linux::sensors::SensorSnapshot;
use tuxmaid_linux::storage::{BlockDevice, FilesystemUsage};

/// Points kept per history series.
pub const HISTORY_POINTS: usize = 120;
/// GPU queries never run more often than this, whatever the refresh rate.
pub const GPU_MIN_INTERVAL: Duration = Duration::from_secs(5);
/// Longest back-off between queries of an idle discrete GPU.
pub const GPU_IDLE_MAX_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshRate {
    OneSecond,
    TwoSeconds,
    FiveSeconds,
}

impl RefreshRate {
    pub const ALL: [RefreshRate; 3] = [Self::OneSecond, Self::TwoSeconds, Self::FiveSeconds];

    pub fn duration(self) -> Duration {
        match self {
            Self::OneSecond => Duration::from_secs(1),
            Self::TwoSeconds => Duration::from_secs(2),
            Self::FiveSeconds => Duration::from_secs(5),
        }
    }

    /// Catalogue key of the label.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::OneSecond => "1 s",
            Self::TwoSeconds => "2 s",
            Self::FiveSeconds => "5 s",
        }
    }
}

/// A fixed-capacity series of samples, oldest first.
#[derive(Clone, Debug)]
pub struct History {
    values: VecDeque<f32>,
    capacity: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::with_capacity(HISTORY_POINTS)
    }
}

impl History {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            values: VecDeque::with_capacity(capacity),
            capacity: capacity.max(1),
        }
    }

    pub fn push(&mut self, value: f32) {
        if self.values.len() == self.capacity {
            self.values.pop_front();
        }
        self.values.push_back(value);
    }

    pub fn values(&self) -> impl Iterator<Item = f32> + '_ {
        self.values.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn latest(&self) -> Option<f32> {
        self.values.back().copied()
    }

    pub fn max(&self) -> Option<f32> {
        self.values.iter().copied().reduce(f32::max)
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }
}

/// One refresh of everything the live views show.
#[derive(Clone, Debug)]
pub struct LiveSnapshot {
    pub sample: MonitorSample,
    pub sensors: SensorSnapshot,
    pub power: PowerSnapshot,
    pub filesystems: Vec<FilesystemUsage>,
}

#[derive(Clone, Debug)]
pub struct GpuStatus {
    pub device: GpuDevice,
    /// Runtime power state read on the worker, so the render thread never touches sysfs.
    pub power: tuxmaid_linux::gpu::RuntimePower,
    pub reading: GpuReading,
}

/// Whether a set of readings shows an awake GPU doing nothing. Querying such a GPU on every tick
/// could keep resetting its runtime-PM idle timer, so the query interval backs off.
pub fn has_idle_awake_gpu(statuses: &[GpuStatus]) -> bool {
    statuses.iter().any(|status| match &status.reading {
        GpuReading::Sample(sample) => sample.utilization_percent == Some(0.0),
        _ => false,
    })
}

/// Identity data that does not change while the program runs.
#[derive(Clone, Debug, Default)]
pub struct HardwareInfo {
    pub cpu: CpuIdentity,
    pub governor: Option<String>,
    pub machine: MachineIdentity,
    pub disks: Vec<BlockDevice>,
    pub gpus: Vec<GpuDevice>,
    pub os: OsRelease,
    pub kernel: KernelIdentity,
    pub session: SessionInfo,
    /// SMART health from UDisks2, empty when unavailable.
    pub drives: Vec<tuxmaid_linux::udisks::DriveHealth>,
    /// Why drive health could not be read (UDisks2 or busctl missing), if so.
    pub drives_error: Option<String>,
    /// Space allocation of each mounted Btrfs filesystem (sysfs; no privileges needed).
    pub btrfs: Vec<tuxmaid_linux::btrfs::BtrfsAllocation>,
}

impl HardwareInfo {
    pub fn detect() -> Self {
        let (drives, drives_error) = match tuxmaid_linux::udisks::read_drives() {
            Ok(drives) => (drives, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        Self {
            drives,
            drives_error,
            btrfs: tuxmaid_linux::btrfs::read_allocations(),
            cpu: tuxmaid_linux::cpu::read_identity(),
            governor: tuxmaid_linux::cpu::read_governor(),
            machine: tuxmaid_linux::dmi::read(),
            disks: tuxmaid_linux::storage::read_block_devices(),
            gpus: tuxmaid_linux::gpu::enumerate(),
            os: tuxmaid_linux::host::read_os_release(),
            kernel: tuxmaid_linux::host::kernel_identity(),
            session: SessionInfo::from_env(),
        }
    }
}

#[derive(Debug)]
pub struct MonitorState {
    pub live: Option<LiveSnapshot>,
    pub gpus: Vec<GpuStatus>,
    pub hardware: Option<HardwareInfo>,
    pub cpu: History,
    pub memory: History,
    pub swap: History,
    pub net_rx: History,
    pub net_tx: History,
    pub disk_read: History,
    pub disk_write: History,
    pub refresh: RefreshRate,
    pub paused: bool,
    pub sampling: bool,
    pub gpu_sampling: bool,
    pub hardware_loading: bool,
    pub last_sample: Option<Instant>,
    pub last_gpu_sample: Option<Instant>,
    /// Current GPU query interval: the floor, doubled while a queried GPU is idle.
    pub gpu_interval: Duration,
}

impl Default for MonitorState {
    fn default() -> Self {
        Self {
            live: None,
            gpus: Vec::new(),
            hardware: None,
            cpu: History::default(),
            memory: History::default(),
            swap: History::default(),
            net_rx: History::default(),
            net_tx: History::default(),
            disk_read: History::default(),
            disk_write: History::default(),
            refresh: RefreshRate::TwoSeconds,
            paused: false,
            sampling: false,
            gpu_sampling: false,
            hardware_loading: false,
            last_sample: None,
            last_gpu_sample: None,
            gpu_interval: GPU_MIN_INTERVAL,
        }
    }
}

impl MonitorState {
    /// Whether a live sample should be taken now.
    pub fn sample_due(&self, now: Instant) -> bool {
        !self.paused
            && !self.sampling
            && self
                .last_sample
                .is_none_or(|last| now.duration_since(last) >= self.refresh.duration())
    }

    pub fn gpu_due(&self, now: Instant) -> bool {
        let interval = self.refresh.duration().max(self.gpu_interval);
        !self.paused
            && !self.gpu_sampling
            && self
                .last_gpu_sample
                .is_none_or(|last| now.duration_since(last) >= interval)
    }

    /// Store GPU readings and adapt the query interval: back off while an awake GPU is idle,
    /// return to the floor as soon as it does work.
    pub fn apply_gpus(&mut self, statuses: Vec<GpuStatus>) {
        self.gpu_interval = if has_idle_awake_gpu(&statuses) {
            (self.gpu_interval * 2).min(GPU_IDLE_MAX_INTERVAL)
        } else {
            GPU_MIN_INTERVAL
        };
        self.gpus = statuses;
        self.gpu_sampling = false;
    }

    /// Fold one live snapshot into the histories. A rate that is not known yet (first sample)
    /// adds no point rather than a fake zero.
    pub fn apply_live(&mut self, live: LiveSnapshot) {
        let sample = &live.sample;
        if let Some(cpu) = sample.cpu_total {
            self.cpu.push(cpu * 100.0);
        }
        if let Some(memory) = &sample.memory {
            if memory.total > 0 {
                self.memory
                    .push(memory.used() as f32 / memory.total as f32 * 100.0);
            }
            if memory.swap_total > 0 {
                self.swap
                    .push(memory.swap_used() as f32 / memory.swap_total as f32 * 100.0);
            }
        }
        let physical = sample.network.iter().filter(|n| !n.is_virtual);
        let (rx, tx, known) = physical.fold((0.0, 0.0, false), |(rx, tx, known), n| {
            match (n.rx_bytes_per_sec, n.tx_bytes_per_sec) {
                (Some(r), Some(t)) => (rx + r, tx + t, true),
                _ => (rx, tx, known),
            }
        });
        if known {
            self.net_rx.push(rx as f32);
            self.net_tx.push(tx as f32);
        }
        let (read, write, known) =
            sample.disks.iter().fold((0.0, 0.0, false), |(r, w, k), d| {
                match (d.read_bytes_per_sec, d.write_bytes_per_sec) {
                    (Some(dr), Some(dw)) => (r + dr, w + dw, true),
                    _ => (r, w, k),
                }
            });
        if known {
            self.disk_read.push(read as f32);
            self.disk_write.push(write as f32);
        }
        self.live = Some(live);
    }
}

/// Format a byte rate the way the views show it.
pub fn human_rate(bytes_per_second: f64) -> String {
    format!(
        "{}/s",
        tuxmaid_core::system::human_bytes(bytes_per_second.max(0.0) as u64)
    )
}

/// Format an uptime in days, hours and minutes.
pub fn human_uptime(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let days = total / 86_400;
    let hours = (total % 86_400) / 3_600;
    let minutes = (total % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_bounded_and_keeps_the_newest_points() {
        let mut history = History::with_capacity(3);
        for value in [1.0, 2.0, 3.0, 4.0, 5.0] {
            history.push(value);
        }
        assert_eq!(history.values().collect::<Vec<_>>(), vec![3.0, 4.0, 5.0]);
        assert_eq!(history.latest(), Some(5.0));
        assert_eq!(history.max(), Some(5.0));
    }

    #[test]
    fn sampling_is_paced_by_the_refresh_rate_and_stops_when_paused() {
        let mut state = MonitorState::default();
        let now = Instant::now();
        assert!(state.sample_due(now));
        state.last_sample = Some(now);
        assert!(!state.sample_due(now + Duration::from_millis(1500)));
        assert!(state.sample_due(now + state.refresh.duration()));
        state.paused = true;
        assert!(!state.sample_due(now + Duration::from_secs(10)));
    }

    #[test]
    fn gpu_sampling_never_runs_faster_than_its_floor() {
        let mut state = MonitorState {
            last_gpu_sample: Some(Instant::now()),
            ..Default::default()
        };
        let base = state.last_gpu_sample.unwrap();
        assert!(!state.gpu_due(base + Duration::from_millis(1500)));
        assert!(state.gpu_due(base + GPU_MIN_INTERVAL));
        state.refresh = RefreshRate::OneSecond;
        assert!(
            !state.gpu_due(base + Duration::from_secs(3)),
            "the floor wins over a faster refresh"
        );
    }

    #[test]
    fn an_idle_awake_gpu_is_queried_less_and_less_often() {
        use tuxmaid_linux::gpu::{GpuSample, GpuVendor, RuntimePower};
        let status = |util: f32| GpuStatus {
            device: GpuDevice {
                card: "card1".into(),
                device_dir: "/nonexistent".into(),
                pci_address: None,
                vendor: GpuVendor::Nvidia,
                device_id: None,
                driver: Some("nvidia".into()),
                boot_vga: false,
            },
            power: RuntimePower::Active,
            reading: GpuReading::Sample(GpuSample {
                utilization_percent: Some(util),
                ..GpuSample::default()
            }),
        };
        let mut state = MonitorState::default();
        for _ in 0..10 {
            state.apply_gpus(vec![status(0.0)]);
        }
        assert_eq!(state.gpu_interval, GPU_IDLE_MAX_INTERVAL);
        state.apply_gpus(vec![status(40.0)]);
        assert_eq!(state.gpu_interval, GPU_MIN_INTERVAL);
    }

    #[test]
    fn uptime_formatting() {
        assert_eq!(human_uptime(59.0), "0m");
        assert_eq!(human_uptime(3_660.0), "1h 1m");
        assert_eq!(human_uptime(90_061.0), "1d 1h 1m");
    }
}
