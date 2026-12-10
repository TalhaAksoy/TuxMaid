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

## Phase 2 — Safe maintenance ✅

- [x] Smart Clean, Storage Treemap, Duplicate Finder, Project Purge, Developer Storage, History &
      Recovery ported
- [x] Docker disk use and reviewed removal of the unused build cache; Podman shown by its path
- [x] Journal disk use and reviewed vacuuming through the root helper (never below 64 MiB)

## Phase 3 — Monitoring, administration and feature completion ✅

- [x] Dashboard, System Monitor, GPU providers that never wake a sleeping GPU, Hardware & Health,
      SMART via UDisks2 with a reviewed short self-test (NVMe verified; ATA unverified)
- [x] Processes with pidfd termination
- [x] Packages: inventory, details, updates from local metadata, Flatpak/Snap listing, reviewed
      removal (never cascading) and cache cleaning (pacman, APT) through a root helper
- [x] Repositories: listed for four managers; DNF 5 and Zypper enable/disable (signed only)
- [x] systemd services and timers, XDG autostart, hosts editor with backups
- [x] Btrfs subvolumes and Snapper snapshots: reviewed create/delete; no rollback; Timeshift detected
- [x] Root helper `tuxmaid-helper` via pkexec, one polkit action per verb
- [x] Packages: Arch, deb, rpm, AppImage, tar.gz

## Phase 4 — Feature freeze and beta verification ✅ (superseded by Phase 5)

- [x] Host-protection rules for every test and agent; storage and privileged tests moved into
      disposable VMs; a test that fails on host-reaching constructs
- [x] Public-repository secret scan; final security audit of the helper, filesystem races and test
      infrastructure, with fixes and regression tests ([FINAL_SECURITY_AUDIT](docs/FINAL_SECURITY_AUDIT.md))
- [x] GNOME polkit agent verified in VMs (Ubuntu Wayland and X11, Fedora Wayland)
- [x] Package install/upgrade/uninstall tests; performance certification; accessibility audit

## Phase 5 — Final acceptance and first beta candidate (0.1.0-beta.2; manual acceptance outstanding)

- [x] S6: permanent folder removal limited to the reviewed entries; F7b and partial results
- [x] KDE Plasma (Arch Linux) and openSUSE Zypper verified in disposable VMs; AppImage through FUSE
- [x] Version 0.1.0-beta.1 with correct prerelease ordering; packages rebuilt and verified
- [x] Disposable acceptance VM, test data, read-only state check and Turkish guide for the owner
- [x] Draft release notes and issue templates (nothing published)
- [x] Pre-beta polish (candidate 3c067e1): small and scaled screens, review preparation off the
      interface thread, partial-result banner ([PRE_BETA_POLISH_REPORT](docs/PRE_BETA_POLISH_REPORT.md))
- [x] Final release preparation (candidate 937c0ac): maintainer contact@devopen.io in every
      package, rebuilt artifacts and checksums, prerelease notes ([FINAL_RELEASE_PREP](docs/FINAL_RELEASE_PREP.md))
- [x] `v0.1.0-beta.1` tagged on 937c0ac (not released); agent-driven acceptance passes found
      interface defects, fixed in 0.1.0-beta.2 (candidate d24853b,
      [BETA2_CANDIDATE_REPORT](docs/BETA2_CANDIDATE_REPORT.md))
- [ ] A person completes the [manual acceptance checklist](docs/MANUAL_ACCEPTANCE_CHECKLIST.md) —
      the only remaining condition for BETA READY

## Phase 6 — Native scanning engine and 0.2.0-beta.1 (candidate; manual acceptance outstanding)

- [x] Engine: anchored parallel walk, process-wide worker and descriptor budget, bounded memory per
      directory, final-only Treemap rows ([scan-engine reports](docs/scan-engine/))
- [x] Seven modules migrated; adaptive default (half the CPUs on four or more, sequential below);
      `TUXMAID_SCAN_ENGINE=sequential` rollback
- [x] Real-window responsiveness gate on the host and in GNOME (Wayland, X11), Fedora and Plasma VMs
- [x] Duplicate Finder: identity-checked, non-blocking reads; bounded memory; virtualized result list
- [x] Version 0.2.0-beta.1, packages and checksums ([candidate report](docs/CANDIDATE_0.2.0-beta.1.md))
- [ ] A person completes the acceptance guide for 0.2.0-beta.1 ([KABUL_REHBERI](docs/KABUL_REHBERI.md))
- [ ] Owner approves the merge, the tag and the release

## Deferred until after the beta

Full Timeshift integration; Flatpak and Snap removal; further package-manager mutations (DNF/Zypper
cache cleaning, APT/pacman repository changes); extended SMART self-tests and smartctl JSON;
Project Purge markers for Flutter/Dart, CMake and Go; reflink/shared-extent disclosure per item;
ARM64; desktops beyond GNOME and KDE; automatic optimisation; new monitoring modules; new cleanup
categories; an About/Version section that shows the installed version and build commit in the
application (0.2.0-beta.1 has none; the build is identified by `tuxmaid-accept-verify` and the
package manager). Known limits of this candidate: [KNOWN_LIMITATIONS](docs/KNOWN_LIMITATIONS.md).

## Out of scope

- Electron, web UI, localhost servers, Python runtime, CLI/TUI product surfaces
- "RAM cleaning", dropping kernel caches, automatic package/orphan removal, automatic service
  disabling, deleting browser sessions/cookies/credentials as "cache", running the GUI as root
