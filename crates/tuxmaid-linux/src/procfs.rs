//! Parsers and readers for the `/proc` files TuxMaid uses.
//!
//! Parsers take the file contents as a string so they are tested against captured fixtures; the
//! readers are thin wrappers that read the live file. Nothing here writes to `/proc`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Fields of `/proc/<pid>/stat` TuxMaid needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcStat {
    pub pid: i32,
    /// Command name from the parenthesised field (may contain spaces and parentheses).
    pub comm: String,
    pub state: char,
    pub ppid: i32,
    /// User-mode CPU time in clock ticks.
    pub utime: u64,
    /// Kernel-mode CPU time in clock ticks.
    pub stime: u64,
    pub num_threads: i64,
    /// Process start time in clock ticks after boot. Together with the PID this identifies one
    /// process instance: a reused PID has a later start time.
    pub start_ticks: u64,
    /// Resident set size in pages.
    pub rss_pages: u64,
}

/// Parse one `/proc/<pid>/stat` line.
///
/// The command name may itself contain `)` and spaces, so the field boundary is the **last** `)`.
pub fn parse_stat(contents: &str) -> Option<ProcStat> {
    let open = contents.find('(')?;
    let close = contents.rfind(')')?;
    if close < open {
        return None;
    }
    let pid: i32 = contents[..open].trim().parse().ok()?;
    let comm = contents[open + 1..close].to_string();
    let rest: Vec<&str> = contents[close + 1..].split_whitespace().collect();
    // rest[0] is field 3 (state); field N is rest[N - 3].
    let field = |n: usize| rest.get(n - 3).copied();
    Some(ProcStat {
        pid,
        comm,
        state: field(3)?.chars().next()?,
        ppid: field(4)?.parse().ok()?,
        utime: field(14)?.parse().ok()?,
        stime: field(15)?.parse().ok()?,
        num_threads: field(20)?.parse().ok()?,
        start_ticks: field(22)?.parse().ok()?,
        rss_pages: field(24)?.parse().ok()?,
    })
}

pub fn read_stat(pid: i32) -> std::io::Result<ProcStat> {
    let contents = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    parse_stat(&contents).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "unparseable /proc stat")
    })
}

/// Real, effective UIDs from `/proc/<pid>/status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcStatus {
    pub real_uid: u32,
    pub effective_uid: u32,
    pub vm_swap_kib: Option<u64>,
}

pub fn parse_status(contents: &str) -> Option<ProcStatus> {
    let mut uids = None;
    let mut swap = None;
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            let values: Vec<u32> = rest
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            if values.len() >= 2 {
                uids = Some((values[0], values[1]));
            }
        } else if let Some(rest) = line.strip_prefix("VmSwap:") {
            swap = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok());
        }
    }
    let (real_uid, effective_uid) = uids?;
    Some(ProcStatus {
        real_uid,
        effective_uid,
        vm_swap_kib: swap,
    })
}

pub fn read_status(pid: i32) -> std::io::Result<ProcStatus> {
    let contents = std::fs::read_to_string(format!("/proc/{pid}/status"))?;
    parse_status(&contents).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "unparseable /proc status")
    })
}

