# Test report

> **Current candidate: 0.1.0-beta.2, the commit named in `build/packages/BUILD-INFO` (after `d24853b`).** Its results, packages and checksums are in
> [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md); this page stays as the record of the
> commit it names. `v0.1.0-beta.1` was tagged on 937c0ac but never released; no beta.2 tag exists.

Every result below comes from an actual run, on the reference system in
[PERFORMANCE](PERFORMANCE.md) unless another environment is named. Skipped is reported as skipped.
Tests that need a real resource (a user session, real mounts, a systemd container, the host's
package database) are `#[ignore]`d with a reason, and they **assert** the resource when run.

## Final release preparation — candidate 937c0ac (2026-12-08, 0.1.0-beta.1)

Packaging metadata only; the application source and dependencies are 3c067e1's.

| Check | Result on 937c0ac |
|---|---|
| fmt, clippy (`--locked`, `-D warnings`), release build | pass |
| `cargo test --workspace --locked` | **542 passed, 0 failed, 37 ignored** (adds `every_package_format_names_one_maintainer`) |
| CI 48006831533 | both quality gates and `cargo deny check` green |
| Package builds with makepkg `check()` and RPM `%check` | pass |
| `scripts/test-packages.sh` | 8/8 |
| Acceptance VM self-checks, Ubuntu GNOME and Arch + KDE | pass, `BUILD commit=937c0ac…` with the SHA256SUMS checksums |

Not re-run on 937c0ac, because nothing they exercise changed: everything else in the 3c067e1
section below. Details: [FINAL_RELEASE_PREP](FINAL_RELEASE_PREP.md).

## Pre-beta polish — candidate 3c067e1 (2026-12-08, 0.1.0-beta.1)

Everything below ran on 3c067e1 (packages built from it, `BUILD commit=3c067e1…` recorded in every
VM), in one pass with no step repeated. Nothing from an earlier commit is counted here.

### Gates

