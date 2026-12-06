#!/bin/sh
# Runs as root inside the disposable test VM (scripts/vm/run-test-vm.sh), started by
# scripts/test-filesystems.sh. Creates its filesystem images inside the guest, mounts them only
# there, and runs the test binaries as the unprivileged guest user tester (uid 1000).
set -eu
. /payload/env
mkdir -p "$(dirname "$ROOT")"
ln -sfn /payload/src "$ROOT"
BINARIES=$(ls /payload/bin/ | grep -v '^tuxmaid-helper$' | sed 's|^|/payload/bin/|' | tr '\n' ' ')
FS_BINARY=$(ls /payload/bin/filesystem_tests-* | head -n 1)
img=/var/tmp/fs-images
mkdir -p "$img"
truncate -s 512M "$img/primary.img"
truncate -s 64M "$img/second.img" "$img/third.img" "$img/shared.img"
truncate -s 16M "$img/tiny.img"
case "$KIND" in
    ext4) mkfs.ext4 -q -F "$img/primary.img" ;;
    btrfs) mkfs.btrfs -q -f "$img/primary.img" ;;
    *) echo "unknown filesystem $KIND"; exit 2 ;;
esac
for small in second third tiny shared; do mkfs.ext4 -q -F "$img/$small.img"; done
echo "guest kernel $(uname -r), filesystem $KIND"
useradd -m -u 1000 tester >/dev/null 2>&1 || true
useradd -m -u 1001 other >/dev/null 2>&1 || true
mkdir -p /mnt/primary
mount -o loop $img/primary.img /mnt/primary
H=/mnt/primary/home/tester
mkdir -p "$H/data" "$H/.cache/appcache/mnt" "$H/tiny" "$H/shared" /mnt/primary/tmp
mkdir -p "$H/bindsrc" "$H/.cache/bindcache/bound"
mount -o loop $img/second.img "$H/data"
mount -o loop $img/third.img "$H/.cache/appcache/mnt"
mount -o loop $img/tiny.img "$H/tiny"
mount -o loop $img/shared.img "$H/shared"
mount --bind "$H/bindsrc" "$H/.cache/bindcache/bound"
# Probe filesystems for identity components: tmpfs, vfat and XFS besides the primary.
mkdir -p /probe/tmpfs /probe/vfat /probe/xfs /probe/ramfs
mount -t ramfs ramfs /probe/ramfs && chmod 1777 /probe/ramfs
mkdir -p "$H/.cache/weakcache" && mount -t ramfs ramfs "$H/.cache/weakcache" && chown 1000:1000 "$H/.cache/weakcache"
mount -t tmpfs -o size=16m,mode=1777 tmpfs /probe/tmpfs
truncate -s 64M /probe-vfat.img && mkfs.vfat /probe-vfat.img >/dev/null
mount -o loop,uid=1000,gid=1000 /probe-vfat.img /probe/vfat
truncate -s 320M /probe-xfs.img && mkfs.xfs -q /probe-xfs.img
mount -o loop /probe-xfs.img /probe/xfs && chmod 1777 /probe/xfs
mkdir -p "$H/probe" && chown 1000:1000 "$H/probe"
PROBE="$H/probe:/probe/tmpfs:/probe/vfat:/probe/xfs:/probe/ramfs"
WEAK=/probe/ramfs
chown -R 1000:1000 /mnt/primary/home /mnt/primary/tmp "$H/data" "$H/.cache" "$H/tiny"
chmod 1777 /mnt/primary/tmp
chown 1000:1000 "$H/bindsrc"
chmod 1777 "$H/shared"
# Another user owns the shared .Trash: its sticky bit does not stop that owner from
# renaming the directories other users keep inside it.
setpriv --reuid=1001 --regid=1001 --clear-groups mkdir -m 1777 "$H/shared/.Trash"
# A cache whose world-writable subfolder holds a file of the second user.
mkdir -p "$H/.cache/sharedcache/open" && chown -R 1000:1000 "$H/.cache/sharedcache"
chmod 0777 "$H/.cache/sharedcache/open"
setpriv --reuid=1001 --regid=1001 --clear-groups touch "$H/.cache/sharedcache/open/theirs.txt"
SUBVOL=""
if [ "$KIND" = btrfs ]; then
    mkdir -p "$H/projects"; chown 1000:1000 "$H/projects"
    setpriv --reuid=1000 --regid=1000 --clear-groups btrfs subvolume create "$H/projects/sub" >/dev/null
    SUBVOL="$H/projects/sub"
fi
as_tester() {
    setpriv --reuid=1000 --regid=1000 --clear-groups env -i \
        PATH=/usr/bin:/bin HOME="$H" TMPDIR=/mnt/primary/tmp \
        TUXMAID_FS_HOME="$H" TUXMAID_FS_SUBVOLUME="$SUBVOL" TUXMAID_FS_PROBE_DIRS="$PROBE" TUXMAID_FS_WEAK_DIR="$WEAK" "$@"
}
echo "-- real-filesystem tests"
if [ "$KIND" = btrfs ]; then
    as_tester "$FS_BINARY" --include-ignored --test-threads=1 --nocapture 2>&1 | grep -A1 -E "^test |test result|^PROBE|panicked|^[a-z_ ]*error|must|refused"
else
    as_tester "$FS_BINARY" --include-ignored --test-threads=1 --nocapture --skip nested_btrfs --skip a_btrfs_subvolume 2>&1 | grep -A1 -E "^test |test result|^PROBE|panicked|^[a-z_ ]*error|must|refused"
fi
echo "-- whole suite with fixtures on $KIND"
failed=0
for b in $BINARIES; do
    out=$(as_tester "$b" 2>&1) || failed=1
    printf "%s\n" "$out" | grep -E "^test result" | tail -n 1
    printf "%s\n" "$out" | grep -E "FAILED|panicked" | head -n 5
done
exit $failed