/// The NUL-separated command line, joined with spaces for display.
pub fn read_cmdline(pid: i32) -> Option<String> {
    let bytes = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let parts: Vec<String> = bytes
        .split(|b| *b == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

/// The executable link target, when readable (other users' processes usually are not).
pub fn read_exe(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// Every numeric entry of `/proc`.
pub fn list_pids() -> Vec<i32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut pids: Vec<i32> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .filter(|pid| *pid > 0)
        .collect();
    pids.sort_unstable();
    pids
}

/// Kernel clock ticks per second (`_SC_CLK_TCK`).
pub fn clock_ticks_per_second() -> u64 {
    // SAFETY: sysconf has no preconditions.
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks > 0 {
        ticks as u64
    } else {
        100
    }
}

/// Page size in bytes.
pub fn page_size() -> u64 {
    // SAFETY: sysconf has no preconditions.
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if size > 0 {
        size as u64
    } else {
        4096
    }
}

/// Aggregate and per-core jiffies from `/proc/stat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
}

impl CpuTimes {
    pub fn total(&self) -> u64 {
        self.user
            + self.nice
            + self.system
            + self.idle
            + self.iowait
            + self.irq
            + self.softirq
            + self.steal
    }

    pub fn idle_all(&self) -> u64 {
        self.idle + self.iowait
    }

    /// Busy fraction in `0.0..=1.0` between two samples, or `None` when no time elapsed.
    pub fn busy_since(&self, earlier: &CpuTimes) -> Option<f32> {
        let total = self.total().checked_sub(earlier.total())?;
        if total == 0 {
            return None;
        }
        let idle = self.idle_all().saturating_sub(earlier.idle_all());
        Some((total.saturating_sub(idle) as f32 / total as f32).clamp(0.0, 1.0))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KernelStat {
    pub total: CpuTimes,
    pub cores: Vec<CpuTimes>,
    /// Boot time, seconds since the epoch.
    pub boot_time: Option<u64>,
    pub context_switches: Option<u64>,
    pub processes_running: Option<u64>,
}

pub fn parse_kernel_stat(contents: &str) -> KernelStat {
    let mut stat = KernelStat::default();
    for line in contents.lines() {
        let mut fields = line.split_whitespace();
        let Some(key) = fields.next() else { continue };
        if key == "cpu" || (key.starts_with("cpu") && key[3..].parse::<u32>().is_ok()) {
            let values: Vec<u64> = fields.filter_map(|v| v.parse().ok()).collect();
            let get = |i: usize| values.get(i).copied().unwrap_or(0);
            let times = CpuTimes {
                user: get(0),
                nice: get(1),
                system: get(2),
                idle: get(3),
                iowait: get(4),
                irq: get(5),
                softirq: get(6),
                steal: get(7),
            };
            if key == "cpu" {
                stat.total = times;
            } else {
                stat.cores.push(times);
            }
        } else if key == "btime" {
            stat.boot_time = fields.next().and_then(|v| v.parse().ok());
        } else if key == "ctxt" {
            stat.context_switches = fields.next().and_then(|v| v.parse().ok());
        } else if key == "procs_running" {
            stat.processes_running = fields.next().and_then(|v| v.parse().ok());
        }
    }
    stat
}

pub fn read_kernel_stat() -> std::io::Result<KernelStat> {
    Ok(parse_kernel_stat(&std::fs::read_to_string("/proc/stat")?))
}

/// `/proc/meminfo` values in bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemInfo {
    pub total: u64,
    pub free: u64,
    pub available: Option<u64>,
    pub buffers: u64,
    pub cached: u64,
    pub shmem: u64,
    pub sreclaimable: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

impl MemInfo {
    /// Memory in use by applications, the same quantity `free` reports as "used".
    pub fn used(&self) -> u64 {
        match self.available {
            Some(available) => self.total.saturating_sub(available),
            None => self
                .total
                .saturating_sub(self.free + self.buffers + self.cached + self.sreclaimable),
        }
    }

    pub fn swap_used(&self) -> u64 {
        self.swap_total.saturating_sub(self.swap_free)
    }
}

pub fn parse_meminfo(contents: &str) -> MemInfo {
    let mut values: HashMap<&str, u64> = HashMap::new();
    for line in contents.lines() {
        let mut parts = line.split_whitespace();
        let (Some(key), Some(value)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Ok(value) = value.parse::<u64>() else {
            continue;
        };
        let unit = parts.next();
        let bytes = if unit == Some("kB") {
            value.saturating_mul(1024)
        } else {
            value
        };
        values.insert(key.trim_end_matches(':'), bytes);
    }
    let get = |key: &str| values.get(key).copied().unwrap_or(0);
    MemInfo {
        total: get("MemTotal"),
        free: get("MemFree"),
        available: values.get("MemAvailable").copied(),
        buffers: get("Buffers"),
        cached: get("Cached"),
        shmem: get("Shmem"),
        sreclaimable: get("SReclaimable"),
        swap_total: get("SwapTotal"),
        swap_free: get("SwapFree"),
    }
}

pub fn read_meminfo() -> std::io::Result<MemInfo> {
    Ok(parse_meminfo(&std::fs::read_to_string("/proc/meminfo")?))
}

/// Uptime in seconds from `/proc/uptime`.
pub fn parse_uptime(contents: &str) -> Option<f64> {
    contents.split_whitespace().next()?.parse().ok()
}

pub fn read_uptime() -> Option<f64> {
    parse_uptime(&std::fs::read_to_string("/proc/uptime").ok()?)
}

/// 1/5/15-minute load averages.
pub fn parse_loadavg(contents: &str) -> Option<[f64; 3]> {
    let mut parts = contents.split_whitespace();
    Some([
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ])
}

pub fn read_loadavg() -> Option<[f64; 3]> {
    parse_loadavg(&std::fs::read_to_string("/proc/loadavg").ok()?)
}

/// Byte and packet counters of one interface from `/proc/net/dev`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetCounters {
    pub interface: String,
    pub rx_bytes: u64,
    pub rx_packets: u64,
    pub tx_bytes: u64,
    pub tx_packets: u64,
}

pub fn parse_net_dev(contents: &str) -> Vec<NetCounters> {
    contents
        .lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            let values: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            if values.len() < 16 {
                return None;
            }
            Some(NetCounters {
                interface: name.trim().to_string(),
                rx_bytes: values[0],
                rx_packets: values[1],
                tx_bytes: values[8],
                tx_packets: values[9],
            })
        })
        .collect()
}

pub fn read_net_dev() -> Vec<NetCounters> {
    std::fs::read_to_string("/proc/net/dev")
        .map(|c| parse_net_dev(&c))
        .unwrap_or_default()
}

/// Sector counters of one block device from `/proc/diskstats`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiskCounters {
    pub name: String,
    pub sectors_read: u64,
    pub sectors_written: u64,
    /// Milliseconds spent doing I/O.
    pub io_ms: u64,
}

