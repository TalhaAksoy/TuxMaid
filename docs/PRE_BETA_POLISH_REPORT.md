# Pre-beta polish — final report (2026-12-08)

> **Current candidate: 0.1.0-beta.2, the commit named in `build/packages/BUILD-INFO` (after `d24853b`).** Its results, packages and checksums are in
> [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md); this page stays as the record of the
> commit it names. `v0.1.0-beta.1` was tagged on 937c0ac but never released; no beta.2 tag exists.

> **Superseded packages.** The final candidate is now **937c0ac**: the same application, with the
> maintainer `DevOpen.io <contact@devopen.io>` in every package and new checksums
> ([FINAL_RELEASE_PREP](FINAL_RELEASE_PREP.md)). This report stays as the record of 3c067e1.

**Verdict: BETA CANDIDATE, awaiting human acceptance. Not BETA READY.** No release, tag or public
artifact exists. Version 0.1.0-beta.1 is kept (it was never published).

## Final candidate

**`3c067e1`** ("Process table fits narrow windows; the preparing dialog is tested drawn"), on
`main` after Phase 5's `ae36fce`; later commits change documentation only. CI run 47963678523 on
3c067e1: both quality gates and the dependency and licence audit (`cargo deny check`) green.
An intermediate candidate, ab381c5, passed the same matrix; reviewing its evidence found the
process table's buttons off a narrow window, fixed in 3c067e1, and the whole matrix ran again.

## What was fixed

| Item | Before | Now | Evidence |
|---|---|---|---|
| Small and scaled screens | 960×640 minimum; larger than the usable screen on 1280×800 at 125–150 % and 1366×768 at 125 %; on Wayland eframe sized the first window from the output's integer scale (960×600 on a 1536×960 logical screen) | window fitted to the monitor (maximised when under 760×400 points of room), 560×290 minimum, pages lay out to 540×532 and scroll below, compact sidebar below 960 px with a toggle, tighter padding on narrow windows, review dialog sized from its measured title and footer | 78 configurations on four desktops, [SMALL_SCREEN_VERIFICATION](SMALL_SCREEN_VERIFICATION.md) |
| Processes on a narrow window | totals drawn over the view buttons; at 540 points the table's Stop and Force Stop were off the window | totals on their own line; columns sized from the table's width, the history sparkline left out below 620 points | captures at 640×400 and 640×600; `no_module_paints_beyond_a_narrow_window` (fails on ab381c5) |
| "0 kept" | a metadata-only partial result read "0 kept (added or changed after the review)" | kept entries named only when some were kept | unit test, fails with the old condition |
| Review preparation | recording a folder's entries ran on the interface thread: 352 ms for 500 000 entries (warm cache), longer cold | runs on a cancellable worker; "Preparing the review…" with Cancel after 150 ms; a cancelled or stale preparation issues no review and no token | six GUI tests (one draws the dialog and stops it with Cancel and Escape), one core test, [PERFORMANCE](PERFORMANCE.md) |
| Build provenance | the VMs did not record which commit their package came from | `build/packages/BUILD-INFO`; every VM prints `BUILD commit=… sha256=…` | every VM log of this report |
| Acceptance VM | default screen; checklist had no small-screen steps | 1280×800 (GNOME offers 125 % and 150 % there; not at 1366×768), checklist D1–D2c, Turkish guide §3a | self-checks below |

