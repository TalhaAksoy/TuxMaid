# Final security audit — Phase 4 (beta candidate)

Scope: the code at the beta candidate (see [BETA_VERIFICATION](BETA_VERIFICATION.md) for the exact
commit), audited by four independent reviewer agents (privileged helper; filesystem safety and
recovery; test infrastructure and packaging; UI, accessibility and code quality) plus automated
repository scanning. Every finding below was **reproduced** before it was fixed, and every fix has
a regression test that fails without it. Earlier audits: [SECURITY_AUDIT](SECURITY_AUDIT.md)
(Phases 1–3).

Severity scale: critical / high / medium / low / info. **No critical or high security finding is
open.** The two high findings of this phase were accessibility defects, not security defects; both
are fixed.

## 1. P0 incident: `losetup -D` in a privileged container

A Phase 3 reviewer agent ran `losetup -D` inside a privileged container that had the host's `/dev`.

**Read-only investigation of this machine, after the fact:**
- the kernel log since boot (12:07) shows the first loop device at 14:53, created by TuxMaid's own
  filesystem test;
- every loop-backed mount since boot was a test image (127 ext4, 20 Btrfs and 19 XFS mount
  events);
- `losetup -a` lists nothing, `/sys/block/loop*` have no backing files, and no loop device is
  referenced in `fstab` or `crypttab`;
- Snap is not installed (Snap mounts its packages from loop devices);
- `findmnt` shows the root, `/home`, `/var/*`, `/boot` and `/boot/efi` mounts intact.

**Conclusion:** no host-owned loop device or mount existed, so none was affected. Only loop
devices that tests had created could have been detached. The host was not repaired, because
nothing needed repairing.

**Prevention:**
- Destructive storage tests and privileged system tests now run only in disposable virtual
  machines (`scripts/vm/run-test-vm.sh`).
- No script uses `--privileged`, the host's `/dev`, `/sys`, cgroup tree or namespaces.
- `host_isolation_tests` tokenizes every script, CI file, `Makefile` and packaging script, and
  fails on any of those constructs. It catches every spelling the infrastructure review used to
  bypass the first version.
- AGENTS.md "Host protection (P0)" binds every contributor, agent and reviewer. All Phase 4
  reviewers worked under it.

## 2. Public repository

- **Secret scanners:** gitleaks (59 commits) and trufflehog (1 271 chunks) were run over the full
  history, in containers, on a read-only clone. Both found nothing, verified or unverified.
- **Host identifiers:** this machine's disk serials, MAC addresses, machine id and hostname
  appear nowhere in the history. Test fixtures use placeholder serials.
- **Author email:** present in commit metadata only. It was kept public by the owner's decision.
- **Removed during the audit:** a committed `__pycache__` bytecode file (now ignored), and a
  personal home path in a test guard (replaced by a stronger VM-marker check). The path remains
  in old history; rewriting history needs the owner's approval and was not done.
- **Licenses:**
  - TuxMaid is MIT and keeps MacMaid's MIT notice (the upstream checkout is MIT, untracked and
    ignored).
  - `cargo deny check`: advisories, bans, licenses and sources all ok, with no exception.
  - `THIRD_PARTY_NOTICES.md` is current (401 crates, 27 license expressions).
- **Artifacts:** no packages, VM images or logs are tracked. Only icons are binary.

## 3. Privileged helper (`tuxmaid-helper`) as a security boundary

The helper is audited on its own terms, not as part of the GUI. It is root, started by `pkexec`,
and reads one JSON request from an unprivileged caller that may be hostile.

**Verified sound** (in the VM, against real polkit, Snapper and pkexec, and in containers):
- Polkit binding:
  - one action per verb with the exact `exec.path` and `exec.argv1`;
  - `argv1` must equal the request's verb;
  - an authorization for one verb never runs another;
  - everything is `auth_admin` except `snapshots-list` (`auth_admin_keep`, read-only);
  - `snapshot-create` still asks right after a kept listing (desktop VM).
- Caller checks: `PKEXEC_UID` must be set and not 0; exactly one argument.
- Request shape:
  - a 4 MiB cap, and 5 000-level nesting is refused;
  - empty, duplicate-field and unknown-field requests are refused (every request shape, after
    the Phase 4 fix).
- Command execution: only absolute programs from system directories, with an empty environment,
  `LC_ALL=C`, no shell and no stdin.
