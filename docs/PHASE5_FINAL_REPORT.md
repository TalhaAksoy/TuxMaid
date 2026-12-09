# Phase 5 final report — first beta candidate (0.1.0-beta.1)

> **Current candidate: 0.1.0-beta.2, the commit named in `build/packages/BUILD-INFO` (after `d24853b`).** Its results, packages and checksums are in
> [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md); this page stays as the record of the
> commit it names. `v0.1.0-beta.1` was tagged on 937c0ac but never released; no beta.2 tag exists.

Date: 2026-12-07. Every result below is from an actual run; nothing marked as passed was skipped.
**No person has tested this candidate.** No release, tag or upload exists.

> **Superseded candidate.** The final candidate is now **937c0ac** (release preparation,
> 2026-12-08: 3c067e1's application with the maintainer contact@devopen.io in every package, see
> [FINAL_RELEASE_PREP](FINAL_RELEASE_PREP.md)). Its application candidate was **3c067e1** (pre-beta polish):
> small screens and scaling, background review preparation and the "0 kept" banner were fixed and the whole matrix was run again on it. See [PRE_BETA_POLISH_REPORT](PRE_BETA_POLISH_REPORT.md).

## Commits

| | Commit | Content |
|---|---|---|
| Phase 5 baseline | `dae5a77` | Phase 4 final HEAD (code of 358300b) |
| **Final code candidate** | **`ae36fce`** | every crate, packaging file and test of the candidate; CI run 47809226848 green |
| Documentation after it | the commit recording these results | documents only — no change to `crates/`, `packaging/`, `scripts/`, `Cargo.toml` or `Cargo.lock` |

Intermediate Phase 5 commits:

| Commit | Content |
|---|---|
| `fe97445` | S6, U6, version |
| `c898328` | VMs, F7b, docs |
| `4065f29` | Zypper signature check, RPM requires pkexec |
| `c02d85a` | helper backup names |
| `d1ef7ae` | partial results in History and Developer Storage, Zypper fail-closed, test fixes; fully verified, then superseded |
| `2486889`, `829544a` | records and acceptance-VM display/keyboard |
| `9b8cb5d` | serde_json 1.0.157 for two advisories published that day; superseded during its matrix |
| `ae36fce` | an entry vanishing mid-walk no longer fails a removal |

Every result below is from `ae36fce`.

## Confirmed defects and fixes