Found and fixed while verifying (each before the final candidate): the window fit never ran on
Wayland (egui reports no inner rectangle without a window position); KWin placed small windows
under the panel at 100 % and 200 % on 1366×768 (fixed by the margin and maximising); pages scrolled
sideways below 812 logical points (KDE at 175–200 %, Fedora's GNOME at 167 %), cutting off the
header action.

## Screenshots

[screenshots/small-screen](screenshots/small-screen/), from 3c067e1's layout runs:

| File | Shows |
|---|---|
| `kde-wayland-1366x768-150-review.png`, `kde-wayland-1366x768-200-review.png` | maximised window, review dialog with warnings and both buttons |
| `kde-wayland-1280x720-175-smartclean.png`, `kde-wayland-1280x720-200-smartclean.png` | compact sidebar, header action inside the window |
| `kde-wayland-2560x1440-100-dashboard.png` | a large display keeps the original layout |
| `gnome-wayland-1280x720-150-review.png`, `gnome-x11-1280x800-150-review.png` | GNOME, Wayland and X11 |
| `gnome-wayland-fedora-1280x800-167-smartclean.png`, `…-167-review.png` | Fedora's GNOME at 167 % |

## Test results on 3c067e1

| Check | Result |
|---|---|
| fmt, clippy (`--locked`, `-D warnings`), release build | pass |
| `cargo test --workspace --locked` | **541 passed, 0 failed, 37 ignored** |
| `scripts/test-isolated.sh` (bubblewrap) | 541 / 0 / 37 |
| Ignored tests run | 36 of 37 (VM filesystems ext4 9/9 and Btrfs 11/11, services, helper, race 9 000 and 30 000, host read-only, performance); SMART self-test **not run** |
| Containers: Ubuntu 24.04, 22.04, Debian 12, Fedora, Tumbleweed, Arch, Leap 15.6 | 541 / 0 / 37 each |
| Package lifecycles | 8/8 |
| Desktop VMs with the desktop's own polkit agent | Ubuntu GNOME Wayland, Ubuntu X11, Fedora GNOME Wayland, Arch + Plasma Wayland: every scenario ok or not applicable, 0 failed |
| Snapshot, system-services, Zypper VMs | pass |
| Layout VMs | 78 configurations, 0 windows outside, 0 review dialogs cut off |
| Acceptance VM self-checks (Ubuntu, KDE) | pass |
| CI | green (47963678523) |

Run on 3c067e1 in one pass, not reused: everything above. Reused with the reason stated: the
beta.1 → 0.1.0 upgrade order with apt, dnf and pacman (verified on ae36fce; the packaging files
and the version have not changed since). The ab381c5 run and its harness problems are in
[TEST_REPORT](TEST_REPORT.md).

## Packages (not published)

Built from 3c067e1; `build/packages/SHA256SUMS`:

```
0ea682636866b572d51f7c764aef7b022abbc22f06dcb1076a10a619266214c6  tuxmaid-0.1.0beta1-1-x86_64.pkg.tar.zst
cd9a2cd17117c30224b0bbd413016c809efdeed115051950617c8d11656c21bb  tuxmaid_0.1.0-beta.1_amd64.deb
63cf6ba8ee6d3ebd31c0aba75575fb1c0643ec04fee5bba869a81cb8a42bf34a  tuxmaid-0.1.0~beta.1-1.fc45.x86_64.rpm
ad4aa3e168d69dd2ffaeaf28bc6543b3ff8132ca8f42a83366ef5f8c191bafac  TuxMaid-0.1.0-beta.1-x86_64.AppImage
fb0ac776b71bfe8a27f1a8058a354d33dafa48f085f72563027a40860334ac48  tuxmaid-0.1.0-beta.1-x86_64.tar.gz
de10163463512e70a2d434bba47a2fe1183673c560d77d97bc5feb12a2a50e75  tuxmaid-0.1.0-beta.1.tar.gz
```

The source archive is `git archive --prefix=tuxmaid-0.1.0-beta.1/ 3c067e1` and reproduces its
checksum. The RPM build also leaves `debuginfo` and `debugsource` packages; they are build
by-products, not release artifacts, and are not listed.

## Metadata

Repository URL `https://github.com/TalhaAksoy/TuxMaid`, application id `io.devopen.tuxmaid`,
licence MIT and version `0.1.0-beta.1` (Debian/RPM/AppStream `0.1.0~beta.1`, Arch `0.1.0beta1`)
agree across Cargo, the Debian control and copyright files, the RPM spec, the PKGBUILD, the desktop
entry and the AppStream metainfo. The maintainer is `DevOpen.io` everywhere; the Debian files carry
the placeholder address `maintainer@devopen.invalid`, kept at the owner's decision (replaced on
937c0ac with `contact@devopen.io`).

## Acceptance VM

```sh
scripts/acceptance-vm.sh start ubuntu-24.04          # GNOME, Wayland (x11 as third argument)
scripts/acceptance-vm.sh start archlinux-kde         # KDE Plasma, Wayland
scripts/acceptance-vm.sh dispose ubuntu-24.04        # delete that VM's disk afterwards
```

It installs 3c067e1's package from `build/packages`, records `commit=3c067e1…` with the package
checksum (shown by `tuxmaid-accept-verify`), creates synthetic data in the throwaway user's home
on first login, has a disposable service and package, and offers its screen over VNC on
`127.0.0.1:5905` only when this machine's QEMU has no window support. Nothing is installed or
changed on this machine. Guide: [KABUL_REHBERI](KABUL_REHBERI.md); checklist:
[MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) (D1–D2c are the new small-screen
steps). The checklist is empty: no step was performed for the owner.

## Remaining limitations

- Not verified: a person using the real window (the whole checklist); Orca; the discrete GPU
  staying asleep; the SMART self-test (owner approval needed); CachyOS itself (Arch + Plasma
  stands in).
- winit tells a window neither the work area nor, on Wayland, its position; an unusual panel
  layout can still put part of a free window under a panel.
- GNOME offers no fractional scale at 1366×768, and Fedora's GNOME no 150 %/175 % at 1280×720 or
  1280×800.
- Earlier limits stand: [KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md).

## What the owner needs to do

1. Run the acceptance checklist in the VM (command above) and record the results; that is the only
   remaining blocker for BETA READY.
2. Enable GitHub's private vulnerability reporting for the repository (it is off; SECURITY.md and
   the release notes point to it).
3. Before publishing, replace the placeholder maintainer address in `packaging/deb/control` and
   `packaging/deb/changelog`.
4. Decide on publishing; nothing was tagged or uploaded.
