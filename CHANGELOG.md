# Changelog

All notable changes to TuxMaid are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow Semantic Versioning.

## [Unreleased]

### 0.2.0-beta.1: native scanning engine (candidate, not released)

A native parallel scanning engine (`tuxmaid-core::scan_engine`) for the modules that walk directory
trees. It keeps TuxMaid's rules: every directory is opened from its parent's descriptor without
following symlinks and its identity is checked, inodes are counted once, and a partial or failed
walk is reported as such. Measurements and the full verification: `docs/scan-engine/`.

- **Seven modules use it by default** on machines with four or more CPUs available to the process:
  Storage Treemap, Large & Old Files, Duplicate Finder, and the size estimates of Smart Clean,
  Project Purge, Developer Storage and Browser Privacy. Workers: half the available CPUs, at most
  eight; all scans together never exceed one less than the CPUs. Below four CPUs the previous
  sequential walks are used. `TUXMAID_SCAN_ENGINE=sequential` forces the sequential walks
  everywhere (rollback); `=parallel` forces the engine. Smart Downloads is unchanged.
- **Speed** (this project's synthetic datasets, warm cache, a 20-thread NVMe machine; other machines
  and storage will differ): Storage Treemap 6.6× faster on 1M entries, Large & Old Files 8.4×,
  Duplicate Finder 10.2× on 500K files, Smart Clean, Project Purge, Developer Storage and Browser
  Privacy 5.6–7.9×. In four-CPU virtual machines with software rendering, Treemap scans were
  2.2–2.4× faster with frame pacing within the project's targets.
- **Memory**: the Treemap no longer keeps every inode it has seen (1M entries: 29 → 18 MiB) and
  reads huge directories in bounded chunks; Duplicate Finder's parallel search stays close to the
  sequential one (500K candidates: 97 vs 90 MiB). Memory still grows with the result size.
- **Duplicate Finder safety**: a candidate is read only if it still is the regular file the search
  found (same device, inode and length, unchanged while it is read); a file replaced by a FIFO,
  symlink, socket, device or another file is skipped, never blocks the search, and the page says
  how many files were left out. The re-hash before a cleanup uses the same checks.
- **Duplicate Finder page**: only the visible groups are laid out (thousands of groups used to stall
  the window for a quarter of a second per frame).
- Btrfs subvolumes, snapshots and other mounts are treated as before; no index or background service
  was added.

### 0.1.0-beta.2: final interface corrections (after d24853b)

The owner's review of the d24853b candidate: pointer-only authorization is not acceptable, and the
remaining interface remarks are fixed before publication.

- **Keyboard authorization**: a review opens with the focus on Cancel. Tab and Shift+Tab reach
  Authorize & Execute, which keeps the focus and shows a focus ring (it used to give the focus up).
  Space authorizes only as a fresh press after the button has held the focus armed and enabled
  with Space and Enter up; a key held from before, its auto-repeat, a press in the frame that
  moved the focus, a press with a modifier, a disabled button or an expired token never do.
  Enter never authorizes and does nothing on that button; Escape cancels. Pointer, Space and an
  assistive technology's click all end in the same confirmation behind the same checks. The Enter
  warning now names the Space key. A banner's Dismiss and the "Clear all" link show the ring too.
- **Smart Clean**: the page shows the last cleanup's own result ("Last cleanup: Operation
  completed · … reclaimed", partial, failed, refused or "Review cancelled") instead of "Nothing
  deleted". A rescan keeps only the items the user still had selected and selects nothing new
  (it selected every safe item again after each cleanup).
- **Hosts editor**: when the password dialog is cancelled, the authorization denied or the helper
  fails, the draft is kept and can be reviewed again; the new review compares it with the file as
  it is then and gets a new token.
- **Result banners**: kept per page. A success replaces only an earlier success of its page; a
  warning stays until dismissed (at most six banners; a warning that must go to make room is
  counted and announced). Success, partial result, failure, refusal and cancellation have their
  own colour and icon. After a banner moves the page, clicks on it wait 0.5 s. Trash moves report
  what they moved instead of "0 B reclaimed".
- **History & Recovery** reloads after an operation on any page (at once when shown, otherwise
  when next opened; no polling), names operations and the "Restored: …" detail in the window's
  language (file names stay exact), and sizes its status column to the widest badge.
- **Layout**: the scroll bars of reviews and of every page's lists have their own lane (the hosts
  list's Remove buttons were covered too); the light
  theme's secondary buttons (Cancel) have a 3:1 outline. Service and startup reviews read "Can be
  undone on this page". A closed password dialog that the polkit agent reports like a denial
  reads "Not authorized" and names the closed dialog among the reasons.
- Not changed: the GNOME title bar still has no title text (the winit option that draws it runs
  `PATH` programs); on KDE at 1280×800 and 100 % an un-maximised window still reaches under the
  panel (KWin did not apply a smaller size sent before maximising). See KNOWN_LIMITATIONS.

### 0.1.0-beta.2 candidate (d24853b): fixes from the acceptance passes

