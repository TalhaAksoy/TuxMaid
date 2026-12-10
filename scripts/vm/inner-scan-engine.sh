#!/bin/sh
# Runs as root inside the disposable test VM (scripts/vm/run-test-vm.sh), started by
# scripts/test-scan-engine.sh. Builds filesystem images inside the guest, mounts them only there,
# generates synthetic datasets on them as the unprivileged guest user tester (uid 1000), and
# checks that the parallel Storage Treemap walk measures every row exactly like the sequential
# one (scanbench parity). Then it times both walks right after the filesystem was unmounted and
# mounted again, which evicts its cached pages and inodes in the guest ("guest-cold": the host
# may still hold the image file in its own page cache), and again warm.
#
# Every line that matters starts with RESULT, PARITY, COLD or WARM, so the log can be filtered.
set -u
B=/payload/bin/scanbench
OLD=/payload/bin/scanbench-baseline
img=/var/tmp/scan-images
mnt=/mnt/scan
mkdir -p "$img" "$mnt"
useradd -m -u 1000 tester >/dev/null 2>&1 || true
echo "guest kernel $(uname -r), $(nproc) CPUs, $(free -m | awk '/Mem:/ {print $2}') MiB"
status=0

as_tester() { su tester -s /bin/sh -c "$1"; }

# parity NAME DIR [THREADS]
parity() {
    out=$(as_tester "$B parity --root '$2' --threads ${3:-1,2,4,8} --repeat 3" 2>&1)
    code=$?
    if [ $code -eq 0 ]; then echo "PARITY PASS $1 $out"; else echo "PARITY FAIL $1 $out"; status=1; fi
}

# The migrated modules on one tree, sequential against parallel (4 workers): Large & Old Files
# and Duplicate Finder (result digests of every reported path, size and group) and the size
# estimate of the cleanup scans (system::size_of, allocated bytes).
module_parity() { # LABEL DIR
    for m in largefiles dups; do
        a=$(as_tester "$B run --backend $m --root '$2' --threads 4" 2>&1 >/dev/null | grep DIGEST)
        b=$(as_tester "$B run --backend $m-parallel --root '$2' --threads 4" 2>&1 >/dev/null | grep DIGEST)
        if [ -n "$a" ] && [ "$a" = "$b" ]; then echo "MODULE PASS $1 $m $a"; else echo "MODULE FAIL $1 $m sequential=[$a] parallel=[$b]"; status=1; fi
    done
    a=$(as_tester "$B run --backend sizeof --root '$2'" | sed 's/.*"allocated_bytes":\([0-9]*\).*/\1/')
    b=$(as_tester "$B run --backend sizeof-parallel --root '$2' --threads 4" | sed 's/.*"allocated_bytes":\([0-9]*\).*/\1/')
    if [ -n "$a" ] && [ "$a" = "$b" ]; then echo "MODULE PASS $1 sizeof $a"; else echo "MODULE FAIL $1 sizeof sequential=$a parallel=$b"; status=1; fi
}

# gen DIR ENTRIES [--plain]
gen() {
    as_tester "$B gen --out '$1' --seed 42 --entries $2 --max-bytes 900000000 ${3:-}" >/dev/null 2>&1
}

make_fs() { # KIND SIZE -> mounted at $mnt/KIND, owned by tester
    kind=$1
    truncate -s "$2" "$img/$kind.img"
    case "$kind" in
        # One inode per 2 KiB: the 200 000-entry dataset plus the mount tests fit.
        ext4) mkfs.ext4 -q -F -i 2048 "$img/$kind.img" ;;
        btrfs) mkfs.btrfs -q -f "$img/$kind.img" ;;
        xfs) mkfs.xfs -q -f "$img/$kind.img" ;;
        vfat) mkfs.vfat "$img/$kind.img" >/dev/null ;;
        exfat) mkfs.exfat "$img/$kind.img" >/dev/null ;;
        ntfs3) mkfs.ntfs -Q -F "$img/$kind.img" >/dev/null 2>&1 ;;
    esac
    mkdir -p "$mnt/$kind"
    case "$kind" in
        btrfs) mount -o loop,compress=zstd "$img/$kind.img" "$mnt/$kind" ;;
        vfat|exfat) mount -o loop,uid=1000,gid=1000 "$img/$kind.img" "$mnt/$kind" ;;
        ntfs3) mount -t ntfs3 -o loop,uid=1000,gid=1000 "$img/$kind.img" "$mnt/$kind" ;;
        *) mount -o loop "$img/$kind.img" "$mnt/$kind" ;;
    esac
    chown tester:tester "$mnt/$kind" 2>/dev/null || true
}

