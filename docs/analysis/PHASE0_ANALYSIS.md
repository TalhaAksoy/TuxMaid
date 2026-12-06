# Phase 0 — Repository analysis

Date: 2026-12-06. Analyst host: CachyOS (kernel 7.3.7-2-cachyos), KDE Plasma on Wayland, Btrfs root,
Intel Raptor Lake UHD + NVIDIA RTX 4060 Max-Q (hybrid), Rust 1.100.1.

## Source revisions

| Repository | Role | Commit |
|---|---|---|
| DevOpen-io/MacMaid (`main`) | Primary codebase, design and safety reference (MIT) | `1af5b90d3c0b90a57a0f9cfda1ce6def670a6a66` (workspace version 0.24.0) |
| oguzhaninan/Stacer (`HEAD`) | Functional reference only (GPL-3.0) | `a44d0565a05c996b1058f950f1d308e1964c8320` |
| QuentiumYT/Stacer (`HEAD`) | Functional reference only (GPL-3.0) | `33a0c26ebd67612e702924a5ef85aefffd4ef8cb` |

The local MacMaid checkout at `./MacMaid` is a read-only reference. It is excluded from the TuxMaid
workspace and from Git (`.gitignore`), and it is never modified or pushed.

## License analysis

- MacMaid is MIT. TuxMaid reuses MacMaid source files and keeps the MacMaid copyright line in
  `LICENSE` next to the TuxMaid line, as the MIT license requires.
- Stacer is GPL-3.0. TuxMaid does **not** copy, translate or paraphrase Stacer source. Only the
  user-visible feature list (page names, the kinds of data shown, the README) was used to build
  `docs/FEATURE_PARITY.md`. Every Stacer-inspired feature is implemented independently in Rust from
  Linux interfaces (procfs, sysfs, systemd D-Bus, package-manager CLIs) and their documentation.
- Third-party crates are listed in `THIRD_PARTY_NOTICES.md`; `cargo deny`/`cargo about` style audits
  are part of the CI plan.

## MacMaid architecture (as found)

Two crates:

- `macmaid-core` (~13k lines incl. tests): scanning, review planning, HMAC single-use review tokens
  (`review.rs`), the only destructive entry point (`operations.rs::OperationService` +
  `StagedOperation`), execution-time revalidation (`cleaner.rs`), descriptor-anchored no-follow
  filesystem operations (`fs_ops.rs`), path policy (`safety.rs`), whitelist/settings (`config.rs`),
  JSONL audit log (`reporting.rs`), Trash restore (`recovery.rs`), English/Turkish catalogue
  (`i18n.rs`).
- `macmaid-gui` (~14k lines incl. tests): eframe 0.31 / egui 0.31 on wgpu, the "Pure" monochrome
  design system (`theme.rs`), a central vector icon painter (`icons.rs`), shared widgets, a review
  modal, views per feature, one bounded worker channel (`WorkerMessage`, capacity 256, 64 messages
  per frame) so no long work runs on the render thread.

Safety lifecycle: Discover → Classify → Validate → exact `ReviewPlan` → plan-bound single-use token
→ user confirmation (+ explicit opt-in for user data / permanent / SIGKILL) → consume token →
revalidate → descriptor-anchored execution → post-condition verification → audit.

## Portability findings

Portable as-is or with small changes: `models`, `cancellation`, `review` (token logic), `operations`
(staging/execution structure), `cleaner` (execution loop), `duplicates`, `large_files`, `analyzer`,
`purge`, `smart_downloads`, `reporting` (paths), `config` (paths), `i18n` (strings), all of
`theme.rs`, `icons.rs`, `widgets.rs`, `review_modal.rs`, `scan_progress.rs`, `treemap_*`.

Compile blockers found by building the unmodified core on Linux:

1. `libc::__error` (macOS errno accessor) in `fs_ops.rs` → Linux `__errno_location`.
2. `renameatx_np(..., RENAME_EXCL)` (macOS-only symbol, link failure) → Linux `renameat2(...,
   RENAME_NOREPLACE)`. `EXDEV`/`EINVAL` must fail closed; never copy-and-delete.
3. GUI: `eframe` built with `default-features = false` and no `wayland`/`x11` features → winit
   refuses to compile on Linux. Enable both features.

### macOS-specific dependencies and behavior

