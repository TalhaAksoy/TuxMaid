# Performance

Measured, not estimated. Re-measure on every release candidate and record the hardware.
`scripts/measure-performance.sh` reproduces every row marked "script" below.

## Reference system (2026-12-06)

ASUS ROG Strix G614JV laptop · Intel Core i7-13650HX (14 cores / 20 threads) · 31 GiB RAM ·
Intel UHD (Raptor Lake, primary) + NVIDIA RTX 4060 Laptop (offload, driver 620.85.02) ·
KIOXIA EXCERIA G2 NVMe · CachyOS, kernel 7.3.7-2-cachyos · KDE Plasma (Wayland) · Btrfs ·
TuxMaid 0.1.0-dev, `cargo build --release` (thin LTO).

The machine was not idle during these runs (builds and test containers were running); CPU figures
are the TuxMaid process's own `utime+stime`, which other load does not inflate, but wall-clock
figures such as start-up time carry that noise.

## Phase 4 certification (2026-12-07, beta candidate)

Same machine, **idle** (no builds or containers running). Script rows: commit e800d50. Test rows:
the working tree that was committed unchanged as 358300b (e800d50 plus the measurement tests; no
application code differs between the two). The
system swapped in about 27 MB during the short runs; the TuxMaid process itself had
`VmSwap` 0 throughout, so its resident figures are complete.

| Metric | Phase 3 baseline | Phase 4 | Method |
|---|---|---|---|
| Start-up to first frame, binary evicted from the page cache (6 runs) | ~200 ms | 331, 189, 182, 204, 182, 189 ms (first run highest) | script `startup` |
| Start-up, warm | — | 184–190 ms | script |
| Idle, Smart Clean tab | 0.00 % | 0.00 %, 84 MiB | script `idle` |
| Dashboard visible, 60 s | 0.35 % own | 0.32 % own + 0.25 % children, 81 MiB | script `dashboard` |
| Processes tab, 60 s | — | 0.32 %, 82 MiB | script |
| Packages tab, 60 s | — | 0.00 %, 83 MiB | script |
| **System Monitor, 30 min** (1 800 s, 2 s refresh) | 0.53 % (machine busy) | **0.31 % own + 0.15 % children**; VmRSS 80 → 81 MiB, flat from minute 4; VmSwap 0; VmHWM 81 MiB | script `monitor`, `MONITOR_SECONDS=1800` |
| **System Monitor, 60 min** (3 600 s), directly after | — | **0.31 % own + 0.15 % children**; VmRSS 81 MiB at every one of the 60 per-minute samples; VmSwap 0 | `MONITOR_SECONDS=3600` |
| Analyzer, synthetic tree | — | 763 000 files/s | `performance_tests` (ignored, on demand) |
| Analyzer cancellation latency | — | median 9.1 ms, max 9.7 ms | `performance_tests` |
| Storage treemap of the real home (484 GB) | — | 18.1 s; cancelling it 190 ms | `performance_tests`, read-only |
| Large files / Smart Clean scan of the real home | — | 0.5 s / 0.4 s (49 items) | `performance_tests`, read-only |
| Duplicates: 2 000 files, 500 MiB, 1 000 groups | — | 0.31–0.32 s (~1.6 GiB/s, warm page cache) | `performance_tests`, isolated home |
| Memory after 20 repeated scans | — | +1.2 MiB | `performance_tests` |
| Packages table with 20 000 rows | — | 0.28 ms per frame | `performance_gui_tests` (headless) |
| Slowest first frame of any view | — | 1.33 ms (Settings) | `performance_gui_tests` |
| Navigation through every view, 60 rounds | — | 26 984 → 30 664 KiB in steps (caches filling), flat over the last 10 rounds | `performance_gui_tests` |

**Discrete GPU:** the NVIDIA GPU (01:00.0) was already `active` before TuxMaid started, in every
run, because of other clients on this desktop. Whether TuxMaid lets a sleeping dGPU stay asleep
was therefore **not observed** in Phase 4; the earlier evidence is that the release binary opens
no NVIDIA library or device node (table below) and queries no runtime-suspended GPU.

## Phase 5: cost of the S6 fix (2026-12-07)

A permanent folder removal now records every entry when the operation is staged and moves each
name to a private name before removing it (see SECURITY.md, invariant 7). Measured on the
reference system with a release build: a folder of 1 000 subfolders × 100 one-byte files
(101 000 entries), three runs each, same code before (dae5a77) and after, warm page cache.

