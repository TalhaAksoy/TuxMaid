# Native parallel scanning engine — report (2026-12-09)

Branch `feat/native-parallel-scan-engine` (experimental; not merged, not tagged, not released).
Baseline: `88c78e7` (the 0.1.0-beta.2 line). Raw results: [results/](results/); how to reproduce:
[README](README.md); upstream research: [UPSTREAM](UPSTREAM.md).

> **Phase 2** (budget, descriptor limits, memory, every module, the real window, exFAT/NTFS3):
> [REPORT-PHASE2](REPORT-PHASE2.md). This file is the Phase 1 record and is not updated.

## Verdict

**Engine: EXPERIMENTAL.** Every target that was measured was met, on this machine and in the
VM, with no correctness difference found. The Storage Treemap keeps the **sequential walk as its
default**: the interface's responsiveness and the whole application's CPU while a measurement runs
were not measured in a real window, so switching the default is the owner's decision (one line,
or `TUXMAID_SCAN_ENGINE=parallel` to try it without a rebuild). **Application: unchanged, BETA
CANDIDATE** (0.1.0-beta.2; human acceptance pending). Nothing here changes the release.

## What was built

- `crates/tuxmaid-core/src/scan_engine.rs`: a read-only, bounded, parallel walk over TuxMaid's
  descriptor-anchored directories (`fs_ops::AnchoredDirectory`): every directory opened from its
  parent's descriptor with `O_NOFOLLOW`, identity compared, one device, depth limit 96, each inode
  counted once by the lowest-ranked row (deterministic), partial rows as lower bounds,
  cancellation an error. Scoped worker threads; a small shared queue (2 per worker) that a worker
  only pushes to while it has room — a push never blocks, queued descriptors stay bounded; rows
  opened lazily by the worker that starts them; a process-wide worker budget; directories read
  with `getdents64` from the freshly opened descriptor.
- Integrated into **one module: the Storage Treemap** (`IncrementalAnalyzer::measure_sizes_with`,
  `MeasureBackend`), behind a selector whose default is the sequential walk. Same row checks and
  issue texts; every row's identity compared before and after; a failed parallel walk returns its
  error and is never mixed with sequential results.
- **Not migrated, not measured:** Smart Clean (targeted cache locations), Large & Old Files and
  Duplicate Finder (walk whole user roots with `walkdir` by path), Smart Downloads, Project Purge,
  Developer Storage, Browser Privacy. Migrating them is a separate, measured step each.
- Worker count: `min(8, cores − 1)` (one core left for the interface), lowered further so the
  descriptors a walk can hold (workers × (depth + 4)) fit under the process's descriptor limit;
  with a low limit it is 1, like the sequential walk. Concurrent engine walks share one
  process-wide worker budget (duplicate hashing starts no threads of its own).
- No backend from crates.io: `ignore` (and so fd), jwalk and walkdir 2 open directories by path;
  walkdir 3 is anchored but sequential ([UPSTREAM](UPSTREAM.md)). No new product dependency.

## Environment

| | |
|---|---|
| CPU | Intel Core i7-13650HX, 14 cores (6 P + 8 E), 20 threads, governor `powersave` |
| RAM | 31 GiB |
| Storage | KIOXIA EXCERIA G2 NVMe SSD (`/home`) |
| Filesystem | Btrfs, `noatime,compress=zstd:1,ssd,discard=async,space_cache=v2` |
| OS / kernel | CachyOS, Linux 7.3.7-2-cachyos |
| Rust | rustc 1.100.1, release profile of the product (thin LTO, 4 codegen units) for both builds |
| VM | Arch Linux, Linux 7.3.7-arch1-1, 4 vCPU, 3.9 GiB, images on a qcow2 overlay |
| Datasets | seed 42 — 735 / 9 836 / 99 984 / 499 984 / 999 984 / 4 999 984 entries (manifests in results/) |

