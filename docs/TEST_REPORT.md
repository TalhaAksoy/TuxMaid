# Test report

Every result below comes from an actual run, on the reference system in
[PERFORMANCE](PERFORMANCE.md) unless another environment is named. Skipped is reported as skipped.
Tests that need a real resource (a user session, real mounts, a systemd container, the host's
package database) are `#[ignore]`d with a reason, and they **assert** the resource when run.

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
