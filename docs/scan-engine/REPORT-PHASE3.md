# Native scanning engine, Phase 3 — adaptive performance and merge readiness (2026-12-10)

Branch `feat/native-parallel-scan-engine`. Not merged, not tagged, not released.

| | |
|---|---|
| Starting commit | `f5ed162` (code `e2e11df`, Phase 2) |
| Final code commit | `bc68721` (later commits change only this report and its evidence) |
| Baseline for "original" | `88c78e7` (0.1.0-beta.2 line), frozen harness `build/scanbench-baseline-88c78e7` |
| Host | i7-13650HX, 20 threads, 31 GiB, NVMe, Btrfs (zstd), CachyOS, Linux 7.3.7, Intel RPL-S iGPU (Vulkan, Mesa), KDE Plasma Wayland session |
| Guests | 4 vCPU / 3 GiB (and 2 vCPU / 2 GiB), Wayland and X11, llvmpipe (no GPU), images on the host NVMe |
| Datasets | the Phase 1/2 sets (seed 42), kept; guests generate 500K entries on their own disk |

Raw data: [results/phase3/](results/phase3/). Phase 1 and 2 evidence is unchanged and reused where
marked "reused".

## Verdict

**Merge-ready from an engineering standpoint, pending the owner's decision and the human acceptance
of 0.1.0-beta.2.** All seven migrated modules now default to the adaptive engine on machines with
four or more CPUs (half the CPUs as workers, at most eight) and to the sequential walk below; every
module met its gate. The responsiveness gate was re-run in the real window on the host and in five
desktop configurations; the Phase 2 failure was mostly a measurement artifact, and the real
contention found on Plasma with CPUs − 1 workers is avoided by the policy. Two pre-existing problems
were found and fixed on the way: Duplicate Finder hashing could block forever on a FIFO and read a
substituted file, and its result view stalled the interface with thousands of groups. Not verified:
real SATA SSDs and rotating disks, GPUs other than the host's Intel iGPU, human acceptance.

## 1. Confirmed responsiveness bottlenecks

The Phase 2 gate failed on frame-interval p95 during the scan. Measured again with a common
observation window (every phase observed for the same 2.5 s, so a 0.2 s parallel scan and a 0.7 s
sequential one are compared over the same frames):

- **Host, hardware GPU: no regression.** Every configuration at 1, 2, 4, 6, 8, 12 and 20 CPUs
  had 0 long frames (>33 ms) in about 6 000–9 400 frames; p95 6.4–12 ms for all. The Phase 2
  "6.3 → 25.1 ms" compared the p95 of ~20 frames (the parallel scan, including the window's first
  frames) with that of ~177.
- **GNOME (Wayland, 4 vCPU, llvmpipe Vulkan): no regression** with any worker count, including
  CPUs − 1: 0 long frames in 4 600–8 400 frames per configuration. The Phase 2 "54 ms" was the
  same small-sample effect (49 frames).
- **Plasma (Wayland, 4 vCPU, llvmpipe GL): a real, burst-like regression with CPUs − 1 workers**:
  25 long frames in 4 058 (22 of them in one run) against 0 in 2 680 sequential. Cause: CPU
  contention between three walk workers, the software rasterizer and KWin on four vCPUs — not
  the application's frame work (UI pass p95 0.24 ms in every configuration, input handling 0.25 ms),
  not result aggregation (rows are batched, the channel is bounded, repaint is a 40 ms tick while
  scanning), not storage (warm cache). Two workers removed the bursts. With the final policy the
  same pattern stayed visible, smaller, on Fedora GNOME (16 long frames in 4 667, none over
  100 ms; sequential 1 in 3 214) and CPUs − 1 produced 38 stalls over 100 ms on Plasma.
- **A GUI stall independent of the backend: the Duplicate Finder view** laid out every group card
  every frame: 11 ms at 300 groups, 76 ms at 2 000, 259 ms at 6 500 (release, headless). Fixed:
  only visible cards are laid out (0.2 ms median at 6 500 groups, also while scrolling). The other
  result views show small bounded sets (about 20 Developer sections, a few browser profiles, tens of
  Smart Clean items, tens to hundreds of purge artifacts or downloads) and were left as they are.

