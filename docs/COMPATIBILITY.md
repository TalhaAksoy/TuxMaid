# Compatibility

TuxMaid decides what to offer from detected capabilities (running systemd, installed tools,
sandbox), not from the distribution name. "Verified" below means a person ran TuxMaid on that
system and checked the listed behaviour; everything else is **unverified**, not "supported".

## Verified environments

| Environment | Date | Build | What was verified |
|---|---|---|---|
| CachyOS (Arch-based), kernel 7.3.7-2-cachyos, KDE Plasma, **Wayland**, Btrfs root, Intel UHD (Raptor Lake) + NVIDIA RTX 4060 Max-Q, x86_64 | 2026-12-06 | 0.1.0-dev | Build; launch; Smart Clean scan with real data; Settings capability detection; process sampler; renderer opens no `/dev/nvidia*`; automated test suites |

## Distribution matrix (2026-12-07, commit ae36fce — the Phase 5 final candidate)

`scripts/test-distros.sh` ran every row in a clean, unprivileged container of that distribution's
image, with rustup's stable Rust 1.100.1: `cargo build --release`, `cargo test --workspace`, the
package-inventory tests against that distribution's real package database, and the helper's
root-side checks (a package another package needs is refused, removing it alone is allowed; for
Zypper and DNF, the repository rules). A container proves the build, the tests and the userland;
graphical sessions and polkit are covered by the VMs in [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md).

| Distribution (image) | glibc | Build | Tests | Package inventory (real DB) | Host checks |
|---|---|---|---|---|---|
| Ubuntu 24.04 | 2.39 | ✅ | ✅ 524 passed, 0 failed, 36 ignored | ✅ dpkg: 164 packages, 33 essential | 4 passed; Flatpak and Snap skipped (not installed) |
| Ubuntu 22.04 | 2.35 | ✅ | ✅ 524 / 0 / 36 | ✅ dpkg: 160, 33 essential | 4 passed, 2 skipped |
| Debian 12 | 2.36 | ✅ | ✅ 524 / 0 / 36 | ✅ dpkg: 159, 32 essential | 4 passed, 2 skipped |
| Fedora (latest, fc45) | 2.44 | ✅ | ✅ 524 / 0 / 36 | ✅ rpm: 168, 8 essential; libdnf5 cache found | 4 passed, 2 skipped |
| openSUSE Tumbleweed | 2.44 | ✅ | ✅ 524 / 0 / 36 | ✅ rpm: 153, 7 essential | 4 passed, 2 skipped |
| openSUSE Leap 15.6 | — | **not run on ae36fce**: on three attempts (two on d1ef7ae, one on ae36fce) the container stopped at 0 % CPU in `zypper refresh`/install of its build tools (the image's repository mirrors did not answer) and was removed by its own name. Passed on 358300b (Phase 4), which does not count for this candidate | — | — | — |
| Arch Linux (latest) | 2.44 | ✅ | ✅ 524 / 0 / 36 | ✅ pacman: 140, 28 essential | 4 passed, 2 skipped |
| CachyOS (reference machine, host) | 2.44 | ✅ | ✅ 524 / 0 / 36 (host and bubblewrap) | ✅ pacman, plus the repository and Docker/journal read-only tests | — |

CI builds and tests every push on GitHub's ubuntu-24.04 and ubuntu-22.04 runners (green on
ae36fce, run 47809226848).

## Target matrix (superseded by SUPPORTED_PLATFORMS)

| Tier | Distribution | Session | Status |
|---|---|---|---|
| 1 | CachyOS | KDE Wayland | reference desktop; KDE polkit agent only for the SMART self-test (earlier commit) |
| 1 | CachyOS / Arch | X11 | unverified |
| 1 | Arch Linux | GNOME Wayland / X11 | unverified |
| 1 | Ubuntu 24.04 LTS | GNOME Wayland / X11 | verified in VMs with GNOME's polkit agent (beta candidate) |
| 1 | Fedora 45 | GNOME Wayland | verified in a VM with GNOME's polkit agent, SELinux enforcing (beta candidate); KDE unverified |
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
| Flatpak / Snap | `flatpak` tool; snapd socket | Listed when present (Snap needs a running snapd); never removed |
| Btrfs | `/sys/fs/btrfs/<fsid>/allocation` | Allocation block hidden |
| UDisks2 | system bus service | SMART health and the self-test unavailable, stated |
| btrfs / snapper / timeshift | tool present, Btrfs root | Snapshots shows what is available; creation and deletion only through Snapper; Timeshift detected, never touched |
| nvidia-smi | tool present | NVIDIA metrics unavailable |
| Flatpak/Snap sandbox | `/.flatpak-info`, `SNAP` | Host management disabled and stated |
| Root helper | `/usr/lib/tuxmaid/tuxmaid-helper` root-owned in root-owned directories, polkit policy and `pkexec` present | Privileged changes (hosts, packages, journal, snapshots, repositories) disabled with the reason (AppImage, development build) |

## Hybrid graphics

When the panel runs on a non-NVIDIA GPU and an NVIDIA GPU is an offload device (`boot_vga=0`),
TuxMaid hides the NVIDIA Vulkan driver and EGL vendor from its own process so its window does not
render on the discrete GPU. Set `TUXMAID_RENDER_ON_DGPU=1` to opt out. Whether a suspended discrete
GPU then stays suspended has not been observed (see PERFORMANCE).
