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

## Phase 6 — Native scanning engine and 0.2.0-beta.1 ✅ (released as a beta prerelease)

- [x] Engine: anchored parallel walk, process-wide worker and descriptor budget, bounded memory per
      directory, final-only Treemap rows ([scan-engine reports](docs/scan-engine/))
- [x] Seven modules migrated; adaptive default (half the CPUs on four or more, sequential below);
      `TUXMAID_SCAN_ENGINE=sequential` rollback
- [x] Real-window responsiveness gate on the host and in GNOME (Wayland, X11), Fedora and Plasma VMs
- [x] Duplicate Finder: identity-checked, non-blocking reads; bounded memory; virtualized result list
- [x] Version 0.2.0-beta.1, packages and checksums ([candidate report](docs/CANDIDATE_0.2.0-beta.1.md))
- [x] Final acceptance: the owner's own inspection plus agent-driven objective verification
      ([FINAL_ACCEPTANCE_0.2.0-beta.1](docs/FINAL_ACCEPTANCE_0.2.0-beta.1.md)); the manual checklist is not signed
- [x] Owner approves the engineering merge — PR #1 merged into `main` at `5b7f443` (2026-12-10)
- [x] Agent-driven acceptance on GNOME and KDE and an actual beta.2 upgrade
      ([AGENT_ACCEPTANCE_0.2.0-beta.1](docs/AGENT_ACCEPTANCE_0.2.0-beta.1.md)); not human acceptance
- [x] Tag `v0.2.0-beta.1` on `b69c1e6`, GitHub prerelease published 2026-12-17 (BETA RELEASED)

## Deferred until after the beta

Full Timeshift integration; Flatpak and Snap removal; further package-manager mutations (DNF/Zypper
cache cleaning, APT/pacman repository changes); extended SMART self-tests and smartctl JSON;
Project Purge markers for Flutter/Dart, CMake and Go; reflink/shared-extent disclosure per item;
ARM64; desktops beyond GNOME and KDE; automatic optimisation; new monitoring modules; new cleanup
categories. Known limits of this candidate: [KNOWN_LIMITATIONS](docs/KNOWN_LIMITATIONS.md).

### Improvement backlog (after 0.2.0-beta.1)

Not part of the 0.2.0-beta.1 candidate. Items 1–8 are the observations of the agent-driven
acceptance ([AGENT_ACCEPTANCE_0.2.0-beta.1](docs/AGENT_ACCEPTANCE_0.2.0-beta.1.md#observations-none-is-a-safety-or-correctness-regression-none-blocks-the-candidate));
none is a safety or correctness regression and all predate the scanning engine (their code is
unchanged since 0.1.0-beta.2). P1 = the user can be misled or blocked; P2 = clarity and
localization; P3 = consistency or design decision.

| Priority | Item | Source |
|---|---|---|
| P1 | History lists an operation whose authorization was declined (polkit dialog closed) as "Failed"/"Başarısız"; it should read as cancelled, nothing changed | observation 3 |
| P1 | Moving a sparse duplicate reports the allocated size ("4.0 KB moved to Trash") while the review showed the apparent size (1.0 MB); show one size consistently, or both | observation 4 |
| P1 | At the minimum window size (640×290) stacked result banners can fill the whole view and hide the page until dismissed; let banners scroll with the page or cap their height | observation 1 |
| P2 | About/Version section showing the installed version and the build commit (0.2.0-beta.1 has none; the build is identified by `tuxmaid-accept-verify` and the package manager) | owner request |
| P2 | A result banner keeps the language it was created in after switching language | observation 2 |
| P2 | The privileged helper's result detail ("/etc/hosts updated, previous version saved as …", "Teknik ayrıntı: …") is English under the Turkish UI | observation 6 |
| P2 | On a page with several results, a new result replaces the previous green success banner while refusal and cancellation banners stay; make retention consistent | observation 5 |
| P3 | Declined-authorization wording differs by desktop ("Cancelled: …" on GNOME, "Not authorized: …" on KDE) because pkexec returns different statuses; unify the message | observation 7 |
| P3 | A held Space with focus on Cancel activates Cancel and closes the review (a held Space never authorizes); decide whether held keys should be ignored for Cancel too | observation 8 |

## Out of scope

- Electron, web UI, localhost servers, Python runtime, CLI/TUI product surfaces
- "RAM cleaning", dropping kernel caches, automatic package/orphan removal, automatic service
  disabling, deleting browser sessions/cookies/credentials as "cache", running the GUI as root