| | before (dae5a77) | after | change |
|---|---|---|---|
| Recording the tree at staging, Btrfs | — | 70–71 ms | new step |
| Recording the tree at staging, tmpfs | — | 72–75 ms | new step |
| Removing the folder, Btrfs (`/home`) | 963–984 ms | 1 858–1 869 ms | about 1.9× |
| Removing the folder, tmpfs | 267–268 ms | 475–477 ms | about 1.8× |
| Memory of the recorded tree | — | about 4–8 MiB per 100 000 entries (RSS delta) | freed after the operation |

In ae36fce the recording ran when the review was opened, on the interface thread: about 0.7 µs
per entry with a warm cache. Since the pre-beta polish it runs on a cancellable worker (see
"Review preparation" below), so the window no longer pauses. A folder with more than
4 000 000 entries is refused at review. Scans, monitoring and start-up are unchanged (no code on
those paths changed); they were not measured again.

## Review preparation (pre-beta polish, 3c067e1, 2026-12-08, idle machine)

Staging a permanent folder removal records every entry below the folder (S6). Measured with the
ignored test `review_preparation_time_for_large_folders` on synthetic trees in a temporary
directory (`/tmp`, tmpfs), warm cache, one run:

| Entries recorded | Time |
|---|---|
| 10 010 | 7 ms |
| 100 100 | 69 ms |
| 200 200 | 139 ms |
| 500 500 | 373 ms |

The same measurement on Btrfs (`/home`) before the change gave 7, 65, 132 and 352 ms. On ae36fce
this ran on the interface thread, so a large cache paused the window for that long (longer with a
cold cache, which was not measured: dropping the page cache needs root on this machine). Since
the polish Smart Clean, Developer Storage and Browser Privacy stage on a worker; the window keeps
drawing, a "Preparing the review…" dialog with Cancel appears after 150 ms, and Cancel stops the
walk at the next folder. The recording itself is unchanged apart from that check, so its cost is
the same.

## Pre-beta polish re-run on 3c067e1 (2026-12-08, idle machine)

| Metric | ae36fce | 3c067e1 |
|---|---|---|
| Analyzer, synthetic tree (200 000 files) | 702 000 files/s (285 ms) | 712 000 files/s (281 ms) |
| Analyzer cancellation latency (7 runs) | median 10.1 ms, max 10.5 ms | median 9.5 ms, max 9.6 ms |
| Treemap of the real home | 24.3 s (505 GB); cancel 188 ms | 23.7 s (506 GB); cancel 186 ms |
| Large & old files / Smart Clean scan of the real home | 0.4 s / 0.4 s (53 items) | 0.4 s / 0.4 s (53 items) |
| Duplicates, 2 000 files, 500 MiB | 0.30 s | 0.31 s |
| Memory after 20 repeated scans | +1.2 MiB | +1.2 MiB |
| Packages table, 20 000 rows | 0.29 ms per frame | 0.28 ms per frame |
| Slowest first frame of a view | 1.47 ms (Settings) | 1.55 ms (Settings) |
| Navigation through every view, 60 rounds | 23 760 → 29 792 KiB | 22 528 → 29 696 KiB; 29 484 KiB from round 10 to 50 |

The scans did not change in the polish; the views changed only on windows smaller than their
layout (a scroll area, tighter padding, narrower table columns). The differences are within
run-to-run variation. The long monitoring runs and start-up were not repeated. (An intermediate
run on ab381c5 gave the same figures within noise.)

## Phase 5 re-run on ae36fce (2026-12-07, idle machine)

| Metric | Phase 4 | Phase 5 (ae36fce) |
|---|---|---|
| Analyzer, synthetic tree (200 000 files) | 763 000 files/s | 702 000 files/s (285 ms) |
| Analyzer cancellation latency (7 runs) | median 9.1 ms, max 9.7 ms | median 10.1 ms, max 10.5 ms |
| Treemap of the real home | 18.1 s (484 GB); cancel 190 ms | 24.3 s (505 GB); cancel 188 ms |
| Large & old files / Smart Clean scan of the real home | 0.5 s / 0.4 s | 0.4 s / 0.4 s (53 items) |
| Duplicates, 2 000 files, 500 MiB | 0.31–0.32 s | 0.30 s |
| Memory after 20 repeated scans | +1.2 MiB | +1.2 MiB |
| Packages table, 20 000 rows | 0.28 ms per frame | 0.29 ms per frame |
| Slowest first frame of a view | 1.33 ms (Settings) | 1.47 ms (Settings) |
| Navigation through every view, 60 rounds | 26 984 → 30 664 KiB, flat over the last 10 rounds | 23 760 → 29 792 KiB; 29 240 KiB from round 10 to 40 |

