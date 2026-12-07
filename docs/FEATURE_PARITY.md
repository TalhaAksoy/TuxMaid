# Feature parity

Status values: **Done** (implemented and tested; its read-only side was observed with real data on
the reference system — every tab was captured on 2026-12-06), **Partial** (works with stated gaps),
**Planned** (not implemented), **Won't** / **Replaced** (deliberately not offered, with reason).

Destructive execution (delete, move to Trash, restore, signal) is verified by isolated integration
tests on disposable fixtures, on real ext4/Btrfs images in a disposable VM, and by headless GUI workflow
tests that drive the real application frame with clicks (Phase 2). Privileged changes are verified
through the real root helper and real polkit in disposable VMs, including the desktop's own polkit
agent on GNOME (Ubuntu 24.04 Wayland and X11, Fedora 45 Wayland) and KDE Plasma (Arch Linux,
Wayland); see SUPPORTED_PLATFORMS. The
destructive workflows have **not** yet been run by a person on a real desktop with real data: that
is the [manual acceptance checklist](MANUAL_ACCEPTANCE_CHECKLIST.md).

## Stacer features (functional reference; no Stacer code used)

| Stacer page / feature | TuxMaid module | Status | Evidence / notes |
|---|---|---|---|
| Dashboard: CPU, memory, disk usage | Dashboard | Done | Live cards from procfs/statvfs; captured 2026-12-06 |
| Dashboard: download/upload speed | Dashboard / System Monitor | Done | `monitor.rs` rates (first sample reports no rate); virtual NICs separated via sysfs |
| Dashboard: system info (hostname, platform, distro, kernel, CPU model/speed/cores) | Dashboard, Hardware & Health | Done | os-release, uname, cpuinfo, cpufreq, DMI |
| System Cleaner: package caches | Smart Clean (user-level AUR helpers) + Packages | Partial | Packages shows the system download cache size and location (pacman, APT, DNF/libdnf5, Zypper); reviewed cleaning through the root helper with the manager's own command for pacman and APT (one configured cache directory); DNF and Zypper caches shown only |
| System Cleaner: crash reports | Smart Clean → Crash reports | Partial | Apport `/var/crash` (user-owned). systemd-coredump files are root-owned: not offered |
| System Cleaner: application logs | Developer Storage → Managed by other tools | Partial | Journal disk use is shown with journald's own setting; reviewed `journalctl --vacuum-size` through the root helper, never below 64 MiB. Application log files outside the journal: not offered |
| System Cleaner: application caches | Smart Clean → User caches | Done | `scanner.rs` rules + tests; real scan 2026-12-06 |
| System Cleaner: Trash | Smart Clean → Trash (per-entry review) | Done | freedesktop Trash; see TEST_REPORT |
| Search (advanced file search by name/size/date/owner) | Large & Old Files, Treemap | Partial | No free-form search UI yet |
| Startup Apps (list/add/edit/enable XDG autostart) | Startup Apps | Done | User/system entries merged per spec; disable via `Hidden=true` override, enable, remove (Trash, restorable), add; atomic compare-before-replace writes; isolated integration tests. Editing an existing command line is not offered |
| Services (systemd start/stop, enable/disable) | Services | Partial | System + user units and timers over D-Bus (`busctl`), dependencies, journal, reviewed start/stop/restart/enable/disable. Policy is judged on the unit systemd resolves a name to (aliases), refuses essential, recovery and session-ending/rebooting units, and asks for disruption opt-ins. User-unit mutations verified in a disposable VM's user manager; system-unit mutations verified against real polkit in a disposable VM (no agent, deny, allow) and with GNOME's polkit agent (cancel, then authorize) in desktop VMs. Not offered: editing unit files |
| Processes (list, search, end) | Processes | Done | List, search, by-app / tree / list views, per-process memory and CPU history, reviewed SIGTERM through pidfd (SIGKILL only with its own opt-in) |
| Uninstaller (packages incl. Snap) | Packages | Partial | Inventory from pacman, dpkg and rpm (install reason, orphans on pacman, essential marks, sizes), details with dependencies and reverse dependencies, updates from local metadata; reviewed **removal** through the root helper that never cascades and refuses essential packages. Flatpak and Snap are **listed only**; automatic orphan removal is not offered |
| Resources (CPU per core, load, memory, disk, network history) | System Monitor | Done | Bounded 120-point histories, 1/2/5 s refresh, pause; GPU via capability providers |
| Helpers: hosts file manager | Hosts editor | Done | Validated lines, diff review, the previous ten versions kept, localhost entries protected, atomic write through the root helper; verified with the desktop's polkit agent (cancel, wrong password, authorized) |
| APT Source Manager | Packages → Repositories | Partial | Repositories listed for APT, pacman, DNF 5 and Zypper; enable/disable for DNF 5 (verified on Fedora 45) and Zypper (verified against real Zypper on openSUSE Tumbleweed) only, never a repository whose package signature checks are off, a backup of the file kept. APT sources are read-only; adding sources and keys is not offered |
| GNOME/Unity settings tweaks | — | Won't (for now) | Desktop-specific preference editing is outside a system manager's safety scope |
| Settings: language, theme | Settings | Done | English/Turkish, light/dark |
| Settings: disk selection, usage alerts | Dashboard → Health | Partial | Fixed thresholds (90 %/97 % fill, driver temperature limits, battery wear, memory pressure); not user-configurable yet |

## MacMaid features (portable subset)

| MacMaid feature | TuxMaid status | Evidence / notes |
|---|---|---|
| Smart Clean (reviewed) | Done | Linux rules; scan → review → execute flow unchanged |
| App Uninstaller | Won't (replaced) | macOS bundles; replaced by distribution-aware Packages (Phase 4) |
| Project Purge | Done | Markers for Cargo, npm, Python, Gradle/Maven `build/` evidence; more ecosystems planned |
| Developer Storage | Done | Linux tool table; info-only for environment-backing stores; Docker engine and journal disk use shown read-only |
| Storage Treemap | Done | Ported; "Show in Folder" via `xdg-open` |
| Duplicate Finder | Done | Byte-exact; one copy per group always kept |
| Large & Old Files | Done | Ported |
| Smart Downloads | Done | Linux installer suffixes |
| Browser Privacy | Done | Chromium family + Firefox Linux layouts; site data never selectable |
| Memory & CPU | Done | procfs sampler, cgroup app grouping, desktop-entry icons, pidfd termination |
| Health & Doctor | Replaced | Hardware & Health: machine, CPU, memory, GPU, disks, battery, sensors, Btrfs allocation, SMART via UDisks2 (NVMe verified; ATA unverified); reviewed short self-test (verified on a real NVMe with the desktop's polkit agent; ATA self-test unverified) |
| Time Machine snapshot thinning | Replaced | Snapshots: Btrfs subvolumes and Snapper snapshots listed; reviewed Snapper creation and deletion (running system, boot, important, mounted and nested snapshots protected); no rollback. **Timeshift is detected only**, never touched |
| History & Recovery | Done | Operations and "Restore from Trash" side by side; restores only items TuxMaid moved, to their recorded origin, while the Trash still holds that very object |
| Settings, whitelist | Done | XDG config location |
| Update check | Won't (for now) | Distribution packages own updates; no network use in 0.1 |
