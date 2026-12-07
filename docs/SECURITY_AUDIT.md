# Security audit — Phase 2 hardening (2026-12-06)

> **Superseded for the beta candidate by [FINAL_SECURITY_AUDIT](FINAL_SECURITY_AUDIT.md)**
> (Phase 4: root helper, filesystem races, test infrastructure, public repository). Status of the
> open items below at the Phase 4 candidate: **F5 fixed** (a temporary item is old only when the
> newest of mtime and ctime of every entry in it is old, and processes whose open files cannot be
> read are named in the review); **F2b fixed** (the whole tree is checked read-only before the
> first removal, `fs_ops::precheck_tree`); **A6 fixed** (a change whose daemon reload fails is
> reported as done with the reload failure, verified in the VM's `no-reload` phase); **F4 mostly
> fixed** (hard links count only when every name is inside the target, sizes are allocated
> blocks, the free-space probe counts each filesystem once; reflinks, Btrfs shared extents and
> snapshots still cannot be seen); **F7b partly fixed** (a target that vanished is reported as
> skipped with 0 bytes; a deletion whose `.trashinfo` cannot be removed is still counted as
> failed, with a message that says the item was deleted); the compositor list of A7 now covers
> sway, Hyprland, niri, labwc, cosmic-comp and xfwm4, and its exec window remains. Remaining
> residuals are in [KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md).

Scope: every destructive or privileged path in TuxMaid 0.1.0-dev: Trash moves and restores,
permanent deletion, the review/authorization lifecycle, process signals, systemd service changes,
autostart changes, the command runner, and dependencies.

Method: two independent read-only reviews (filesystem destructive paths; authorization,
privileged and GUI paths), each told to report only what it could tie to code. Every finding was
then **reproduced before it was fixed**: a test written first and shown to fail on the unfixed code,
or, for live-system claims, a read-only `systemctl show` / `busctl` check. A finding that was not
reproduced is marked so. Nothing here was tested on the developer's real files, real Trash or a
real system service.

Severity is "what can happen to a user who reviewed X": **Medium** = something not reviewed is
changed or destroyed; **Low** = misleading result, narrow race, or defence in depth.

## Findings and status

| ID | Severity | Finding | Status | Evidence |
|---|---|---|---|---|
| F1 | Medium | A review bound paths, not objects. Emptying the Trash permanently deleted a never-reviewed file that took a reviewed name; a cache folder recreated after review was removed. | **Fixed** (187e43d) | `review_hardening_tests::emptying_the_trash_never_deletes_another_item_that_took_a_reviewed_name`, `a_cache_recreated_after_its_review_is_not_removed` (both failed before) |
| F6 | Medium (reproduced worse than reported) | Restore accepted a Trash item TuxMaid never moved and any free destination under `$HOME`: a file-manager-trashed file could be restored into `~/.config/autostart/`. | **Fixed** (187e43d) | `restore_needs_the_record_of_the_move_and_its_original_location` (failed before) |
| A1 | Medium | A service alias was classified by its own name: stopping `pipewire-session-manager.service` stopped the essential `wireplumber.service` with no opt-in. | **Fixed** (4f9d485) | read-only `systemctl --user show` (Id=wireplumber.service); `service_policy_tests::an_alias_is_judged_as_the_unit_it_resolves_to` against a captured `GetAll` reply |
| A2 | Medium | Units with `SuccessAction=exit-force/reboot-force/poweroff-force` (`systemd-exit`, `-reboot`, `-poweroff`) were "Normal": Start ended the session or rebooted. | **Fixed** (4f9d485) | `a_unit_that_ends_the_session_or_reboots_is_never_touched`, `unreadable_terminating_actions_fail_closed`, `recovery_units_are_never_started`; container: refused before polkit is asked |
| F2 | Medium-Low | The deletion walk compared `st_dev` only; a bind mount of the same filesystem inside a cleanup target was entered and its contents deleted. Needs a root-made bind mount. | **Fixed** (7fbc057) — mount id (`statx STATX_MNT_ID`) on every anchored identity; kernels < 5.8 fail closed | `filesystem_tests::a_recursive_cleanup_never_enters_a_bind_mount_of_the_same_filesystem` on real ext4 and Btrfs (failed before) |
| F3 | Low-Medium | A sticky `$topdir/.Trash` owned by another user was used, and pinned `files/`/`info/` descriptors were never checked, so a hostile owner could swap directories. | **Fixed** (7fbc057) — shared `.Trash` must be root-owned; every pinned Trash descriptor must be the checked directory, owned by the user, not writable by others | `a_shared_trash_owned_by_another_user_is_never_used` with a real second uid (failed before). The rename-exchange race itself was **not reproduced**; the fix closes it by construction |
| A3 | Low-Medium | User-scope essential list was out of date (GNOME 40+ `org.gnome.Shell@`, uwsm `wayland-wm@`, Plasma 6, polkit agents, KWallet, AT-SPI, portals). | **Fixed** (4f9d485) | `current_desktop_session_units_are_essential` |
| A4 | Low | A review that finished staging late replaced the open review or opened over a running one. | **Fixed** (d921acf) | GUI unit test `a_late_review_never_replaces_an_open_or_running_one` (failed without the guard) |
| A5 | Low | The startup review did not show the `Exec=` command. | **Fixed** (f205313) | `a_startup_review_shows_the_command_it_runs_at_login` |
| A8 | Low | `/usr/local/{bin,sbin}` searched for system tools (often user-owned); a dead, unhardened `system::run_command` existed. | **Fixed** (d921acf, f205313) | code removed; search list is `/usr/bin:/bin:/usr/sbin:/sbin` |
| F8 | Low | `user-dirs.dirs` values like `"/home/u"`, `"$HOME/."` or `"/"` made the home (or `/`) the Downloads folder. | **Fixed** (d921acf) | `a_user_dir_that_is_the_home_or_one_of_its_ancestors_is_disabled` |
| F7a | Low | A completed action whose audit record failed to write was reported as plain success and was missing from History. | **Fixed** (f205313) — reported as "done, but its History record could not be written" | code review; no fault-injection test |
| — | Low | Atomic replacement wrote a fixed 0644, widening a 0600 file. | **Fixed** (7fa10e5) | `a_replacement_keeps_the_permissions_of_the_file_it_replaces` (failed before) |
| — | Medium (found during P0) | Two movers creating the Trash for the first time at once: one failed with `EEXIST`. | **Fixed** (0306e6e) | barrier-started concurrency test: 19/20 failures before, 0/30 after |
| — | Medium (found during P0) | Audit log: a record could be split across writes, and one damaged or non-UTF-8 line hid every later record from History. | **Fixed** (2ae1b32) | `an_interrupted_audit_write_loses_neither_later_records_nor_restores` (failed before) |
| — | Advisory | `quick-xml` 0.30 (RUSTSEC-2026-0194/0195) via eframe 0.31 → AccessKit AT-SPI. | **Fixed** (9ff7bd2) — eframe 0.38 resolves quick-xml 0.41.0 (patched ≥ 0.41.0); `deny.toml` ignores nothing | `cargo tree -i quick-xml`; CI `cargo deny check` |

### Open (accepted for now, with reason)

| ID | Severity | Finding | Why still open |
|---|---|---|---|
| F2b | Low | A nested mount or foreign-owned entry deep in a tree is refused only when the walk reaches it, after earlier siblings were already removed (the root and every descended directory are checked; a whole-tree pre-check is not done). | Fails closed for the foreign part; the partially cleaned item is reported failed. A pre-walk would double the I/O of every cleanup. |
| F4 | Low | "Freed" bytes over-count hard-linked, sparse and reflinked/snapshotted (Btrfs) data; the free-space probe can count one filesystem two or three times. | Reporting only; no wrong file is touched. Tracked for the size-accounting work (logical vs reclaimable vs released). |
| F5 | Low | `/tmp` age uses mtime only (an extracted archive keeps old mtimes) and the in-use check skips unreadable `/proc/<pid>/fd`. | Items are the user's own temp files and are reviewed by name; fix planned (newest of mtime/ctime over the tree). |
| F7b | Low | Some failures are reported after the action happened (e.g. the file is deleted but its `.trashinfo` removal fails); a vanished target is logged as success with 0 freed. | Never hides a destructive change; wording/accounting only. |
| A6 | Low | Enable/Disable is two systemd calls (`EnableUnitFiles` then `Reload`); a failed reload is reported as a failed operation although the symlinks changed. | Polkit cancel of the first call fails safely (verified in the container). |
| A7 | Low | Process protection is by name and desktop-specific (no sway, Hyprland, niri, labwc, cosmic-comp, xfwm4, …); `exec()` between the executable check and `pidfd_open` is not detected. | SIGTERM only, after review; the exec window is microseconds. Planned: protect the session leader tree from logind. |
| A8b | Low | `xdg-open` runs with an empty environment and probably cannot open anything (functional, not a safety issue). | Not reproduced. |
| — | Info | The review token's lifetime uses wall-clock time while the modal countdown is monotonic; after suspend the modal can say "active" and execution then fails as expired. | Fails closed. |
| — | Info | No single-instance lock. Two instances have separate token secrets (a token of one is rejected by the other); their operations are not serialised, but each re-validates its own targets. | Concurrency of the Trash layer itself is tested. |
| — | Info | A wholly refused single action (e.g. a polkit denial) is audited as an operation summary with status `completed_with_errors`. | Wording; the error text is in the record. |
| — | Info | Orphaned `.trashinfo` reservations from a killed mover are never cleaned up. | They only use up a name; verified harmless by the SIGKILL test. |

## Verified safety properties (with the test that proves each)

- **Review binds objects.** Execution acts only on a target whose identity (`dev:ino`, inode
  generation, birth time, measured through the pinned parent) equals the reviewed one.
- **Crash safety.** A mover killed with SIGKILL at any point never loses or duplicates an item;
  orphaned reservations only consume a name; History stays readable
  (`a_mover_killed_at_any_point_never_loses_or_duplicates_an_item`, progress-driven kills).
- **Filesystem boundaries.** Cross-filesystem items go to their own per-mount Trash; mount points,
  bind mounts and nested Btrfs subvolumes are refused; ENOSPC fails closed for Trash moves and
  config writes (real ext4 and Btrfs images, `scripts/test-filesystems.sh`).
- **Concurrency.** Four movers of the same name never overwrite each other; concurrent first
  creation of the Trash works.
- **Corrupt metadata, permission denied.** A corrupt `.trashinfo` neither blocks nor misdirects a
  restore; `EACCES` leaves the item in place.
- **Privileged services.** System-scope Start/Stop/Enable/Disable go through systemd's D-Bus API
  and polkit: with no agent and with a deny rule nothing changes and the refusal is audited; with an
  allow rule each change is applied, verified and audited. Protected, aliased-protected,
  terminating and recovery units are refused before polkit is asked
  (`scripts/test-system-services.sh`, disposable container).

## Not verified (blocks a BETA READY verdict where relevant)

- Polkit with a **real interactive agent** (user cancels / enters a wrong password) in a graphical
  session, and on a **virtual machine** rather than a container.
- Any destructive workflow on GNOME, X11, Fedora, Ubuntu, Debian or openSUSE desktops.
- Package-manager mutations (not implemented).
- Screen-reader behaviour of the AccessKit tree (the feature is compiled in; not exercised).
