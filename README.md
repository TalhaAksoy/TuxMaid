<p align="center">
  <img src="assets/TuxMaid-Logo.png" alt="TuxMaid logo" width="120" height="120">
</p>

<h1 align="center">TuxMaid</h1>

<p align="center">A safe, reviewed Linux system manager built in Rust — MacMaid's Linux sibling.</p>

> **Status: development build (0.1.0), NOT READY for release.** See [`ROADMAP.md`](ROADMAP.md),
> [`docs/FEATURE_PARITY.md`](docs/FEATURE_PARITY.md) and the honest status report
> [`docs/DURUM_RAPORU.md`](docs/DURUM_RAPORU.md) (Turkish) for what works today and what does not.

TuxMaid shows the storage you can reclaim and the state of your system, and never changes anything
on its own. Every change is listed in an exact review and explicitly authorized first; removed files
go to the freedesktop.org Trash, where History can restore them. The native interface (egui on
wgpu, Wayland and X11) ships in English and Turkish, in light and dark appearance.

## What works today

- **Dashboard** — distribution, kernel, session, uptime; live CPU (clock, package temperature,
  load), memory/swap/zram, GPUs, filesystems, network, battery; reclaimable space after a Smart
  Clean scan; health warnings derived only from measured values and driver thresholds.
- **System Monitor** — total and per-core CPU, memory/swap, network and disk I/O with bounded
  history, 1/2/5 s refresh and pause; GPU table (NVIDIA via `nvidia-smi`, AMD sysfs, Intel
  frequency). A runtime-suspended GPU is never queried.
- **Hardware & Health** — machine and firmware (DMI), CPU topology and governor, memory, GPUs with
  driver/PCI/power state, disks, filesystems, Btrfs space allocation, SMART health through UDisks2
  (NVMe verified; ATA unverified), battery wear and cycles, hwmon temperatures and fans.
- **Smart Clean** — `$XDG_CACHE_HOME` caches, thumbnails, AUR-helper build caches, browser caches
  (site data excluded), old installer packages, Apport crash reports, old unused temporary files
  and the Trash (each entry reviewed).
- **Project Purge** — regenerable build and dependency folders (`target/`, `node_modules/`,
  `.venv/`, `build/`, `dist/`, …) proven by a project marker.
- **Developer Storage** — Cargo, npm, Yarn, Bun, pip, Poetry, Go, Gradle, node-gyp, Electron,
  sccache; stores that environments depend on (pnpm, uv, Go modules, Maven, Pub, Podman) are shown
  with the owning tool's command instead of being deleted.
- **Storage Treemap**, **Duplicate Finder** (byte-exact; one copy of every group always stays),
  **Large & Old Files**, **Smart Downloads**, **Browser Privacy**.
- **Processes** — per-process memory and CPU with a ten-minute growth window; termination through
  pidfd with PID + start-time identity; SIGTERM never escalates to SIGKILL.
- **History & Recovery** — operation log; restore of items TuxMaid moved to the Trash, to their
  original location, only while the Trash still holds that very object.
- **Services** — systemd system and user services and timers over D-Bus: state, dependencies,
  journal, and reviewed start/stop/restart/enable/disable judged on the unit systemd resolves a
  name to. System changes go through polkit.
- **Startup Apps** — XDG autostart entries: reviewed enable, disable (personal override), add and
  remove (to the Trash).
- **Packages** — read-only inventory from pacman, dpkg or rpm: install reason, orphans (pacman),
  essential packages, sizes and the download cache.
- **Settings** — language, appearance, protected-path whitelist and the detected host capabilities.

Not implemented yet: package removal and cache cleaning, Flatpak/Snap, process tree, SMART
self-tests, hosts editor, Btrfs subvolumes and snapshots. See the [roadmap](ROADMAP.md) and the
[release readiness](docs/RELEASE_READINESS.md) verdict (developer preview, not beta).

## Safety

- Runs as a normal user; refuses to start as root. No `sudo`, no shell command execution.
- A scan is not authorization: every change needs a reviewed plan and a single-use, short-lived,
  plan-bound token.
- Paths are revalidated immediately before execution through descriptor-anchored, no-follow
  operations; protected paths, foreign owners and symlinked ancestors are refused.
- Trash moves never overwrite and never fall back to permanent deletion.
- Details: [`SECURITY.md`](SECURITY.md), [`FALLBACK_POLICY.md`](FALLBACK_POLICY.md).

## Requirements

- Linux x86_64 with a Wayland or X11 session; Vulkan or OpenGL ES 3 capable graphics.
- Rust 1.95+ to build from source (eframe 0.38 requires it).
- Optional tools are detected at runtime (systemd, pacman/APT/DNF/Zypper, Flatpak, smartctl, btrfs).

## Build, test, install

```sh
make check                 # fmt, clippy (-D warnings) and tests
make build                 # release build
./install.sh               # per-user install into ~/.local (no root)
./uninstall.sh             # remove; --purge-data also removes settings and history
./scripts/build-linux.sh   # staged FHS tree + .tar.gz + .sha256 in build/linux/
```

Verification beyond `make check` (each script says what it isolates and what it does not cover):

```sh
scripts/test-isolated.sh          # whole suite in bubblewrap: host read-only, /home empty
scripts/test-filesystems.sh       # real ext4/Btrfs images, mounts, ENOSPC, second user (Docker)
scripts/test-system-services.sh   # systemd + polkit in a disposable container (Docker)
scripts/test-distros.sh           # build + tests + package inventory per distribution (Docker)
scripts/measure-performance.sh    # start-up, CPU and memory on this desktop
```

## Data locations

- Settings and whitelist: `$XDG_CONFIG_HOME/tuxmaid/` (default `~/.config/tuxmaid/`)
- Operation history: `$XDG_STATE_HOME/tuxmaid/operations.jsonl` (default `~/.local/state/tuxmaid/`)
- Removed files: the freedesktop.org Trash (`~/.local/share/Trash`, or `.Trash-$UID` on other mounts)

## Credits and license

TuxMaid is MIT-licensed. It is derived from [MacMaid](https://github.com/DevOpen-io/MacMaid)
(MIT, © MacMaid contributors) and keeps that copyright notice. Feature ideas were informed by
[Stacer](https://github.com/oguzhaninan/Stacer) (GPL-3.0); no Stacer code is used. Third-party
crates: [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