Warm = the dataset was just read (page cache warm), interleaved runs, one process per run.
Guest-cold = in the VM, right after the filesystem was unmounted and mounted again (the host may
still have cached the image file, so this is not a true device-cold measurement).

## Storage Treemap, old vs new (allocated bytes identical in every run)

Warm, this machine, new engine with 8 workers. Speedup = old median / new median; time reduction
= (old − new) / old. Every harness process grows its descriptor table before the timer starts
(the application pays that once per session; without it the first harness charged the old walk
about 9 ms per run on small trees — an artifact found in review and corrected here).

| Dataset | Runs | Old median (p95) | New median (p95) | Speedup | Time reduction | Old peak RSS | New peak RSS |
|---|---|---|---|---|---|---|---|
| 1K | 30 | 2.2 ms (2.5) | 1.3 ms (1.6) | 1.7× | 40.9 % | 17.5 MiB | 17.5 MiB |
| 10K | 30 | 12.9 ms (14.2) | 3.2 ms (3.5) | 4.0× | 75.2 % | 17.5 | 17.5 |
| 100K | 30 | 123.3 ms (128.5) | 21.9 ms (23.1) | 5.6× | 82.2 % | 17.5 | 17.5 |
| 500K | 20 | 599.8 ms (688.8) | 95.5 ms (101.5) | 6.3× | 84.1 % | 17.7 | 17.7 |
| 1M | 20 | 1217.8 ms (1425.1) | 193.3 ms (196.7) | 6.3× | 84.1 % | 28.6 | 17.7 |
| 5M | 5 | 6629.9 ms | 960.0 ms | 6.9× | 85.5 % | 207.2 | 17.6 |

5M was measured with the first harness (5 runs; the descriptor-table cost is negligible at that
size). The old walk had outliers (1M max 4.5 s, 500K max 2.0 s); they are kept in the raw data.
Memory reduction at 1M: 38 %; at 5M: 91 % (the old walk kept every inode in a set; the new one
keeps only inodes with more than one name). Of the 1M gain, about 15 % comes from the sequential
changes alone (one worker: 1131 → 960 ms) and the rest from parallelism.

Guest-cold and warm in the VM (200K entries, 4 workers, 5 runs each):

| Filesystem | Cache | Old | New | Speedup | Read from disk (both) |
|---|---|---|---|---|---|
| ext4 | guest-cold | 790.9 ms | 273.6 ms | 2.9× | 190 MiB |
| Btrfs (zstd) | guest-cold | 692.1 ms | 259.5 ms | 2.7× | 93 MiB |
| XFS | guest-cold | 527.3 ms | 179.3 ms | 2.9× | 116 MiB |
| ext4 | warm | 241.1 ms | 58.2 ms | 4.1× | – |
| Btrfs (zstd) | warm | 231.2 ms | 59.7 ms | 3.9× | – |
| XFS | warm | 195.2 ms | 44.6 ms | 4.4× | – |

## Backends on the same 1M dataset (warm, 10 runs)

Metadata-rich (sizes, each inode once, one device, no symlink following):

| Scanner | Median | Peak RSS | User / sys CPU | Notes |
|---|---|---|---|---|
| Legacy Treemap (88c78e7) | 1353.5 ms | 28.7 MiB | 264 / 1093 ms | anchored, sequential |
| **Treemap with engine (8)** | **211.4 ms** | **17.8 MiB** | 274 / 1347 ms | anchored, parallel |
| engine alone (8) | 211.3 ms | 17.8 MiB | 268 / 1351 ms | anchored |
| std, 8 threads by path | 343.9 ms | 75.0 MiB | 440 / 1916 ms | not anchored |
| ignore 0.4.35, 8 threads | 365.0 ms | 113.3 MiB | 631 / 1853 ms | not anchored |
| walkdir 2.5.1 | 1721.8 ms | 28.8 MiB | 287 / 1443 ms | not anchored |
| jwalk 0.8.1, 8 threads | 1290.3 ms | 276.5 MiB | 874 / 2227 ms | not anchored, ordered output |
| GNU du -sx | 1177.3 ms | 3.3 MiB | 152 / 1024 ms | external reference |

