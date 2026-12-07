# Beta verification — Phase 4

The record of how the beta candidate was verified, what each check proves, and where its detailed
evidence is. Verdict: **BETA CANDIDATE, not BETA READY** ([RELEASE_READINESS](RELEASE_READINESS.md)).

## Commits

| | Commit | Content |
|---|---|---|
| Phase 4 baseline | a155f8c | end of Phase 3 |
| **Final code candidate** | **358300b** | every run below used this commit's code and packages |
| Documentation commit after it | the commit that adds this file | documentation, plus two guest-side VM scripts (`scripts/vm/vm-prepare.sh`, `scripts/vm/vm-check.sh`) that add the repository, package-removal and cache-cleaning scenarios; no application, helper, packaging or test code changes. All three desktop VMs were run with the final scripts; CI runs on each documentation commit |

Between a155f8c and 358300b, Phase 4 fixed the findings in
[FINAL_SECURITY_AUDIT](FINAL_SECURITY_AUDIT.md), moved every storage and privileged test into
disposable VMs, and added the race, accessibility and performance tests.

## Host protection (P0)

- The `losetup -D` incident of Phase 3 was investigated with read-only checks only: every loop
  device that existed had been created by tests on test images, none remained attached, host
  mounts and fstab were intact. No host repair was attempted. Evidence:
  FINAL_SECURITY_AUDIT §1.
- AGENTS.md "Host protection (P0)" binds every contributor, script, agent and reviewer.
- `host_isolation_tests` tokenizes every script, CI file, Makefile and packaging file and fails on
  `losetup`, `pkill`/`killall`, privileged or capability-adding containers, host namespaces, host
  `/dev`, `/sys` or udev mounts, Docker prune, `docker rm $(…)`, `drop_caches`, and on
  `mount`/`umount` outside guest-only scripts; its own test lists every bypass spelling the review
  found.
- Storage, Snapper and privileged tests run only in disposable QEMU VMs (overlay per run, no
  network in the Arch test VM, cleanup by PID and path on EXIT, INT, TERM and HUP). Containers
  that remain (builds, package tests, distribution matrix) are unprivileged, named per run and
  removed by name.

## What was run on 358300b

| Area | Check | Result | Details |
|---|---|---|---|
| Gates | fmt, clippy `-D warnings`, test, release build | pass; 499 / 0 / 35 | [TEST_REPORT](TEST_REPORT.md) |
| Isolation | `scripts/test-isolated.sh` | 499 / 0 / 35 | TEST_REPORT |
| CI | GitHub Actions run 47736225043 | green (two Ubuntu gates, `cargo deny`) | — |
| Ignored tests | 34 of 35 run, all pass; SMART self-test not run (real hardware) | pass | TEST_REPORT table |
| Filesystems | Arch VM: ext4, Btrfs fixtures; XFS, vfat, tmpfs, ramfs probes | 8/8 on ext4 (Btrfs-only tests skipped), 10/10 on Btrfs | TEST_REPORT |
| Races | 4 × 9 000 and 4 × 30 000 swapped runs | decoy never lost | FINAL_SECURITY_AUDIT §4 |
| Snapshots | Arch VM, Snapper on Btrfs | 0 failures | TEST_REPORT |
| Privileged helper and services | Arch VM, every polkit phase and verb | pass | TEST_REPORT |
| Desktops | Ubuntu 24.04 GNOME Wayland and X11, Fedora 45 GNOME Wayland (SELinux enforcing), GNOME's polkit agent | every scenario passes | [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md) |
| Packages | 5 formats built, linted, checksummed; 8 install → upgrade → uninstall lifecycles | 8/8 | [PACKAGING_VERIFICATION](PACKAGING_VERIFICATION.md) |
| Distributions | 7 containers: Ubuntu 24.04/22.04, Debian 12, Fedora, Tumbleweed, Leap 15.6, Arch | 499 / 0 / 35 each | [COMPATIBILITY](COMPATIBILITY.md) |
| Performance | idle machine: start-up, CPU per view, 30 + 60 min monitoring, scans, GUI frame times | flat memory, 0.31 % CPU monitoring | [PERFORMANCE](PERFORMANCE.md) |
| Accessibility | every screen in both languages through the AccessKit tree; focus ring; screen-reader Click authorizes, Enter/Space never do | pass | FINAL_SECURITY_AUDIT §6 |

## Automated versus human verification

Every result above is automated: tests, scripts and VMs driven by scripts, including the polkit
dialogs, whose password was typed by the VM driver into the desktop's own agent. **No person
tested TuxMaid in Phase 4.** The destructive GUI workflows (discovery, selection, review,
cancellation, no change after cancellation, authorization, execution, postconditions, history,
recovery) are covered by headless tests of the real application frame on disposable data, not by a
person on a desktop. That is what [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) is
for, and it is the remaining condition for BETA READY.

## Feature freeze

No feature was added in Phase 4. The deferred list is in [ROADMAP](../ROADMAP.md) and
[KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md).
