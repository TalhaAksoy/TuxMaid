# Beta verification — Phase 5

The record of how the 0.1.0-beta.1 candidate was verified, what each check proves, and where its
detailed evidence is. Verdict: **BETA CANDIDATE, not BETA READY** ([RELEASE_READINESS](RELEASE_READINESS.md)).

> **Superseded candidate.** The final candidate is now **937c0ac** (release preparation,
> 2026-12-08: 3c067e1's application with the maintainer contact@devopen.io in every package, see
> [FINAL_RELEASE_PREP](FINAL_RELEASE_PREP.md)). Its application candidate was **3c067e1** (pre-beta polish):
> every check below was run again on it, plus the layout VMs of [SMALL_SCREEN_VERIFICATION](SMALL_SCREEN_VERIFICATION.md). See [PRE_BETA_POLISH_REPORT](PRE_BETA_POLISH_REPORT.md).
Summary of the phase: [PHASE5_FINAL_REPORT](PHASE5_FINAL_REPORT.md).

## Commits

| | Commit | Content |
|---|---|---|
| Phase 5 baseline | dae5a77 | end of Phase 4 (code of 358300b) |
| **Final code candidate** | **ae36fce** | every run below used this commit's code and packages |
| Documentation after it | the commit recording these results | documents only; no change to crates, packaging, scripts or Cargo files |

## Host protection (P0)

Unchanged from Phase 4 and binding: AGENTS.md "Host protection (P0)"; `host_isolation_tests` scans
every script (including the new VM, Zypper and acceptance scripts). Storage, privileged and
desktop tests ran only in disposable QEMU VMs (overlay per run, cleanup by PID and path); builds,
package tests and the distribution matrix in unprivileged, per-run named containers. No host
package, service, mount or loop device was touched; processes were stopped only by their own PID.

## What was run on ae36fce

| Area | Check | Result | Details |
|---|---|---|---|
| Gates | fmt, clippy `-D warnings`, test, release build | pass; 524 / 0 / 36 | [TEST_REPORT](TEST_REPORT.md) |
| Isolation | `scripts/test-isolated.sh` | 524 / 0 / 36 | TEST_REPORT |
| CI | GitHub Actions run 47809226848 | green (two Ubuntu gates, `cargo deny`) | — |
| Ignored tests | 35 of 36 run, all pass; SMART self-test not run | pass | TEST_REPORT |
| Filesystems | Arch VM: ext4, Btrfs; XFS, vfat, tmpfs, ramfs probes | ext4 9/9, Btrfs 11/11, reviewed trees on every probe (ramfs refused) | TEST_REPORT |
| S6 | reviewed-tree regression tests, kill -9 mid-walk, concurrent writers | pass | PHASE5_FINAL_REPORT |
| Races | 9 000 and 30 000 swapped runs | decoy never lost | TEST_REPORT |
| Snapshots, helper, services | Arch VM | 0 failures; every polkit phase | TEST_REPORT |
| Desktops | Ubuntu 24.04 GNOME Wayland and X11, Fedora 45 GNOME Wayland, Arch + KDE Plasma 6.8.4 Wayland, with the desktop's own polkit agent | every scenario passes | [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md) |
| Zypper | openSUSE Tumbleweed VM, real Zypper | every scenario passes | SUPPORTED_PLATFORMS |
| Packages | 5 formats built, linted, checksummed; 8 lifecycles; upgrade order to 0.1.0 | 8/8; upgrades | [PACKAGING_VERIFICATION](PACKAGING_VERIFICATION.md) |
| Distributions | 7 containers | 6 pass (524 / 0 / 36 each); Leap 15.6 could not run (its repositories did not answer) | [COMPATIBILITY](COMPATIBILITY.md) |
| Acceptance environment | `scripts/acceptance-vm.sh selfcheck` on Ubuntu GNOME and Arch + Plasma; discovery test of the test data | pass | [KABUL_REHBERI](KABUL_REHBERI.md) |

## Automated versus human verification

Every result above is automated: tests, scripts and VMs driven by scripts, including the polkit
dialogs, whose throwaway password was typed by the VM driver into the desktop's own agent, and the
screenshots of the real window, which were inspected by the agent, not by a person. **No person
tested TuxMaid in Phase 5.** The human-only steps are the [manual acceptance
checklist](MANUAL_ACCEPTANCE_CHECKLIST.md), prepared in a disposable acceptance VM with test data
and a read-only state check; its result columns are empty.

## Feature freeze

No feature was added in Phase 5. Changes were fixes (S6, F7b reporting, Zypper signature rule,
RPM dependency, helper backup names, entries vanishing mid-walk, serde_json advisories), translations of existing messages (U6), test and VM
infrastructure, packaging version, and documentation.