Enumeration only (names and types; no sizes) — not comparable with the table above:

| Scanner | Median | Peak RSS |
|---|---|---|
| engine (8) | 143.1 ms | 17.4 MiB |
| fd 10.5.2 (`-HI --one-file-system`) | 151.9 ms | 80.4 MiB |
| ignore (8) | 162.3 ms | 17.4 MiB |
| jwalk (8) | 242.8 ms | 67.7 MiB |
| std by path (8) | 254.5 ms | 17.4 MiB |
| walkdir | 712.2 ms | 17.4 MiB |
| GNU find -xdev | 734.9 ms | 3.6 MiB |

## Lower-level differences (1M entries unless stated)

| Metric | Before | After | Difference |
|---|---|---|---|
| Syscalls, 100K (strace -c, container) | 296 963 | 201 294 (1 worker), 204 478 (8; 9 663 of them futex) | −32 %: fcntl 54 699 → 6, close 38 181 → 19 370 |
| newfstatat / statx / openat, 100K | 100 026 / 19 087 / 19 949 | unchanged | each still required by the anchored rules |
| Peak RSS | 28.7 MiB | 17.7 MiB | −38 % (5M: 207 → 17.6 MiB, −91 %) |
| User CPU | 267 ms | 277 ms | +4 % |
| System CPU | 887 ms | 1209 ms | +36 % (parallel walkers contend in the kernel) |
| Time to first measured row | 121.9 ms | 38.7 ms | −68 % (1K: 0.2 → 0.5 ms, thread start) |
| Cancellation latency (cancel at 50 ms, 30 runs) | p95 0.11 ms | p95 2.16 ms, max 4.87 ms | well under the 250 ms target |
| Threads (sampled peak) | 1 | 9 (8 workers + caller) | bounded |
| Open descriptors (sampled peak) | 94 | 146 | bounded: workers × (depth + 4), capped by the limit |
| Disk bytes read (guest-cold) | identical | identical | – |
| `tuxmaid` binary | 27 901 784 B | 28 072 072 B | +170 KiB (+0.6 %) |

Thread scaling, 1M (10 runs each): 1 → 1015 ms, 2 → 544, 4 → 309, 6 → 236, 8 → 217,
12 → 184, 16 → 176, 20 → 169 ms; system CPU 857 → 2425 ms. Default: `min(8, cores − 1)`.
`getdents64` A/B (1M, 8 workers, 20 runs): 209.0 → 178.0 ms median, system CPU 1344 → 1107 ms.

The new walk uses more total CPU (system CPU +36 % on 1M) for a much shorter time; the interface
keeps one core free. Whole-application idle CPU is unchanged by construction (the engine has no
thread outside a measurement) but was not re-measured.

## Correctness

| Check | Result |
|---|---|
| Totals, every backend, 1K–5M datasets | identical allocated bytes in every run |
| Every existing measurement unit test, run again on the parallel walk (14) | pass |
| Row-by-row differential test (hard links across rows and to immediate files, unreadable dirs, symlink loops, FIFO, non-UTF-8 names, depth > 96, 300 rows), 1–16 workers × 15 | identical rows, states, sorted issues |
| A mutation (no inode ownership transfer) | caught by the differential test |
| VM parity (12 parallel runs each): ext4 200K, Btrfs 200K (zstd), XFS 200K, Btrfs subvolume + nested + ro/rw snapshots + reflinks, inside a subvolume, ext4 with same-device bind mounts (inside and from outside) and a tmpfs inside, tmpfs 50K, OverlayFS, FAT 10K | PASS (9/9) |
| exFAT, NTFS3 | BLOCKED: no mkfs tools in the test image (test runs have no network) |
| 20 walks while files are created, renamed and removed | 20 ended, 0 crashed, 0 hung |
| Eight 90-level rows under a 160-descriptor limit (child process) | identical to the sequential walk, no partial row |
| Whole workspace with `TUXMAID_SCAN_ENGINE=sequential`, `=parallel` and unset | 615 / 615 / 615 pass, 0 fail |

