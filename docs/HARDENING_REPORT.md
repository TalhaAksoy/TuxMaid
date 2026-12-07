# Hardening report — Phase 2 (2026-12-06)

> Phase 2 record. The beta candidate's verification is in [BETA_VERIFICATION](BETA_VERIFICATION.md)
> and [FINAL_SECURITY_AUDIT](FINAL_SECURITY_AUDIT.md). Since this report, storage and privileged
> tests moved from privileged containers into disposable VMs (AGENTS.md, "Host protection").

This phase continued from the 2026-12-06 status report (`docs/DURUM_RAPORU.md`, commit 11cd7ac).
Its priority order was safety first: prove the destructive and privileged paths under failure,
fix what the proof found, then remove dependency advisories, and only then add features. This
report says what was done, how it was verified, and what is still open. Sibling documents:
[SECURITY_AUDIT](SECURITY_AUDIT.md), [TEST_REPORT](TEST_REPORT.md), [PERFORMANCE](PERFORMANCE.md),
[COMPATIBILITY](COMPATIBILITY.md), [FEATURE_PARITY](FEATURE_PARITY.md),
[RELEASE_READINESS](RELEASE_READINESS.md).

## 1. Verification infrastructure (aec8aaf, 8e04b31, 3b1984d)

Temporary `HOME`/`XDG_*` variables alone are not treated as isolation. Four runners exist:

| Runner | Isolation | What it proves |
|---|---|---|
| `scripts/test-isolated.sh` | bubblewrap: host filesystem read-only, `/home` an empty tmpfs, private `/tmp`, no session bus | No test can see or change a real file; the whole suite passes there |
| `scripts/test-filesystems.sh` | disposable container, loop-mounted ext4 and Btrfs images, a second filesystem, a mount inside a cache, a tiny full filesystem, a nested subvolume, a same-filesystem bind mount, a second user's shared `.Trash` | Real mount, ENOSPC, subvolume, bind-mount and cross-user behaviour |
| `scripts/test-system-services.sh` | disposable container booting systemd + polkit, a fixture unit that exists only there | System-scope service changes under polkit: no agent, deny rule, allow rule |
| `scripts/test-distros.sh` | clean distribution containers, source mounted read-only | Build + automated tests on each distribution's userland |

Tests that need a real resource are `#[ignore]`d with a reason and **assert** the resource when
run; nothing silently skips and reports success. `scripts/measure-performance.sh` reproduces the
performance method (the capture harness was fixed to stop repainting every 50 ms, which had
inflated idle CPU to 1.7 %).

## 2. Destructive-operation verification (P0)

| Scenario from the brief | Result | Where |
|---|---|---|
| Full GUI workflows | Scan → review → cancel (Escape) → nothing changed → rescan → authorize → only the reviewed cache removed, audited; Downloads → Trash (opt-in) → History → Restore, byte-identical | `gui_workflow_tests` (headless driving of the real frame, real clicks, arming delay) |
| Interrupted operations / crash between metadata and move | A mover is SIGKILLed at progress-driven points in 24 rounds: no item lost or duplicated, orphaned reservations only consume a name, History still restores, later moves not blocked | `a_mover_killed_at_any_point_never_loses_or_duplicates_an_item` |
| Interrupted audit write | Fixed: single `write_all` per record, tail repair, byte-wise tolerant reading | `an_interrupted_audit_write_loses_neither_later_records_nor_restores` |
| Permission denial | Item left in place, failure reported | `permission_denied_fails_the_item_and_leaves_it_in_place` |
| Full disk | Trash move and config replacement fail closed, original untouched, no temp left | real 16 MiB ext4 image |
| Changed files after review | Fixed: identity binding (F1) | `emptying_the_trash_never_deletes_…`, `a_cache_recreated_after_its_review_…` |
| Stale tokens | Generation bump, expiry, reuse, changed plan rejected (existing tests); a late review can no longer replace an open one (A4) | `review_tests`, GUI unit test |
| Restore collisions | Never overwrites; restores only TuxMaid's own moves to their recorded origin (F6) | `restore_*` tests |
| Cross-filesystem | Per-mount Trash with relative `Path=`; never copies; subvolumes and bind mounts refused | real ext4/Btrfs images |
| Corrupt Trash metadata | Neither blocks nor misdirects a restore | `corrupt_trash_metadata_…` |
| Concurrent instances | Four movers never overwrite; first-time Trash creation race fixed | `concurrent_movers_…` |
| Privileged operations, polkit | no-agent / deny: unchanged + audited; allow: applied, verified, audited; protected units refused before polkit | `scripts/test-system-services.sh` |

## 3. Independent review and fixes

Two independent read-only reviews produced 16 findings (4 medium). Each was reproduced before it
was fixed; see [SECURITY_AUDIT](SECURITY_AUDIT.md). Fixed in this phase: F1, F2, F3, F6, F7a, F8,
A1–A5, A8, atomic-write permissions, the Trash creation race and audit-log robustness. Open lows
are listed there with the reason they are open.

## 4. Dependency security (9ff7bd2, 45ec09e)

eframe/egui 0.31 → 0.38 and wgpu 24 → 30. This removed quick-xml 0.30 (RUSTSEC-2026-0194/0195,
patched ≥ 0.41.0); `deny.toml` now ignores no advisory and no license exception was added. CI's
`cargo deny check` passed on the upgrade commit. Kept: AccessKit, Wayland and X11, the Pure design
in both themes (compared against a 0.31 build; one regression — egui 0.38's scroll-edge fade —
was switched off), and the hybrid-GPU confinement (re-checked: no NVIDIA library or device opened
by the release binary). Performance before → after is in [PERFORMANCE](PERFORMANCE.md). The
minimum Rust version is now 1.95.

## 5. What this phase did not do

The brief's feature sections were **not** reached in this phase and are not claimed:

- Package management (pacman/APT/DNF/Zypper/Flatpak/Snap providers and reviewed mutations).
- Hosts editor, repository management, timers beyond listing, startup improvements beyond A5.
- Process tree, per-process CPU history, SMART self-tests, ATA verification, GPU provider work.
- Btrfs/Snapper/Timeshift module, Docker/Podman build cache, journald retention.
- UI audit items beyond the review-modal translation fix (service panel at narrow width, process
  table, History restore discoverability, below-the-fold captures).
- Packaging beyond the existing archive (`PKGBUILD`, AppImage, DEB, RPM).

They remain in [ROADMAP](../ROADMAP.md). The order was deliberate: the brief says never to
prioritise feature count over safety, and the P0 work found four medium-severity defects.