No code on the scan, monitoring, rendering or start-up paths changed in Phase 5 except the status
banner's text; the differences are within run-to-run variation of this machine (the home folder
also grew by 21 GB). An intermediate run on d1ef7ae showed a 2.6 MiB step in the last navigation
rounds that did not recur. The long monitoring runs and start-up were not repeated.

## eframe/egui 0.31 → 0.38 upgrade (same machine, same script, minutes apart)

| Metric | eframe 0.31 / wgpu 24 | eframe 0.38 / wgpu 30 |
|---|---|---|
| Cold start → first frame saved and window closed (6 runs) | 193, 194, 199, 203, 209, 269 ms | 203, 207, 213, 214, 215, 219 ms |
| Idle CPU, Smart Clean tab, 30 s | 0.00 % | 0.00 % |
| CPU, Dashboard visible (2 s refresh), 60 s | 0.33 % own + 0.20 % children (`nvidia-smi`) | 0.35 % own + 0.20 % children |
| Resident memory (VmRSS / VmHWM) | 76–78 / 78–86 MiB | 80–82 / 80–87 MiB |
| NVIDIA library or `/dev/nvidia*` opened by the release binary | none | none (Intel `renderD128`, `libvulkan_intel` only) |

The differences are within run-to-run noise except memory, which is 2–6 MiB higher on 0.38.

## Earlier results (0.31, still representative)

| Metric | Target | Measured | Method |
|---|---|---|---|
| CPU, Dashboard at 1 s refresh (before tuning) | — | 0.63 % own + 0.77 % children | led to the 2 s default and a 5 s floor for `nvidia-smi` |
| Smart Clean scan of a real home | no UI freeze | completes in < 4 s on a worker thread; the UI stays interactive | capture 4 s after launch shows completed results |
| `nvidia-smi` query cost | — | 19 ms wall per call (20 calls) | only while the dGPU is already awake and a monitoring tab is visible |
| Package inventory (pacman, 1 472 packages) | — | 0.57 s including `pacman -Qdtq` and the 13.4 GiB cache measurement | `package_inventory_tests` on the host |

## Long monitoring run

| Metric | Measured | Method |
|---|---|---|
| CPU, System Monitor tab visible for 30 minutes (1 800 s, 2 s refresh) | **0.53 % own + 0.25 % children** (`nvidia-smi`; the dGPU was awake throughout because of other clients) | script, `MONITOR_SECONDS=1800 scripts/measure-performance.sh monitor`, eframe 0.38 build |
| Memory over the same 30 minutes | peak resident (VmHWM) **77 MiB**, the same as right after start-up; resident at the end 15 MiB | `/proc/<pid>/status` |

*Superseded by the Phase 4 idle-machine runs above (30 and 60 minutes, flat memory, no swap).*

The memory row is weaker evidence than it looks. During this run, container builds put the machine
under memory pressure and into swap. The end-of-run resident size (15 MiB) therefore reflects pages
the kernel swapped out, not a smaller process. Swapped memory was not recorded. The 77 MiB peak
shows the process never became resident beyond its start-up size, but growth that went straight to
swap would not show in it. `scripts/measure-performance.sh` now also records `VmSwap`. A clean
leak check needs a re-run on an idle machine.

## Design choices that keep it light

- Sampling is driven by the visible tab; nothing is sampled when no monitoring view is shown.
- History buffers are fixed at 120 points per series.
- GPU metrics: runtime-PM status first; `nvidia-smi` at most every 5 s; nothing on a sleeping GPU.
- The renderer requests the low-power adapter and hides an offload NVIDIA GPU on hybrid laptops.
- One bounded worker channel (256) drained at most 64 messages per frame.
- Long lists (services, packages) are virtualised: only visible rows are laid out.

## Not yet measured

- 60 FPS interaction under load, large-directory treemap scans (> 1 M files), scan cancellation
  latency, X11 and GNOME sessions, other hardware. Do not assume targets hold there until measured.
