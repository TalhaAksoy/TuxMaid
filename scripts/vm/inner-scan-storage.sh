#!/bin/sh
# Simulated storage: runs as root inside the disposable test VM (scripts/test-scan-engine.sh
# storage). The dataset is generated on the run's own data disk (/dev/vdc, rate-limited by QEMU
# throttling per profile); every measurement starts after an unmount and mount of that disk, so
# the guest's cache is cold. The limits are QEMU's, not a real SATA SSD or rotating disk.
set -u
B=/payload/bin/scanbench
OLD=/payload/bin/scanbench-baseline
profile=$(cat /payload/profile 2>/dev/null || echo unknown)
mnt=/mnt/data
useradd -m -u 1000 tester >/dev/null 2>&1 || true
as_tester() { su tester -s /bin/sh -c "$1"; }
echo "guest kernel $(uname -r), $(nproc) CPUs, profile $profile"
[ -b /dev/vdc ] || { echo "RESULT FAIL no data disk"; echo "RESULT exit 1"; exit 1; }
mkfs.ext4 -q -F /dev/vdc
mkdir -p "$mnt"
mount /dev/vdc "$mnt"
chown tester:tester "$mnt"
started=$(date +%s)
as_tester "$B gen --out '$mnt/d100k' --seed 42 --entries 100000 > /dev/null 2>&1"
sync
echo "RESULT generated in $(( $(date +%s) - started )) s"
cold() { umount "$mnt" && mount /dev/vdc "$mnt"; }
for rep in 1 2 3; do
    for engine in "$OLD treemap-legacy 1" "$B treemap-parallel 1" "$B treemap-parallel 2" \
        "$B treemap-parallel 4" "$OLD largefiles 1" "$B largefiles-parallel 4"; do
        set -- $engine
        cold
        echo "COLD $profile $rep $2:$3 $(as_tester "$1 run --backend $2 --root '$mnt/d100k' --threads $3")"
    done
done
umount "$mnt"
echo "RESULT exit 0"
exit 0
