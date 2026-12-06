#!/bin/sh
# Runs as root inside the disposable test VM (scripts/vm/run-test-vm.sh), started by
# scripts/test-snapshots.sh: the snapshot verbs of tuxmaid-helper against real Snapper and
# btrfs-progs on a Btrfs image the guest creates and mounts itself.
set -eu
mkdir -p /mnt/b /mnt/elsewhere
truncate -s 320M /var/tmp/btrfs.img
mkfs.btrfs -q -f /var/tmp/btrfs.img
mount -o loop /var/tmp/btrfs.img /mnt/b
snapper --no-dbus -c test create-config /mnt/b

failures=0
pass() { echo "PASS $1"; }
fail() { echo "FAIL $1"; failures=$((failures + 1)); }
call() { env -i PATH=/usr/bin:/bin PKEXEC_UID=1000 /payload/bin/tuxmaid-helper "$1"; }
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
mount -o loop,subvolid="$id4" /var/tmp/btrfs.img /mnt/elsewhere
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
