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
# exFAT and NTFS3 tools for the guest, if scripts/vm/fetch-test-packages.sh fetched them.
if ls build/vm/test-pkgs/*.pkg.tar.zst >/dev/null 2>&1; then
    mkdir -p "$stage/pkgs"
    cp build/vm/test-pkgs/*.pkg.tar.zst "$stage/pkgs/"
fi
case "${1:-}" in
    debug) cp scripts/vm/inner-scan-debug.sh "$stage/run.sh" ;;
    # Simulated storage (scripts/vm/inner-scan-storage.sh): one boot per profile, each with a
    # rate-limited data disk. These are QEMU throttling limits, not real SATA or rotating disks.
    storage)
        cp scripts/vm/inner-scan-storage.sh "$stage/run.sh"
        status=0
        for profile in ${STORAGE_PROFILES:-unthrottled sata-like:throttling.iops-total=20000,throttling.bps-total=500000000 hdd-like:throttling.iops-total=150,throttling.bps-total=150000000}; do
            name=${profile%%:*}
            throttle=""
            [ "$name" = "$profile" ] || throttle=${profile#*:}
            echo "== storage profile $name ${throttle:-(no limit)}"
            echo "$name" > "$stage/profile"
            TUXMAID_VM_DATA_DISK=6G TUXMAID_VM_DATA_THROTTLE=$throttle \
                scripts/vm/run-test-vm.sh "$stage" 10800 || status=1
        done
        exit $status
        ;;
    *) cp scripts/vm/inner-scan-engine.sh "$stage/run.sh" ;;
esac
scripts/vm/run-test-vm.sh "$stage" 5400