| # | Defect | How it was found | Fix | Regression test |
|---|---|---|---|---|
| 1 | **S6**: a permanent folder removal also removed files added to the folder after the review, and reviewed files replaced by others | reproduced on dae5a77: 5 of 5 scenarios lost the added or replaced file | per-entry record at staging; removal of recorded objects only, via private rename and check | `reviewed_tree_tests.rs` (13), `reviewed_trees_per_filesystem` (VM) |
| 2 | A Trash folder partly kept (S6) would have lost its `.trashinfo` | review of the S6 change | `.trashinfo` kept unless the folder is gone | `a_trash_folder_that_kept_new_entries_keeps_its_trash_information` (fails without the fix) |
| 3 | F7b: a Trash item deleted but whose `.trashinfo` stayed was counted as failed | Phase 4 limitation | reported as partially completed, with the reason | `a_deleted_trash_item_whose_information_file_stays_is_partial_not_failed` |
| 4 | History showed a partial item as "Skipped"; Developer Storage announced a partial removal as completed | review | "Partially completed" status in History and the summary; Developer Storage carries the partial result | GUI workflow test, `a_developer_cache_that_kept_new_entries_is_reported_as_partial` |
| 5 | The RPM required only `polkit`; on openSUSE `pkexec` is a separate package, so privileged changes could not run | openSUSE VM: `pkexec: command not found` | `Requires: /usr/bin/pkexec` | openSUSE VM install |
| 6 | Zypper: TuxMaid judged signatures by `gpgcheck` only; `pkg_gpgcheck` off was not considered | openSUSE VM listing | refused when the effective or the file's own `gpgcheck`/`pkg_gpgcheck` is off | `effective_package_signature_checks_decide` (lines Zypper printed), openSUSE VM |
| 7 | Two helpers in the same second chose the same backup name; the second refused its change | openSUSE VM, two requests at once | the backup name is claimed by the exclusive write itself | `backups_made_in_the_same_second_never_collide`, openSUSE VM |
| 8 | Acceptance checklist wrong: Smart Clean caches are deleted permanently, not moved to the Trash; an `.AppImage` is not a Smart Downloads installer; the large test file was below the default 500 MiB | review and a discovery test | checklist and test data corrected | `acceptance_fixture_tests.rs` |
| 9 | Documentation claimed more than verified: the dGPU "does not stay awake", "only SIGTERM", per-user install with system changes | review | corrected | — |
| 10 | U6 (partly): TuxMaid's own result messages reached Turkish users in English | Phase 4 limitation | explained in Turkish, original kept as "Teknik ayrıntı" | `localize.rs` tests, Turkish GUI workflow test |
| 11 | `serde_json` 1.0.154 affected by RUSTSEC-2026-0649 and RUSTSEC-2026-0650 (published on 2026-12-07, after the d1ef7ae audit passed); the root helper parses requests from an unprivileged user | `cargo deny` in CI | updated to 1.0.157; the audit is not weakened | `cargo deny check` in CI |
| 12 | A folder removal failed whole when another program removed or renamed an entry between listing and measuring it (pre-existing in the precheck, since Phase 3) | the concurrent-writer test failed once in the Ubuntu 24.04 container under load | a vanished entry or sub-folder is no longer part of the tree; the root vanishing is still an error | three tests through a test-only seam; the precheck test fails without the fix; 36 of 36 stress runs pass |

## S6 resolution

Exact reviewed-operation contract is now enforced for permanent folder removal:

- **At staging.** Every entry below the folder is recorded: inode, type and birth time, keyed by
  the reviewed parent folder's inode and the entry's name.
- **During removal.** A name is removed only while it still reaches the recorded object, inside a
  folder that is itself the recorded one. The name is first moved to a private name, never over
  anything; it is checked there, and only the recorded object is removed. Anything else is put
  back.
- **What is kept and reported.** Entries added after the review, replaced entries, new names for
  reviewed objects, and the folders that hold them are kept. The item reads "partially completed",
  with the number of entries kept.
- **Filesystems without birth times** (ramfs) refuse permanent folder removal. ext4, Btrfs, XFS,
  vfat and tmpfs were verified in the VM.
- **No atomicity claim.** A folder removal is a sequence of single checked removals.
- **Scope of the guarantee.** It covers object identity, not contents: a reviewed file that a
  program rewrote in place (same inode) is still removed. A folder moved to the Trash goes whole,
  including later additions; it stays restorable.
- **Interrupted removal.** `kill -9` mid-walk was tested. No unreviewed file is lost, and an entry
  caught under its private name is intact (S7 guidance updated).
- **Cost.** Removal takes about 1.8–1.9× as long. Recording takes about 0.7 µs per entry, on the
  interface thread when the review opens ([PERFORMANCE](PERFORMANCE.md)).

## Partial-operation reporting (section 3)

The six outcomes the brief lists are not all distinct yet. What exists:

| Outcome | Status |
|---|---|
| Completed | its own state |
| Partially completed | new in Phase 5: entries kept by S6, or metadata cleanup failed after the change (F7b) |
| Cancelled | a cancelled review or a cancelled polkit dialog changes nothing and is reported as refused |
| Refused | still shares the "failed" count with failures before any mutation; the message says which |
| Failed before mutation | as above |

Separating "refused" from "failed before mutation" is left for after the beta. S5 (an orphan
`.trashinfo`) is documented, not detected.

## Remaining security limitations

- S5: an orphan `.trashinfo` after a kill between reservation and move. Documented, harmless.
- S7: an entry under a `.tuxmaid-removing-…` name after a kill. Intact, documented, never removed
  automatically.
