#!/bin/sh
# Run the test suite on real ext4 and Btrfs filesystems inside a disposable container.
#
# Filesystem images are created as plain files under build/fs-test (no root needed for mkfs).
# Only the container mounts them (it is started --privileged so it may use loop devices); the
# host mounts nothing. Test binaries built on the host run inside the container as an
# unprivileged user (uid 1000) whose home is on the image under test:
#
#   primary filesystem (ext4 or Btrfs)   /mnt/primary, home at /mnt/primary/home/tester
#   second filesystem (ext4)             $HOME/data
#   third filesystem inside a cache      $HOME/.cache/appcache/mnt
#   tiny filesystem (ext4, 16 MiB)       $HOME/tiny
#   nested subvolume (Btrfs run only)    $HOME/projects/sub
#   shared filesystem (ext4, mode 1777)  $HOME/shared, holding a sticky .Trash owned by a
#                                        second user (uid 1001), not by root
#   bind mount of the same filesystem    $HOME/bindsrc mounted at $HOME/.cache/bindcache/bound
#
#   scripts/test-filesystems.sh            # ext4 and btrfs
#   scripts/test-filesystems.sh ext4
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
image=${TUXMAID_TEST_IMAGE:-archlinux:latest}
kinds=${*:-ext4 btrfs}
work="$root/build/fs-test"
mkdir -p "$work"

binaries=$(cargo test --workspace --no-run --message-format=json 2>/dev/null \
    | grep '"profile":{[^}]*"test":true' \
    | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tr '\n' ' ')
fs_binary=$(printf '%s\n' $binaries | grep '/filesystem_tests-' | head -n 1)

status=0
for kind in $kinds; do
    rm -f "$work"/*.img
    truncate -s 512M "$work/primary.img"
    truncate -s 64M "$work/second.img" "$work/third.img" "$work/shared.img"
    truncate -s 16M "$work/tiny.img"
    case "$kind" in
        ext4) mkfs.ext4 -q -F "$work/primary.img" ;;
        btrfs) mkfs.btrfs -q -f "$work/primary.img" ;;
        *) echo "unknown filesystem $kind" >&2; exit 2 ;;
    esac
    for small in second third tiny shared; do mkfs.ext4 -q -F "$work/$small.img"; done

    echo "== $kind"
    docker run --rm --privileged -v /dev:/dev \
        -v "$root:$root:ro" -v "$work:/images" \
        -e KIND="$kind" -e BINARIES="$binaries" -e FS_BINARY="$fs_binary" \
        "$image" sh -eu -c '
            if [ "$KIND" = btrfs ]; then
                pacman -Sy --noconfirm --needed btrfs-progs >/dev/null 2>&1
            fi
            useradd -m -u 1000 tester >/dev/null 2>&1 || true
            useradd -m -u 1001 other >/dev/null 2>&1 || true
            mkdir -p /mnt/primary
            mount -o loop /images/primary.img /mnt/primary
            H=/mnt/primary/home/tester
            mkdir -p "$H/data" "$H/.cache/appcache/mnt" "$H/tiny" "$H/shared" /mnt/primary/tmp
            mkdir -p "$H/bindsrc" "$H/.cache/bindcache/bound"
            mount -o loop /images/second.img "$H/data"
            mount -o loop /images/third.img "$H/.cache/appcache/mnt"
            mount -o loop /images/tiny.img "$H/tiny"
            mount -o loop /images/shared.img "$H/shared"
            mount --bind "$H/bindsrc" "$H/.cache/bindcache/bound"
            chown -R 1000:1000 /mnt/primary/home /mnt/primary/tmp "$H/data" "$H/.cache" "$H/tiny"
            chmod 1777 /mnt/primary/tmp
            chown 1000:1000 "$H/bindsrc"
            chmod 1777 "$H/shared"
            # Another user owns the shared .Trash: its sticky bit does not stop that owner from
            # renaming the directories other users keep inside it.
            setpriv --reuid=1001 --regid=1001 --clear-groups mkdir -m 1777 "$H/shared/.Trash"
            SUBVOL=""
            if [ "$KIND" = btrfs ]; then
                mkdir -p "$H/projects"; chown 1000:1000 "$H/projects"
                setpriv --reuid=1000 --regid=1000 --clear-groups btrfs subvolume create "$H/projects/sub" >/dev/null
                SUBVOL="$H/projects/sub"
            fi
            as_tester() {
                setpriv --reuid=1000 --regid=1000 --clear-groups env -i \
                    PATH=/usr/bin:/bin HOME="$H" TMPDIR=/mnt/primary/tmp \
                    TUXMAID_FS_HOME="$H" TUXMAID_FS_SUBVOLUME="$SUBVOL" "$@"
            }
            echo "-- real-filesystem tests"
            if [ "$KIND" = btrfs ]; then
                as_tester "$FS_BINARY" --include-ignored --test-threads=1 2>&1 | grep -E "^test |test result"
            else
                as_tester "$FS_BINARY" --include-ignored --test-threads=1 --skip nested_btrfs 2>&1 | grep -E "^test |test result"
            fi
            echo "-- whole suite with fixtures on $KIND"
            failed=0
            for b in $BINARIES; do
                out=$(as_tester "$b" 2>&1) || failed=1
                printf "%s\n" "$out" | grep -E "^test result" | tail -n 1
                printf "%s\n" "$out" | grep -E "FAILED|panicked" | head -n 5
            done
            exit $failed
        ' || status=1
done
exit $status