pub fn parse_diskstats(contents: &str) -> Vec<DiskCounters> {
    contents
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 14 {
                return None;
            }
            Some(DiskCounters {
                name: parts[2].to_string(),
                sectors_read: parts[5].parse().ok()?,
                sectors_written: parts[9].parse().ok()?,
                io_ms: parts[12].parse().ok()?,
            })
        })
        .collect()
}

pub fn read_diskstats() -> Vec<DiskCounters> {
    std::fs::read_to_string("/proc/diskstats")
        .map(|c| parse_diskstats(&c))
        .unwrap_or_default()
}

/// One line of `/proc/self/mountinfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountInfo {
    pub mount_id: u32,
    pub major: u32,
    pub minor: u32,
    /// Root of the mount within its filesystem (for Btrfs, the subvolume path).
    pub root: PathBuf,
    pub mount_point: PathBuf,
    pub options: String,
    pub fs_type: String,
    pub source: String,
    pub super_options: String,
}

impl MountInfo {
    /// The `subvol=` super option, for Btrfs mounts.
    pub fn btrfs_subvolume(&self) -> Option<&str> {
        self.super_options
            .split(',')
            .chain(self.options.split(','))
            .find_map(|opt| opt.strip_prefix("subvol="))
    }

    pub fn is_read_only(&self) -> bool {
        self.options.split(',').any(|o| o == "ro")
    }
}

