#!/bin/sh
# Verify the snapshot verbs of tuxmaid-helper against real Snapper and btrfs-progs, on a
# disposable Btrfs image mounted inside a disposable privileged container. Nothing on the host is
# mounted, created or deleted: the image is a file under build/, the container is removed at the
# end. The helper is called the way pkexec starts it (root, PKEXEC_UID of an ordinary user);
# polkit itself is verified in scripts/test-system-services.sh.
#
# Checks, each printed as PASS or FAIL:
#   create through the helper; bad descriptions and unknown configs refused
#   the listing reports the config, its snapshots and the image's subvolumes
#   delete refused for: #0, an important snapshot, a changed (not reviewed) snapshot,
#     the default subvolume, a snapshot mounted elsewhere, a snapshot holding a nested subvolume
#   delete of an ordinary snapshot removes exactly that snapshot
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
image=${TUXMAID_TEST_IMAGE:-archlinux:latest}
work="$root/build/snapshot-test"
cargo build -q -p tuxmaid-helper
helper="$root/target/debug/tuxmaid-helper"
mkdir -p "$work"
rm -f "$work/btrfs.img"
truncate -s 320M "$work/btrfs.img"
mkfs.btrfs -q -f "$work/btrfs.img"

docker run --rm --privileged -v /dev:/dev \
    -v "$work:/images" -v "$helper:/opt/tuxmaid-helper:ro" \
    "$image" sh -eu -c '
pacman -Sy --noconfirm --needed btrfs-progs snapper >/dev/null 2>&1
mkdir -p /mnt/b /mnt/elsewhere
mount -o loop /images/btrfs.img /mnt/b
snapper --no-dbus -c test create-config /mnt/b

failures=0
pass() { echo "PASS $1"; }
fail() { echo "FAIL $1"; failures=$((failures + 1)); }
call() { env -i PATH=/usr/bin:/bin PKEXEC_UID=1000 /opt/tuxmaid-helper "$1"; }
ok() { echo "$1" | grep -q "\"ok\":true"; }
exists() { snapper --no-dbus -c test list --columns number | awk "{print \$1}" | tr -d "+*-" | grep -qx "$1"; }
field() {
    col=$(case $2 in date) echo 2;; description) echo 3;; cleanup) echo 4;; esac)
    snapper --no-dbus --csvout -c test list --columns number,date,description,cleanup \
        | awk -F, -v n="$1" -v c="$col" "NR > 1 && \$1 == n { print \$c }"
}
refused_because() { ! ok "$1" && echo "$1" | grep -q "$2"; }
delete() {
    printf "{\"verb\":\"snapshot-delete\",\"config\":\"test\",\"number\":%s,\"date\":\"%s\",\"description\":\"%s\"}" \
        "$1" "$2" "$3" | call snapshot-delete || true
}
delete_reviewed() { delete "$1" "$(field "$1" date)" "$(field "$1" description)"; }

out=$(printf "{\"verb\":\"snapshot-create\",\"config\":\"test\",\"description\":\"tuxmaid test\"}" | call snapshot-create || true)
echo "$out"
if ok "$out" && exists 1 && [ "$(field 1 description)" = "tuxmaid test" ] && [ "$(field 1 cleanup)" = number ]; then
    pass "create through the helper"; else fail "create through the helper"; fi

out=$(printf "{\"verb\":\"snapshot-create\",\"config\":\"test\",\"description\":\"two\\\\nlines\"}" | call snapshot-create || true)
if ! ok "$out" && ! exists 2; then pass "multi-line description refused"; else fail "multi-line description refused: $out"; fi
out=$(printf "{\"verb\":\"snapshot-create\",\"config\":\"nope\",\"description\":\"x\"}" | call snapshot-create || true)
if ! ok "$out"; then pass "unknown config refused"; else fail "unknown config refused: $out"; fi

snapper --no-dbus -c test create -d keep --userdata important=yes   # 2
snapper --no-dbus -c test create -d boot                            # 3
snapper --no-dbus -c test create -d mounted                         # 4
snapper --no-dbus -c test create -d spare                           # 5
snapper --no-dbus -c test create -d nested                          # 6

out=$(printf "{\"verb\":\"snapshots-list\"}" | call snapshots-list || true)
if ok "$out" && echo "$out" | grep -q "\"name\":\"test\"" && echo "$out" | grep -q "\"description\":\"keep\"" \
    && echo "$out" | grep -q "\"path\":\".snapshots/4/snapshot\""; then
    pass "listing reports config, snapshots and subvolumes"; else fail "listing: $out"; fi

out=$(delete 0 "" current); echo "$out"
if refused_because "$out" "current system"; then pass "#0 refused"; else fail "#0 refused"; fi

out=$(delete_reviewed 2); echo "$out"
if refused_because "$out" "marked important" && exists 2; then pass "important snapshot refused"; else fail "important snapshot refused"; fi

out=$(delete 1 "$(field 1 date)" "something else"); echo "$out"
if refused_because "$out" "not the one that was reviewed" && exists 1; then pass "snapshot that is not the reviewed one refused"; else fail "not-reviewed snapshot refused"; fi

id3=$(btrfs subvolume show /mnt/b/.snapshots/3/snapshot | sed -n "s/^[[:space:]]*Subvolume ID:[[:space:]]*//p")
btrfs subvolume set-default "$id3" /mnt/b
out=$(delete_reviewed 3); echo "$out"
if refused_because "$out" "default" && exists 3; then pass "default subvolume refused"; else fail "default subvolume refused"; fi
btrfs subvolume set-default 5 /mnt/b

id4=$(btrfs subvolume show /mnt/b/.snapshots/4/snapshot | sed -n "s/^[[:space:]]*Subvolume ID:[[:space:]]*//p")
mount -o loop,subvolid="$id4" /images/btrfs.img /mnt/elsewhere
out=$(delete_reviewed 4); echo "$out"
if refused_because "$out" "mounted" && exists 4; then pass "snapshot mounted elsewhere refused"; else fail "mounted snapshot refused"; fi
umount /mnt/elsewhere

btrfs property set /mnt/b/.snapshots/6/snapshot ro false
btrfs subvolume create /mnt/b/.snapshots/6/snapshot/inner >/dev/null
out=$(delete_reviewed 6); echo "$out"
if refused_because "$out" "other subvolumes" && exists 6 && [ -d /mnt/b/.snapshots/6/snapshot/inner ]; then
    pass "snapshot holding a nested subvolume refused"; else fail "nested subvolume refused"; fi
btrfs subvolume delete /mnt/b/.snapshots/6/snapshot/inner >/dev/null
out=$(delete_reviewed 6); echo "$out"
if ok "$out" && ! exists 6; then pass "deletable once the nested subvolume is gone"; else fail "delete of #6"; fi

out=$(delete_reviewed 1); echo "$out"
if ok "$out" && ! exists 1 && exists 2 && exists 3 && exists 4 && exists 5; then
    pass "delete removes exactly the reviewed snapshot"; else fail "delete of #1"; fi

out=$(delete_reviewed 4); echo "$out"
if ok "$out" && ! exists 4; then pass "unmounted snapshot deletable again"; else fail "delete of #4 after unmount"; fi

umount /mnt/b
echo "snapshot checks: $failures failure(s)"
[ "$failures" -eq 0 ]
'
