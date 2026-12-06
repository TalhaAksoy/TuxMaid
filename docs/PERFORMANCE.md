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