/// Decode the octal escapes (`\040` for space, …) mountinfo uses in paths.
pub fn unescape_mount_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let digits = &bytes[i + 1..i + 4];
            if digits.iter().all(|b| (b'0'..=b'7').contains(b)) {
                let digits = std::str::from_utf8(digits).unwrap_or("x");
                if let Ok(value) = u8::from_str_radix(digits, 8) {
                    out.push(value);
                    i += 4;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_mountinfo(contents: &str) -> Vec<MountInfo> {
    contents
        .lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let l: Vec<&str> = left.split_whitespace().collect();
            let r: Vec<&str> = right.split_whitespace().collect();
            if l.len() < 6 || r.len() < 2 {
                return None;
            }
            let (major, minor) = l[2].split_once(':')?;
            Some(MountInfo {
                mount_id: l[0].parse().ok()?,
                major: major.parse().ok()?,
                minor: minor.parse().ok()?,
                root: PathBuf::from(unescape_mount_path(l[3])),
                mount_point: PathBuf::from(unescape_mount_path(l[4])),
                options: l[5].to_string(),
                fs_type: r[0].to_string(),
                source: unescape_mount_path(r[1]),
                super_options: r.get(2).copied().unwrap_or_default().to_string(),
            })
        })
        .collect()
}

pub fn read_mountinfo() -> Vec<MountInfo> {
    std::fs::read_to_string("/proc/self/mountinfo")
        .map(|c| parse_mountinfo(&c))
        .unwrap_or_default()
}

/// The mount that contains `path`: the longest mount point that is a component prefix of it.
pub fn mount_containing<'a>(mounts: &'a [MountInfo], path: &Path) -> Option<&'a MountInfo> {
    // Later entries shadow earlier ones on the same mount point, so prefer the last match of the
    // longest prefix.
    mounts
        .iter()
        .filter(|m| path.starts_with(&m.mount_point))
        .max_by_key(|m| (m.mount_point.components().count(), m.mount_id))
}

