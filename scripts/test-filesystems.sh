#!/bin/sh
# Run the test suite on real ext4 and Btrfs filesystems inside a disposable virtual machine.
#
# Each filesystem kind gets a fresh VM (scripts/vm/run-test-vm.sh). The guest creates and mounts
# every image itself (scripts/vm/inner-filesystems.sh); this machine mounts nothing, attaches no
# loop device and shares none of its /dev with the test. Test binaries built here run in the
# guest as an unprivileged user (uid 1000) whose home is on the image under test:
#
#   primary filesystem (ext4 or Btrfs)   /mnt/primary, home at /mnt/primary/home/tester
#   second filesystem (ext4)             $HOME/data
#   third filesystem inside a cache      $HOME/.cache/appcache/mnt
#   tiny filesystem (ext4, 16 MiB)       $HOME/tiny
#   nested subvolume (Btrfs run only)    $HOME/projects/sub
#   shared filesystem (ext4, mode 1777)  $HOME/shared, holding a sticky .Trash owned by a
#                                        second user (uid 1001), not by root
#   bind mount of the same filesystem    $HOME/bindsrc mounted at $HOME/.cache/bindcache/bound
#   probes                               tmpfs, vfat, XFS and ramfs (weak identity)
#
#   scripts/test-filesystems.sh            # ext4 and btrfs
#   scripts/test-filesystems.sh ext4
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
kinds=${*:-ext4 btrfs}
stage=$(mktemp -d "$root/build/fs-payload-XXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 130' INT TERM HUP
scripts/vm/stage-payload.sh "$stage" scripts/vm/inner-filesystems.sh

status=0
for kind in $kinds; do
    echo "== $kind"
    sed -i '/^KIND=/d' "$stage/env"
    echo "KIND=$kind" >> "$stage/env"
    scripts/vm/run-test-vm.sh "$stage" 3600 || status=1
done
exit $status
