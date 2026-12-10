#!/bin/sh
# Runs as root inside a disposable container (scripts/test-upgrade.sh): installs the published
# package from /pkg/old, prepares a user's TuxMaid state, upgrades to the package in /pkg/new and
# checks that the upgrade took and left the user's files alone.
set -eu
kind=$1
fail() { echo "-- FAIL: $*"; exit 1; }
pass() { echo "-- $*"; }
old=$(ls /pkg/old/*)
new=$(ls /pkg/new/*)
quiet() { "$@" > /tmp/step.log 2>&1 || { tail -n 20 /tmp/step.log; return 1; }; }

case "$kind" in
deb)
    export DEBIAN_FRONTEND=noninteractive
    quiet apt-get update -qq
    quiet apt-get install -y -qq "$old"
    oldv=$(dpkg-query -W -f '${Version}' tuxmaid)
    newv=$(dpkg-deb -f "$new" Version)
    dpkg --compare-versions "$newv" gt "$oldv" || fail "dpkg orders $newv before $oldv"
    ;;
rpm)
    quiet dnf install -y -q "$old"
    oldv=$(rpm -q --qf '%{VERSION}-%{RELEASE}' tuxmaid)
    newv=$(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$new")
    quiet dnf install -y -q rpmdevtools
    # rpmdev-vercmp exits 11 when the first version is newer.
    order=0
    rpmdev-vercmp "$newv" "$oldv" >/dev/null 2>&1 || order=$?
    [ "$order" -eq 11 ] || fail "rpm orders $newv not after $oldv ($order)"
    ;;
arch)
    quiet pacman -Sy --noconfirm
    quiet pacman -U --noconfirm "$old"
    oldv=$(pacman -Q tuxmaid | cut -d' ' -f2)
    newv=$(pacman -Qp "$new" | cut -d' ' -f2)
    [ "$(vercmp "$newv" "$oldv")" = 1 ] || fail "vercmp orders $newv not after $oldv"
    ;;
esac
pass "installed $oldv; $newv sorts after it"

# A user with TuxMaid state of every kind it keeps.
useradd -m tester 2>/dev/null || true
h=/home/tester
mkdir -p $h/.config/tuxmaid $h/.local/state/tuxmaid $h/.local/share/Trash/files $h/.local/share/Trash/info
echo '{"language":"tr","theme":"light"}' > $h/.config/tuxmaid/settings.json
echo "$h/Documents/keep" > $h/.config/tuxmaid/whitelist
printf '%s\n' '{"timestamp":"2026-12-09T10:00:00Z","operation_id":"op-beta2","event_type":"trash","path":"/home/tester/Documents/a.bin"}' \
    > $h/.local/state/tuxmaid/operations.jsonl
echo data > $h/.local/share/Trash/files/a.bin
printf '[Trash Info]\nPath=/home/tester/Documents/a.bin\nDeletionDate=2026-12-09T10:00:00\n' \
    > $h/.local/share/Trash/info/a.bin.trashinfo
chown -R tester:tester $h
(cd $h && find .config .local -type f -exec sha256sum {} + | sort) > /tmp/user-before
old_binary=$(sha256sum /usr/bin/tuxmaid | cut -d' ' -f1)

case "$kind" in
deb) quiet apt-get install -y -qq "$new" ;;
rpm) quiet dnf install -y -q "$new" ;;
arch) quiet pacman -U --noconfirm "$new" ;;
esac
case "$kind" in
deb) now=$(dpkg-query -W -f '${Version}' tuxmaid) ;;
rpm) now=$(rpm -q --qf '%{VERSION}-%{RELEASE}' tuxmaid) ;;
arch) now=$(pacman -Q tuxmaid | cut -d' ' -f2) ;;
esac
[ "$now" = "$newv" ] || fail "installed version is $now, not $newv"
pass "upgraded to $now"

[ "$(stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper)" = "root:root 755" ] || fail "helper $(stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper)"
[ "$(stat -c '%U:%G %a' /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy)" = "root:root 644" ] || fail "policy $(stat -c '%U:%G %a' /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy)"
grep -q "io.devopen.tuxmaid" /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy || fail "policy content"
pass "helper root:root 755 and polkit policy root:root 644 after the upgrade"

(cd $h && find .config .local -type f -exec sha256sum {} + | sort) > /tmp/user-after
[ "$(cat /tmp/user-before)" = "$(cat /tmp/user-after)" ] || { cat /tmp/user-before /tmp/user-after; fail "user files changed"; }
pass "settings, protection rule, history and Trash files unchanged ($(wc -l < /tmp/user-after) files)"

# The new binary is the one installed and its libraries resolve.
if ldd /usr/bin/tuxmaid | grep -q "not found"; then fail "missing libraries: $(ldd /usr/bin/tuxmaid | grep 'not found')"; fi
# The application displays no version (as in 0.1.0-beta.2), so the new binary is identified by
# the package manager: the files on disk are exactly the installed package's, and the binary
# changed with the upgrade.
[ "$(sha256sum /usr/bin/tuxmaid | cut -d' ' -f1)" != "$old_binary" ] || fail "the binary did not change"
case "$kind" in
deb) verify=$(dpkg --verify tuxmaid 2>&1) ;;
rpm) verify=$(rpm -V tuxmaid 2>&1) ;;
# Arch's container image does not extract documentation (NoExtract in its pacman.conf), so
# pacman reports those paths missing; everything else must match.
arch)
    report=$(pacman -Qkk tuxmaid 2>&1 || true)
    missing_docs=$(printf '%s\n' "$report" | grep -c -E "^warning: tuxmaid: /usr/share/doc" || true)
    verify=$(printf '%s\n' "$report" | grep -v -E "^warning: tuxmaid: /usr/share/doc" \
        | grep -v -E "^tuxmaid: [0-9]+ total files, ${missing_docs} altered files?$" || true)
    ;;
esac
[ -z "$verify" ] || fail "installed files differ from the package: $verify"
pass "the binary changed with the upgrade; the package manager verifies every installed file; libraries resolve"
echo "-- $kind: upgrade passed"
