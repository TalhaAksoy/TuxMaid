# Feature parity

Status values: **Done** (implemented and tested; its read-only side was observed with real data on
the reference system — every tab was captured on 2026-12-06), **Partial** (works with stated gaps),
**Planned** (not implemented), **Won't** / **Replaced** (deliberately not offered, with reason).

Destructive execution (delete, move to Trash, restore, signal) is verified by isolated integration
tests on disposable fixtures, on real ext4/Btrfs images in a container, and by headless GUI workflow
tests that drive the real application frame with clicks (Phase 2). It has **not** been exercised by
a person on a real desktop with real data.

## Stacer features (functional reference; no Stacer code used)

| Stacer page / feature | TuxMaid module | Status | Evidence / notes |
|---|---|---|---|
| Dashboard: CPU, memory, disk usage | Dashboard | Done | Live cards from procfs/statvfs; captured 2026-12-06 |
| Dashboard: download/upload speed | Dashboard / System Monitor | Done | `monitor.rs` rates (first sample reports no rate); virtual NICs separated via sysfs |
| Dashboard: system info (hostname, platform, distro, kernel, CPU model/speed/cores) | Dashboard, Hardware & Health | Done | os-release, uname, cpuinfo, cpufreq, DMI |
| System Cleaner: package caches | Smart Clean (user-level AUR helpers) + Packages | Partial | Packages shows the system download cache size and location (pacman, APT, DNF/libdnf5, Zypper); cleaning it needs the privileged route — not implemented |
| System Cleaner: crash reports | Smart Clean → Crash reports | Partial | Apport `/var/crash` (user-owned). systemd-coredump files are root-owned: not offered |
| System Cleaner: application logs | Developer Storage → Managed by other tools | Partial | Journal disk use is shown (read-only, files this user can read) with journald's own setting and command; vacuuming needs the privileged route — not implemented |
| System Cleaner: application caches | Smart Clean → User caches | Done | `scanner.rs` rules + tests; real scan 2026-12-06 |
| System Cleaner: Trash | Smart Clean → Trash (per-entry review) | Done | freedesktop Trash; see TEST_REPORT |
| Search (advanced file search by name/size/date/owner) | Large & Old Files, Treemap | Partial | No free-form search UI yet |
| Startup Apps (list/add/edit/enable XDG autostart) | Startup Apps | Done | User/system entries merged per spec; disable via `Hidden=true` override, enable, remove (Trash, restorable), add; atomic compare-before-replace writes; isolated integration tests. Editing an existing command line is not offered |
| Services (systemd start/stop, enable/disable) | Services | Partial | System + user units and timers over D-Bus (`busctl`), dependencies, journal, reviewed start/stop/restart/enable/disable. Policy is judged on the unit systemd resolves a name to (aliases), refuses essential, recovery and session-ending/rebooting units, and asks for disruption opt-ins. User-unit mutations verified on this host (transient unit); system-unit mutations verified against real polkit in a disposable systemd container (no agent, deny, allow). **Not verified: an interactive polkit agent in a real desktop or VM** |
| Processes (list, search, end) | Processes | Done | List, search, by-app / tree / list views, per-process memory and CPU history, reviewed SIGTERM through pidfd (SIGKILL only with its own opt-in) |
| Uninstaller (packages incl. Snap) | Packages | Partial | Read-only inventory from pacman, dpkg and rpm: install reason, orphans (pacman), essential marks, sizes, cache; verified against the real databases of 7 distributions (see COMPATIBILITY). Removal, orphan removal, Flatpak and Snap: **not implemented** |
| Resources (CPU per core, load, memory, disk, network history) | System Monitor | Done | Bounded 120-point histories, 1/2/5 s refresh, pause; GPU via capability providers |
| Helpers: hosts file manager | Hosts editor | Planned | Phase 4 (validated, backed-up, atomic, authorized) |
| APT Source Manager | Packages → Repositories | Planned | Phase 4, read-only first |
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
| Time Machine snapshot thinning | Won't (replaced) | Replaced by Btrfs/Snapper/Timeshift module (Phase 5) |
| History & Recovery | Done | Operations and "Restore from Trash" side by side; restores only items TuxMaid moved, to their recorded origin, while the Trash still holds that very object |
| Settings, whitelist | Done | XDG config location |
| Update check | Won't (for now) | Distribution packages own updates; no network use in 0.1 |
