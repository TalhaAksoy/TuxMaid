# Changelog

All notable changes to TuxMaid are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow Semantic Versioning.

## [Unreleased]

### Security
- A review now binds each target's identity (device, inode, generation, birth time); execution
  refuses anything that is no longer the reviewed object (a reused Trash name, a recreated cache).
- Restore only returns items TuxMaid moved, to their recorded origin.
- Services are judged on the unit systemd resolves a name to; units that end the session, reboot
  or power off, and recovery units, are refused.
- The deletion walk never crosses a bind mount (mount ids); a shared `.Trash` must belong to root
  and pinned Trash directories are re-checked.
- Atomic replacements keep the original file's permissions; system tools are looked up in `/usr`
  only; `user-dirs.dirs` values naming the home or `/` are ignored.
- eframe/egui 0.38 and wgpu 30 remove quick-xml 0.30 (RUSTSEC-2026-0194/0195); no advisory is
  ignored. Minimum Rust is now 1.95.

### Fixed
- Concurrent first creation of the Trash failed one mover with `EEXIST`.
- One damaged audit-log line hid every later History record.
- A late review could replace the one being confirmed.

### Added
- Packages: read-only inventory from pacman, dpkg and rpm.
- History shows "Operations" and "Restore from Trash (N)" side by side.
- Startup reviews show the `Exec=` command.
- Verification scripts: bubblewrap isolation, real ext4/Btrfs images, systemd + polkit container,
  distribution container matrix, performance measurement.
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
