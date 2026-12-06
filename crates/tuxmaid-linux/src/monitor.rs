//! A stateful system sampler that turns cumulative kernel counters into rates.
//!
//! Each call to [`SystemMonitor::sample`] reads `/proc/stat`, `/proc/meminfo`, `/proc/net/dev`,
//! `/proc/diskstats`, `/proc/loadavg`, `/proc/uptime`, cpufreq and zram — a few dozen small
//! files, no subprocess. Rates need two samples: the first sample reports `None` for every rate
//! rather than a misleading zero.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use crate::procfs::{self, CpuTimes, DiskCounters, KernelStat, MemInfo, NetCounters};
use crate::storage::{self, ZramDevice};

#[derive(Clone, Debug, PartialEq)]
pub struct NetRate {
    pub interface: String,
    pub rx_bytes_per_sec: Option<f64>,
    pub tx_bytes_per_sec: Option<f64>,
    pub rx_total: u64,
    pub tx_total: u64,
    /// Bridges, veth pairs, tunnels and container interfaces.
    pub is_virtual: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiskRate {
    pub name: String,
    pub read_bytes_per_sec: Option<f64>,
    pub write_bytes_per_sec: Option<f64>,
    /// Fraction of wall time the device had I/O in flight.
    pub busy_fraction: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorSample {
    pub cpu_total: Option<f32>,
    pub cpu_cores: Vec<Option<f32>>,
    pub cpu_frequencies_mhz: Vec<Option<u32>>,
    pub load_average: Option<[f64; 3]>,
    pub memory: Option<MemInfo>,
    pub zram: Vec<ZramDevice>,
    pub network: Vec<NetRate>,
    pub disks: Vec<DiskRate>,
    pub uptime_seconds: Option<f64>,
}

/// Whether an interface is virtual: it has no backing `device` in sysfs (bridges, containers,
/// VPNs, tunnels). Falls back to well-known name prefixes when sysfs has no entry.
pub fn interface_is_virtual(name: &str) -> bool {
    let entry = Path::new("/sys/class/net").join(name);
    if entry.exists() {
        return !entry.join("device").exists();
    }
    is_virtual_interface(name)
}

/// Interfaces created by bridges, containers, VPNs and virtualization, by name.
pub fn is_virtual_interface(name: &str) -> bool {
    [
        "veth",
        "docker",
        "br-",
        "virbr",
        "vnet",
        "tun",
        "tap",
        "wg",
        "tailscale",
        "podman",
        "cni",
        "flannel",
        "lxc",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

#[derive(Default)]
pub struct SystemMonitor {
    previous_stat: Option<KernelStat>,
    previous_net: HashMap<String, NetCounters>,
    previous_disks: HashMap<String, DiskCounters>,
    previous_at: Option<Instant>,
}

fn rate(now: u64, before: Option<u64>, seconds: Option<f64>) -> Option<f64> {
    let seconds = seconds?;
    let before = before?;
    // A counter that went backwards (interface re-created, wrap) yields no rate this round.
    let delta = now.checked_sub(before)?;
    Some(delta as f64 / seconds)
}

impl SystemMonitor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self) -> MonitorSample {
        let now = Instant::now();
        let elapsed = self
            .previous_at
            .map(|at| now.duration_since(at).as_secs_f64())
            .filter(|s| *s > 0.0);

        let stat = procfs::read_kernel_stat().ok();
        let (cpu_total, cpu_cores) = match (&stat, &self.previous_stat) {
            (Some(current), Some(previous)) => (
                current.total.busy_since(&previous.total),
                current
                    .cores
                    .iter()
                    .enumerate()
                    .map(|(i, core)| {
                        previous
                            .cores
                            .get(i)
                            .and_then(|prev: &CpuTimes| core.busy_since(prev))
                    })
                    .collect(),
            ),
            (Some(current), None) => (None, vec![None; current.cores.len()]),
            _ => (None, Vec::new()),
        };
        let core_count = stat.as_ref().map(|s| s.cores.len()).unwrap_or(0);

        let net_counters = procfs::read_net_dev();
        let network = net_counters
            .iter()
            .filter(|c| c.interface != "lo")
            .map(|c| {
                let previous = self.previous_net.get(&c.interface);
                NetRate {
                    interface: c.interface.clone(),
                    rx_bytes_per_sec: rate(c.rx_bytes, previous.map(|p| p.rx_bytes), elapsed),
                    tx_bytes_per_sec: rate(c.tx_bytes, previous.map(|p| p.tx_bytes), elapsed),
                    rx_total: c.rx_bytes,
                    tx_total: c.tx_bytes,
                    is_virtual: interface_is_virtual(&c.interface),
                }
            })
            .collect();

        let disk_counters: Vec<DiskCounters> = procfs::read_diskstats()
            .into_iter()
            .filter(|d| {
                storage::is_physical_disk_name(&d.name)
                    && Path::new("/sys/block").join(&d.name).exists()
            })
            .collect();
        let disks = disk_counters
            .iter()
            .map(|d| {
                let previous = self.previous_disks.get(&d.name);
                DiskRate {
                    name: d.name.clone(),
                    read_bytes_per_sec: rate(
                        d.sectors_read.saturating_mul(512),
                        previous.map(|p| p.sectors_read.saturating_mul(512)),
                        elapsed,
                    ),
                    write_bytes_per_sec: rate(
                        d.sectors_written.saturating_mul(512),
                        previous.map(|p| p.sectors_written.saturating_mul(512)),
                        elapsed,
                    ),
                    busy_fraction: rate(d.io_ms, previous.map(|p| p.io_ms), elapsed)
                        .map(|ms_per_sec| (ms_per_sec / 1000.0).clamp(0.0, 1.0) as f32),
                }
            })
            .collect();

        self.previous_net = net_counters
            .into_iter()
            .map(|c| (c.interface.clone(), c))
            .collect();
        self.previous_disks = disk_counters
            .into_iter()
            .map(|d| (d.name.clone(), d))
            .collect();
        self.previous_stat = stat;
        self.previous_at = Some(now);

        MonitorSample {
            cpu_total,
            cpu_cores,
            cpu_frequencies_mhz: crate::cpu::read_frequencies_mhz(core_count),
            load_average: procfs::read_loadavg(),
            memory: procfs::read_meminfo().ok(),
            zram: storage::read_zram(),
            network,
            disks,
            uptime_seconds: procfs::read_uptime(),
        }
    }
}

/// One reading of the memory figures a user cares about, derived without estimation.
pub fn memory_used_fraction(memory: &MemInfo) -> Option<f32> {
    (memory.total > 0).then(|| memory.used() as f32 / memory.total as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_sample_has_no_rates_and_the_second_has_them() {
        let mut monitor = SystemMonitor::new();
        let first = monitor.sample();
        assert_eq!(
            first.cpu_total, None,
            "no CPU rate without a previous sample"
        );
        assert!(first.network.iter().all(|n| n.rx_bytes_per_sec.is_none()));
        std::thread::sleep(std::time::Duration::from_millis(60));
        let second = monitor.sample();
        assert!(second.cpu_total.is_some());
        assert!(second.cpu_total.unwrap() <= 1.0);
        assert!(second.memory.is_some_and(|m| m.total > 0));
        assert_eq!(second.cpu_cores.len(), second.cpu_frequencies_mhz.len());
    }

    #[test]
    fn a_counter_that_went_backwards_yields_no_rate() {
        assert_eq!(rate(10, Some(20), Some(1.0)), None);
        assert_eq!(rate(30, Some(20), Some(2.0)), Some(5.0));
        assert_eq!(rate(30, None, Some(2.0)), None);
    }

    #[test]
    fn container_and_vpn_interfaces_are_virtual() {
        for name in [
            "veth12ab",
            "docker0",
            "br-1234",
            "virbr0",
            "wg0",
            "tailscale0",
        ] {
            assert!(is_virtual_interface(name), "{name}");
        }
        for name in ["enp3s0", "wlan0", "wlp0s20f3", "eth0"] {
            assert!(!is_virtual_interface(name), "{name}");
        }
    }
}