Found by an agent-driven pass of the manual checklist on 0.1.0-beta.1
([AGENT_ACCEPTANCE_PASS](docs/AGENT_ACCEPTANCE_PASS.md)); `v0.1.0-beta.1` stays on 937c0ac.

- **Window on small screens**: a screen without room for the designed 1180×790 window opens it
  maximised. 0.1.0-beta.1 shrank it instead, and GNOME's placement (beside Ubuntu's dock, or
  cascaded) ran the shrunk window off a 1280×800 screen at 125 %. If the desktop answers a size
  request with less than was asked for, the window is maximised too. The minimum window is
  640×290, wide enough that no page scrolls sideways beside the compact sidebar.
- **History & Recovery**: a restored Trash move reads "Restored" (it read "Emptied"); one that left
  the Trash otherwise reads "No longer in Trash". Operations are counted once each (the count was
  doubled by the cleanup engine's own records), the total is labelled as reclaimed space, and rows
  show the size handled, Trash moves included.
- **Messages**: a service change reports the unit's new state, not systemd's raw D-Bus reply; a
  refused package removal shows dpkg's or pacman's reason without hook noise or a doubled
  "error:". Result banners lose the ". ·" and report reclaimed space only for cleanups.
- **Reviews of changes that are not cleanups** (hosts, services, startup entries, restores, package
  removals) no longer speak of cleanup or reclaimable space; hosts and repository edits read
  "Backup kept". The Enter warning names the confirm button by its own caption.
- **Keyboard**: Cancel in the review shows a focus ring; a control reached with Tab scrolls into
  view in the sidebar, Smart Clean's list and the review. (Authorize & Execute was left
  pointer-only here; see above.)
- **Turkish**: "Clear all" is "Seçimi Kaldır"; the Trash is always "Çöp Kutusu"; "Otomatik
  Başlatma" and "Büyük/Eski Dosyalar" fit the sidebar (a test now measures every module name);
  "Onay geçerli".
- Each page keeps its own scroll position; a review opens at its top; a successful result banner
  stays on its own page (at first errors and partial results still showed on every page; see
  below); "1 unit", "1 category".

From a second agent pass, on c54300c:

- **History & Recovery** left Smart Clean, Developer Storage and Browser Privacy operations out of
  its count and reclaimed total ("0 B reclaimed" after real deletions): those operations wrote
  only the cleanup engine's summary. Every reviewed operation now writes its own summary.
- **Turkish**: the Trash-move banner and the Trash scan said "çöp sepeti", Duplicate Finder's
  deselect "Seçimi Temizle"; five more texts had two different translations. A text listed
  twice with different translations now fails the tests.
- Hosts, service and startup reviews no longer state "0 B" in their summary line.
- A new review of the same plan opened at the previous review's scroll position; it starts at its
  top.
- Error and partial-result banners followed the user to every page; each now stays on the page
  that was open when it arrived.
- `serde` 1.0.229 was yanked upstream; the lock file moves to 1.0.230.

### Final release preparation (0.1.0-beta.1 candidate 937c0ac)

- The packages name `DevOpen.io <contact@devopen.io>` as maintainer: Debian control, changelog and
  copyright (`Upstream-Contact`), the PKGBUILD and the Arch package's `packager`, the RPM changelog
  and the AppStream `update_contact`. A packaging test keeps them in step.

### Pre-beta polish (0.1.0-beta.1 candidate, unchanged version)