| Command | Result |
|---|---|
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo build --release --workspace --locked` | pass |
| `cargo test --workspace --locked` | **541 passed, 0 failed, 37 ignored** |
| `scripts/test-isolated.sh` (bubblewrap) | **541 passed, 0 failed, 37 ignored** |
| `cargo deny check` | pass (CI run 47963678523; not installed locally) |
| GitHub Actions on 3c067e1 | ubuntu-24.04 gate, ubuntu-22.04 gate, dependency and licence audit: all green |

New tests in the polish:

- `layout` unit tests: window fitting, maximising small screens, the sidebar rule.
- The review dialog at the minimum window in Turkish, plain and with the opt-in. The second fails
  with the previous dialog sizing.
- `page_actions_stay_inside_a_narrow_window`: header actions inside a 640×314 window. Fails with
  the previous page width and padding.
- `no_module_paints_beyond_a_narrow_window`: all 19 modules at 640×600 in Turkish with data, and
  the process table's Action column on screen. Fails on ab381c5.
- `ProcessColumns` column-width test.
- Five review-preparation tests: opens when ready; a cancelled preparation never opens; a second
  click starts nothing; a result for a rescanned list is dropped; a rescan cancels it.
- `a_slow_preparation_shows_its_dialog_and_cancel_and_escape_stop_it`: the dialog is drawn after
  its delay.
- `a_cancelled_review_preparation_yields_no_review` (core): no review and no token from a
  cancelled tree recording; the path without cancellation removes as before.
- The result banner test: "0 kept" only when entries were kept. Fails with the previous
  condition.
- The ignored measurement `review_preparation_time_for_large_folders`.

### The 37 ignored tests

| Tests | Run on 3c067e1 | Result |
|---|---|---|
| 11 × `filesystem_tests` | `scripts/test-filesystems.sh`, disposable Arch VM | **ext4 9/9** (two Btrfs-subvolume tests skipped by design), **Btrfs 11/11**; whole suite with fixtures on each passed |
| 2 × `system_service_tests`, 7 × `privileged_helper_tests`, 2 × `services_tests`, 1 × `systemd_user_unit_tests` | Arch VM (`test-system-services.sh`, every phase) and the desktop VMs | pass |
| 1 × `race_regression_tests` | host, isolated home, 9 000 and 30 000 iterations | pass (2.1 s, 7.5 s), decoy never lost |
| 4 × `package_inventory_tests`, repositories, managed storage, memory `cpu_history…` | host, read-only | pass |
| 4 × `performance_tests`, 1 × `performance_gui_tests` | host, idle | pass; figures in [PERFORMANCE](PERFORMANCE.md) |
| 1 × `smart_selftest_tests` | **not run**: a real drive, owner approval each time | not run |

36 of 37 ignored tests ran on 3c067e1; the SMART self-test did not.

### Distributions, packages, VMs

| Check | Result on 3c067e1 |
|---|---|
| Containers: Ubuntu 24.04, 22.04, Debian 12, Fedora, openSUSE Tumbleweed, Arch, openSUSE Leap 15.6 | 541 passed, 0 failed, 37 ignored in each |
| `scripts/test-packages.sh` | 8/8 lifecycles (deb, rpm, Arch, AppImage on Ubuntu and Fedora, archive) |
| Snapshot VM, system-services VM | pass |
| Desktop VMs (`scripts/test-vm-desktop.sh`) | Ubuntu GNOME Wayland 16 ok + 4 not applicable, Ubuntu X11 18 + 2, Fedora GNOME Wayland 17 + 4, Arch + Plasma Wayland 21 + 3 (each with one informational backend line), 0 failed |
| Zypper VM (openSUSE Tumbleweed) | pass |
| Acceptance VM self-checks (Ubuntu, KDE; 1280×800) | pass: build recorded, fixtures as recorded, nothing else touched |
| Layout VMs | 78 configurations, see [SMALL_SCREEN_VERIFICATION](SMALL_SCREEN_VERIFICATION.md) |

The "window-backend" line reads `wayland` in the X11 session as well, as it did on ae36fce. The
check looks for `libwayland-client` among the loaded libraries, and winit loads it in both
sessions. The X11 layout run shows the window is an X11 window: it has a position, which Wayland
never reports, and `xwininfo` finds it.

### The intermediate candidate ab381c5

ab381c5 went through the same matrix first, and everything passed there. Reviewing its evidence
afterwards found the process table's Stop buttons off the window at 540 points. That defect was
not visible in a VM screenshot; it was found by capturing the populated view. 3c067e1 fixes it,
and the matrix above was run again in full on it.

The harness problems met on ab381c5 are fixed, or they did not recur:

- `scripts/test-vm-desktop.sh` was edited while three runs used it.
- Two runs built the service-test binary under one temporary name; the name now carries the
  process id.
- Leap's repositories timed out once.

## Phase 5 — final candidate ae36fce (2026-12-07, 0.1.0-beta.1)

### Gates

| Command | Result |
|---|---|
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --release --workspace` | pass |
| `cargo test --workspace` | **524 passed, 0 failed, 36 ignored** |
| `scripts/test-isolated.sh` (bubblewrap: host read-only, `/home` empty, private `/run`, IPC, network, UTS) | **524 passed, 0 failed, 36 ignored** |
| `cargo deny check` | pass (CI run 47809226848; not installed locally) |
| GitHub Actions on ae36fce | ubuntu-24.04 gate, ubuntu-22.04 gate, dependency and licence audit: all green |

New in Phase 5: `reviewed_tree_tests` (13: S6 after-review and during-execution additions,
replacement races, hard and symbolic links, nested folders, kill -9 mid-walk, Trash folders,
F7b, Developer Storage partial), three unit tests of entries vanishing mid-walk (a test-only seam), `reviewed_trees_per_filesystem` (ignored; VM), the Turkish
minimum-window partial workflow test, `acceptance_fixture_tests`, `localize` tests, the Zypper
signature parse test with Zypper's own output, the helper backup-name test.