# 1. ext4, Btrfs (zstd compression) and XFS with the full dataset (symlinks, hard links, sparse
#    files, FIFO, socket, non-UTF-8 names, an unreadable directory, a chain of 90 levels).
for kind in ext4 btrfs xfs; do
    make_fs $kind 2G
    gen "$mnt/$kind/d200k" 200000 || { echo "RESULT FAIL dataset generation on $kind"; status=1; }
    echo "RESULT dataset $kind $(cat "$mnt/$kind/d200k.manifest.json" | tr -d ' \n' | cut -c1-160)"
    sync
    parity "$kind-200k" "$mnt/$kind/d200k"
    module_parity "$kind-200k" "$mnt/$kind/d200k"
done

# 2. Btrfs: a subvolume, a nested subvolume, read-only and writable snapshots, reflinked copies.
#    Subvolumes have their own device number, so both walks skip them as another filesystem
#    (TuxMaid's policy since 0.1.0); parity checks they agree on that and on everything else.
b=$mnt/btrfs/subvols
mkdir -p "$b"
btrfs -q subvolume create "$b/sub"
btrfs -q subvolume create "$b/sub/nested"
chown -R tester:tester "$b"
gen "$b/sub/data" 5000
gen "$b/sub/nested/data" 3000
gen "$b/plain" 4000
btrfs -q subvolume snapshot -r "$b/sub" "$b/snap-ro"
btrfs -q subvolume snapshot "$b/sub" "$b/snap-rw"
as_tester "dd if=/dev/urandom of='$b/plain/big.bin' bs=1M count=32 status=none && cp --reflink=always '$b/plain/big.bin' '$b/plain/big-reflink.bin'"
sync
parity "btrfs-subvolumes-snapshots-reflinks" "$b"
parity "btrfs-inside-subvolume" "$b/sub"

# 3. Mounts inside the measured directory: a bind mount of the same filesystem (both walks must
#    count its inodes once; the parallel walk measures again with every inode recorded), a bind
#    mount from outside the directory, and a separate filesystem (skipped by both).
r=$mnt/ext4/mounts
mkdir -p "$r/src" "$r/bound-inside" "$r/bound-outside" "$r/tmp"
chown -R tester:tester "$r"
gen "$r/src/data" 8000
mount --bind "$r/src" "$r/bound-inside"
mount --bind "$mnt/ext4/d200k/cache" "$r/bound-outside"
mount -t tmpfs -o size=64m tmpfs "$r/tmp"
parity "ext4-bind-mounts-and-tmpfs-inside" "$r"
umount "$r/bound-inside" "$r/bound-outside" "$r/tmp"

