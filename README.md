<p align="center">
  <img src="assets/TuxMaid-Logo.png" alt="TuxMaid logo" width="120" height="120">
</p>

<h1 align="center">TuxMaid</h1>

<p align="center">A safe, reviewed Linux system manager built in Rust — MacMaid's Linux sibling.</p>

> **Status: 0.1.0 beta candidate — not yet BETA READY, nothing released.** All automated checks
> pass on Ubuntu 24.04 GNOME (Wayland, X11) and Fedora 45 GNOME; a person still has to run the
> [manual acceptance checklist](docs/MANUAL_ACCEPTANCE_CHECKLIST.md). Other distributions are
> alpha. See [`docs/RELEASE_READINESS.md`](docs/RELEASE_READINESS.md),
> [`docs/SUPPORTED_PLATFORMS.md`](docs/SUPPORTED_PLATFORMS.md),
> [`docs/KNOWN_LIMITATIONS.md`](docs/KNOWN_LIMITATIONS.md) and the Turkish status report
> [`docs/DURUM_RAPORU.md`](docs/DURUM_RAPORU.md).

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
  pidfd with PID + start-time identity; SIGTERM never escalates to SIGKILL, which is a separate
  action with its own review and opt-in.
- **History & Recovery** — operation log; restore of items TuxMaid moved to the Trash, to their
  original location, only while the Trash still holds that very object.
- **Services** — systemd system and user services and timers over D-Bus: state, dependencies,
  journal, and reviewed start/stop/restart/enable/disable judged on the unit systemd resolves a
  name to. System changes go through polkit.
- **Startup Apps** — XDG autostart entries: reviewed enable, disable (personal override), add and
  remove (to the Trash).
- **Packages** — inventory from pacman, dpkg or rpm (install reason, orphans on pacman, essential
  packages, sizes), package details with dependencies and reverse dependencies, updates listed from
  metadata already on the computer (never refreshed or installed), Flatpak and Snap listing, reviewed
  **removal** that never cascades, and reviewed **cache cleaning** with the manager's own command
  (pacman, APT). Repositories are shown for all four managers; DNF 5 and Zypper repositories can be
  enabled or disabled (an unsigned one never is).
- **Hosts** — `/etc/hosts` editor with a diff review, the previous ten versions kept, and the
  localhost entries protected.
- **Snapshots** — Btrfs subvolumes and Snapper snapshots: reviewed creation and deletion through
  Snapper; the running system, the boot snapshot, important, mounted and nested snapshots are never
  deleted. No rollback. Timeshift is detected and left alone.
- **Developer Storage** also shrinks the systemd journal (`journalctl --vacuum-size`, never below
  64 MiB) and removes Docker's unused build cache, both reviewed.
- **Settings** — language, appearance, protected-path whitelist and the detected host capabilities.

System changes (hosts, packages, journal, snapshots, repositories) go through a small root helper
started by `pkexec`, one polkit action per kind of change, with the exact change reviewed in
TuxMaid first. They are available only when TuxMaid is installed system-wide from a package (or
with the archive's `install.sh`, run as root); the AppImage and a per-user install show them
disabled with the reason. Limits are listed in
[`docs/KNOWN_LIMITATIONS.md`](docs/KNOWN_LIMITATIONS.md).

**Moving to the Trash does not free disk space** until the Trash is emptied; TuxMaid says
"reclaimable" for that reason, and empties the Trash only one reviewed item at a time.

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
./install.sh               # per-user install into ~/.local (no root; no helper, so system changes stay disabled)
./uninstall.sh             # remove; --purge-data also removes settings and history
./scripts/build-linux.sh   # staged FHS tree + .tar.gz + .sha256 in build/linux/
```

Verification beyond `make check` (each script says what it isolates and what it does not cover;
see [`CONTRIBUTING.md`](CONTRIBUTING.md) for where each kind of test runs):

```sh
scripts/test-isolated.sh          # whole suite in bubblewrap: host read-only, /home empty, no buses
scripts/test-filesystems.sh       # real ext4/Btrfs/XFS/vfat/tmpfs/ramfs in a disposable VM
scripts/test-snapshots.sh         # Snapper/btrfs helper verbs in a disposable VM
scripts/test-system-services.sh   # systemd, polkit phases and the root helper in a disposable VM
scripts/test-distros.sh           # build + tests + package checks per distribution (containers)
scripts/build-packages.sh         # Arch, deb, rpm, AppImage, tar.gz (containers) + linters
scripts/test-packages.sh          # install, launch, upgrade, uninstall per package (containers)
scripts/test-vm-desktop.sh        # GNOME on Wayland/X11 with the real polkit agent (VMs)
scripts/measure-performance.sh    # start-up, CPU, memory, GPU power state on this desktop
```

No test touches this machine's devices, mounts, services or packages (AGENTS.md, "Host
protection").

## Data locations

- Settings and whitelist: `$XDG_CONFIG_HOME/tuxmaid/` (default `~/.config/tuxmaid/`)
- Operation history: `$XDG_STATE_HOME/tuxmaid/operations.jsonl` (default `~/.local/state/tuxmaid/`)
- Removed files: the freedesktop.org Trash (`~/.local/share/Trash`, or `.Trash-$UID` on other mounts)

## Credits and license

TuxMaid is MIT-licensed. It is derived from [MacMaid](https://github.com/DevOpen-io/MacMaid)
(MIT, © MacMaid contributors) and keeps that copyright notice. Feature ideas were informed by
[Stacer](https://github.com/oguzhaninan/Stacer) (GPL-3.0); no Stacer code is used. Third-party
crates: [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