S6 reproduction first: on dae5a77 five of the new tests failed (the added or replaced file was
deleted in 5 of 5 scenarios); all pass on ae36fce.

### All 36 ignored tests

| Tests | Run on ae36fce | Result |
|---|---|---|
| 11 × `filesystem_tests` | `scripts/test-filesystems.sh`, disposable Arch VM, ext4 and Btrfs | **ext4 9/9** (two Btrfs-subvolume tests skipped by design), **Btrfs 11/11**; whole suite with fixtures on each also passed |
| 2 × `system_service_tests` | Arch VM (no-agent, deny, allow, no-reload) and every desktop VM with its agent | pass |
| 7 × `privileged_helper_tests` | Arch VM, every phase | pass |
| 2 × `services_tests`, 1 × `systemd_user_unit_tests` | Arch VM user manager | pass |
| 1 × `race_regression_tests` | host, isolated home only, 9 000 and 30 000 iterations | pass, decoy never lost |
| 4 × `package_inventory_tests`, 1 × repositories, 1 × managed storage | host, read-only | pass |
| 1 × memory `cpu_history_fills_for_a_busy_process` | host | pass |
| 3 × `performance_tests`, 1 × `performance_gui_tests` | host, idle | see PERFORMANCE |
| 1 × `smart_selftest_tests` | **not run**: real drive, owner approval each time | not run |

35 of 36 ignored tests ran on the final candidate; the SMART self-test did not.

### VM, container and package suites on ae36fce

| Suite | Result |
|---|---|
| `scripts/test-snapshots.sh` | 0 failures |
| `scripts/test-system-services.sh` | every phase passed |
| `scripts/test-packages.sh` | 8/8 |
| `scripts/test-vm-desktop.sh` | Ubuntu 24.04 GNOME Wayland and X11, Fedora 45 GNOME Wayland, Arch + KDE Plasma 6.8.4 Wayland: every scenario passes |
| `scripts/test-vm-zypper.sh` | every scenario passes |
| `scripts/acceptance-vm.sh selfcheck` | Ubuntu GNOME and Arch + Plasma: test data created, TuxMaid starts, read-only check matches |
| `scripts/test-distros.sh` | see COMPATIBILITY |

### Human testing

**No manual test by a person was performed in Phase 5.**

## Phase 4 — final candidate 358300b (2026-12-07)

### Gates

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | **499 passed, 0 failed, 35 ignored** |
| `cargo build --release --workspace` | pass |
| `scripts/test-isolated.sh` (bubblewrap: host read-only, `/home` empty, private `/run`, IPC, network, UTS) | **499 passed, 0 failed, 35 ignored** |
| `cargo deny check` | pass (CI run 47736225043) |
| GitHub Actions on 358300b | ubuntu-24.04 gate, ubuntu-22.04 gate, dependency and licence audit: all green |
| Distribution containers (7) | 499 / 0 / 35 on each ([COMPATIBILITY](COMPATIBILITY.md)) |

### All 35 ignored tests