| Item | Where | Purpose | Linux decision |
|---|---|---|---|
| `objc2`, `objc2-app-kit`, `objc2-foundation` | GUI, `app_icons.rs` | Read `.app` bundle icons through AppKit | Removed. No Linux equivalent needed for v0.1; process/app icons use the central glyph set. |
| `plist` | core `apps.rs`, GUI dev harness | Parse `Info.plist` | Removed with the App Uninstaller. |
| `renameatx_np` / `RENAME_EXCL` | `fs_ops.rs` | Exclusive rename | `renameat2` + `RENAME_NOREPLACE`. |
| `__error` | `fs_ops.rs` | errno | `__errno_location`. |
| `SF_DATALESS` (`st_flags`) | `scan_utils.rs` | Skip iCloud placeholders | Not applicable; function kept returning `false` on Linux. |
| `~/.Trash` | `fs_ops`, `cleaner`, `recovery`, `safety`, `operations` | User Trash | freedesktop.org Trash: `$XDG_DATA_HOME/Trash/{files,info}` with an `O_EXCL` `.trashinfo` reservation; `$topdir/.Trash-$uid` for other mounts. |
| `~/Library/...` roots | `safety`, `scanner`, `developer`, `browser_storage`, `purge`, `scan_utils` | Cleanup allow-roots and exclusions | Rewritten for XDG (`~/.cache`, `~/.local/share`, `~/.local/state`, `~/.config`). |
| `/System`, `/private`, `/Volumes`, `/Users`, `/Applications` | `safety.rs` | Hard-blocked roots | Rewritten: `/`, `/boot`, `/bin`, `/sbin`, `/lib*`, `/usr`, `/etc`, `/var`, `/opt`, `/srv`, `/proc`, `/sys`, `/dev`, `/run`, `/root`, `/home`, `/mnt`, `/media`, `/snap`, `/nix`, `/tmp` (as a whole). |
| `~/Library/Logs/MacMaid/operations.jsonl` | `reporting.rs` | Audit log | `$XDG_STATE_HOME/tuxmaid/operations.jsonl`. |
| `~/.config/macmaid` | `config.rs` | Settings/whitelist | `$XDG_CONFIG_HOME/tuxmaid`. |
| `brew` (Homebrew), `brew cleanup`, cask uninstall | `scanner`, `apps`, `operations`, `update` | Package cleanup/uninstall | Replaced by distribution-aware package providers (pacman/APT/DNF/Zypper/Flatpak/Snap) and a narrow privileged helper. |
| `tmutil` (Time Machine) | `snapshots.rs` | Local snapshot thinning | Removed. Btrfs/Snapper/Timeshift module replaces it (Phase 5). |
| `sw_vers`, Full Disk Access, TCC | `doctor.rs` | Health checks | Replaced by Linux capability detection (`/etc/os-release`, sysfs, systemd, tool presence). |
| `/usr/bin/curl` GitHub update check, Homebrew channel | `update.rs` | Update check | Removed from v0.1 (distribution packages own updates). |
| `.app` bundles, App Store receipts, Launch Services | `apps.rs`, GUI app uninstaller | App uninstall | Replaced by the package manager module; raw deletion of managed packages is forbidden. |
| SF Pro / SF Mono fonts from `/System/Library/Fonts` | `fonts.rs` | Typography | Linux font discovery (Inter / Noto Sans / Cantarell / DejaVu fallbacks) with egui defaults. |
| macOS `.app` bundle + DMG scripts, `macos-dmg.yml` | `scripts/`, CI | Packaging | Replaced by PKGBUILD, AppImage, DEB, RPM, tarball, desktop entry, AppStream. |
| APFS case-insensitive comparisons | `safety.rs` | Deny-side case folding | Linux filesystems are case-sensitive; deny-side case folding is kept (it can only refuse more), allow-side stays exact. |

## Feature reuse plan

| MacMaid feature | TuxMaid decision |
|---|---|
| Smart Clean | Ported; Linux rules (XDG caches, thumbnails, user package-manager caches, AUR helper caches, crash dumps, old temp files, Trash per-entry). |
| App Uninstaller | Replaced by distribution-aware Packages module. |
| Project Purge | Ported (platform-independent markers). |
| Developer Storage | Ported; Xcode sections removed; Linux paths for Cargo, npm/pnpm/Yarn/Bun, pip, Go, Gradle, Maven, Flutter/Dart, Android SDK. |
| Storage Treemap | Ported. |
| Duplicate Finder | Ported (byte-exact, keeps one copy per group). |
| Large & Old Files | Ported. |
| Smart Downloads | Ported; installer suffixes for Linux (`.deb`, `.rpm`, `.pkg.tar.*`, `.AppImage`, `.flatpakref`, `.iso`, …). |
| Browser Privacy | Ported to Linux profile locations (Firefox, Chromium family). |
| Memory & CPU | Replaced by the Linux System Monitor + Process Manager (procfs, pidfd). |
| Health & Doctor | Replaced by Hardware & Health (sysfs, hwmon, smartctl JSON). |
| History & Recovery | Ported to the freedesktop Trash. |
| Settings | Ported (language, theme, whitelist). |
| Update check | Dropped for v0.1. |

## Stacer feature surface (functional reference)

Pages found in both Stacer trees: Dashboard, System Cleaner, Search, Startup Apps, Services,
Processes, Uninstaller, Resources, Helpers (hosts manager), APT Source Manager, GNOME Settings,
Settings. Tracked item by item in `docs/FEATURE_PARITY.md`.