- Package removal:
  - names starting with `-` and option-like names are refused;
  - it never cascades on pacman, dpkg or rpm (verified on 7 distributions);
  - essential packages are refused;
  - the native simulation must equal the reviewed set, and versions are rechecked.
- Cache clean:
  - the listing hash must match the review;
  - a second configured cache directory is refused;
  - pacman's lock is respected.
- Repositories:
  - no globs, options, positions or URIs;
  - Zypper name/alias ambiguity is refused;
  - an unsigned repository is never enabled, judged by the effective DNF/libzypp value;
  - keys are never imported;
  - a backup is taken first, and exactly one repository may change.
- Snapshots: Snapper only, with the config checked before use. Refused: #0, the running system,
  the default/boot snapshot, important snapshots, a changed (non-reviewed) snapshot, mounted
  snapshots and snapshots holding nested subvolumes.
- Hosts:
  - hash recheck; no-follow, descriptor-pinned atomic replace that keeps mode and owner;
  - the protected localhost entries stay;
  - non-loopback localhost lines and unparseable new lines are refused.
- Replay: every mutating verb needs a fresh password and carries a state precondition (hash,
  version, enabled state, snapshot date and description).
- Trust (Phase 4): the GUI offers and starts system changes only when the helper is root-owned
  and not group/other-writable in root-owned directories, with its policy and `pkexec` present.
  A user-owned helper is refused before polkit is asked (VM test). The AppImage carries no helper
  and never resolves one from its own directory.

**Findings this phase, all fixed:**

| # | Severity | Finding | Fix and regression test |
|---|---|---|---|
| H1 | medium/low | Hosts: a line with one invalid name (`10.6.6.6 localhost x_y`) was parsed as "invalid" and skipped the localhost rule, while glibc still used it (Debian resolved localhost to it) | New unparseable lines refused; `hosts` tests for `x_y`, `LOCALHOST.`, `fe80::1%eth0` |
| H2 | low | Backups were always 0644, even of a private `/etc/hosts` or repository file | Backups keep the source mode, at most 0644; helper test with a 0600 source |
| H3 | low | `apt-get clean` also removes `partial/` and the package-list caches, which the review did not show | The review says so explicitly; the APT preview lists every file `apt-get clean` removes in the archive directory |
| H4 | info | `snapshots-list` and package removal targets accepted unknown fields | Struct variant plus `deny_unknown_fields`; request tests |
| H5 | info | pkexec status 127 described as "not available" even when a rule denied it | Wording covers policy denial, no agent and no helper |

Phase 3 helper findings (Zypper alias ambiguity, DNF effective `gpgcheck`, pacman multiple
`CacheDir`, localhost shadowing, the Snapper config pre-check, unknown fields): retested and
holding.

## 4. Filesystem safety and recovery

**Verified sound** (9 000-iteration races per cell on tmpfs, ext4, XFS and Btrfs; disk full;
`kill -9` with two concurrent instances; mount replacement; identity per filesystem):
- Removing a reviewed directory, Trash moves of files and directories, and the mid-clean root
  exchange: 0 wrong objects touched. A mismatched object is always put back.
- A mounted, bind-mounted or unmounted-after-review root is refused, with its contents intact.
- Disk full (ENOSPC) during a Trash move: the item stays in place and no reservation is left.
- `kill -9` with two concurrent instances: no item lost (ext4 1 021 items, XFS 1 091 items).
- Recreated files never reproduce a strong identity. Weak identity (ramfs) refuses permanent
  deletion.
- No copy-and-delete or plain-rename fallback exists anywhere.

**Findings this phase:**