| Tests | Why ignored | Run on 358300b | Result |
|---|---|---|---|
| 10 × `filesystem_tests` | real mounts, a second user, Btrfs subvolumes | `scripts/test-filesystems.sh`, disposable Arch VM, fixtures on ext4 and again on Btrfs, with XFS, vfat, tmpfs and ramfs probes | **8/8 on ext4** (the two Btrfs-subvolume tests are skipped there by design) and **10/10 on Btrfs**, counted from the `test result` line of each filesystem's real-filesystem pass; the whole suite also passed with its fixtures on each |
| 2 × `system_service_tests` | change a system service | both in `scripts/test-system-services.sh` (Arch VM), phases no-agent, deny, allow, no-reload; one of them (`a_system_service_change_follows_the_polkit_decision`) also in the desktop VMs with GNOME's agent (cancel, then authorize) | pass in every phase |
| 7 × `privileged_helper_tests` | run the installed helper through pkexec | Arch VM, phases no-agent, deny, allow, hosts-allow, cache-allow, journal-allow, snapshots-allow, remove-allow, helper-user-owned | pass in every phase |
| 2 × `services_tests`, 1 × `systemd_user_unit_tests` | a systemd user manager | the Arch VM's user manager (`loginctl enable-linger` for the test user); never on this desktop's own user manager | pass |
| 1 × `race_regression_tests` | timing stress test | host, isolated home only (touches nothing else), `TUXMAID_RACE_ITERATIONS=9000` and again 30 000 | pass: 4 × 9 000 and 4 × 30 000 swapped runs, decoy never lost; run time grows linearly (1.7 s → 6.5 s), confirming the iterations ran |
| 4 × `package_inventory_tests` | the host's package database | host (pacman, read-only) and every distribution container | pass |
| 1 × repos `the_hosts_repositories_are_listed`, 1 × managed_storage `the_host_engine_and_journal…` | read the host's configuration, Docker engine and journal | host, read-only | pass |
| 1 × memory `cpu_history_fills_for_a_busy_process` | samples for 11 s | host | pass |
| 3 × `performance_tests`, 1 × `performance_gui_tests` | timings depend on the machine | numbers: host, idle, the tree committed unchanged as 358300b; pass/fail re-run on the final code (application code identical to 358300b) | pass; numbers in [PERFORMANCE](PERFORMANCE.md) |
| 1 × `smart_selftest_tests` | starts a real self-test on a real drive | **not run in Phase 4**: it touches real hardware and needs the owner's approval each time. Last run on 2026-12-06 (earlier commit) with KDE's agent: pass both ways | not run |

34 of 35 ignored tests ran on the final candidate; the SMART self-test did not.

### VM and package suites on 358300b

| Suite | Result |
|---|---|
| `scripts/test-snapshots.sh` (Arch VM, Snapper on Btrfs) | 0 failures: creation; refusals of snapshot 0, important, a changed snapshot, the boot default, mounted, nested; deletions |
| `scripts/test-packages.sh` | 8/8 ([PACKAGING_VERIFICATION](PACKAGING_VERIFICATION.md)) |
| `scripts/test-vm-desktop.sh` | Ubuntu 24.04 GNOME Wayland, Ubuntu 24.04 X11, Fedora 45 GNOME Wayland: every scenario passes, including DNF repository enable/disable and refusal of an unsigned repository on Fedora, package removal through dpkg and rpm with refusal of a needed package, and APT cache cleaning with refusal of a stale review ([SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md)) |

### Human testing

**No manual test by a person was performed in Phase 4.** GUI workflows are verified by automated
headless tests of the real application and by scripted checks in the desktop VMs. The owner's
checklist is [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md).

## Quality gate — 2026-12-06 (Phase 2, latest commit)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass, no warnings |
| `cargo test --workspace` | **437 passed, 0 failed, 12 ignored** (the ignored tests are listed below) |
| `cargo build --release --workspace` | pass |
| `cargo deny check` | **pass with no advisory ignored** (CI run 47651112988 on the eframe 0.38 commit). Not run locally: the tool is not installed here |
| GitHub Actions | ubuntu-24.04 and ubuntu-22.04 quality gate and the dependency/license audit: green on the head of every Phase 2 push except 8e04b31. That one failed clippy (an unused test helper); the fix 41f2e34 was pushed right after it. CI runs on push heads, not on every intermediate commit |
| `scripts/test-isolated.sh` (bubblewrap: host read-only, `/home` empty tmpfs, no session bus) | **437 passed, 0 failed, 12 ignored** |

### Ignored tests and where they run

