# Performance

Measured, not estimated. Re-measure on every release candidate and record the hardware.

## Reference system (2026-12-06)

ASUS ROG Strix G614JV laptop · Intel Core i7-13650HX (14 cores / 20 threads) · 31 GiB RAM ·
Intel UHD (Raptor Lake, primary) + NVIDIA RTX 4060 Laptop (offload, driver 620.85.02) ·
KIOXIA EXCERIA G2 NVMe · CachyOS, kernel 7.3.7-2-cachyos · KDE Plasma (Wayland) · Btrfs ·
TuxMaid 0.1.0-dev, `cargo build --release` (thin LTO).

## Results

| Metric | Target | Measured | Method |
|---|---|---|---|
| Cold start → first frame | < 2 s | 167–247 ms (6 runs) | Capture example with 0 ms delay: process start until the first viewport screenshot is saved and the window closes |
| Idle CPU, non-monitoring tab | < 1 % | 0.07 % | Release binary, Smart Clean tab after its scan finished, `utime+stime` delta over 30 s |
| CPU, Dashboard visible (2 s refresh, NVIDIA GPU awake) | — (live view) | 0.32 % own + 0.32 % children (`nvidia-smi`) | `utime+stime` and `cutime+cstime` over 60 s |
| CPU, Dashboard at 1 s refresh (before tuning) | — | 0.63 % own + 0.77 % children | same; led to 2 s default and a 5 s GPU floor |
| Resident memory | < 150 MiB | 78–83 MiB (`VmRSS`), peak 87 MiB after a Smart Clean scan | `/proc/<pid>/status` |
| NVIDIA device opened by TuxMaid's renderer | none | none (`/proc/<pid>/fd`, `/proc/<pid>/maps`) | before the fix: `/dev/nvidia0`, libEGL_nvidia mapped, 167 MB RSS (debug) |
| Smart Clean scan of a real home | no UI freeze | completes in < 4 s on worker thread; UI stays interactive | capture taken 4 s after launch shows completed results |
| `nvidia-smi` query cost | — | 19 ms wall per call (20 calls) | only run while the dGPU is already awake and a monitoring tab is visible |

## Design choices that keep it light

- Sampling is driven by the visible tab; nothing is sampled when no monitoring view is shown.
- History buffers are fixed at 120 points per series.
- GPU metrics: runtime-PM status first; `nvidia-smi` at most every 5 s; nothing on a sleeping GPU.
- The renderer requests the low-power adapter and hides an offload NVIDIA GPU on hybrid laptops.
- One bounded worker channel (256) drained at most 64 messages per frame.

## Not yet measured

- 60 FPS interaction under load, large-directory treemap scans (> 1 M files), X11 and GNOME
  sessions, other hardware. Do not assume targets hold there until measured.
