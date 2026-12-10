# Native scanning engine, Phase 2 — production hardening and progressive integration (2026-12-09)

Branch `feat/native-parallel-scan-engine`, from `a7d4595` (Phase 1, [REPORT](REPORT.md)) to the
commit that adds this file. Experimental: not merged, not tagged, not released. Baseline for
"old" numbers: `88c78e7` (the published 0.1.0-beta.2 line), built with the same harness source.
Raw data: [results/phase2/](results/phase2/). Environment as in [REPORT](REPORT.md#environment)
(i7-13650HX, 20 threads, NVMe, Btrfs; VMs: 4 vCPU).

> **Phase 3**: [REPORT-PHASE3](REPORT-PHASE3.md). This file is the Phase 2 record and is not updated.

## Verdict

**Engine: EXPERIMENTAL, hardened.** Every module that walks a tree can now use it, and every
result set compared (old, sequential, parallel) was identical. **The default stays sequential
everywhere**, including the Storage Treemap: the parallel scan is 2.8–6× faster end to end, but
in the GNOME and KDE VMs (4 vCPU, software rendering) frame pacing during the shorter scan is
worse (frame-interval p95 54–65 ms against 18–28 ms; on Plasma most frames of the 0.2 s scan exceed 33 ms), which the gate's "no meaningful UI
responsiveness regression" does not allow, and SATA/HDD are not tested. `TUXMAID_SCAN_ENGINE=
parallel` turns it on for every migrated module; `=sequential` (or unset) is the tested rollback.

## 1. Strict process-wide worker budget

`scan_budget.rs`: one `ResourceBudget` per process. Workers = CPUs in the affinity mask − 1
(the interface keeps one; no exclusive core is claimed), descriptors = soft limit − open − 128.

- No unlimited fallback: a request that cannot get a worker waits its FIFO turn (cancellable,
  polled every 20 ms) or, if the descriptor limit leaves no room at all, runs the sequential walk
  one at a time (`low_resource_turn`) with the issue note "Measured one directory at a time".
- Hashing (Duplicate Finder) draws from the same budget (2 descriptors per worker).
- A cancelled waiter never starts afterwards (no stale start); 7 unit tests.

Concurrent requests (d100k, one process):

| Requests | Budget peak workers (cap 19) | Sampled threads | Peak RSS | All results = sequential |
|---|---|---|---|---|
| 1 | 8 | 10 | 6.5 MiB | yes |
| 2 | 16 | 19 | 6.7 MiB | yes |
| 4 | 19 | 24 | 6.6 MiB | yes |
| 8 | 19 | 28 | 7.0 MiB | yes |
| 16 | 19 | 36 | 8.2 MiB | yes |
| 32 | 19 | 52 | 8.9 MiB | yes |

Threads beyond the cap are the waiting requests' own (blocked) threads, never extra workers.

## 2. Descriptor limits (child processes, the host limit is never raised)

| Soft limit | Budget descriptors | Peak workers | Wide, deep and 4 concurrent scans |
|---|---|---|---|
| 128 | 0 | 0 (sequential, serialized) | identical to sequential, no partial row |
| 160 | 28 | 0 (sequential, serialized) | identical |
| 256 | 124 | 1 | identical |
| 512 | 380 | 3 | identical |
| 1024 | 892 | 8 | identical |

An incomplete scan is never presented as complete: a row the walk could not finish is a lower
bound ("Partial"), and the issue says why.

## 3. Memory

Directories are read in chunks (`getdents64`, 32 KiB buffer reused per depth) instead of
collecting a whole directory first.

| Tree | Before (Vec) | After (chunked) | Old walk (88c78e7) |
|---|---|---|---|
| 1 directory, 1M entries | 64.2 MiB, 646.8 ms | 17.5 MiB, 629.2 ms | 107.4 MiB, 748.8 ms |
| 1 directory, 500K | 33.6 MiB | 17.5 MiB | 55.2 MiB |
| d1m tree | 189.3 ms | 182.2 ms | 1217.8 ms (Phase 1) |
| 200K hard links | – | 50.3 ms | 322.2 ms |
| 50K unreadable/error entries | – | 26.3 ms | 67.3 ms |

17.5 MiB is the harness's floor. Memory is **not constant**: inodes with more than one name are
remembered (and every inode when a mount lies below the root), and result sets grow with results
(Duplicate Finder parallel: 132 MiB at 500K candidates against 87 MiB sequential).

## 4. Streaming correctness

A row is emitted once, with its final value: rows that may hold shared inodes wait until every
lower-ranked row is done; ownership moves before emission, never after. A remeasure (a mount
appeared) discards the attempt and starts again; a cancelled walk is an error, never a partial
"complete" listing. Tests: `every_published_row_is_final_and_published_once`, cancellation,
`a_panicking_visitor_stops_the_walk_instead_of_hanging_it` (core); in the GUI the existing
`a_stale_walk_result_is_refused_and_the_entry_refresh_starts_one_replacement` passes with both
backends (the workspace runs with `TUXMAID_SCAN_ENGINE=parallel` too).

## 5. Fair comparison with fd (d1m, 10 runs, warm; same 999 983 entries)

| Level | Engine (8) | ignore (8) | fd |
|---|---|---|---|
| count | 129.0 ms | 162.3 ms | – |
| paths (build every path) | 136.8 | 162.6 | – |
| filter (320 773 matches) | 131.6 | 165.1 | – |
| stream (send every path) | 153.9 | 174.2 | – |
| print through a pipe | 179.7 | 197.9 | 200.8 (`-j8`), 151.5 (default, 20 threads), 192.6 (filter `-j8`) |
| metadata-rich Treemap | 193.3 (Phase 1) | 365.0 | not comparable (fd does not size) |

fd is not embedded or executed; the engine is not anchored-equivalent to fd (it opens every
directory from its parent with `O_NOFOLLOW` and compares identity).

## 6. Real application (the Treemap window itself)

`crates/tuxmaid-gui/examples/treemap_perf.rs` runs the production window and drives it with the
typed actions a click produces. Values: median of runs. `ui` = time in the app's frame function;
interval = wall time between frames; input = synthetic pointer + wheel, injection to end of that
UI pass (not compositor-to-photon latency). Scrolling is the same wheel event; that it lands on
a scrollable area was not verified, so scrolling is reported only as part of input handling.

Host (CachyOS, Intel RPL-S iGPU via Vulkan, 1M entries, warm, 3 runs each):

| Backend | First row | First scan final | Refresh | ui p95 | Interval p95 | Frames > 33 ms (3 scans) | Idle CPU | Peak RSS | Threads | Into child / back | Cancel → threads gone |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sequential | 20.9 ms | 1131 ms | 1115 ms | 0.2 ms | 6.3 ms | 2 of 529 | 0.3 % | 99 MiB | 12 | 219 / 5.6 ms | 6–12 ms |
| parallel | 20.2 ms | 201 ms | 182 ms | 1.4 ms | 25.1 ms | 3 of 62 | 0.7 % | 83 MiB | 20 | 37 / 5.2 ms | 6–12 ms |

Desktop VMs (4 vCPU, 3 GiB, Wayland, software rendering; 500K entries;
guest-cold = first run after a boot, n=1 per backend; warm n=5):

| Desktop | Backend | Cache | Runs | Startup | First row | First scan final | Refresh | ui p95 | Interval p95 | Frames > 33 ms / frames (all runs) | Idle CPU | Peak RSS | Threads | Into child / back |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Ubuntu 24.04, GNOME 46 | sequential | guest-cold | 1 | 1017 ms | 13.7 ms | 9187 ms | 682 ms | 0.2 ms | 11.7 ms | 2 / 1235 | 7.3 % | 182 MiB | 25 | 140 / 8.0 ms |
| | parallel | guest-cold | 1 | 993 ms | 53.2 ms | 3104 ms | 246 ms | 0.4 ms | 18.1 ms | 1 / 300 | 8.3 % | 158 MiB | 28 | 57 / 6.5 ms |
| | sequential | warm | 5 | 433 ms | 11.1 ms | 718 ms | 698 ms | 0.6 ms | 17.5 ms | 3 / 420 | 10.0 % | 169 MiB | 25 | 141 / 7.9 ms |
| | parallel | warm | 5 | 445 ms | 13.4 ms | 254 ms | 238 ms | 8.5 ms | 54.0 ms | 6 / 49 | 13.0 % | 157 MiB | 28 | 54 / 6.4 ms |
| Arch Linux, Plasma 6.8.4 | sequential | guest-cold | 1 | 213 ms | 11.3 ms | 3819 ms | 703 ms | 0.4 ms | 30.7 ms | 8 / 207 | 9.0 % | 160 MiB | 15 | 146 / 13.4 ms |
| | parallel | guest-cold | 1 | 72 ms | 10.1 ms | 1966 ms | 209 ms | 0.6 ms | 32.9 ms | 5 / 108 | 8.0 % | 137 MiB | 18 | 46 / 9.7 ms |
| | sequential | warm | 5 | 69 ms | 10.6 ms | 623 ms | 629 ms | 0.8 ms | 27.9 ms | 8 / 177 | 9.0 % | 148 MiB | 15 | 123 / 13.4 ms |
| | parallel | warm | 5 | 72 ms | 10.4 ms | 222 ms | 203 ms | 9.2 ms | 64.5 ms | 18 / 26 | 12.0 % | 137 MiB | 18 | 53 / 10.5 ms |

Renderer in both guests: llvmpipe (software; Vulkan on Ubuntu, GL on Arch). Peak descriptors 33–128.
Cancellation in the VMs was measured with an earlier thread baseline and is not reported; on the
host (fixed harness) threads return to the idle count 6–12 ms after cancelling.
With the parallel walk on 4 vCPU, the three workers and the software rasterizer compete: during
the 0.2-second scan most frames on Plasma were longer than 33 ms. The scan itself is 2.8× shorter.

Startup is from `main` to the end of the first frame. Cold values vary between boots (an earlier
Ubuntu run: sequential 7.7 s, parallel 2.8 s), so no cold speedup is claimed.

## 7. Module migration (progressive; default sequential in every module)

| Module | Old median | New median | Speedup | Old peak RSS | New peak RSS | Correctness | Default backend |
|---|---|---|---|---|---|---|---|
| Storage Treemap (1M) | 1217.8 ms | 182.2 ms | 6.7× | 28.6 MiB | 17.5 MiB | identical bytes, rows, states, issues (differential tests, 9 filesystems) | sequential (UI gate) |
| Large & Old Files (1M) | 778.2 ms | 97.1 ms | 8.0× | 17.7 MiB | 17.7 MiB | identical candidates (6), digest-equal | sequential |
| Duplicate Finder (500K) | 11 225 ms | 1022.5 ms | 11.0× (3.5× from keeper-key fix alone: sequential 3232.7 ms) | 76.3 MiB | 132.2 MiB | identical groups (4307 at 100K), full SHA-256 only, a copy always kept | sequential |
| Smart Clean (500K-entry ~/.cache) | 689.4 ms | 113.8 ms | 6.1× | 17.6 MiB | 17.6 MiB | identical estimates (2 169 188 352 B) | sequential |
| Project Purge (716K-entry home) | 582.1 ms | 109.6 ms | 5.3× | 17.4 MiB | 17.4 MiB | identical 25 artifacts, digest-equal | sequential |
| Developer Storage | 277.6 ms | 41.2 ms | 6.7× | 17.5 MiB | 17.5 MiB | identical sections, digest-equal | sequential |
| Browser Privacy | 183.8 ms | 38.0 ms | 4.8× | 17.9 MiB | 17.9 MiB | identical profile sizes, digest-equal | sequential |
| Smart Downloads | 15.4 ms | 16.0 ms | – | 17.7 MiB | 17.7 MiB | identical 3000 items | not migrated (no bottleneck) |

Old = 88c78e7; new = parallel with 8 workers (Treemap: old from Phase 1's 20 runs, new from
Phase 2's 10 runs of the same harness); the branch's sequential path matches old within
noise in every module (Duplicate Finder is faster sequentially because of the keeper fix).

- **Large & Old Files**: same size and age filters, exclusions, mount policy (crosses mounts, as
  before), hidden files, non-UTF-8 names; depth limit, an unopenable root or no worker fall back to
  the whole sequential walk; cancellation returns nothing.
- **Duplicate Finder**: discovery (sequential or engine, same filters) → one name per inode (the
  smallest path) → size groups → 4 KiB prefix hash → full SHA-256. Only full-hash matches form a
  group; hashing runs on budget workers, each file named before it is read; hard links never
  count as reclaimable twins; `order_by_keeper_preference` (the real bottleneck: XDG config and
  two metadata reads per comparison) now reads each key once. Traversal and hashing separately,
  d100k: old enumeration ≈ 442 ms then prefix ≈ 610 ms; parallel prefix starts at 44 ms, full
  hashing at 96 ms.
- **Smart Clean, Developer Storage, Project Purge, Browser Privacy**: the demonstrated cost was the
  reclaimable-size walk `system::size_of` (1416 ms on 1M); `size_of_parallel` applies its exact
  rules (hard link counted only when all names are inside; mounts crossed; every inode recorded
  when a mount lies below, rechecked after the walk). Operations and the cleaner keep `size_of`.
  Project Purge's project discovery walk is unchanged (its time is in sizing).
- Destructive execution is unchanged: every module still revalidates at execution and never
  trusts scan results.

### A flaky comparison found by the distribution containers

The Ubuntu 24.04 and 22.04 containers failed two engine tests: a parallel total one block
(4096 B) above the sequential one. Reproduced in an Arch container (25 of 40 runs) and on the host
with `TMPDIR` on Btrfs (19 of 20); never on tmpfs. It is not an engine fault: two *sequential*
measurements disagree the same way (the limit-128 case); at one moment the engine's per-file view
(path, inode, bytes, links) equals a plain std walk exactly; each test alone never fails. A freshly
written file's allocated size reads differently for a moment while the kernel writes it back
(Btrfs, also as a container's overlay upper layer), so two measurements taken at different times
can differ. The tests now flush the fixture filesystem (`syncfs`) before each compared
measurement: 0 of 20 failures on Btrfs and 0 of 20 in the container. For users this means an
allocated size of files written seconds ago can change by a block between two scans, with either
backend.

## 8. Btrfs

Unchanged: subvolumes and snapshots have their own device; the Treemap does not enter them (the
row is a lower bound with the reason); the cleanup scans cross devices as they always did. No raw
metadata is parsed. Design of an optional traversal: [BTRFS-SUBVOLUMES](BTRFS-SUBVOLUMES.md).

## 9. Security review (independent agent, b1f8ff7..HEAD)

No safety-contract violation. Fixed: a panicking hashing worker could hang the pool (regression
test fails without the fix); depth-limit fallback matched an issue string (now a typed count); a
bind mount appearing during `size_of_parallel` could double count (now rechecked → sequential);
the perf example skipped the root refusal (added); VM runner session validation. Remaining risks:

- A rename across rows or a hard link created mid-scan can be double counted (same as before).
- A mount created mid-walk between the last check and emission (narrow race; documented).
- `low_resource_turn` is not FIFO; the budget's capacity is a snapshot at first use.
- Pre-existing, unchanged: hashing opens by path without `O_NONBLOCK`, so a candidate swapped for
  a FIFO between discovery and hashing could block one worker (both backends).

## 10. Verification matrix

Final branch commit for code: `e2e11df` (later commits change only this report).

| Category | Total | Pass | Fail | Blocked / not tested |
|---|---|---|---|---|
| `cargo fmt --check`, `clippy --workspace --all-targets --locked -D warnings`, `build --release --locked` | 3 | 3 | 0 | – |
| Workspace tests, `TUXMAID_SCAN_ENGINE` unset / `=sequential` / `=parallel` | 3 × 665 | 3 × 628 | 0 | 37 ignored each (as on main) |
| Isolated (bubblewrap: read-only host, empty /home) | 665 | 628 | 0 | 37 ignored |
| Distribution containers (Ubuntu 24.04, 22.04, Debian 12, Fedora, openSUSE Tumbleweed, Leap 15.6, Arch): build, tests, package inventory | 7 | 7 | 0 | – (an earlier run on `a02a144` failed Ubuntu 24.04/22.04: the Btrfs writeback flake above, fixed in `e2e11df`) |
| Packages built from the branch (deb, rpm, Arch, AppImage, archive) | 5 | 5 | 0 | – |
| Package lifecycle in containers (install, launch, upgrade, uninstall) | 8 | 8 | 0 | – |
| Filesystem VM, engine parity (ext4, Btrfs, XFS, Btrfs subvolumes/snapshots/reflinks, inside a subvolume, bind mounts + tmpfs inside, tmpfs, OverlayFS, vfat, **exFAT, NTFS3**) | 11 | 11 | 0 | 0 (exFAT/NTFS3 blocker resolved: tools fetched in an unprivileged container, installed only in the guest) |
| Filesystem VM, module parity (Large & Old Files, Duplicate Finder digests, size_of bytes) on ext4, Btrfs, XFS, vfat, exFAT, NTFS3 | 18 | 18 | 0 | – |
| Filesystem VM, walks under concurrent changes | 20 | 20 | 0 | – |
| Desktop VMs, real window (Ubuntu GNOME 46, Arch Plasma 6.8.4; Wayland) | 2 | 2 ran | – | X11, Fedora desktop VM not run for the branch |
| Storage: NVMe (host, VM images on NVMe) | measured | | | SATA SSD, HDD: **NOT TESTED** (no such device) |
| CI (`feat/*` push: fmt, clippy, tests, `cargo deny`) | every push | green on every push through `e2e11df` | 0 | – |
| Human acceptance | – | – | – | NOT TESTED (not fabricated) |

The published 0.1.0-beta.2 artifacts in the main checkout still match their `SHA256SUMS`; the
branch's packages were built into the worktree's own `build/packages`.

## 11. Treemap default-backend gate

| Condition | Result |
|---|---|
| No confirmed correctness regression | met (differential tests, digests, 9 filesystems in the VM) |
| No new unresolved security finding | met (review findings fixed; remaining risks pre-existing or documented) |
| Strict resource limits | met (budget, descriptor matrix, concurrent requests) |
| Correct partial-result reporting | met |
| No meaningful UI responsiveness regression | **not met in the VMs**: during the scan, frame-interval p95 54 ms (GNOME) and 65 ms (Plasma) parallel vs 18 / 28 ms sequential; on Plasma 18 of 26 frames exceeded 33 ms. Host (hardware GPU): no regression (3 / 62 vs 2 / 529 long frames over 3 scans) |
| Meaningful end-to-end improvement | met (host 1131 → 201 ms; VMs 718 → 254 ms, 623 → 222 ms warm) |
| Cancellation and worker cleanup | met (threads back to idle 6–12 ms after cancel) |
| Sequential fallback verified | met (workspace passes with `=sequential`, `=parallel`, unset) |

**Decision: the Treemap default stays sequential.** Blocker: frame pacing on low-core machines
with software rendering, plus SATA and HDD NOT TESTED. A likely fix to measure next: cap the
GUI's walk at half the cores (not cores − 1) so the renderer keeps CPU, then rerun the VM gate.

## 12. Merge blockers

1. The UI responsiveness condition above (VMs), and SATA/HDD measurements (no such device here).
2. Owner decision on any default; human acceptance of 0.1.0-beta.2 is still pending.
3. X11 sessions and the Fedora desktop VM were not run for the branch.

## Datasets on this machine

`build/datasets`: 35 GB (d5m 20 GB, modhome 5.0 GB, d1m 4.0 GB, d500k and home500k 2.1 GB each,
the rest smaller). Removed only with owner approval through `bench/scanbench/remove-dataset.sh`.
