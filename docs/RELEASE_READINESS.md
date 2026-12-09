# Release readiness — pre-beta polish (2026-12-08)

> **Current candidate: 0.1.0-beta.2, the commit named in `build/packages/BUILD-INFO` (after `d24853b`).** Its results, packages and checksums are in
> [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md); this page stays as the record of the
> commit it names. `v0.1.0-beta.1` was tagged on 937c0ac but never released; no beta.2 tag exists.

**Overall verdict: BETA CANDIDATE — not BETA READY.** Every automated criterion is met on the
final candidate **937c0ac** (0.1.0-beta.1; the application of 3c067e1, which supersedes Phase 5's
ae36fce, with the maintainer `DevOpen.io <contact@devopen.io>` in every package; see
[FINAL_RELEASE_PREP](FINAL_RELEASE_PREP.md) and [PRE_BETA_POLISH_REPORT](PRE_BETA_POLISH_REPORT.md)) for Ubuntu 24.04 GNOME (Wayland and X11), Fedora 45
GNOME (Wayland, SELinux enforcing) and Arch Linux + KDE Plasma 6.8.4 (Wayland). No environment is
BETA READY: **the only remaining blocker is human acceptance** — a person completing the
[manual acceptance checklist](MANUAL_ACCEPTANCE_CHECKLIST.md) in the prepared acceptance VM. One
repository setting is also needed before a public beta (below). No release, tag or package has
been published.

## Criteria and their state

| Criterion | State | Evidence |
|---|---|---|
| No unresolved critical, high or safety-relevant medium finding | ✅ | [FINAL_SECURITY_AUDIT](FINAL_SECURITY_AUDIT.md); S6 fixed in Phase 5 |
| Exact reviewed-operation contract for permanent folder removal | ✅ | S6 regression tests on ext4 and Btrfs in a VM, kill -9 mid-walk, concurrent writers |
| Destructive operation and recovery workflows verified | ⚠️ automated only | headless GUI workflow tests of the real application (including Turkish at the minimum window), isolated-home tests, real filesystems in a VM; **not run by a person** |
| Privileged operations verified | ✅ | root helper in a VM with every polkit outcome; GNOME's agent (Ubuntu, Fedora) and KDE's agent (Arch + Plasma) in VMs; DNF and Zypper repository changes against the real tools |
| Package installation, upgrade and uninstallation | ✅ | 8/8 container lifecycles on 937c0ac's packages, Arch upgrade/uninstall in the KDE VM (3c067e1), beta.1 → 0.1.0 version order checked again on 937c0ac with dpkg, rpm and pacman ([FINAL_RELEASE_PREP](FINAL_RELEASE_PREP.md), [PACKAGING_VERIFICATION](PACKAGING_VERIFICATION.md)) |
| AppImage through FUSE, no privileged helper from it | ✅ | GNOME and KDE VMs |
| Dependency audit and final CI | ✅ | `cargo deny check` and both gates green, CI run 48006831533 on 937c0ac |
| GUI on real desktops | ⚠️ partly | runs in all four desktop VMs; small screens and every scale the desktops offer from 100 % to 200 % at five resolutions, Turkish/light, window geometry and screenshots ([SMALL_SCREEN_VERIFICATION](SMALL_SCREEN_VERIFICATION.md)); **no person-driven pass**; Orca not run |
| Acceptable performance | ✅ | [PERFORMANCE](PERFORMANCE.md) |
| Accurate documentation and explicit limitations | ✅ | this update; [KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md) |

## Per environment

| Environment | Verdict |
|---|---|
| Ubuntu 24.04 GNOME Wayland | **BETA CANDIDATE** (manual acceptance outstanding) |
| Ubuntu 24.04 GNOME X11 | **BETA CANDIDATE** (manual acceptance outstanding) |
| Fedora 45 GNOME Wayland (SELinux enforcing) | **BETA CANDIDATE** (manual acceptance outstanding) |
| Arch Linux + KDE Plasma 6.8.4 Wayland | **BETA CANDIDATE** (manual acceptance outstanding) |
| CachyOS KDE Plasma Wayland | ALPHA READY (the Arch + Plasma VM stands in; CachyOS itself not run on this commit) |
| Ubuntu 22.04, Debian 12 | ALPHA READY (no desktop session tested) |
| openSUSE Tumbleweed | ALPHA READY (no openSUSE package; Zypper verbs verified) |
| openSUSE Leap 15.6 | ALPHA READY (container build and tests; no desktop session tested) |
| Other desktops, ARM64 | NOT TESTED |

## What turns a candidate into BETA READY

The owner runs [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) in the acceptance VM
of that environment (`scripts/acceptance-vm.sh start …`, guide: [KABUL_REHBERI](KABUL_REHBERI.md))
and every item passes. A failing item is a defect to fix on a new candidate, followed by a re-run
of the automated matrix on that commit.

## Before a public beta (repository settings, not code)

- Enable GitHub's **private vulnerability reporting** (Settings → Code security). SECURITY.md and
  the issue templates send security reports there; it is currently off.