- A7: a process `exec` in the window between the check and the signal.
- U6 (partly): system tools' own messages are shown untranslated.
- Identical repository requests sent at the same moment can both succeed (the end state is the one
  both reviewed).
- polkit's dialog shows a fixed text.

There are no open critical, high or medium safety findings
([FINAL_SECURITY_AUDIT](FINAL_SECURITY_AUDIT.md)).

## KDE verification

Environment: **Arch Linux with KDE Plasma 6.8.4 (Wayland, kernel 7.3.7, pkexec 128)** in a
disposable VM, not CachyOS (CachyOS publishes no cloud image).

On `ae36fce` the following were verified with KDE's real polkit agent:

- native Wayland window (libwayland-client loaded);
- KDE taskbar icon;
- cancel, wrong password, correct password;
- administrator denial;
- no-agent request: KDE's agent does not answer it, so it is refused, which GNOME could not show;
- hosts editing and backup;
- disposable service stop/start/disable/enable, cancel refused;
- protected units refused;
- essential package (pacman) refused;
- a needed package refused, a leaf package removed alone;
- pacman cache cleaning, and a stale review refused;
- package upgrade and uninstall with root-owned files;
- AppImage through FUSE with no helper anywhere.

Snapshots do not apply: the VM's root is ext4, so `snapshots-list` runs and reports none.

Arch's `pam_faillock` locked the throwaway account after the single wrong-password scenario. The
test VMs disable the lockout, and the cause was not determined.

## Zypper verification

openSUSE Tumbleweed (zypper 1.14.102, libzypp 17.38.17, SELinux enforcing) in a disposable VM. The
requests came from a real login session (`unconfined_t`) with polkit rules instead of an agent.

The following were verified on `ae36fce`:

