use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use tuxmaid_linux::process::{signal_verified, ProcessIdentity, StopSignal};
use tuxmaid_linux::procfs;

/// One sample every five seconds, over a ten-minute growth window. A process must be watched for
/// the whole window before a growth number is reported, so a short spike can never be presented
/// as sustained growth.
pub const SAMPLE_INTERVAL_SECONDS: u64 = 5;
pub const GROWTH_WINDOW_SECONDS: u64 = 10 * 60;
pub const HISTORY_RETENTION_SECONDS: u64 = GROWTH_WINDOW_SECONDS + 2 * SAMPLE_INTERVAL_SECONDS;
pub const GROWTH_BUCKET_COUNT: usize = 10;
pub const GROWTH_REQUIRED_INCREASING_BUCKETS: usize = 7;
pub const GROWTH_MINIMUM_BYTES: u64 = 256 * 1024 * 1024;
pub const GROWTH_MINIMUM_RATIO: f64 = 0.25;
pub const GROWTH_WINDOW_TOLERANCE_SECONDS: u64 = 5;
pub const MAX_UI_HISTORY_POINTS: usize = 121;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub executable: String,
    pub application: Option<String>,
    pub rss_bytes: u64,
    pub cpu_percent: f32,
    pub category: String,
    pub is_protected: bool,
    pub growth_bytes_per_sec: f64,
    pub start_time: u64,
    pub uid: Option<u32>,
    /// Desktop application id from the process's systemd scope/service (`app-<id>-….scope`),
    /// used to group helper processes under their application.
    pub bundle_path: Option<String>,
    /// Full command line, for search and the detail panel.
    pub command_line: String,
    /// Kernel state letter (`R`, `S`, `D`, `Z`, …).
    pub state: char,
    pub threads: i64,
    /// Median change across the ten-minute window, once the window is complete.
    pub growth_bytes: Option<i64>,
    pub growing: bool,
    pub history_ready: bool,
    pub growth_window_seconds: u64,
    pub growth_elapsed_seconds: u64,
    pub growth_remaining_seconds: u64,
    /// Downsampled resident-memory history, oldest first, for the row sparkline and detail graph.
    pub memory_history: Vec<u64>,
    /// CPU % at the same sampling points, oldest first. A process's first sample has no rate
    /// yet and adds no point (it is not reported as 0 %).
    pub cpu_history: Vec<f32>,
}

/// Result of the ten-minute growth detector.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GrowthStats {
    pub bytes: Option<i64>,
    pub growing: bool,
    pub ready: bool,
    pub elapsed_seconds: u64,
    pub remaining_seconds: u64,
}

struct ProcessHistory {
    start_time: u64,
    samples: Vec<(Instant, u64)>,
    /// CPU rate at each sample that had a previous measurement to compare with.
    cpu_samples: Vec<(Instant, f32)>,
}

/// CPU time of one process at the previous sample, for the per-process CPU rate.
struct CpuSample {
    start_time: u64,
    ticks: u64,
    at: Instant,
}

/// Process names that are part of the session, the display stack or system plumbing. Stopping
/// one can end the login session, drop the display or break authentication, so they are never
/// offered for termination.
pub const PROTECTED_PROCESS_NAMES: &[&str] = &[
    "systemd",
    "init",
    "dbus-daemon",
    "dbus-broker",
    "dbus-broker-launch",
    "Xorg",
    "Xwayland",
    "kwin_wayland",
    "kwin_wayland_wrapper",
    "kwin_x11",
    "plasmashell",
    "ksmserver",
    "kded5",
    "kded6",
    "startplasma-wayland",
    "startplasma-x11",
    "gnome-shell",
    "gnome-session-binary",
    "gnome-session-ctl",
    "mutter",
    "gdm",
    "gdm-wayland-session",
    "gdm-x-session",
    "sddm",
    "sddm-helper",
    "lightdm",
    "pipewire",
    "pipewire-pulse",
    "wireplumber",
    "pulseaudio",
    "xdg-desktop-portal",
    "xdg-desktop-portal-kde",
    "xdg-desktop-portal-gnome",
    "xdg-desktop-portal-gtk",
    "xdg-document-portal",
    "xdg-permission-store",
    "at-spi-bus-launcher",
    "at-spi2-registryd",
    "gpg-agent",
    "ssh-agent",
    "gnome-keyring-daemon",
    "kwalletd5",
    "kwalletd6",
    "polkit-kde-authentication-agent-1",
    "polkit-gnome-authentication-agent-1",
    "polkitd",
    "NetworkManager",
    // Other compositors and window managers, their session managers and launchers.
    "sway",
    "Hyprland",
    "niri",
    "labwc",
    "river",
    "wayfire",
    "cosmic-comp",
    "cosmic-session",
    "xfwm4",
    "xfce4-session",
    "cinnamon",
    "cinnamon-session",
    "cinnamon-session-binary",
    "muffin",
    "marco",
    "mate-session",
    "budgie-wm",
    "lxqt-session",
    "openbox",
    "i3",
    "uwsm",
    // Authentication agents and secret services of other desktops.
    "lxpolkit",
    "lxqt-policykit-agent",
    "polkit-mate-authentication-agent-1",
    "xfce-polkit",
    "hyprpolkitagent",
    "cosmic-osd",
    "ksecretd",
    "tuxmaid",
    "TuxMaid",
];