/// Pseudo filesystems that never hold user data and are excluded from disk summaries.
pub fn is_pseudo_filesystem(fs_type: &str) -> bool {
    matches!(
        fs_type,
        "proc"
            | "sysfs"
            | "devtmpfs"
            | "devpts"
            | "tmpfs"
            | "securityfs"
            | "cgroup"
            | "cgroup2"
            | "pstore"
            | "efivarfs"
            | "bpf"
            | "autofs"
            | "mqueue"
            | "hugetlbfs"
            | "debugfs"
            | "tracefs"
            | "fusectl"
            | "configfs"
            | "binfmt_misc"
            | "ramfs"
            | "rpc_pipefs"
            | "nsfs"
            | "overlay"
            | "squashfs"
            | "fuse.portal"
            | "fuse.gvfsd-fuse"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_with_parentheses_and_spaces_in_comm_parses() {
        let line = "1234 (Web (Content) x) S 1 1234 1234 0 -1 4194560 100 0 0 0 250 75 0 0 20 0 7 0 98765 123456789 4321 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 3 0 0 0 0 0";
        let stat = parse_stat(line).expect("parses");
        assert_eq!(stat.pid, 1234);
        assert_eq!(stat.comm, "Web (Content) x");
        assert_eq!(stat.state, 'S');
        assert_eq!(stat.ppid, 1);
        assert_eq!(stat.utime, 250);
        assert_eq!(stat.stime, 75);
        assert_eq!(stat.num_threads, 7);
        assert_eq!(stat.start_ticks, 98765);
        assert_eq!(stat.rss_pages, 4321);
    }

    #[test]
    fn truncated_stat_is_rejected() {
        assert_eq!(parse_stat("12 (x) S 1 2"), None);
        assert_eq!(parse_stat("garbage"), None);
    }

    #[test]
    fn the_live_stat_of_this_process_matches_its_pid() {
        let pid = std::process::id() as i32;
        let stat = read_stat(pid).expect("own stat");
        assert_eq!(stat.pid, pid);
        assert!(stat.start_ticks > 0);
    }

    #[test]
    fn status_uids_and_swap_parse() {
        let status = "Name:\tbash\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\nVmSwap:\t     128 kB\n";
        assert_eq!(
            parse_status(status),
            Some(ProcStatus {
                real_uid: 1000,
                effective_uid: 1000,
                vm_swap_kib: Some(128)
            })
        );
    }

    #[test]
    fn cpu_busy_fraction_is_derived_from_deltas() {
        let a = CpuTimes {
            user: 100,
            idle: 100,
            ..Default::default()
        };
        let b = CpuTimes {
            user: 150,
            idle: 150,
            ..Default::default()
        };
        assert_eq!(b.busy_since(&a), Some(0.5));
        assert_eq!(a.busy_since(&a), None);
    }

    #[test]
    fn kernel_stat_parses_cores_and_btime() {
        let text = "cpu  10 0 10 80 0 0 0 0 0 0\ncpu0 5 0 5 40 0 0 0 0 0 0\ncpu1 5 0 5 40 0 0 0 0 0 0\nintr 1\nctxt 99\nbtime 1700000000\nprocs_running 3\n";
        let stat = parse_kernel_stat(text);
        assert_eq!(stat.cores.len(), 2);
        assert_eq!(stat.total.user, 10);
        assert_eq!(stat.boot_time, Some(1_700_000_000));
        assert_eq!(stat.context_switches, Some(99));
        assert_eq!(stat.processes_running, Some(3));
    }

    #[test]
    fn meminfo_used_follows_available() {
        let text = "MemTotal:       16000 kB\nMemFree:         2000 kB\nMemAvailable:    6000 kB\nBuffers:          100 kB\nCached:          3000 kB\nSwapTotal:       4000 kB\nSwapFree:        3000 kB\n";
        let info = parse_meminfo(text);
        assert_eq!(info.total, 16000 * 1024);
        assert_eq!(info.used(), 10000 * 1024);
        assert_eq!(info.swap_used(), 1000 * 1024);
    }

    #[test]
    fn net_dev_parses_interfaces() {
        let text = "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 1000 10 0 0 0 0 0 0 1000 10 0 0 0 0 0 0\n  eth0: 5000 50 0 0 0 0 0 0 7000 70 0 0 0 0 0 0\n";
        let parsed = parse_net_dev(text);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1].interface, "eth0");
        assert_eq!(parsed[1].rx_bytes, 5000);
        assert_eq!(parsed[1].tx_bytes, 7000);
    }

    #[test]
    fn mountinfo_parses_escapes_and_btrfs_subvolumes() {
        let text = "29 1 0:26 /@ / rw,noatime shared:1 - btrfs /dev/nvme0n1p2 rw,ssd,subvol=/@\n40 29 0:26 /@home /home rw,noatime shared:2 - btrfs /dev/nvme0n1p2 rw,subvol=/@home\n50 40 8:1 / /mnt/My\\040Disk rw - ext4 /dev/sda1 rw\n";
        let mounts = parse_mountinfo(text);
        assert_eq!(mounts.len(), 3);
        assert_eq!(mounts[0].btrfs_subvolume(), Some("/@"));
        assert_eq!(mounts[2].mount_point, PathBuf::from("/mnt/My Disk"));
        let home = mount_containing(&mounts, Path::new("/home/user/file")).expect("home mount");
        assert_eq!(home.mount_point, PathBuf::from("/home"));
        let root = mount_containing(&mounts, Path::new("/etc/hosts")).expect("root mount");
        assert_eq!(root.mount_point, PathBuf::from("/"));
    }

    #[test]
    fn diskstats_parses_sector_counters() {
        let text =
            " 259       0 nvme0n1 1000 0 80000 500 2000 0 160000 900 0 1200 1400 0 0 0 0 0 0\n";
        let parsed = parse_diskstats(text);
        assert_eq!(parsed[0].name, "nvme0n1");
        assert_eq!(parsed[0].sectors_read, 80000);
        assert_eq!(parsed[0].sectors_written, 160000);
        assert_eq!(parsed[0].io_ms, 1200);
    }
}
