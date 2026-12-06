//! CPU identity and frequencies from `/proc/cpuinfo` and cpufreq sysfs.

use std::collections::HashSet;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuIdentity {
    pub model: Option<String>,
    pub vendor: Option<String>,
    /// Logical CPUs (hardware threads) listed in `/proc/cpuinfo`.
    pub logical: usize,
    /// Distinct `(physical id, core id)` pairs; `None` when the kernel does not report topology.
    pub physical_cores: Option<usize>,
    pub sockets: Option<usize>,
}

pub fn parse_cpuinfo(contents: &str) -> CpuIdentity {
    let mut identity = CpuIdentity::default();
    let mut cores = HashSet::new();
    let mut sockets = HashSet::new();
    let mut physical: Option<String> = None;
    for line in contents.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "processor" => {
                identity.logical += 1;
                physical = None;
            }
            "model name" | "Model" if identity.model.is_none() && !value.is_empty() => {
                identity.model = Some(value.to_string());
            }
            "vendor_id" | "CPU implementer" if identity.vendor.is_none() => {
                identity.vendor = Some(value.to_string());
            }
            "physical id" => {
                physical = Some(value.to_string());
                sockets.insert(value.to_string());
            }
            "core id" => {
                cores.insert((physical.clone().unwrap_or_default(), value.to_string()));
            }
            _ => {}
        }
    }
    identity.physical_cores = (!cores.is_empty()).then_some(cores.len());
    identity.sockets = (!sockets.is_empty()).then_some(sockets.len());
    identity
}

pub fn read_identity() -> CpuIdentity {
    std::fs::read_to_string("/proc/cpuinfo")
        .map(|c| parse_cpuinfo(&c))
        .unwrap_or_default()
}

/// Current frequency of each logical CPU in MHz, `None` where cpufreq is not exposed.
pub fn read_frequencies_mhz(cpu_count: usize) -> Vec<Option<u32>> {
    read_frequencies_in(Path::new("/sys/devices/system/cpu"), cpu_count)
}

pub fn read_frequencies_in(root: &Path, cpu_count: usize) -> Vec<Option<u32>> {
    (0..cpu_count)
        .map(|index| {
            std::fs::read_to_string(root.join(format!("cpu{index}/cpufreq/scaling_cur_freq")))
                .ok()
                .and_then(|raw| raw.trim().parse::<u64>().ok())
                .map(|khz| (khz / 1000) as u32)
        })
        .collect()
}

/// The scaling governor of CPU 0, when cpufreq is available.
pub fn read_governor() -> Option<String> {
    std::fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_intel_cpuinfo_counts_threads_and_cores() {
        let text = "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: 13th Gen Intel(R) Core(TM) i7-13620H\nphysical id\t: 0\ncore id\t\t: 0\n\nprocessor\t: 1\nvendor_id\t: GenuineIntel\nmodel name\t: 13th Gen Intel(R) Core(TM) i7-13620H\nphysical id\t: 0\ncore id\t\t: 0\n\nprocessor\t: 2\nphysical id\t: 0\ncore id\t\t: 8\n";
        let identity = parse_cpuinfo(text);
        assert_eq!(identity.logical, 3);
        assert_eq!(identity.physical_cores, Some(2));
        assert_eq!(identity.sockets, Some(1));
        assert_eq!(
            identity.model.as_deref(),
            Some("13th Gen Intel(R) Core(TM) i7-13620H")
        );
    }

    #[test]
    fn missing_topology_is_unknown_not_zero() {
        let identity = parse_cpuinfo("processor : 0\nModel : Raspberry Pi 4\n");
        assert_eq!(identity.physical_cores, None);
        assert_eq!(identity.model.as_deref(), Some("Raspberry Pi 4"));
    }

    #[test]
    fn frequencies_are_read_per_cpu_and_missing_ones_are_none() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("cpu0/cpufreq")).unwrap();
        std::fs::write(
            dir.path().join("cpu0/cpufreq/scaling_cur_freq"),
            "2400000\n",
        )
        .unwrap();
        assert_eq!(read_frequencies_in(dir.path(), 2), vec![Some(2400), None]);
    }
}