/// NixOS runs programs through wrappers named `.<name>-wrapped`; compare the wrapped name.
fn unwrapped(name: &str) -> &str {
    name.strip_prefix('.')
        .and_then(|rest| rest.strip_suffix("-wrapped"))
        .unwrap_or(name)
}

pub struct MemoryService {
    history: Mutex<HashMap<u32, ProcessHistory>>,
    cpu: Mutex<HashMap<u32, CpuSample>>,
    protected_names: HashSet<&'static str>,
}

impl Default for MemoryService {
    fn default() -> Self {
        Self {
            history: Mutex::new(HashMap::new()),
            cpu: Mutex::new(HashMap::new()),
            protected_names: PROTECTED_PROCESS_NAMES.iter().copied().collect(),
        }
    }
}

/// The PIDs of this process and every ancestor up to PID 1. Stopping one of them could stop
/// TuxMaid itself (its terminal, its session launcher), so they are protected.
fn own_ancestry() -> HashSet<u32> {
    let mut chain = HashSet::new();
    let mut pid = std::process::id() as i32;
    for _ in 0..64 {
        chain.insert(pid as u32);
        match procfs::read_stat(pid) {
            Ok(stat) if stat.ppid > 0 && stat.ppid != pid => pid = stat.ppid,
            _ => break,
        }
    }
    chain
}

