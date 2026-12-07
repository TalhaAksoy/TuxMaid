# Packaging verification — Phase 5 beta candidate (0.1.0-beta.1)

Every package below was built from commit **d1ef7ae** (version 0.1.0-beta.1) by
`scripts/build-packages.sh`, in unprivileged disposable containers, from a `git archive` of that
commit (source tarball `tuxmaid-0.1.0-beta.1.tar.gz`, sha256
`74236a70568ee2a07f618e2e508c313db1a95f6d26c914fb93b23dcaaa143008`).
**Nothing was published**: no release, no tag, no upload to any repository.

## Artifacts and checksums (2026-12-07)

| Format | File | Built in | SHA-256 |
|---|---|---|---|
| Arch | `tuxmaid-0.1.0beta1-1-x86_64.pkg.tar.zst` | `archlinux:latest`, makepkg with `check()` (whole suite) | `a0b0591b1204537829928206b7c47b8c6480823ac7abc2468f6e40c38e1af44d` |
| Debian/Ubuntu | `tuxmaid_0.1.0-beta.1_amd64.deb` (package version `0.1.0~beta.1-1`) | `ubuntu:22.04`, dpkg-deb | `78eb0cb5b9f7a1ff7290b3206da4bc0e6a355ebcafe159dbeca45360d054a49f` |
| Fedora | `tuxmaid-0.1.0~beta.1-1.fc45.x86_64.rpm` | `fedora:latest` (45), rpmbuild with `%check` (whole suite) | `99a088f83ebf0cfd29261846f4744b6ffbd36db2f68f809e625479aee82a4574` |
| AppImage | `TuxMaid-0.1.0-beta.1-x86_64.AppImage` | `ubuntu:22.04`, appimagetool 1.9.0, type2 runtime 20251108 | `9c7b76127f84876191fb044ffefb4cc6bf8c67add2da1be17fed051241a68cc3` |
| Archive | `tuxmaid-0.1.0-beta.1-x86_64.tar.gz` | `ubuntu:22.04` | `5fa30d8927344e3bc555f6fed3790110c0fe7b68be5928b2981af35dc395a6fe` |

(The rpm build also leaves `-debuginfo` and `-debugsource` packages; they are not part of the
candidate.) The Phase 4 packages of 358300b (version 0.1.0) are kept in `build/packages-358300b`
and were used only for the upgrade-order check below.

## Version ordering (prerelease before the stable release)

| Tool | Comparison | Result |
|---|---|---|
| pacman `vercmp` | `0.1.0beta1` vs `0.1.0` | −1 (older) |
| `dpkg --compare-versions` | `0.1.0~beta.1-1` lt `0.1.0-1` | true |
| rpm `rpm.vercmp` | `0.1.0~beta.1` vs `0.1.0` | −1 |
| `appstreamcli vercmp` | `0.1.0~beta.1` vs `0.1.0` | older; `0.1.0-beta.1` would sort **after** 0.1.0, so the metainfo uses the tilde |
| Real upgrade (containers) | beta.1 installed, then the 0.1.0 package | apt: "Unpacking tuxmaid (0.1.0-1) over (0.1.0~beta.1-1)"; dnf: "Upgrading"; pacman: "upgrading tuxmaid" |

## Linters

| Format | Linter | Errors | Warnings and why they remain |
|---|---|---|---|
| Arch | namcap | none | "Dependency included, but may not be needed" for the graphics/X11/Wayland libraries and polkit: TuxMaid loads them at run time (`dlopen`) or calls `pkexec`, which namcap cannot see; without them the GUI does not start (verified by the install tests). `libgcc` implicitly satisfied; "unused shared library ld-linux" (the dynamic loader) |
| deb | lintian | none | no manual page; `initial-upload-closes-no-bugs` (Debian archive only); `uses-dpkg-database-directly` (package-manager detection checks that `/var/lib/dpkg/status` exists) |
| rpm | rpmlint | two "spelling errors" for the words *systemd* and *autostart* (dictionary false positives) | no manual page; `Source0` is a local tarball because no release exists. Requires `/usr/bin/pkexec` by path (openSUSE ships it outside polkit) |
| AppImage | `desktop-file-validate` | none | — |

## Build-supply-chain pins

- appimagetool 1.9.0: GitHub publishes no digest for this asset; the sha256
  `46fdd785…83d1` is pinned from the first download (trust on first use) and checked on every
  build.
- AppImage runtime: release `20251108`, sha256 `2fca8b44…260d`, the digest GitHub publishes; the
  moving "continuous" runtime is never fetched.
- Rust dependencies: `cargo build --locked`; `cargo deny check` (advisories, licences, sources) is
  green on d1ef7ae in CI (run 47783918086). `Cargo.lock` is used with `--locked` in every build.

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

| Package | Image | Result |
|---|---|---|
| deb | ubuntu:24.04 | **pass** |
| deb | ubuntu:22.04 | **pass** |
| deb | debian:12 | **pass** |
| rpm | fedora:latest (45) | **pass** |
| Arch | archlinux:latest | **pass** |
| AppImage | ubuntu:24.04 (`--appimage-extract-and-run`; a container has no FUSE) | **pass** |
| AppImage | fedora:latest (45) (same) | **pass** |
| Archive | debian:12 (`sudo ./install.sh`, `uninstall.sh`) | **pass** |

8/8. The containers have no session bus, polkit agent or GPU (Mesa's software renderer on Xvfb).

## In the desktop VMs (scripts/test-vm-desktop.sh)

- **Arch + KDE Plasma 6.8.4:** the Arch package installed, upgraded to a pkgrel+1 repack and
  uninstalled as root through pkexec with KDE's agent. The helper was root:root 0755 in a
  root-owned directory before and after the upgrade, and the binary, helper and policy were gone
  after uninstalling.
- **AppImage through FUSE** (`fuse.TuxMaid.AppImage` mount, no extraction), started as the session
  user:
  - Ubuntu 24.04 GNOME Wayland and X11, Fedora 45 GNOME Wayland: running, no helper inside the
    AppImage; the system helper of the installed package was present.
  - Arch + KDE Plasma Wayland **after the package was uninstalled**: no helper anywhere. TuxMaid
    therefore trusts none and system changes stay disabled; the path check that decides this is
    unit-tested.
- **openSUSE Tumbleweed:** the Fedora RPM (only to test the Zypper verbs) installed and pulled in
  `pkexec` through the new `/usr/bin/pkexec` requirement. The helper was root:root 0755.

## Not verified

- The AppImage on distributions other than Ubuntu 24.04, Fedora 45 and Arch; its glibc floor
  (2.35) alone is not taken as proof.
- openSUSE packages: none is built.
- Flatpak: not built.
- Installing over a previously **published** version: nothing has been published (the upgrade
  order to 0.1.0 was checked with the unpublished Phase 4 packages).
- Package signatures: the packages are not signed.
