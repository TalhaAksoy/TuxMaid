#!/bin/sh
# Runs as root inside the disposable test VM: reproduces the bind-mount parity case of
# inner-scan-engine.sh alone, with exit codes and error output (scripts/test-scan-engine.sh debug).
set -u
B=/payload/bin/scanbench
img=/var/tmp/scan-images
mnt=/mnt/scan
mkdir -p "$img" "$mnt/ext4"
useradd -m -u 1000 tester >/dev/null 2>&1 || true
truncate -s 1G "$img/ext4.img" && mkfs.ext4 -q -F -N 300000 "$img/ext4.img"
mount -o loop "$img/ext4.img" "$mnt/ext4" && chown tester:tester "$mnt/ext4"
su tester -s /bin/sh -c "$B gen --out $mnt/ext4/other --seed 7 --entries 3000" >/dev/null
r=$mnt/ext4/mounts
mkdir -p "$r/src" "$r/bound-inside" "$r/bound-outside" "$r/tmp"
chown -R tester:tester "$r"
su tester -s /bin/sh -c "$B gen --out $r/src/data --seed 42 --entries 2000" >/dev/null
for step in none inside outside tmpfs; do
    case $step in
        inside) mount --bind "$r/src" "$r/bound-inside" ;;
        outside) mount --bind "$mnt/ext4/other" "$r/bound-outside" ;;
        tmpfs) mount -t tmpfs -o size=16m tmpfs "$r/tmp" ;;
    esac
    out=$(su tester -s /bin/sh -c "RUST_BACKTRACE=1 $B parity --root $r --threads 1,4 --repeat 2" 2>&1)
    echo "STEP $step exit=$? output=$out"
done
grep -E " $r" /proc/self/mountinfo
exit 0