/// The desktop application id systemd assigned to a process's unit, if any.
///
/// Desktop environments launch applications in `app[-<launcher>]-<id>[@…].service` or
/// `app[-<launcher>]-<id>-<random>.scope` units. The id groups an application's helper processes.
pub fn application_from_cgroup(cgroup: &str) -> Option<String> {
    let line = cgroup.lines().find(|line| line.starts_with("0::"))?;
    let unit = line.rsplit('/').find(|part| part.starts_with("app-"))?;
    let unit = unit
        .strip_suffix(".scope")
        .or_else(|| unit.strip_suffix(".service"))?;
    let mut rest = unit.strip_prefix("app-")?;
    // Optional launcher prefixes used by desktop environments.
    for launcher in ["flatpak-", "gnome-"] {
        if let Some(stripped) = rest.strip_prefix(launcher) {
            rest = stripped;
            break;
        }
    }
    let rest = rest.split('@').next().unwrap_or(rest);
    // Scopes end in `-<random>` (digits or hex); drop that suffix.
    let id = match rest.rsplit_once('-') {
        Some((head, tail))
            if !tail.is_empty()
                && tail.chars().all(|c| c.is_ascii_hexdigit())
                && !head.is_empty() =>
        {
            head
        }
        _ => rest,
    };
    let id = id.replace("\\x2d", "-");
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

fn read_application(pid: i32) -> Option<String> {
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    application_from_cgroup(&cgroup)
}

impl MemoryService {
    pub fn new() -> Self {
        Self::default()
    }

    /// One snapshot of every process visible in `/proc`.
    pub fn snapshot(&self) -> Vec<ProcessInfo> {
        let now = Instant::now();
        let ticks_per_second = procfs::clock_ticks_per_second() as f64;
        let page_size = procfs::page_size();
        let current_uid = unsafe { libc::getuid() };
        let ancestry = own_ancestry();

        let mut history = self
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut cpu = self
            .cpu
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut results = Vec::new();
        let mut seen = HashSet::new();
        for pid in procfs::list_pids() {
            let Ok(stat) = procfs::read_stat(pid) else {
                continue;
            };
            let raw_pid = pid as u32;
            seen.insert(raw_pid);
            let status = procfs::read_status(pid).ok();
            let uid = status.as_ref().map(|s| s.real_uid);
            // Kernel threads have no command line and descend from kthreadd (PID 2).
            let command_line = procfs::read_cmdline(pid).unwrap_or_default();
            let kernel_thread = raw_pid == 2 || stat.ppid == 2;
            let exe = procfs::read_exe(pid)
                .map(|path| path.to_string_lossy().to_string())
                .unwrap_or_default();
            let name = stat.comm.clone();
            let rss = stat.rss_pages.saturating_mul(page_size);
            let start_time = stat.start_ticks;

            // CPU rate since the previous sample of the same process instance.
            let ticks = stat.utime + stat.stime;
            let cpu_rate = match cpu.get(&raw_pid) {
                Some(previous) if previous.start_time == start_time => {
                    let elapsed = now.duration_since(previous.at).as_secs_f64();
                    (elapsed > 0.0).then(|| {
                        let used = ticks.saturating_sub(previous.ticks) as f64 / ticks_per_second;
                        (used / elapsed * 100.0) as f32
                    })
                }
                _ => None,
            };
            let cpu_percent = cpu_rate.unwrap_or(0.0);
            cpu.insert(
                raw_pid,
                CpuSample {
                    start_time,
                    ticks,
                    at: now,
                },
            );

            // A reused PID must never inherit another process's growth history.
            let entry = history.entry(raw_pid).or_insert_with(|| ProcessHistory {
                start_time,
                samples: Vec::new(),
                cpu_samples: Vec::new(),
            });
            if entry.start_time != start_time {
                entry.start_time = start_time;
                entry.samples.clear();
                entry.cpu_samples.clear();
            }
            // A manual refresh inside the sampling interval must not add a second sample, or the
            // ten-minute buckets would be weighted by how often the user clicked.
            let should_sample = entry.samples.last().is_none_or(|(last, _)| {
                now.duration_since(*last).as_secs() >= SAMPLE_INTERVAL_SECONDS
            });
            if should_sample {
                entry.samples.push((now, rss));
                if let Some(rate) = cpu_rate {
                    entry.cpu_samples.push((now, rate));
                }
            }
            entry
                .samples
                .retain(|(t, _)| now.duration_since(*t).as_secs() <= HISTORY_RETENTION_SECONDS);
            entry
                .cpu_samples
                .retain(|(t, _)| now.duration_since(*t).as_secs() <= HISTORY_RETENTION_SECONDS);
            let cpu_history: Vec<f32> = entry
                .cpu_samples
                .iter()
                .rev()
                .take(MAX_UI_HISTORY_POINTS)
                .rev()
                .map(|(_, rate)| *rate)
                .collect();

            let growth = compute_growth(&entry.samples, now);
            let memory_history: Vec<u64> = entry
                .samples
                .iter()
                .rev()
                .take(MAX_UI_HISTORY_POINTS)
                .rev()
                .map(|(_, bytes)| *bytes)
                .collect();

            let is_protected = raw_pid == 1
                || kernel_thread
                || ancestry.contains(&raw_pid)
                || is_protected_process(&self.protected_names, &name, &exe)
                || uid.is_none_or(|process_uid| process_uid != current_uid);

            let application = if kernel_thread {
                None
            } else {
                read_application(pid)
            };
            let category = if kernel_thread {
                "kernel"
            } else if is_protected {
                "protected"
            } else if application.is_some() {
                "applications"
            } else if is_developer_executable(&exe) {
                "developer"
            } else if rss > 500 * 1024 * 1024 {
                "high"
            } else {
                "system"
            };

            results.push(ProcessInfo {
                pid: raw_pid,
                ppid: stat.ppid.max(0) as u32,
                name,
                executable: exe,
                application: application.clone(),
                rss_bytes: rss,
                cpu_percent,
                category: category.into(),
                is_protected,
                growth_bytes_per_sec: growth.bytes.unwrap_or(0) as f64
                    / GROWTH_WINDOW_SECONDS as f64,
                start_time,
                uid,
                bundle_path: application,
                command_line,
                state: stat.state,
                threads: stat.num_threads,
                growth_bytes: growth.bytes,
                growing: growth.growing,
                history_ready: growth.ready,
                growth_window_seconds: GROWTH_WINDOW_SECONDS,
                growth_elapsed_seconds: growth.elapsed_seconds,
                growth_remaining_seconds: growth.remaining_seconds,
                memory_history,
                cpu_history,
            });
        }

        // Bounded memory: forget processes that exited.
        history.retain(|pid, entry| {
            entry
                .samples
                .retain(|(t, _)| now.duration_since(*t).as_secs() <= HISTORY_RETENTION_SECONDS);
            seen.contains(pid) && !entry.samples.is_empty()
        });
        cpu.retain(|pid, _| seen.contains(pid));

        results.sort_by_key(|a| std::cmp::Reverse(a.rss_bytes));
        results
    }

    /// Sends exactly one reviewed signal through a pidfd. A graceful request never escalates to
    /// SIGKILL.
    pub fn terminate_process_checked(
        &self,
        pid: u32,
        expected_start_time: Option<u64>,
        expected_executable: Option<&str>,
        force: bool,
    ) -> Result<(), String> {
        if pid <= 1 {
            return Err("Cannot terminate system root PID 1".into());
        }
        if pid == std::process::id() {
            return Err("Cannot terminate TuxMaid self process".into());
        }
        let current_uid = unsafe { libc::getuid() };
        if current_uid == 0 {
            return Err("TuxMaid must run as a normal user, never as root".into());
        }
        if own_ancestry().contains(&pid) {
            return Err("Cannot terminate a process TuxMaid itself runs under".into());
        }
        let Some(expected_time) = expected_start_time else {
            return Err("The reviewed process identity is incomplete; nothing was sent".into());
        };

        let pid_i = pid as i32;
        let stat =
            procfs::read_stat(pid_i).map_err(|_| format!("Process with PID {pid} not found"))?;
        let exe = procfs::read_exe(pid_i)
            .map(|path| path.to_string_lossy().to_string())
            .unwrap_or_default();
        if stat.ppid == 2 {
            return Err("Kernel threads cannot be terminated".into());
        }
        if is_protected_process(&self.protected_names, &stat.comm, &exe) {
            return Err(format!(
                "Process '{}' is protected and cannot be terminated",
                stat.comm
            ));
        }
        // Without an executable path the process identity cannot be compared with the one that
        // was reviewed, so no signal is sent.
        if exe.is_empty() {
            return Err(format!(
                "The executable of process '{}' (PID {pid}) could not be read; its identity cannot be verified",
                stat.comm
            ));
        }
        if stat.start_ticks != expected_time {
            return Err(format!(
                "Process identity changed: PID {pid} was recycled (reviewed start {expected_time} != current start {})",
                stat.start_ticks
            ));
        }
        if let Some(expected_executable) = expected_executable {
            // A deleted executable (after a package upgrade) is reported with a " (deleted)"
            // suffix; it is still the same process instance, which the start time proves.
            let current = exe.trim_end_matches(" (deleted)");
            let reviewed = expected_executable.trim_end_matches(" (deleted)");
            if !expected_executable.is_empty() && current != reviewed {
                return Err(format!(
                    "Process executable changed after review: PID {pid} now runs {exe}"
                ));
            }
        }

        let identity = ProcessIdentity {
            pid: pid_i,
            start_ticks: expected_time,
            uid: current_uid,
        };
        let signal = if force {
            StopSignal::Kill
        } else {
            StopSignal::Terminate
        };
        signal_verified(&identity, signal)
            .map_err(|error| format!("{} was not sent to PID {pid}: {error}", signal.name()))
    }
}

fn is_developer_executable(exe: &str) -> bool {
    let name = Path::new(exe)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    [
        "node",
        "cargo",
        "rustc",
        "rust-analyzer",
        "python",
        "python3",
        "git",
        "java",
        "go",
        "gopls",
        "dart",
        "flutter",
        "clangd",
        "gcc",
        "cc1",
        "cc1plus",
        "ld",
        "make",
        "cmake",
        "ninja",
        "gradle",
        "mvn",
        "bun",
        "deno",
    ]
    .iter()
    .any(|tool| name == *tool || name.starts_with(&format!("{tool}3.")))
}

/// Whether a process is protected, by its reported name or by its executable's file name (the
/// kernel truncates `comm` to 15 bytes).
pub fn is_protected_process<S: std::hash::BuildHasher>(
    protected_names: &std::collections::HashSet<&'static str, S>,
    name: &str,
    executable: &str,
) -> bool {
    let executable_name = Path::new(executable.trim_end_matches(" (deleted)"))
        .file_name()
        .map(|file| unwrapped(&file.to_string_lossy()).to_string())
        .unwrap_or_default();
    let name = unwrapped(name);
    protected_names.contains(name)
        || name.starts_with("systemd")
        || (!executable_name.is_empty() && protected_names.contains(executable_name.as_str()))
        || executable_name.starts_with("systemd")
        || executable.starts_with("/usr/lib/systemd/")
        || executable.starts_with("/lib/systemd/")
}

/// Ten-minute growth detector.
///
/// The window is divided into ten one-minute buckets and each bucket is reduced to the median of
/// its samples, so one noisy sample cannot make a process look like it is leaking. A number is
/// only reported once every bucket exists and the window is complete; growth requires at least
/// 256 MiB, at least a 25% increase over the first bucket, and seven increasing bucket medians.
pub fn compute_growth(samples: &[(Instant, u64)], now: Instant) -> GrowthStats {
    let window_start = now
        .checked_sub(std::time::Duration::from_secs(GROWTH_WINDOW_SECONDS))
        .unwrap_or(now);
    let window: Vec<(Instant, u64)> = samples
        .iter()
        .copied()
        .filter(|(at, _)| *at >= window_start)
        .collect();
    let Some(&(first_at, _)) = window.first() else {
        return GrowthStats {
            remaining_seconds: GROWTH_WINDOW_SECONDS,
            ..GrowthStats::default()
        };
    };

    let elapsed = now
        .duration_since(first_at)
        .as_secs()
        .min(GROWTH_WINDOW_SECONDS);
    let remaining = GROWTH_WINDOW_SECONDS.saturating_sub(elapsed);

    let mut buckets: Vec<Vec<u64>> = vec![Vec::new(); GROWTH_BUCKET_COUNT];
    for (at, bytes) in &window {
        let offset = at.duration_since(first_at).as_secs() / 60;
        let index = (offset as usize).min(GROWTH_BUCKET_COUNT - 1);
        buckets[index].push(*bytes);
    }
    let ready = elapsed + GROWTH_WINDOW_TOLERANCE_SECONDS >= GROWTH_WINDOW_SECONDS
        && buckets.iter().all(|bucket| !bucket.is_empty());
    if !ready {
        return GrowthStats {
            bytes: None,
            growing: false,
            ready: false,
            elapsed_seconds: elapsed,
            remaining_seconds: remaining,
        };
    }

    let medians: Vec<i64> = buckets
        .iter()
        .map(|bucket| {
            let mut sorted = bucket.clone();
            sorted.sort_unstable();
            if sorted.len() % 2 == 0 {
                let middle = sorted.len() / 2;
                ((sorted[middle - 1] + sorted[middle]) / 2) as i64
            } else {
                sorted[sorted.len() / 2] as i64
            }
        })
        .collect();
    let delta = medians[GROWTH_BUCKET_COUNT - 1] - medians[0];
    let increasing = medians.windows(2).filter(|pair| pair[1] > pair[0]).count();
    let growing = delta >= GROWTH_MINIMUM_BYTES as i64
        && (delta as f64) > (medians[0] as f64) * GROWTH_MINIMUM_RATIO
        && increasing >= GROWTH_REQUIRED_INCREASING_BUCKETS;
    GrowthStats {
        bytes: Some(delta),
        growing,
        ready: true,
        elapsed_seconds: elapsed,
        remaining_seconds: remaining,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "samples for 11 s; run with --ignored"]
    fn cpu_history_fills_for_a_busy_process() {
        // A child that burns CPU, sampled three times SAMPLE_INTERVAL_SECONDS apart.
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "while :; do :; done"])
            .spawn()
            .expect("busy child");
        let service = MemoryService::new();
        for _ in 0..3 {
            service.snapshot();
            std::thread::sleep(
                std::time::Duration::from_secs(SAMPLE_INTERVAL_SECONDS)
                    + std::time::Duration::from_millis(200),
            );
        }
        let last = service.snapshot();
        let _ = child.kill();
        let _ = child.wait();
        let busy = last
            .iter()
            .find(|process| process.pid == child.id())
            .expect("child sampled");
        assert!(busy.cpu_history.len() >= 2, "{:?}", busy.cpu_history);
        assert!(
            busy.cpu_history.iter().skip(1).all(|rate| *rate > 50.0),
            "a busy loop uses most of a CPU: {:?}",
            busy.cpu_history
        );
    }

    #[test]
    fn a_first_sample_reports_no_cpu_history_point() {
        // The first snapshot has nothing to compare CPU time with, so no process may show a
        // CPU point yet (a fabricated 0 % would be a measurement that was never made).
        let service = MemoryService::new();
        let first = service.snapshot();
        assert!(!first.is_empty());
        assert!(first.iter().all(|process| process.cpu_history.is_empty()));
    }
    use std::time::Duration;

    #[test]
    fn application_ids_come_from_systemd_app_units() {
        let scope = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-org.kde.konsole-1234.scope\n";
        assert_eq!(
            application_from_cgroup(scope).as_deref(),
            Some("org.kde.konsole")
        );
        let flatpak = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-flatpak-org.mozilla.firefox-98765.scope\n";
        assert_eq!(
            application_from_cgroup(flatpak).as_deref(),
            Some("org.mozilla.firefox")
        );
        let gnome = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-org.gnome.Nautilus-4242.scope\n";
        assert_eq!(
            application_from_cgroup(gnome).as_deref(),
            Some("org.gnome.Nautilus")
        );
        let service = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-org.kde.kalendarac@autostart.service\n";
        assert_eq!(
            application_from_cgroup(service).as_deref(),
            Some("org.kde.kalendarac")
        );
        let session = "0::/user.slice/user-1000.slice/session-2.scope\n";
        assert_eq!(application_from_cgroup(session), None);
    }

    #[test]
    fn systemd_and_session_processes_are_protected() {
        let names: HashSet<&'static str> = PROTECTED_PROCESS_NAMES.iter().copied().collect();
        assert!(is_protected_process(
            &names,
            "systemd",
            "/usr/lib/systemd/systemd"
        ));
        assert!(is_protected_process(&names, "systemd-journal", ""));
        assert!(is_protected_process(
            &names,
            "kwin_wayland",
            "/usr/bin/kwin_wayland"
        ));
        assert!(is_protected_process(
            &names,
            "short",
            "/usr/bin/gnome-shell"
        ));
        assert!(!is_protected_process(
            &names,
            "firefox",
            "/usr/lib/firefox/firefox"
        ));
    }

    #[test]
    fn compositors_session_managers_and_agents_beyond_kde_and_gnome_are_protected() {
        let names: HashSet<&'static str> = PROTECTED_PROCESS_NAMES.iter().copied().collect();
        for (name, exe) in [
            ("sway", "/usr/bin/sway"),
            ("Hyprland", "/usr/bin/Hyprland"),
            ("niri", "/usr/bin/niri"),
            ("labwc", "/usr/bin/labwc"),
            ("cosmic-comp", "/usr/bin/cosmic-comp"),
            ("xfwm4", "/usr/bin/xfwm4"),
            ("xfce4-session", "/usr/bin/xfce4-session"),
            ("cinnamon", "/usr/bin/cinnamon"),
            ("ksecretd", "/usr/bin/ksecretd"),
            ("lxpolkit", "/usr/bin/lxpolkit"),
            ("hyprpolkitagent", "/usr/lib/hyprpolkitagent"),
            ("uwsm", "/usr/bin/uwsm"),
            // NixOS wraps binaries as `.<name>-wrapped`.
            (".sway-wrapped", "/nix/store/abc-sway/bin/.sway-wrapped"),
        ] {
            assert!(is_protected_process(&names, name, exe), "{name}");
        }
        assert!(!is_protected_process(
            &names,
            ".firefox-wrapped",
            "/nix/store/x/.firefox-wrapped"
        ));
    }

    #[test]
    fn the_snapshot_contains_this_process_with_a_verifiable_identity() {
        let service = MemoryService::new();
        let snapshot = service.snapshot();
        let me = snapshot
            .iter()
            .find(|p| p.pid == std::process::id())
            .expect("own process in snapshot");
        assert!(me.is_protected, "TuxMaid never offers itself");
        assert!(me.start_time > 0);
        assert!(me.rss_bytes > 0);
    }

    #[test]
    fn termination_of_a_reused_pid_identity_is_refused() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("sleep");
        let pid = child.id();
        let stat = procfs::read_stat(pid as i32).expect("stat");
        let service = MemoryService::new();
        let error = service
            .terminate_process_checked(pid, Some(stat.start_ticks + 7), None, true)
            .expect_err("a different start time is another process");
        assert!(error.contains("recycled"), "{error}");
        assert!(
            child.try_wait().expect("try_wait").is_none(),
            "still running"
        );
        service
            .terminate_process_checked(pid, Some(stat.start_ticks), Some("/usr/bin/sleep"), false)
            .or_else(|_| {
                service.terminate_process_checked(pid, Some(stat.start_ticks), None, false)
            })
            .expect("the reviewed identity is signalled");
        let status = child.wait().expect("wait");
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            status.signal(),
            Some(libc::SIGTERM),
            "graceful stop never escalates"
        );
    }

    #[test]
    fn a_missing_start_time_refuses_to_signal() {
        let service = MemoryService::new();
        let error = service
            .terminate_process_checked(999_999, None, None, false)
            .expect_err("incomplete identity");
        assert!(error.contains("incomplete"));
    }

    fn series(now: Instant, values: &[u64]) -> Vec<(Instant, u64)> {
        let count = values.len();
        values
            .iter()
            .enumerate()
            .map(|(index, bytes)| {
                let age = 60 * (count - 1 - index) as u64;
                (now - Duration::from_secs(age), *bytes)
            })
            .collect()
    }

    #[test]
    fn growth_is_not_reported_before_the_window_is_complete() {
        let now = Instant::now();
        let values: Vec<u64> = (0..6)
            .map(|i| 512 * 1024 * 1024 + i * 40 * 1024 * 1024)
            .collect();
        let stats = compute_growth(&series(now, &values), now);
        assert!(!stats.ready);
        assert_eq!(stats.bytes, None);
        assert_eq!(stats.elapsed_seconds, 300);
        assert_eq!(stats.remaining_seconds, 300);
    }

    #[test]
    fn seven_increasing_buckets_over_256_mib_are_sustained_growth() {
        let now = Instant::now();
        let values: Vec<u64> = (0..11)
            .map(|i| 512 * 1024 * 1024 + i * 40 * 1024 * 1024)
            .collect();
        let stats = compute_growth(&series(now, &values), now);
        assert!(stats.ready);
        assert!(stats.growing);
        assert_eq!(stats.bytes, Some(380 * 1024 * 1024));
        assert_eq!(stats.remaining_seconds, 0);
    }

    #[test]
    fn a_flat_series_is_ready_but_not_growing() {
        let now = Instant::now();
        let values = vec![512 * 1024 * 1024; 11];
        let stats = compute_growth(&series(now, &values), now);
        assert!(stats.ready);
        assert!(!stats.growing);
        assert_eq!(stats.bytes, Some(0));
    }

    #[test]
    fn a_short_spike_is_not_sustained_growth() {
        let now = Instant::now();
        let mut values = vec![512 * 1024 * 1024; 11];
        values[9] = 1024 * 1024 * 1024;
        values[10] = 1400 * 1024 * 1024;
        let stats = compute_growth(&series(now, &values), now);
        assert!(stats.ready);
        assert!(!stats.growing);
    }
}
