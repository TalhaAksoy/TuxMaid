#!/bin/sh
# Check the parallel Storage Treemap walk on real filesystems inside a disposable virtual machine
# (scripts/vm/inner-scan-engine.sh): ext4, Btrfs (compression, subvolumes, snapshots, reflinks),
# XFS, tmpfs, OverlayFS, FAT, bind mounts and a separate mount inside the measured directory,
# changes during the walk, and guest-cold timings. Nothing is mounted on this machine.
#
#   scripts/test-scan-engine.sh          # the whole check
#   scripts/test-scan-engine.sh debug    # only the bind-mount case, with exit codes
#
# Needs bench/scanbench built with the engine (cargo build --release --features engine) and the
# frozen baseline harness at build/scanbench-baseline-88c78e7 (see docs/scan-engine/README.md).
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
new=bench/scanbench/target/release/scanbench
old=build/scanbench-baseline-88c78e7
[ -x "$new" ] && [ -x "$old" ] || { echo "build both harnesses first (docs/scan-engine/README.md)" >&2; exit 2; }
stage=$(mktemp -d "$root/build/scan-payload-XXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 130' INT TERM HUP
mkdir -p "$stage/bin"
cp "$new" "$stage/bin/scanbench"
cp "$old" "$stage/bin/scanbench-baseline"
echo "ROOT=$root" > "$stage/env"
case "${1:-}" in
    debug) cp scripts/vm/inner-scan-debug.sh "$stage/run.sh" ;;
    *) cp scripts/vm/inner-scan-engine.sh "$stage/run.sh" ;;
esac
scripts/vm/run-test-vm.sh "$stage" 5400