| # | Severity | Finding | Status |
|---|---|---|---|
| S1 | **medium** | Permanent deletion of a reviewed **file**: an exchange between the identity check and `unlink` deleted the other file and reported success (246–2 598 of 9 000 per filesystem) | **Fixed.** The file is first moved to a private name with `RENAME_NOREPLACE`, the full identity is checked there, then it is unlinked or put back. `race_regression_tests` failed before, and passes 36 000 swapped runs after; on the final candidate 358300b again 36 000 and 120 000 runs, decoy never lost |
| S2 | medium (Phase 3) | RemoveChildren re-resolved the root by path for each child | Fixed in Phase 3 (descriptor-anchored); 0 wrong in Phase 4 races |
| S3 | low/medium | A Trash move whose History write failed was reported as a failure | **Fixed:** done, with a warning; `history_warning_tests` |
| S4 | low | Restore (`rename_exclusive`) measured the Trash source without binding it to the recorded identity, and on a post-move mismatch left the other object at the destination | **Fixed:** the source must be the recorded object; a mismatched object is moved back with `RENAME_NOREPLACE`; `safety_tests::a_restore_moves_only_the_recorded_object` |
| S5 | low | `kill -9` between the `.trashinfo` reservation and the move leaves an orphan info file; nothing removes orphans | Open (cosmetic; the file manager ignores them) |
| S6 | medium (contract) | Entries inside a reviewed tree carried no identity of their own: a file added to the tree after the review, or a reviewed file replaced by another, was removed with it | **Fixed in Phase 5**: every entry is recorded at staging and only recorded objects are removed (see PHASE5_FINAL_REPORT); reproduced first, 5 of 5 scenarios lost data on dae5a77 |
| S7 | design | A crash in the microseconds between the private rename and the unlink (S1) leaves the reviewed file as `.tuxmaid-removing-*` next to its original name | Documented; nothing is lost |

**Device number after reconnecting a disk** (investigated in the VM, not changed):
- ext4 and XFS keep the inode, generation, birth time and filesystem UUID across a remount.
  Btrfs has no UUID ioctl. vfat renumbers inodes.
- A sound recovery is possible only for ext4/XFS. It would match UUID, inode, generation and
  birth time, and refuse when two mounted filesystems share the UUID.
- Restore stays fail-closed on every filesystem for the beta. Identity verification was not
  weakened.

## 5. Test infrastructure and packaging

| # | Severity | Finding | Status |
|---|---|---|---|
| I1 | medium | The first `host_isolation_tests` could be bypassed by spelling variants and `${v#x}` lines | **Fixed:** tokenized check, wider coverage, tests for each bypass |
| I2 | medium | `test-isolated.sh` exposed the session, system and systemd sockets and the host's IPC/network namespaces | **Fixed:** private `/run`, IPC, network, UTS and cgroup. The PID view is kept, with the reason documented |
| I3 | medium | Packages omitted `libxkbcommon-x11`: the GUI panicked on X11 with only the declared dependencies | **Fixed** in deb, rpm and Arch (plus `libwayland-egl`); verified by the install tests |
| I4 | medium | Interrupting VM provisioning left QEMU running; the desktop driver ignored TERM | **Fixed:** QEMU is tracked and killed by PID on exit, INT, TERM and HUP; per-run names |
| I5 | low | `trap … EXIT` does not fire on Ctrl-C under dash; containers were unnamed | **Fixed:** INT, TERM and HUP traps; containers `tuxmaid-*-$$` with `--init`, removed by name |
| I6 | low | Archive uninstall pattern accepted `..`; install followed the umask and could overwrite a package-installed helper | **Fixed** |
| I7 | low | Two project URLs | **Fixed:** `github.com/TalhaAksoy/TuxMaid` |

## 6. Accessibility and UI (reviewed headlessly through the AccessKit tree)

| # | Severity | Finding | Status |
|---|---|---|---|
| U1 | high | Every list and opt-in checkbox, including the review modal's safety opt-in, had no accessible name | **Fixed**; `accessibility_tests` checks every screen in both languages |
| U2 | high | Smart Clean category rows, their select-all boxes and the theme toggle were anonymous, without focus | **Fixed** |
| U3 | medium | Keyboard focus nearly invisible on the Pure buttons and checkboxes | **Fixed:** accent focus ring |
| U4 | medium | Authorize cannot be reached with the keyboard | **Fixed in 0.1.0-beta.2:** the button keeps keyboard focus with a ring and Space authorizes, only as a fresh press after it had the focus armed and enabled (held keys, repeats, modifiers, a disabled button or an expired token never do). Enter never authorizes. A screen reader's Click goes through the same checks (`keyboard_authorization_tests`, `accessibility_tests`) |
| U5 | medium | Page subtitles (with safety wording) cut off at 960 px | **Fixed:** they wrap |
| U6 | medium | Some technical error details and worker failures are shown in English to Turkish users | Partly open: catalogue strings are translated, while dynamic error details from the core, the helper and native tools are shown verbatim (documented) |
| U7 | low | Process tables: unnamed resize handles; protection lock shown by icon only | Handles removed; lock unchanged (the row also shows the protected state in text) |
| U8 | low | Some long lists are not virtualised | Measured in [PERFORMANCE](PERFORMANCE.md); not changed during the freeze |
| B1 | medium | Some rescans did not invalidate their open review scope (latent) | **Fixed**, with a test on the real start path |

