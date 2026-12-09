# Scanning engine: how to reproduce every number

Branch `feat/native-parallel-scan-engine`. Nothing here is shipped: the harness lives in
`bench/scanbench`, its own Cargo workspace.

## 1. Build the two harnesses

```sh
# The frozen baseline: the release candidate's code (88c78e7), in a separate worktree.
git worktree add --detach ../tuxmaid-baseline 88c78e7
cp -r bench/scanbench ../tuxmaid-baseline/bench/
(cd ../tuxmaid-baseline/bench/scanbench && cargo build --release)
cp ../tuxmaid-baseline/bench/scanbench/target/release/scanbench build/scanbench-baseline-88c78e7

# This branch, with the engine.
(cd bench/scanbench && cargo build --release --features engine)
```

Both use the product's release profile (thin LTO, 4 codegen units) and the same compiler.

## 2. Datasets

```sh
B=bench/scanbench/target/release/scanbench
for n in 1000 10000 100000 500000 1000000; do
    $B gen --out build/datasets/d$n --seed 42 --entries $n     # refuses an existing directory
done
sync
bench/scanbench/remove-dataset.sh build/datasets/d1000         # removes only below build/datasets
```

Seed 42 always builds the same tree; the manifest next to each dataset records what it holds.
`--max-bytes` (default 8 GiB) stops the generator before it exceeds a disk budget; `--plain`
leaves out symlinks, hard links and special files (FAT, exFAT, NTFS).

## 3. Benchmarks (warm page cache, this machine)

```sh
python3 bench/scanbench/bench.py run --out build/results/warm.jsonl \
    --datasets d1k,d10k,d100k --repeat 30 \
    --case OLD:treemap-legacy --case NEW:treemap-parallel:8
python3 bench/scanbench/bench.py summary build/results/warm.jsonl
```

A case is `OLD|NEW:backend[:threads[:meta|enum]]` or `EXEC:fd|find|du`. Backends:
`treemap-legacy` (the Storage Treemap's own measurement: immediate listing + `measure_sizes`),
`treemap-parallel` (the same with the engine), `engine` (the engine over the root's
subdirectories), and the references `walkdir`, `stdpar`, `ignore`, `jwalk`. Every repetition runs
every case once, in rotated order; every run is kept.

Cancellation latency: add `--cancel-after 50` (the harness cancels after 50 ms and reports the
time until the call returned).

## 4. Real filesystems and guest-cold timing (disposable VM)

```sh
scripts/test-scan-engine.sh            # ext4, Btrfs, XFS, tmpfs, OverlayFS, FAT, bind mounts, churn
```

Everything is created and mounted inside the guest (`scripts/vm/inner-scan-engine.sh`). The
"cold" runs follow an unmount and remount of the filesystem in the guest; the host may still have
the image in its page cache, so they are labelled guest-cold.

## 5. Syscall counts

`strace` is not installed on this machine. The counts come from an unprivileged, throwaway
container with the dataset mounted read-only (`docker run --rm … archlinux:latest`, `strace -c -f`
under `setpriv --reuid=1000`); see the final report for the exact command.

## Rollback

The Storage Treemap uses `MeasureBackend::for_application()`: `TUXMAID_SCAN_ENGINE=sequential`
or `=parallel` overrides the default without a rebuild, and `MeasureBackend::application_default`
is the one line that chooses the default.