The descriptor cap could not be shown failing without it: while the queue has room a worker hands
each subdirectory on and closes its own descriptor, so even the low-limit test did not exhaust
descriptors uncapped. The cap is kept as an arithmetic guarantee (unit-tested).

The Btrfs policy is unchanged: a subvolume has its own device number and both walks skip it as
another filesystem, reporting why. Descending into subvolumes (with subvolume-aware inode
identity) would be a behaviour change and is left for an owner decision. Logical size, allocated
size and reclaimable space stay distinct (the Treemap shows allocated bytes; reflinked extents are
not resolved, as before). No atomic snapshot of a changing directory is claimed: identities are
compared before and after, as in the sequential walk.

## Security

- The engine only reads: no write, rename, unlink, chmod, snapshot, service or package call.
  Destructive steps keep their own revalidation; nothing they do trusts scan results.
- Anchoring is unchanged: `openat(parent, name, O_NOFOLLOW|O_DIRECTORY)`, identity comparison,
  no path re-resolution. Symlinks are never followed; loops cannot be entered.
- New `unsafe`: one `getdents64` syscall and the byte view of its buffer, with the parser in safe
  code that checks every length (malformed records are errors; unit tests).
- Privileges, polkit and the helper are untouched. The application never runs as root.
- Remaining risks: same as the sequential walk (a replacement that is undone before the final
  identity check is not seen); bind mounts make the walk record every inode (more memory) by design.

## Tests and gates (final branch commit)

| Category | Total | Pass | Fail | Blocked | Skipped |
|---|---|---|---|---|---|
| Workspace unit + integration (`cargo test --workspace --locked`) | 652 | 615 | 0 | – | 37 ignored (as on main) |
| of which new for the engine | 28 | 28 | 0 | – | – |
| VM filesystem parity | 11 | 9 | 0 | 2 (exFAT, NTFS3) | – |
| VM churn (concurrent changes) | 20 | 20 | 0 | – | – |
| Benchmark runs recorded (results/*.jsonl) | 1060 | 1060 | 0 | – | – (du and find exit 1 on the dataset's unreadable directory, by design) |
| UI (real window) | – | – | – | NOT TESTED | – |
| Packaging / distribution containers / desktop VMs | – | – | – | NOT RE-RUN on the branch | – |

`cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -D warnings` and
`cargo build --release --workspace --locked` pass; CI runs on `feat/*` pushes (format, clippy,
tests, `cargo deny`). Distributions: CachyOS (host) and Arch Linux (VM) only; Ubuntu, Debian,
Fedora and openSUSE were not tested with the engine.

Code: `crates/` +1999 / −67 lines (new `scan_engine.rs` 938, `analyzer.rs` +563 of which most are
tests, `fs_ops.rs` +263, `app.rs` 3); `bench/`, `scripts/` and the docs +2405. No new dependency
in the product; the harness uses `ignore`, `jwalk` and `walkdir` in its own workspace.

## Leftovers on the build machine

`build/datasets` (27 GB of synthetic data; `bench/scanbench/remove-dataset.sh` removes it),
the baseline worktree `../tuxmaid-baseline` (detached at 88c78e7), the pushed branch.

## Rollback

The default is the sequential walk. `TUXMAID_SCAN_ENGINE=parallel` (or `=sequential`) selects a
walk at start-up (`MeasureBackend::from_setting`, unit-tested, and the whole workspace passes with
each value); `MeasureBackend::application_default` is the one line that picks the default.