| Tests | Needs | Run where | Result |
|---|---|---|---|
| 6 × `filesystem_tests` | real ext4/Btrfs mounts, a second user, a bind mount | `scripts/test-filesystems.sh` (container, loop images) | **ext4 5/5, Btrfs 6/6 passed** (the subvolume case is Btrfs-only) |
| 2 × `system_service_tests` | systemd as PID 1 + polkit | `scripts/test-system-services.sh` | **passed in all three polkit phases** (no agent, deny rule, allow rule) |
| 3 × user-manager tests (`services_tests`, `systemd_user_unit_tests`) | a systemd user session | host with `--ignored` | **passed** (only the transient unit each test creates is touched) |
| 1 × `package_inventory_tests` | the host's package database | host with `--ignored`, and in every distribution container | **passed**: pacman on the host; dpkg and rpm in the containers (see COMPATIBILITY) |

## Packages (`scripts/build-packages.sh`, commit 44526e4)

| Format | Built in | Tests during build | Linter result |
|---|---|---|---|
| Arch `.pkg.tar.zst` | `archlinux:latest`, makepkg | `check()` ran the whole suite: pass | namcap: no errors. Warnings only that the run-time-loaded libraries "may not be needed" (namcap cannot see `dlopen`) |
| Debian `.deb` | `ubuntu:22.04` (glibc 2.35), dpkg-deb | — (the suite runs in the distribution matrix) | lintian: no errors. Warnings: no manual page; initial-upload-closes-no-bugs (Debian-archive only); uses-dpkg-database-directly (package-manager detection checks that `/var/lib/dpkg/status` exists) |
| Fedora `.rpm` | `fedora:latest`, rpmbuild | `%check` ran the whole suite: pass | rpmlint: two "spelling errors" for the words *systemd* and *autostart* (false positives); warnings: no manual page; Source0 is a local tarball because no release exists |

The first build of each format found real issues, and all are fixed:
- the RPM required libraries by package name instead of soname;
- the RPM had overlong description lines;
- the `.deb` lacked `changelog.Debian.gz`;
- the Arch build produced a `-debug` package with a dangling build-id link.

No package was installed on any machine or published. AppImage and Flatpak are not built.

## SMART self-test on real hardware

| Run | Result |
|---|---|
| Run 1: reviewed short self-test on a Samsung 980 PRO through `smart_selftest_tests`, user-approved, 2026-12-06 17:51 | The KDE polkit agent showed the authentication dialog. It was not answered within busctl's 120 s, so it was cancelled, the operation failed, and the drive's self-test state stayed `success` / no percentage. **Nothing started** (fail-closed path verified with a real agent). |
| Run 2: the same, with the dialog approved, 18:21 | **Pass.** The agent logged "Dialog accepted … Completed: true" 3 s after the request. The operation was authorized, executed and audited, and the drive ran its short self-test for about two minutes. The test polled until the drive stopped reporting `inprogress`, and the drive's result was `success`. UDisks2's `SmartUpdated` timestamp is from the end of the run. Total 133 s. |

## P0 failure scenarios