- listing (the helper's before/after check);
- enabling exactly one repository, with a byte-identical backup;
- disabling;
- refusal of a repository with signature checks off (effective or in the file, three variants);
- refusal after a change since the review;
- refusal of an ambiguous ID and of a missing repository;
- authorization refused by polkit;
- two requests at once.

The first runs from cloud-init's own SELinux domain failed: pkexec may not move from that domain to
the administrator's context at all. That was a harness artefact, shown by the AVC record, not a
TuxMaid result.

**Zypper repository mutations stay enabled**, verified as above. openSUSE has no package, so its
environment label stays ALPHA READY.

## Test results and skips (ae36fce)

| Check | Result |
|---|---|
| Distribution containers | Ubuntu 24.04, 22.04, Debian 12, Fedora, Tumbleweed, Arch: 524 / 0 / 36 each. **Leap 15.6 not run** (its repositories did not answer, twice) |
| fmt, clippy `-D warnings`, release build | pass |
| `cargo test --workspace` | **524 passed, 0 failed, 36 ignored** |
| `scripts/test-isolated.sh` | 524 / 0 / 36 |
| CI run 47809226848 (two Ubuntu gates, `cargo deny`) | green |
| Ignored tests run | 35 of 36. Filesystem tests: ext4 9/9 (Btrfs-only skipped) and Btrfs 11/11 in the VM. Helper, services and user-manager tests in the VM. Host read-only tests: 8. Race: 9 000 and 30 000 runs, the decoy never lost. Performance tests: see below. **SMART self-test not run** (real drive; owner approval needed) |
| VM suites | filesystems ext4/Btrfs pass; snapshots 0 failures; system services every phase |

## Package verification

The five formats were built from `ae36fce` in unprivileged containers, with linters and checksums
([PACKAGING_VERIFICATION](PACKAGING_VERIFICATION.md)):

- RPM `%check` and Arch `check()` ran the whole suite.
- Install → launch → refuse root → upgrade → uninstall: see PACKAGING_VERIFICATION.
- Real upgrade from beta.1 to the Phase 4 `0.1.0` packages: apt, dnf and pacman each report an
  upgrade.
- `SHA256SUMS` and the source tarball: the source reproduces from `git archive` of `ae36fce`.
- AppImage through FUSE on GNOME (Fedora, Ubuntu) and KDE.

## Performance

The S6 cost is as above. The performance tests were run again on the idle machine
([PERFORMANCE](PERFORMANCE.md)):

| Measurement | Result |
|---|---|
| Analyzer | 702k files/s |
| Cancellation | 10.1 ms median |
| Duplicates | 0.30 s |
| Memory after repeated scans | +1.2 MiB |
| Packages table, 20k rows | 0.29 ms per frame |
| Navigation memory | flat (29 240 KiB from round 10 to 40, 29 792 KiB at round 60) |

A run on d1ef7ae had shown a 2.6 MiB step in the last rounds; on ae36fce, with no change on that
path, it was flat, so the step is attributed to run-to-run variation. Start-up and the long
monitoring runs were not repeated; no code on those paths changed.

**Usability finding:** at 150 % scaling on a 1280×800 screen the minimum window (960×640 logical)
is larger than the screen. It is documented in KNOWN_LIMITATIONS and planned after the beta.

## Human acceptance status

**Not performed.** A disposable acceptance VM (`scripts/acceptance-vm.sh`), test data, a read-only
state check (`tuxmaid-accept-verify`) and the Turkish guide ([KABUL_REHBERI](KABUL_REHBERI.md))
are ready. The preparation self-check passed on Ubuntu GNOME and on Arch + Plasma, and a discovery test
confirms that every module offers its item with the default settings. The checklist's result columns are
empty.

## Supported distribution matrix

| Environment | Verdict |
|---|---|
| Ubuntu 24.04 GNOME Wayland | **BETA CANDIDATE** |
| Ubuntu 24.04 GNOME X11 | **BETA CANDIDATE** |
| Fedora 45 GNOME Wayland (SELinux enforcing) | **BETA CANDIDATE** |
| Arch Linux + KDE Plasma 6.8.4 Wayland | **BETA CANDIDATE** |
| CachyOS KDE Plasma | ALPHA READY (Arch + Plasma stands in) |
| Ubuntu 22.04, Debian 12 | ALPHA READY |
| openSUSE Tumbleweed | ALPHA READY (Zypper verbs verified; no openSUSE package) |
| openSUSE Leap 15.6 | NOT TESTED on this candidate (its repositories did not answer) |
| Other desktops, ARM64 | NOT TESTED |
| **BETA READY** | **none**: needs the manual checklist completed by a person |

Evidence: [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md).

## Exact remaining beta blockers

1. The owner completes [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) in the
   acceptance VM of each environment to be called BETA READY, including D2 (fractional scaling on
   GNOME Wayland, not automated) and D6 (Orca, not run).
2. Before publishing, two settings that this work does not change:
   - enable GitHub's private vulnerability reporting (Settings → Code security), where SECURITY.md
     and the issue templates send security reports; it is off today;
   - replace the packages' placeholder maintainer, `DevOpen.io <maintainer@devopen.invalid>`
     (done on 937c0ac: `DevOpen.io <contact@devopen.io>`).

## Decisions for the owner

- **Minimum window on small scaled screens.** At 125 %/150 % on a 1280×800 screen the window is
  larger than the screen. It was deferred because the brief names 960×640 as the minimum. A fix
  means a new candidate and a full re-run of the matrix.
- **Two identical Zypper requests at once both succeed.** The VM check first expected at most one
  to apply. It was relaxed to the observed behaviour: the final state is the one both reviewed,
  nothing else changed, and both backups exist. Serialising the helper would make the second one
  refuse; that is a code change for a later candidate.
- **Cosmetic:** for a metadata-only partial result the banner also says "0 kept".

## Release artifact readiness

Built, checksummed and verified locally; **not published**. Draft notes:
[RELEASE_NOTES_0.1.0-beta.1](RELEASE_NOTES_0.1.0-beta.1.md). Publishing, tagging and uploading
need the owner's explicit approval.