# 4. tmpfs, OverlayFS and FAT (plain dataset: no symlinks, hard links or special files).
mkdir -p "$mnt/tmpfs" && mount -t tmpfs -o size=900m tmpfs "$mnt/tmpfs" && chown tester:tester "$mnt/tmpfs"
gen "$mnt/tmpfs/d50k" 50000
parity "tmpfs-50k" "$mnt/tmpfs/d50k"
mkdir -p "$mnt/ovl-upper" "$mnt/ovl-work" "$mnt/ovl"
mount -t tmpfs -o size=128m tmpfs "$mnt/ovl-upper"
mkdir -p "$mnt/ovl-upper/u" "$mnt/ovl-upper/w"
mount -t overlay overlay -o "lowerdir=$mnt/ext4/d200k/cache,upperdir=$mnt/ovl-upper/u,workdir=$mnt/ovl-upper/w" "$mnt/ovl"
parity "overlayfs" "$mnt/ovl"
make_fs vfat 512M
gen "$mnt/vfat/d10k" 10000 --plain
parity "vfat-10k" "$mnt/vfat/d10k"
module_parity "vfat-10k" "$mnt/vfat/d10k"
# exFAT and NTFS3: their mkfs tools are not in the test image and runs have no network. When
# scripts/test-scan-engine.sh finds the packages fetched by scripts/vm/fetch-test-packages.sh,
# they are on the payload and installed here, in this disposable guest only.
if ls /payload/pkgs/*.pkg.tar.zst >/dev/null 2>&1; then
    pacman -U --noconfirm /payload/pkgs/*.pkg.tar.zst > /var/tmp/test-packages.log 2>&1 \
        || echo "RESULT test packages not installed: $(tail -n 2 /var/tmp/test-packages.log | tr '\n' ' ')"
fi
for pair in exfat:mkfs.exfat ntfs3:mkfs.ntfs; do
    kind=${pair%%:*} tool=${pair#*:}
    if ! command -v $tool >/dev/null 2>&1; then
        echo "RESULT BLOCKED $tool is not in the test image (runs have no network)"
        continue
    fi
    make_fs $kind 512M
    if ! mountpoint -q "$mnt/$kind"; then
        echo "PARITY FAIL $kind could not be mounted"; status=1; continue
    fi
    gen "$mnt/$kind/d10k" 10000 --plain
    parity "$kind-10k" "$mnt/$kind/d10k"
    module_parity "$kind-10k" "$mnt/$kind/d10k"
done

# 5. Changes during the walk: one process creates, renames and removes files below the
#    dataset while the parallel walk measures it 20 times. Each run must end, either with a
#    listing or with a "changed while it was being measured" refusal; never a hang or a crash.
m=$mnt/ext4/d200k/cache
touch /tmp/churn
as_tester "i=0; while [ -e /tmp/churn ]; do mkdir -p '$m/churn'; echo x > '$m/churn/f\$i'; mv '$m/churn/f\$i' '$m/churn/g\$i'; rm -f '$m/churn/g\$i'; i=\$((i+1)); done" &
churn=$!
ended=0; crashed=0; hung=0
for i in $(seq 1 20); do
    as_tester "timeout 60 $B run --backend treemap-parallel --root '$mnt/ext4/d200k' --threads 8" >/dev/null 2>&1
    case "$?" in
        0) ended=$((ended + 1)) ;;
        124) hung=$((hung + 1)); echo "RESULT FAIL a walk under churn did not end within 60 s" ;;
        *) crashed=$((crashed + 1)); echo "RESULT FAIL a walk under churn exited abnormally" ;;
    esac
done
rm -f /tmp/churn; wait $churn 2>/dev/null
echo "RESULT churn runs=20 ended=$ended crashed=$crashed hung=$hung"
[ $hung -eq 0 ] && [ $crashed -eq 0 ] || status=1

# 6. Guest-cold and warm timing on ext4, Btrfs and XFS: old (88c78e7) and new walks alternate.
#    Remounting a filesystem evicts its cached pages, dentries and inodes in the guest.
umount "$mnt/ovl" "$mnt/ovl-upper" 2>/dev/null
remount() {
    umount "$mnt/$1"
    case "$1" in
        btrfs) mount -o loop,compress=zstd "$img/$1.img" "$mnt/$1" ;;
        *) mount -o loop "$img/$1.img" "$mnt/$1" ;;
    esac
}
for kind in ext4 btrfs xfs; do
    for rep in 1 2 3 4 5; do
        for engine in "$OLD treemap-legacy" "$B treemap-parallel"; do
            set -- $engine
            remount $kind
            echo "COLD $kind $rep $(as_tester "$1 run --backend $2 --root '$mnt/$kind/d200k' --threads 4")"
            echo "WARM $kind $rep $(as_tester "$1 run --backend $2 --root '$mnt/$kind/d200k' --threads 4")"
        done
    done
done

echo "RESULT exit $status"
exit $status
