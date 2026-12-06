# Changelog

All notable changes to TuxMaid are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow Semantic Versioning.

## [Unreleased]

### Added
- Linux foundation derived from MacMaid 0.24.0 (`1af5b90d`): three-crate workspace
  (`tuxmaid-linux`, `tuxmaid-core`, `tuxmaid-gui`), application id `io.devopen.tuxmaid`.
- freedesktop.org Trash with `O_EXCL` `.trashinfo` reservation, `renameat2(RENAME_NOREPLACE)`,
  per-mount `.Trash-$uid`, and exact restore that removes the `.trashinfo`.
- XDG base directories and `xdg-user-dirs` support for settings, audit log, caches and user folders.
- Linux Smart Clean rules: cache home, thumbnails, AUR-helper caches, browser caches, installer
  packages, Apport crash reports, in-use-aware temporary file sweep, per-entry Trash emptying.
- procfs process sampler; termination through pidfd with PID + start-time identity.
- Shell-free command runner, host capability detection, DRM GPU discovery with runtime-PM checks.
- Low-power renderer selection that keeps an offload NVIDIA GPU asleep while TuxMaid is open.
- Desktop entry, AppStream metadata, icon set, per-user install/uninstall scripts, archive script,
  Linux CI workflow, cargo-deny configuration.
- English/Turkish catalogue coverage test that scans the GUI source.
- Dashboard, System Monitor and Hardware & Health views on new providers (CPU, cpufreq, hwmon,
  power supply, block devices, zram, DMI, DRM GPUs) with bounded histories and tab-driven sampling.
- Health warnings (filesystem fill, driver temperature limits, battery wear, memory pressure).
- GPU query back-off while an awake GPU is idle (5 s floor, up to 60 s).

### Fixed
- Credential stores in a Downloads folder outside `$HOME` were accepted for cleanup.
- A `.Trash-$uid/files` folder that is not at a mount top was accepted as a restore source.
- Large & Old Files listed credential stores; Smart Downloads ignored `xdg-user-dirs`.
- Deletion validation admitted any depth below `/tmp`; now only direct children.

### Changed
- AUR-helper build caches are Moderate risk and no longer pre-selected.

### Removed (macOS-only)
- App Uninstaller, Homebrew integration, Time Machine snapshot thinning, update check, Full Disk
  Access diagnostics, AppKit icon loading.

### Security
- Test harnesses now pin `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` and `XDG_CACHE_HOME`
  inside the disposable fixture, so no test can reach the developer's real directories.
