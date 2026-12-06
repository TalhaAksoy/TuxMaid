# Compatibility

TuxMaid decides what to offer from detected capabilities (running systemd, installed tools,
sandbox), not from the distribution name. "Verified" below means a person ran TuxMaid on that
system and checked the listed behaviour; everything else is **unverified**, not "supported".

## Verified environments

| Environment | Date | Build | What was verified |
|---|---|---|---|
| CachyOS (Arch-based), kernel 7.3.7-2-cachyos, KDE Plasma, **Wayland**, Btrfs root, Intel UHD (Raptor Lake) + NVIDIA RTX 4060 Max-Q, x86_64 | 2026-12-06 | 0.1.0-dev | Build; launch; Smart Clean scan with real data; Settings capability detection; process sampler; renderer opens no `/dev/nvidia*`; automated test suites |

## Distribution matrix (2026-12-06, commit 0260eb3)

`scripts/test-distros.sh` ran every row in a clean container of that distribution's image, as an
unprivileged user, with rustup's stable Rust (1.100.1). Each row ran `cargo build --release`,
`cargo test --workspace` and the package-inventory test, which reads that distribution's real
package database. A container proves the build, the tests and the userland (glibc, coreutils,
`/proc`). It proves nothing about a graphical session, hardware access or polkit dialogs.

| Distribution (image) | glibc | Build | Automated tests | Package inventory (real DB) | GUI on a real session | Privileged (polkit) |
|---|---|---|---|---|---|---|
| Ubuntu 24.04 | 2.39 | ✅ | ✅ 434 passed, 0 failed | ✅ dpkg: 164 packages, 33 essential | not tested | not tested |
| Ubuntu 22.04 | 2.35 | ✅ | ✅ 434 / 0 | ✅ dpkg: 160, 33 essential | not tested | not tested |
| Debian 12 | 2.36 | ✅ | ✅ 434 / 0 | ✅ dpkg: 159, 32 essential | not tested | not tested |
| Fedora (latest, fc45) | 2.44 | ✅ | ✅ 434 / 0 | ✅ rpm: 168, 8 essential (DNF protected list + core set) | not tested | not tested |
| openSUSE Tumbleweed | 2.44 | ✅ | ✅ 434 / 0 | ✅ rpm: 153, 7 essential | not tested | not tested |
| openSUSE Leap 15.6 | 2.38 | ✅ | ✅ 434 / 0 | ✅ rpm: 167, 6 essential | not tested | not tested |
| Arch Linux (latest) | 2.44 | ✅ | ✅ 434 / 0 | ✅ pacman: 140, 28 essential | not tested | ✅ systemd + polkit container (no agent / deny / allow) |
| CachyOS (reference machine) | 2.44 | ✅ | ✅ 443 / 0 (latest commit) | ✅ pacman: 1 472, 9 orphans | ✅ KDE Plasma Wayland | container only |

The first openSUSE runs failed in the script, not in TuxMaid. Tumbleweed's image has no `awk`,
and Leap's `zypper` waited for a hidden repository-key prompt. Both rows are from the fixed script
(a7fc71a, e9cdb47) running the same commit. CI also builds and tests every push on GitHub's
ubuntu-24.04 and ubuntu-22.04 runners.

## Target matrix

| Tier | Distribution | Session | Status |
|---|---|---|---|
| 1 | CachyOS | KDE Wayland | partially verified (above) |
| 1 | CachyOS / Arch | X11 | unverified |
| 1 | Arch Linux | GNOME Wayland / X11 | unverified |
| 1 | Ubuntu 24.04 LTS | GNOME Wayland / X11 | unverified (CI builds and tests on ubuntu-24.04/22.04 runners, headless) |
| 1 | Fedora | GNOME / KDE | unverified |
| 2 | Debian 12/13 | GNOME | unverified |
| 2 | Linux Mint | Cinnamon (X11) | unverified |
| 2 | openSUSE Tumbleweed / Leap | KDE | unverified |

Architecture: x86_64 first. ARM64 has not been built or tested.

## Runtime requirements

- glibc or musl Linux. Kernel ≥ 5.8 for recursive cleanups: `statx` must report mount ids so a
  bind mount inside a target is recognised; on older kernels such cleanups fail closed. Kernel
  ≥ 5.3 for process termination (`pidfd_open`, `pidfd_send_signal`); without pidfd it is refused
  rather than done with a racy `kill(2)`. `renameat2` (≥ 3.15) for Trash moves.
- Building from source needs Rust ≥ 1.95 (eframe 0.38). Distribution Rust packages are often
  older; `scripts/test-distros.sh` uses rustup's stable toolchain.
- Wayland (xdg-shell) or X11 session.
- Vulkan, or OpenGL ES 3 through EGL.
- Filesystems that support `RENAME_NOREPLACE` for Trash moves (ext4, Btrfs, XFS, tmpfs, F2FS …).
  On a filesystem without it, Trash moves fail closed.

## Capability-dependent features

| Capability | Detection | Effect when missing |
|---|---|---|
| systemd | `/run/systemd/system` | Services/timers show an unsupported state |
| pacman / dpkg / rpm | tool in `/usr/bin` etc. **and** its database present | Packages lists only the detected managers; "no supported package manager" otherwise |
| Flatpak / Snap | — | not read yet |
| Btrfs | `/sys/fs/btrfs/<fsid>/allocation` | Allocation block hidden |
| smartctl | tool present | SMART details limited to UDisks2/sysfs (Phase 3) |
| btrfs / snapper / timeshift | tool present | Btrfs module hidden (Phase 5) |
| nvidia-smi | tool present | NVIDIA metrics unavailable |
| Flatpak/Snap sandbox | `/.flatpak-info`, `SNAP` | Host management disabled and stated |

## Hybrid graphics

When the panel runs on a non-NVIDIA GPU and an NVIDIA GPU is an offload device (`boot_vga=0`),
TuxMaid hides the NVIDIA Vulkan driver and EGL vendor from its own process so its window cannot
keep the discrete GPU awake. Set `TUXMAID_RENDER_ON_DGPU=1` to opt out.
