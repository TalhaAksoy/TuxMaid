# TuxMaid roadmap

Each phase is complete only when its features work on real Linux, have tests, and are documented.
Status is tracked item by item in [`docs/FEATURE_PARITY.md`](docs/FEATURE_PARITY.md); measured
results are in [`docs/TEST_REPORT.md`](docs/TEST_REPORT.md) and [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md).

## Phase 0 — Repository analysis ✅

`docs/analysis/PHASE0_ANALYSIS.md`: source commits, license analysis, macOS dependency inventory,
reuse plan, Stacer feature surface.

## Phase 1 — Native Linux foundation ✅ (development quality)

- [x] Independent workspace, TuxMaid identity (`io.devopen.tuxmaid`), MIT with retained MacMaid notice
- [x] macOS runtime dependencies removed (objc2, plist, renameatx_np, `__error`, Homebrew, tmutil)
- [x] Linux filesystem layer: `renameat2(RENAME_NOREPLACE)`, freedesktop Trash, XDG paths
- [x] Linux path policy and Smart Clean rules
- [x] Process sampler on procfs, pidfd-based verified termination
- [x] Shell-free command runner, capability detection, DRM GPU discovery
- [x] Native Wayland/X11 build; low-power renderer that keeps a sleeping dGPU asleep
- [x] Desktop entry, AppStream metadata, icons, per-user install/uninstall, archive script, CI
- [x] Test harnesses pin every XDG base directory inside disposable fixtures

## Phase 2 — Safe maintenance (in progress)

- [x] Smart Clean, Storage Treemap, Duplicate Finder, Project Purge, Developer Storage, History &
      Recovery ported
- [ ] Project Purge markers for Flutter/Dart, CMake, Go, Gradle module builds
- [ ] Reflink/Btrfs shared-extent disclosure in reclaim estimates per item
- [x] Docker disk use (images, containers, volumes, build cache) through `docker system df`,
      read-only; Podman shown by its storage path
- [x] Journal disk use (`journalctl --disk-usage`), read-only
- [ ] Journald retention through the privileged route

## Phase 3 — System monitoring (in progress)

- [x] Dashboard (distribution, kernel, desktop, uptime, CPU, RAM/swap/zram, GPU, disks, network,
      battery, reclaimable storage after a scan, health warnings)
- [x] Advanced monitor: per-core CPU, memory, GPU/VRAM, disk I/O, network, bounded history,
      configurable refresh, pause
- [x] GPU providers (NVIDIA via nvidia-smi, AMD sysfs, Intel frequency) that never wake a sleeping GPU
- [x] Hardware & Health: machine/firmware (DMI), CPU, memory, GPUs, disks, battery, hwmon sensors
- [x] Process manager: parent/child tree view, per-process CPU history next to memory history
- [x] SMART/NVMe health via UDisks2 (NVMe verified, ATA unverified)
- [x] User-initiated short self-test, reviewed, through UDisks2 and polkit (NVMe verified on real
      hardware; ATA path unverified)
- [ ] Extended self-tests; smartctl JSON for drives UDisks2 cannot read

## Phase 4 — System administration

- [x] Package inventory, read-only: pacman, dpkg/APT, rpm (DNF, Zypper) — install reason, orphans
      (pacman), essential marks, sizes, download cache
- [ ] Flatpak and Snap inventory
- [ ] Reviewed uninstall and cache cleaning through a minimal Polkit-authorized helper
- [x] systemd system/user services and timers over D-Bus, logs, dependency inspection, reviewed
      actions judged on the resolved unit; system-unit mutations verified against real polkit in a
      disposable container (interactive agent / VM: not verified)
- [x] XDG autostart manager
- [ ] Hosts editor with validation, backup and atomic write (privileged helper)

## Phase 5 — Advanced

- [x] Btrfs space allocation per filesystem (sysfs, no privileges)
- [ ] Btrfs subvolumes and snapshots (need administrator access to list); Snapper/Timeshift
      integration; reviewed snapshot creation/deletion with protection of active and rollback
      snapshots
- [ ] No rollback until independently validated

## Phase 6 — Production verification

- [x] Independent security review of destructive and privileged paths; findings reproduced and
      fixed (docs/SECURITY_AUDIT.md)
- [x] Failure-scenario verification: crash (SIGKILL), ENOSPC, EACCES, concurrency, corrupt
      metadata, cross-filesystem, bind mounts, subvolumes, polkit decisions (docs/HARDENING_REPORT.md)
- [x] Dependency advisories cleared (eframe 0.38); `cargo deny check` with no ignores
- [x] Distribution container matrix: build + tests + package inventory (docs/COMPATIBILITY.md)
- [ ] Graphical verification on GNOME / X11 / other distributions; VM-based polkit verification
- [ ] Packaging (PKGBUILD, AppImage, DEB, RPM), accessibility review with a screen reader

## Out of scope

- Electron, web UI, localhost servers, Python runtime, CLI/TUI product surfaces
- "RAM cleaning", dropping kernel caches, automatic package/orphan removal, automatic service
  disabling, deleting browser sessions/cookies/credentials as "cache", running the GUI as root