## 7. Residual risks accepted for the beta

S5, S7 and U6 above (S6 was fixed in Phase 5). In addition:
- polkit's dialog shows a fixed message, so the reviewed content is visible only in TuxMaid's own
  review;
- if a native package manager exceeds the helper's 900 s limit, it is killed, which could leave
  its lock;
- concurrent `hosts-write` calls are serialized only by the backup-name collision (one succeeds,
  verified 30/30), not by a lock;
- backups in `/var/lib/tuxmaid/backups` are not removed when the package is uninstalled.

## Phase 5 addendum (2026-12-07, candidate ae36fce)

| ID | Severity | Finding | Status |
|---|---|---|---|
| S6 | medium (contract) | Permanent folder removal removed entries added or replaced after the review | **Fixed** (per-entry reviewed tree, private-rename check); reproduced first on dae5a77 |
| P5-1 | medium (availability) | RPM required `polkit` only; on openSUSE `pkexec` is a separate package and no privileged change could run | **Fixed** (`Requires: /usr/bin/pkexec`), found in the openSUSE VM |
| P5-2 | medium (supply-chain safety) | Zypper repositories were judged by `gpgcheck` only; a repository with package signature checks off could be enabled | **Fixed**: refused when the effective or the file's own `gpgcheck`/`pkg_gpgcheck` is off |
| P5-3 | low | Two helpers in the same second chose the same backup name; the second refused its change (fail-closed) | **Fixed** (name claimed by the exclusive write) |
| P5-4 | low | Identical repository requests sent at once can both pass their check; both succeed with the end state both reviewed | Documented (no data or safety impact) |
| P5-5 | medium (dependency) | `serde_json` 1.0.154: RUSTSEC-2026-0649 (RawValue from a Map skipped validation) and RUSTSEC-2026-0650 (stack overflow parsing a Value), published 2026-12-07 | **Fixed**: 1.0.157; `cargo deny` green |
| P5-6 | low (availability) | A folder removal failed whole when another program removed an entry between listing and measuring it | **Fixed**: a vanished entry is no longer part of the tree (regression tests through a test-only seam) |
| F7b | low | Metadata cleanup failure counted as failed deletion | **Fixed** (partial result) |
| U6 | medium (wording) | English messages for Turkish users | Partly fixed (TuxMaid's own result messages explained, original kept) |

Investigated and **not** a TuxMaid finding: on openSUSE Tumbleweed, pkexec started from cloud-init's
SELinux domain could not run the helper (AVC: `cloud_init_t` → `unconfined_t` transition denied);
from a real login session (`unconfined_t`) it runs. Recorded so it is not mistaken for one.


## Pre-beta polish addendum (2026-12-08, candidate 3c067e1)

No security finding was opened or reopened. Changes that touch the safety model, and why the
reviewed-operation contract still holds:

- **Review preparation on a worker.** Smart Clean, Developer Storage and Browser Privacy stage on a
  worker thread. The staging code is the same; it now takes a cancellation token, checked once per
  folder while the tree is recorded. A cancelled recording returns an error before any token is
  issued (`a_cancelled_review_preparation_yields_no_review`), so no partial tree can be
  authorised. A preparation result arriving after Cancel, after another preparation started, or
  while its list is being rescanned is dropped unopened; a rescan of the scope cancels it; only one
  preparation and one review can exist at a time (five GUI tests). The single-use token, the arm
  delay, the Enter barrier and the revalidation at execution are unchanged (Space became a
  deliberate activation in 0.1.0-beta.2; see U4).
- **Review dialog on small screens.** Only its size changed; the warnings, the opt-in, Cancel and
  Authorize stay outside the scrolling list and inside the window down to the 560×290 minimum
  (two workflow tests in Turkish; verified in desktop VMs at 1280×720 to 2560×1440, 100–200 %).
- **Diagnostics.** `TUXMAID_LOG_GEOMETRY=1` prints the window's size and monitor to stderr; it
  reads nothing else and changes nothing.
