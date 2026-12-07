# Release readiness — Phase 4 (2026-12-07)

**Overall verdict: BETA CANDIDATE — not yet BETA READY.** Every automated criterion is met on
the final code commit **358300b** for Ubuntu 24.04 GNOME (Wayland and X11) and Fedora 45 GNOME
(Wayland). No environment is declared BETA READY, because two criteria need a person on a real
desktop and have not been done:

1. the [manual acceptance checklist](MANUAL_ACCEPTANCE_CHECKLIST.md) — the destructive and
   recovery workflows driven by a person through the real interface on real (disposable) data;
2. the real-desktop interface checks of the Phase 4 brief — window resizing, fractional scaling,
   scrolling, keyboard navigation and both themes on the desktop itself (they were verified
   headlessly only).

No release, tag or package has been published.

## Criteria (Phase 4 brief, section 16) and their state

| Criterion | State | Evidence |
|---|---|---|
| No unresolved critical or high security finding | ✅ | [FINAL_SECURITY_AUDIT](FINAL_SECURITY_AUDIT.md): none open |
| No unresolved medium finding affecting exposed safety-critical functionality | ✅ | S1 fixed with a race regression test; the open medium U6 (system error text shown untranslated) affects wording, not a safety decision |
| Destructive operation and recovery workflows verified | ⚠️ automated only | headless GUI workflow tests of the real application, isolated-home tests, real filesystems in a VM, 36 000 swap-race runs; **not run by a person** |
| Privileged operations verified | ✅ | root helper in a VM with every polkit rule outcome; GNOME's polkit agent in VMs (cancel, wrong password, correct password, administrator denial, service changes; DNF repository enable/disable and the unsigned-repository refusal on Fedora; package removal through dpkg and rpm including refusal of a needed package; APT cache cleaning including refusal of a stale review). Authorized journal vacuum ran in the Arch VM only |
| Package installation and uninstallation | ✅ | 8/8 lifecycles ([PACKAGING_VERIFICATION](PACKAGING_VERIFICATION.md)) |
| Dependency audit | ✅ | `cargo deny check` green in CI on 358300b |
| Final CI | ✅ | run 47736225043 on 358300b (both Ubuntu gates and the audit); the documentation commit after it is checked again |
| GUI operation | ⚠️ partly | starts and runs in GNOME Wayland/X11 VMs and on KDE Wayland; headless rendering of every view; **no person-driven real-desktop pass** |
| Acceptable performance | ✅ | [PERFORMANCE](PERFORMANCE.md): flat memory over 90 minutes, 0.31 % CPU while monitoring |
| Accurate documentation | ✅ | this update |
| Explicit known limitations | ✅ | [KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md) |

## Per environment

See [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md) for the evidence of each row.

| Environment | Verdict |
|---|---|
| Ubuntu 24.04 GNOME Wayland | **BETA CANDIDATE** (manual acceptance outstanding) |
| Ubuntu 24.04 GNOME X11 | **BETA CANDIDATE** (manual acceptance outstanding) |
| Fedora 45 GNOME Wayland (SELinux enforcing) | **BETA CANDIDATE** (manual acceptance outstanding) |
| CachyOS KDE Plasma Wayland (reference machine) | ALPHA READY (no polkit scenario with KDE's agent on the final commit) |
| Arch Linux | ALPHA READY (no desktop session tested) |
| Ubuntu 22.04, Debian 12 | ALPHA READY (no desktop session tested) |
| openSUSE Tumbleweed, Leap 15.6 | ALPHA READY (build and tests only; no package) |
| Other desktops, ARM64 | NOT TESTED |

## What turns a candidate into BETA READY

The owner runs [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) on that environment
(a disposable account or VM is fine) and every item passes. A failing item is a defect to fix on
a new candidate, followed by a re-run of the automated matrix on that commit.
