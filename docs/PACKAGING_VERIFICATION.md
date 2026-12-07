# Packaging verification — Phase 4 beta candidate

Every package below was built from commit **358300b** (version 0.1.0) by
`scripts/build-packages.sh`, in unprivileged disposable containers, from a `git archive` of that
commit (source tarball sha256 `6a8319bbe112316e01ebdf6ba6473e9a59f97bc6ac1cace643e1aa1e0c1fac37`).
**Nothing was published**: no release, no tag, no upload to any repository.

## Artifacts and checksums (2026-12-07)

| Format | File | Built in | SHA-256 |
|---|---|---|---|
| Arch | `tuxmaid-0.1.0-1-x86_64.pkg.tar.zst` | `archlinux:latest`, makepkg with `check()` (whole suite) | `db6c6f72202a4e218a6929847376317015cd196ed841bded1e13f5d919580d0c` |
| Debian/Ubuntu | `tuxmaid_0.1.0_amd64.deb` | `ubuntu:22.04`, dpkg-deb | `b41734b875d4bbcdd64745ea7116cad83db78a19f87131fb042b87292bcdd506` |
| Fedora | `tuxmaid-0.1.0-1.fc45.x86_64.rpm` | `fedora:latest` (45), rpmbuild with `%check` (whole suite) | `90005030041820288636e45a0aaf70db9d3a5db4537ceceb1397f8fc828c37fb` |
| AppImage | `TuxMaid-0.1.0-x86_64.AppImage` | `ubuntu:22.04`, appimagetool 1.9.0, type2 runtime 20251108 | `c30dd7af3fe139af9842993801f32b0bbe0f3457fe677969313b65c7134b23d2` |
| Archive | `tuxmaid-0.1.0-x86_64.tar.gz` | `ubuntu:22.04` | `ce589565c360f2c3be6adf1a740dd07af9954bcc7a7de2295bc27c61f52ba54a` |

(The rpm build also leaves `-debuginfo` and `-debugsource` packages; they are not part of the
candidate.)

## Linters

| Format | Linter | Errors | Warnings and why they remain |
|---|---|---|---|
| Arch | namcap | none | "Dependency included, but may not be needed" for the graphics/X11/Wayland libraries and polkit: TuxMaid loads them at run time (`dlopen`) or calls `pkexec`, which namcap cannot see; without them the GUI does not start (verified by the install tests). `libgcc` implicitly satisfied |
| deb | lintian | none | no manual page; `initial-upload-closes-no-bugs` (Debian archive only); `uses-dpkg-database-directly` (package-manager detection checks that `/var/lib/dpkg/status` exists) |
| rpm | rpmlint | two "spelling errors" for the words *systemd* and *autostart* (dictionary false positives) | no manual page; `Source0` is a local tarball because no release exists |
| AppImage | `desktop-file-validate` | none | — |

## Build-supply-chain pins

- appimagetool 1.9.0: GitHub publishes no digest for this asset; the sha256
  `46fdd785…83d1` is pinned from the first download (trust on first use) and checked on every
  build.
- AppImage runtime: release `20251108`, sha256 `2fca8b44…260d`, the digest GitHub publishes; the
  moving "continuous" runtime is never fetched.
- Rust dependencies: `cargo build --locked`; `cargo deny check` (advisories, licences, sources) is
  green on 358300b in CI.

## Privileged helper per format

| Format | Helper | Polkit policy | Privileged features |
|---|---|---|---|
| Arch, deb, rpm | `/usr/lib/tuxmaid/tuxmaid-helper`, root:root 0755 (checked by the install tests) | `/usr/share/polkit-1/actions/io.devopen.tuxmaid.policy`, root:root 0644 | available |
| Archive | shipped in `lib/`; usable only after the user runs `sudo ./install.sh`, which installs it root-owned into `/usr/lib/tuxmaid` and refuses to overwrite a package install | installed by `install.sh` | available after `install.sh`; disabled (with the reason) when run from the unpacked folder |
| AppImage | **not shipped** | not shipped | always disabled with the reason. TuxMaid trusts a helper only when it is root-owned and not group/other-writable inside root-owned `/usr`, `/usr/lib` and `/usr/lib/tuxmaid` with the policy installed, so nothing privileged can run from the writable AppImage mount or extraction directory |

## AppImage compatibility

The binary's highest glibc symbol version is **GLIBC_2.35** (built on Ubuntu 22.04). That is a
floor, not a compatibility claim: the AppImage also needs the desktop's own graphics, Wayland/X11
and xkbcommon libraries and a FUSE-capable system or `--appimage-extract-and-run`. Compatibility is
claimed only for the systems where the install tests below actually launched it.

## Install, launch, upgrade, uninstall (`scripts/test-packages.sh`)

Run on 2026-12-07 with the packages above, each case in a fresh unprivileged container of that
image (`scripts/package-lifecycle.sh`). Steps per case: install with the native tool → files in
place, and for the native packages and the archive `/usr/lib/tuxmaid` and the helper root:root
0755 and the polkit policy root:root 0644 → launch as an ordinary user under Xvfb (the window
"TuxMaid" appears and the process stays up) → `tuxmaid` run as root refuses to start → upgrade to
a version-bumped repack (native) or replacement in place (AppImage, archive) → launch again →
uninstall → every installed file gone, a file of the user's own left untouched.

| Package | Image | Install | Launch | Refuses root | Upgrade | Launch after upgrade | Uninstall | Result |
|---|---|---|---|---|---|---|---|---|
| deb | ubuntu:24.04 | 0.1.0-1 | ✅ | ✅ | → 0.1.0-2 | ✅ | `apt-get purge`, files gone | **pass** |
| deb | ubuntu:22.04 | 0.1.0-1 | ✅ | ✅ | → 0.1.0-2 | ✅ | ✅ | **pass** |
| deb | debian:12 | 0.1.0-1 | ✅ | ✅ | → 0.1.0-2 | ✅ | ✅ | **pass** |
| rpm | fedora:latest (45) | 0.1.0-1.fc45 | ✅ | ✅ | → 0.1.0-2 | ✅ | `dnf remove`, files gone | **pass** |
| Arch | archlinux:latest | 0.1.0-1 | ✅ | ✅ | → 0.1.0-2 | ✅ | `pacman -R`, files gone | **pass** |
| AppImage | ubuntu:24.04 | copied to the user's home | ✅ (`--appimage-extract-and-run`; a container has no FUSE) | ✅ | replaced in place | ✅ | file removed | **pass** |
| AppImage | fedora:latest (45) | same | ✅ | ✅ | replaced in place | ✅ | file removed | **pass** |
| Archive | debian:12 | `sudo ./install.sh` | ✅ | ✅ | replaced in place | ✅ | `uninstall.sh`, files gone | **pass** |

The containers have no session bus, polkit agent or GPU (Mesa's software renderer on Xvfb), and the
AppImage and archive cases have the desktop's usual graphics and X11 libraries installed first, as
any desktop has them. The installed deb and rpm were also used in the desktop VMs, where the GNOME
polkit agent and the root helper were exercised (see [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md)).

## Not verified

- An AppImage mounted through FUSE on a real desktop (the tests use `--appimage-extract-and-run`).
- The AppImage on distributions other than Ubuntu 24.04 and Fedora 45; its glibc floor alone is
  not taken as proof.
- openSUSE packages: none is built; openSUSE is covered by build and tests only.
- Flatpak: not built.
- Installing over a previously **published** version: nothing has been published.