| Scenario | Test | Environment | Result |
|---|---|---|---|
| Full GUI workflow: scan → review → cancel → rescan → authorize | `gui_workflow_tests::smart_clean_scan_review_cancel_then_execute_…` | headless frames of the real app, isolated home, bubblewrap | pass |
| Full GUI workflow: Downloads → Trash (opt-in) → History → Restore | `gui_workflow_tests::downloads_trash_and_history_restore_round_trip_…` | same | pass, bytes identical |
| Crash at any point (SIGKILL), incl. between `.trashinfo` creation and the move | `a_mover_killed_at_any_point_never_loses_or_duplicates_an_item` | real process kills, 24 rounds per run | pass. 23/23 interrupted rounds died mid-work. 7–9 moves per run were killed between the rename and the audit write. The reservation→rename window is microseconds wide, so it is covered by a seeded orphan rather than a timed kill |
| Interrupted audit write | `an_interrupted_audit_write_loses_neither_later_records_nor_restores` | isolated home | pass. It failed before the fix |
| Permission denied | `permission_denied_fails_the_item_and_leaves_it_in_place` | isolated home | pass |
| Full disk | `a_full_filesystem_fails_closed_for_trash_moves_and_config_writes` | 16 MiB ext4 image | pass |
| Files changed after review | `emptying_the_trash_never_deletes_another_item_that_took_a_reviewed_name`, `a_cache_recreated_after_its_review_is_not_removed` | isolated home | pass. Both failed before the fix |
| Stale tokens / late review | `review_tests` (generation, expiry, reuse, changed plan), `a_late_review_never_replaces_an_open_or_running_one` | unit | pass |
| Restore collisions / foreign items | `restore_refuses_a_different_item_that_took_the_same_trash_name`, `restore_needs_the_record_of_the_move_and_its_original_location` | isolated home | pass. The second failed before the fix |
| Cross-filesystem | `an_item_on_a_second_filesystem_goes_to_its_own_trash_and_restores` | ext4 + Btrfs images | pass |
| Mount point / bind mount / subvolume inside a target | `a_recursive_cleanup_never_enters_a_mounted_filesystem`, `…_bind_mount_of_the_same_filesystem`, `an_item_in_a_nested_btrfs_subvolume_is_refused_…` | images | pass. The bind-mount test failed before the fix |
| Shared `.Trash` owned by another user | `a_shared_trash_owned_by_another_user_is_never_used` | image + second uid | pass. It failed before the fix |
| Corrupt Trash metadata | `corrupt_trash_metadata_neither_blocks_nor_misdirects_a_restore` | isolated home | pass |
| Concurrent instances | `concurrent_movers_of_the_same_name_never_overwrite_each_other` (4 movers on a barrier) | isolated home | pass 30/30. 19 of 20 runs failed before the creation-race fix |
| Privileged: polkit no agent / deny / allow | `a_system_service_change_follows_the_polkit_decision` | systemd + polkit container | pass in all three phases |
| Privileged: protected units refused before polkit | `protected_and_terminating_units_are_refused_before_polkit_is_asked` | container | pass |
| Privileged: interactive agent, not approved / approved | `smart_selftest_tests` (UDisks2 self-test) | this KDE desktop, real polkit agent | Not approved: the dialog was cancelled at the timeout and nothing started. Approved: the test started and ran to `success`. A deliberate "Cancel" click, a wrong password, and system-service changes with a real agent were not tried |
| PID reuse | `process` tests with real children (changed start time is never signalled) | host | pass |

## Suites by crate

| Crate / binary | What it covers |
|---|---|
| tuxmaid-linux (unit) | procfs/sysfs/os-release/mountinfo/udisks/systemd parsers on captured fixtures (alias + terminating-unit replies, pacman/dpkg/rpm output, Btrfs allocation, NVMe sentinel thresholds); shell-free runner; pidfd signalling; user-dirs normalisation |
| tuxmaid-core (unit + 15 integration binaries) | path safety, Trash, identity binding, review tokens, services policy, startup, package policy, audit log, the P0 scenarios above |
| tuxmaid-gui (unit + 10 integration binaries) | headless rendering of every view in both themes and languages, review modal (Enter never confirms, arming delay, opt-in), layout geometry, i18n source scan, GUI workflows, late-review guard |

## Manual verification on the reference system

| Check | Result |
|---|---|
| Launch on KDE Wayland after the eframe 0.38 upgrade, renderer on the Intel iGPU, no NVIDIA fd or library | pass |
| Light/dark, English/Turkish captures of Dashboard, Services (with detail panel at 960 and 1440 px), Smart Clean, Hardware (full page via zoomed capture), Packages | pass; compared against an eframe 0.31 build. One regression found and fixed (scroll-edge fade) |
| Package inventory against `pacman -Qq`, `pacman -Qdtq`, `du -B1` | equal (1 472 packages, 9 orphans, 14 389 186 560 B cache) |
| A person clicking through destructive workflows on real data | **not performed**. Covered by the headless GUI workflow tests on disposable data |
| X11, GNOME, other distributions as a desktop | **not performed** |