- **Small and scaled screens**: the window opens fitted to its monitor (on Wayland eframe sized it
  from the output's integer scale, e.g. 960×600 on a 1536×960 logical screen) and opens maximised
  when less than 760×400 points of room remain; the minimum window is 560×290 instead of 960×640.
  Pages lay out down to 540 points wide (narrow windows get tighter padding; Processes moves its
  totals to their own line and sizes its table columns to the width, leaving out the history
  sparkline below 620 points so Stop and Force Stop stay in view) and scroll below that or below the former 960×640 content height,
  with a thin scroll bar always visible. Below 960 px the sidebar shows icons only (names as tooltips and
  accessible labels); a top-bar button hides or shows the names. The review dialog sizes its
  scrolling list from its measured title and footer, so the title, the warnings, the opt-in and
  Cancel/Authorize stay inside the window, with tighter margins below 420 px. Verified in desktop
  VMs at 1280×720, 1280×800, 1366×768, 1920×1080 and 2560×1440 at every scale from 100 % to 200 %
  the desktop offers (GNOME Wayland and X11, KDE Wayland), with window geometry and screenshots
  ([SMALL_SCREEN_VERIFICATION](docs/SMALL_SCREEN_VERIFICATION.md)).
- **Review preparation off the interface thread**: staging Smart Clean, Developer Storage and
  Browser Privacy (which records every entry of the selected folders) runs on a cancellable worker.
  A "Preparing the review…" dialog with Cancel appears after 150 ms; a cancelled preparation, or
  one whose list is rescanned meanwhile, opens no review and issues no token. Before, 500 000
  entries froze the window for about 0.35 s with a warm cache.
- A partial result whose only problem was Trash metadata no longer reads "0 kept".
- Packages record the commit they were built from (`build/packages/BUILD-INFO`); the test and
  acceptance VMs record it with the installed package's checksum. The acceptance VM's screen is
  1280×800 (`RESOLUTION=` changes it); the checklist and the Turkish guide gain small-screen and
  scaling steps.

### Phase 5 (0.1.0-beta.1 candidate)

- **S6 fixed**: a permanent folder removal (cache contents, a cache folder, a developer cache,
  a Trash item that is a folder) now removes only the entries that existed when the operation was
  reviewed. Every entry below the folder is recorded at staging (inode and birth time under the
  reviewed parent folder and name); a file or folder added afterwards, a reviewed entry replaced by
  another object, and a new name for a reviewed object are kept with the folders that hold them.
  Each removal moves the name to a private name, checks it there and only then removes it. The
  result is reported as "partially completed" with the number of entries kept. A filesystem that
  reports no birth times (ramfs) is refused for permanent folder removal. Reproduced on the
  previous code first: 5 of 5 scenarios lost the added or replaced file.
- Result and error messages written by TuxMaid are explained in Turkish, with the original
  message kept as a technical detail (U6, partly).
- Version 0.1.0-beta.1 (Debian and RPM `0.1.0~beta.1`, Arch `0.1.0beta1`, AppStream
  `0.1.0~beta.1`), so the stable 0.1.0 upgrades it.
- A Trash item deleted whose `.trashinfo` could not be removed is reported as partially
  completed (F7b); History shows "Partially completed"; Developer Storage reports partial results.
- Zypper: a repository whose package signature checks are off (effective or in its file) is never
  enabled. The RPM requires `/usr/bin/pkexec` (a separate package on openSUSE). Two helpers in the
  same second no longer collide on a backup name.
- A folder removal no longer fails when another program removes or renames an entry while it is
  checked or removed (a vanished entry is no longer part of the tree).
- `serde_json` 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650).
- Verification: KDE Plasma desktop VM (Arch Linux), openSUSE Tumbleweed Zypper VM, AppImage through
  FUSE, a disposable acceptance VM with test data for the owner's manual checklist
  (`scripts/acceptance-vm.sh`, docs/KABUL_REHBERI.md), GitHub issue templates, draft release notes.

### Added (Phases 3 and 4)

- Desktop VM checks through GNOME's polkit agent of DNF repository enable/disable and the refusal
  of an unsigned repository, package removal with dpkg and rpm (a needed package refused, a leaf
  removed alone), and APT cache cleaning (a stale review refused) (`scripts/vm/vm-check.sh`).
- Privileged helper `tuxmaid-helper`, started only by `pkexec`, one polkit action per change:
  hosts file, package cache cleaning, package removal, journal vacuum, snapshot listing, creation
  and deletion, repository enable/disable.
- Hosts editor with diff review, backups (ten kept), restore and protected localhost entries.
- Packages: reviewed removal (never cascades), reviewed cache cleaning (pacman, APT), details
  with dependencies and reverse dependencies, offline update listing with metadata age, Flatpak
  and Snap listing, repositories for pacman, APT, DNF and Zypper with enable/disable for DNF 5
  and Zypper.
- Snapshots: Btrfs subvolumes and Snapper snapshots, reviewed creation and deletion.
- Developer Storage: reviewed journal vacuum and Docker build-cache removal.
- Packaging: AppImage (glibc 2.35 baseline, pinned and checksummed tools) and a tar.gz archive
  with `install.sh`/`uninstall.sh`, besides the Arch, deb and rpm packages.
- New logo (README, window, desktop and package icons).
- Test infrastructure: disposable Arch VM for filesystem, snapshot and system tests; GNOME
  desktop VMs with the real polkit agent; package install/upgrade/uninstall tests; race
  regression; accessibility tests through the AccessKit tree; performance tests.

### Security (Phases 3 and 4, all found by independent review and reproduced first)
- Permanent deletion of a reviewed file moves it to a private name and checks its identity there
  before unlinking (an exchange could have deleted another file).
- Children of a reviewed folder are removed through the folder's descriptor (an exchanged root
  could have redirected the removal); restore and Trash moves act only on the reviewed object
  and put anything else back.
- System changes are offered only with a root-owned, package-installed helper; requests with
  unknown fields are refused; repository IDs cannot carry globs, options or positions; an
  unsigned repository is never enabled (effective DNF/libzypp value); cache cleaning refuses a
  second configured cache directory; the hosts file refuses non-loopback localhost lines and new
  unparseable lines; backups keep the source's permissions.
- Temporary folders count as old only when everything inside is old; deletion depth is capped.
- Host protection: no test may use privileged containers, the host's devices, mounts, cgroups or
  namespaces; enforced by `host_isolation_tests`.

### Fixed
- Packages declare `libxkbcommon-x11` and `libwayland-egl` (the GUI panicked on X11 without
  them).
- Every checkbox and control has an accessible name; keyboard focus is visible; page subtitles
  wrap instead of being cut off; review titles are translated.
- A Trash move whose History record could not be written is reported as done with a warning.
- The settings notice no longer promised update checks over the network.

### Security (earlier)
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