Not a cause, checked: progress event frequency (a latest-value slot, not a queue), per-entry
repaints (none), stale events (generation-checked), lock contention in the GUI (no lock on the
UI thread's path apart from the worker channel).

## 2. Worker policy

`max(1, min(8, available CPUs / 2))` (`scan_engine::policy_workers`), for every engine walk and
for Duplicate Finder hashing; the process budget still caps all workers together at CPUs − 1
(affinity mask, so containers and `taskset` count). No core is reserved or pinned; the kernel
schedules. `TUXMAID_SCAN_WORKERS` (number, `half`, `all-but-one`) overrides it for testers.

Plasma 4 vCPU, warm, 3 runs each (`results/phase3/gui-vm-matrix/`):

| Workers | Scan | Frame p95 | p99 | Long frames | Stalls >100 ms |
|---|---|---|---|---|---|
| sequential | 651 ms | 19.2 ms | 26.6 ms | 0 / 2 680 | 0 |
| 1 | 529 ms | 15.6 | 25.8 | 3 / 4 075 | 0 |
| **2 (policy)** | **290 ms** | 24.2 | 27.7 | **3 / 4 014** | **0** |
| 3 (CPUs − 1) | 209 ms | 24.5 | 27.5 | 25 / 4 058 | 0 |
| 2, nice 10 | 303 ms | 24.4 | 27.0 | 3 / 4 051 | 0 |
| 3, nice 10 | 220 ms | 26.0 | 28.6 | 44 / 3 883 | 1 (645 ms) |

## 3. Scheduling priority

Per-thread `setpriority` (nice 10) and `ioprio_set` (best-effort 7 or idle) on walk and hash
workers only, unprivileged, failures ignored (`scan_budget::lower_worker_priority`, opt-in through
`TUXMAID_SCAN_NICE` / `TUXMAID_SCAN_IOPRIO`). Verified per thread (`/proc/<pid>/task/*/stat`: the 8
workers at nice 10, the main thread unchanged). Measured: no benefit — on Plasma nice 10 made the
bursts worse (44 long frames, one 645 ms stall) and slowed the scan 5–13 %; on the host and GNOME
no difference. Not enabled by default.

## 4. GUI frame pacing before and after

"Before" is Phase 2 (reused): the p95 of the frames during the scan only, without a common
window. "After" is this phase's common-window measurement of the final policy; every desktop and
backend below used the same harness, dataset size and runs (3 per configuration, the first run of a
boot — cold — reported apart). `Input p95` is injection of pointer, wheel and Tab events at the
start of a frame until that frame's UI pass has handled them, not compositor-to-display latency.
The wheel events were consumed by a real scroll area in every run (`scroll_consumed`).

| Environment | Backend | Workers | Scan time | Frame p95 | Frame p99 | Input p95 | Peak RSS | Long frames | Verdict |
|---|---|---|---|---|---|---|---|---|---|
| Host, Intel iGPU (Vulkan), Plasma Wayland, 20 CPUs | parallel | 8 (policy) | 188 ms | 6.4 ms | 12.2 ms | 0.21 ms | 88 MiB | 0 / 9 378 | meets every target |
| Host | sequential | – | 1 194 ms | 6.4 ms | 12.2 ms | 0.21 ms | 115 MiB | 0 / 9 409 | – |
| Ubuntu 24.04 GNOME 46 Wayland, 4 vCPU, llvmpipe | parallel | 2 (policy) | 319 ms | 9.2 ms | 21.0 ms | 0.20 ms | 174 MiB | 0 / 8 271 | meets every target |
| | parallel | 3 (CPUs − 1) | 236 ms | 8.5 ms | 21.8 ms | 0.19 ms | 179 MiB | 0 / 9 311 | (reference) |
| | sequential | – | 723 ms | 9.5 ms | 10.2 ms | 0.20 ms | 190 MiB | 0 / 5 214 | – |
| Ubuntu 24.04 GNOME 46 X11, 4 vCPU, llvmpipe | parallel | 2 (policy) | 335 ms | 8.2 ms | 10.3 ms | 0.20 ms | 181 MiB | 0 / 11 283 | meets every target |
| | parallel | 3 (CPUs − 1) | 262 ms | 8.1 ms | 12.9 ms | 0.19 ms | 183 MiB | 0 / 11 330 | (reference) |
| | sequential | – | 755 ms | 7.9 ms | 9.3 ms | 0.20 ms | 207 MiB | 0 / 7 438 | – |
| Fedora 45 GNOME Wayland, 4 vCPU, llvmpipe | parallel | 2 (policy) | 314 ms | 16.1 ms | 26.9 ms | 0.24 ms | 161 MiB | 16 / 4 667 (0.34 %), max 54 ms | meets the targets; slightly more long frames than sequential |
| | parallel | 3 (CPUs − 1) | 232 ms | 17.2 ms | 26.6 ms | 0.24 ms | 161 MiB | 25 / 4 690 | (reference) |
| | sequential | – | 722 ms | 15.6 ms | 21.3 ms | 0.24 ms | 255 MiB | 1 / 3 214 | – |
| Arch Plasma 6.8 Wayland, 4 vCPU, llvmpipe | parallel | 2 (policy) | 296 ms | 26.0 ms | 27.1 ms | 0.23 ms | 157 MiB | 4 / 4 605 (0.09 %) | meets the targets; p95 above sequential, below 33.3 ms |
| | parallel | 3 (CPUs − 1) | 217 ms | 26.5 ms | 28.2 ms | 0.25 ms | 157 MiB | 54 / 4 279, 38 over 100 ms | fails (rejected) |
| | sequential | – | 654 ms | 17.5 ms | 26.6 ms | 0.24 ms | 219 MiB | 0 / 3 214 | – |
| Arch Plasma 6.8 Wayland, 2 vCPU, 2 GiB, llvmpipe | parallel | 1 (policy) | 621 ms | 28.7 ms | 33.7 ms | 0.23 ms | 153 MiB | 86 / 3 160 (2.7 %) | not better than sequential: default stays sequential |
| | parallel | 1 (CPUs − 1) | 645 ms | 29.6 ms | 32.1 ms | 0.22 ms | 150 MiB | 55 / 3 145 | (reference) |
| | sequential | – | 815 ms | 29.5 ms | 33.2 ms | 0.24 ms | 214 MiB | 45 / 2 043 (2.2 %) | default (below four CPUs) |

Each environment ran every configuration interleaved in one boot; the observed phases (refreshes,
scroll, resize, navigation during a scan, cancellation, and Duplicate Finder plus Large & Old
Files running while the Treemap is used) are pooled for long frames and medianed for percentiles.
Per-run values: `bench/scanbench/gui-summary.py <dir> --runs` on `results/phase3/gui-vm-final/`.

Cold (first run after boot, sequential configuration only, n=1): first scan 3.3–8.2 s, first row
0.37–0.67 s. The parallel cold case is reused from Phase 2 (Ubuntu: 3.1–3.4 s against 9.2–15.4 s
sequential; Plasma 2.0–2.2 s against 3.8–4.4 s), n=1 each, no speedup figure claimed.

## 5. Input and cancellation

- Input handling (UI pass of the frame that received pointer, wheel and keyboard events): p95
  0.19–0.25 ms in every desktop and configuration; no difference between backends.
- Cancellation (navigating to a cached directory 100 ms into a refresh, until scanning stopped and
  the thread count was back at its idle value): host 6–12 ms, guests 5–23 ms (median per desktop,
  every configuration). Target 250 ms: met everywhere.
- Navigation during a scan (into the largest child 50 ms after a refresh started) and window
  resizing during a scan: included in the frame statistics above; no stall in the policy rows.

## 6. Per-module speed and memory

Interleaved on the host, 3 runs each, warm (`results/phase3/modules.jsonl`); "Phase 2" from
REPORT-PHASE2 (reused; another day, the machine measured about 10–20 % faster then, so compare
within a column set). Phase 3 time is the default backend on this host (engine, 8 workers).

| Module | Original time | Phase 2 time | Phase 3 time | Original RSS | Phase 2 RSS | Phase 3 RSS | Default backend | Verdict |
|---|---|---|---|---|---|---|---|---|
| Storage Treemap (1M) | 1 279.7 ms | 182.2 ms | 193.7 ms | 29.0 MiB | 17.5 MiB | 17.6 MiB | adaptive engine | enabled |
| Large & Old Files (1M) | 863.3 ms | 97.1 ms | 102.6 ms | 17.6 MiB | 17.7 MiB | 17.6 MiB | adaptive engine | enabled |
| Duplicate Finder (500K) | 12 330.5 ms | 1 022.5 ms | 1 209.8 ms | 82.5 MiB | 132.2 MiB | 96.9 MiB | adaptive engine | enabled |
| Smart Clean (500K-entry cache) | 817.6 ms | 113.8 ms | 123.3 ms | 18.0 MiB | 17.6 MiB | 18.0 MiB | adaptive engine | enabled |
| Project Purge (716K-entry home) | 697.0 ms | 109.6 ms | 118.0 ms | 17.7 MiB | 17.4 MiB | 17.7 MiB | adaptive engine | enabled |
| Developer Storage | 345.7 ms | 41.2 ms | 44.0 ms | 17.7 MiB | 17.5 MiB | 17.7 MiB | adaptive engine | enabled |
| Browser Privacy | 228.2 ms | 38.0 ms | 40.7 ms | 17.7 MiB | 17.9 MiB | 17.7 MiB | adaptive engine | enabled |
| Smart Downloads | 15.2 ms | 16.0 ms | 16.1 ms | 17.8 MiB | 17.7 MiB | 17.8 MiB | sequential (not migrated) | no bottleneck |

17–18 MiB is the harness's floor. Duplicate Finder's Phase 3 time includes the identity-checked
open (about +12 %, section 8). The branch's sequential path (the default below four CPUs) is
within noise of the original in every module except Duplicate Finder (4 018 ms, 89.9 MiB: faster
than the original because of the Phase 2 keeper fix, more memory because each candidate now
carries its identity).

## 7. Duplicate Finder memory

Probed stage by stage (VmRSS and VmHWM) before each change. 500K candidates:

| | Sequential | Parallel (8) |
|---|---|---|
| Phase 2 | 87.2 MiB, 3 233 ms | 132.2 MiB, 1 023 ms |
| Phase 3 | 89.3 MiB, 3 778 ms | 98.2 MiB, 1 150 ms |
| Phase 3, 100K | 20.4 MiB, 880 ms | 22.9 MiB, 255 ms |
| Phase 3, 1M | 176.3 MiB, 7 661 ms | 190.6 MiB, 2 411 ms |

Changes: hashing results written into one preallocated slot per job instead of a growing list per
worker; full digests kept as 32 bytes until a group forms; the prefix buffer on the stack; group
strings reuse each path's buffer; size grouping sorts and retains in place and turns candidates
into jobs without a copy; memory freed by worker threads returned after each pass (`malloc_trim`,
glibc only) — glibc kept it in the workers' arenas, which was most of the difference. Exactness is
unchanged: groups only from full SHA-256 matches; result digests equal before and after.

## 8. FIFO and file-replacement safety

`hash_prefix`, `hash_full` and the re-hash before a duplicate cleanup opened candidates by path with
`O_NOFOLLOW` only (pre-existing): a candidate replaced by a FIFO blocked a worker forever, and a
replaced file was read as if it were the discovered one. Now (`fs_ops::open_regular_file`):
`lstat` first — a symlink, FIFO, socket or device is refused without being opened; then
`open(O_NOFOLLOW | O_NONBLOCK | O_NOCTTY)` and `fstat`: regular, same device and inode; hashing
also requires the device, inode and length discovery recorded, and after reading compares the
descriptor's length, mtime and ctime and the bytes read. Skipped candidates are counted
(`DuplicateSearch::skipped_changed`, `skipped_unreadable`) and the view says how many files were
left out (English and Turkish). Anchoring every parent directory was measured (3.6× slower) and not
kept: hashing only reads, and the inode check is what guarantees the file read is the one found.

Regression tests (`tests/duplicate_hash_safety_tests.rs`, both backends, disposable home): FIFO
(prefix and full pass), symlink, another regular file, replaced parent directory, modified while
hashed, cancellation while hashing, unreadable, deleted and renamed — 8 tests. With the old open the
FIFO case hangs (30 s guard) and the replacement cases fail.

## 9. Shared resources

`scan_budget.rs` reviewed: grants are returned on drop (also while unwinding); poisoned locks are
recovered; `workers × per_worker` cannot overflow (bounded by the descriptors left); waiting
requests are the callers' own threads (the GUI runs at most one scan per module); the capacity is a
snapshot of the descriptor limit, open descriptors and CPU affinity at first use — descriptors the
application opens later outside the budget are covered by the 128-descriptor reserve, and running
out shows as reported partial rows, not a crash (Phase 2 limits test). No new controller was
added: no reproducible risk justified one.

New test `mixed_modules_share_one_budget_and_give_the_sequential_answers`: Treemap, Large & Old
Files and Duplicate Finder (discovery and hashing) twice each at the same time, descriptor limits
256 and 1024 in child processes — every result equals its sequential answer and the workers in use
never exceed the capacity. The engine budget counts walk and hash workers; the application's total
thread count is higher (GUI, renderer, one caller thread per running scan): host peak 20 threads
during a Treemap scan with 8 workers, 19 while Duplicate Finder and Large & Old Files ran in the
background of the window.

## 10. Storage

**Real:** NVMe only (host and VM images). **Simulated** (QEMU drive throttling on a dedicated data
disk, `cache=none`, guest-cold after unmount and mount, 100K entries, 3 runs; *not* SATA or
rotating hardware — QEMU's limits are a token bucket and do not model seek time):

| Profile | Treemap 88c78e7 | Engine 1 worker | 2 workers | 4 workers | Large Files sequential → engine (4) |
|---|---|---|---|---|---|
| unthrottled | 2 645 ms | 2 825 ms | 1 143 ms | 899 ms | 1 141 → 349 ms |
| 20 000 IOPS, 500 MB/s ("SATA-like") | 2 682 ms | 2 326 ms | 1 432 ms | 1 045 ms | 1 332 → 638 ms |
| 150 IOPS, 150 MB/s ("HDD-like") | 123.4 s | 123.4 s | 123.4 s | 123.4 s | 57.6 → 57.6 s |

Results (bytes) identical in every run. At 150 IOPS the rate limit dominates and concurrency neither
helps nor hurts; whether it would hurt on a real rotating disk (seeks) is **not known** — no such
device was tested.

## 11. Filesystem and distribution verification

For candidate `bc68721`:

| Check | Result |
|---|---|
| Filesystem VM, engine parity: ext4, Btrfs (zstd), XFS, Btrfs subvolumes + snapshots + reflinks, inside a subvolume, bind mounts + tmpfs inside, tmpfs, OverlayFS, vfat, exFAT, NTFS3 | 11 / 11 pass |
| Filesystem VM, module parity (Large & Old Files and Duplicate Finder digests, `size_of` bytes) on ext4, Btrfs, XFS, vfat, exFAT, NTFS3 | 18 / 18 pass |
| Walks under concurrent creation, rename and removal | 20 / 20 ended, 0 crashed, 0 hung |
| Distribution containers: Ubuntu 24.04, 22.04, Debian 12, Fedora, openSUSE Tumbleweed, Leap 15.6, Arch — build, 638 tests, package inventory | 7 / 7 pass |
| Packages built from the branch: deb, rpm, Arch, AppImage, archive | 5 / 5 |
| Package lifecycle in containers (install, launch, upgrade, uninstall) | 8 / 8 pass |
| Desktop VMs (real window): GNOME Wayland, GNOME X11, Fedora GNOME Wayland, Plasma Wayland (4 vCPU), Plasma Wayland (2 vCPU, 2 GiB) | 5 / 5 ran (section 4); measured on `5f6f14c` with the policy selected explicitly — `bc68721` only makes it the default |

Btrfs, mount and snapshot semantics are unchanged (BTRFS-SUBVOLUMES.md); the fixture flush
(`syncfs`) is used only in tests that compare two measurements, never in production scans.

## 12. Default backend per module

All seven migrated modules: **adaptive engine** (`scan_engine::adaptive_backend`): the engine with
half the available CPUs (at most eight) on machines with four or more CPUs, the sequential walk
below. Smart Downloads: unchanged. `TUXMAID_SCAN_ENGINE=sequential` forces the sequential walks
(tested: workspace passes with it).

| Gate condition | Treemap | Large & Old Files | Duplicate Finder | Smart Clean, Project Purge, Developer Storage, Browser Privacy |
|---|---|---|---|---|
| Equivalent results | yes (differential tests, 11 filesystems) | yes (digests) | yes (digests, full SHA-256 only) | yes (digests; same `size_of` rules) |
| No safety regression | yes | yes | improved (section 8) | yes |
| Meaningful speedup | 6.6× | 8.4× | 10.2× | 5.6–7.9× |
| Memory | lower | equal | +8 % over sequential | equal |
| GUI responsiveness | measured, section 4 | measured (background load) | measured (background load); view fixed | same engine walk as the Treemap, which was measured; these views do not stream rows |
| Cancellation | 5–23 ms | tested | tested (also while hashing) | `size_of` cancels to 0 |
| Resource limits | descriptor matrix, mixed test | mixed test | mixed test | budget-shared |
| Sequential fallback | tested | tested | tested | tested |

## 13. Tests and CI

| Gate | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo test --workspace --locked`, `TUXMAID_SCAN_ENGINE` unset / `=sequential` / `=parallel` | 638 passed, 0 failed, 37 ignored (as on main) — each |
| `cargo build --release --workspace --locked` | pass |
| `cargo deny check` (in an unprivileged container; not installed on the host) | advisories, bans, licenses, sources ok (one unused license allowance warned) |
| Isolated runner (bubblewrap: read-only host, empty /home) | 638 passed, 0 failed |
| CI on every push of this phase (fmt, clippy, tests, `cargo deny`) | success, through `bc68721` |

New tests this phase: 8 hashing-safety tests, mixed-modules budget test, worker-policy test,
hash-pool panic test (Phase 2 review), keeper-order and progress tests adapted; none weakened.

## 14. Remaining blockers and risks

1. Owner decision to merge; human acceptance of 0.1.0-beta.2 is still pending.
2. Not tested: physical SATA SSD and rotating disks (only throttled virtual disks), discrete or
   other GPUs, ARM. On a rotating disk, concurrent walks could cost seeks; no data either way.
3. Fedora GNOME (4 vCPU, software rendering) shows slightly more long frames with the engine
   (0.34 % vs 0.03 %, none over 100 ms); within the targets, but not identical to sequential.
4. Known, documented, unchanged: a live filesystem is not an atomic snapshot (renames across rows
   or new hard links mid-scan can be counted twice); the budget's capacity is a snapshot at first
   use; on glibc only, freed worker memory is returned with `malloc_trim`.
5. The datasets (`build/datasets`, about 35 GB) are kept until the owner approves their removal.

## 15. Merge-readiness

| | |
|---|---|
| Correctness | identical results everywhere compared (11 filesystems, 7 modules, 3 engine settings) |
| Safety | unchanged rules; hashing made stricter; no new privilege; host protections kept |
| Performance | 4.8–10× faster per module on this host; 2.2–2.4× in 4-vCPU guests |
| Responsiveness | targets met on 4+ CPUs in every tested desktop; sequential below |
| Memory | at or near the sequential level in every module |
| Rollback | `TUXMAID_SCAN_ENGINE=sequential`, tested |
| Verdict | **ready for the owner's review; not merged, tagged or released** |

