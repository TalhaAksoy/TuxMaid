#!/bin/sh
# tuxmaid-accept-verify: read-only. Compares the acceptance VM's test data with the state recorded
# when it was created, and says for each file whether it is unchanged, gone, or in the Trash.
# It never changes or deletes anything. Run it in a terminal of the VM after each step:
#
#   tuxmaid-accept-verify
set -u
state="$HOME/tuxmaid-acceptance/initial-state.txt"
[ -f "$state" ] || { echo "no recorded state at $state"; exit 2; }
trash="${XDG_DATA_HOME:-$HOME/.local/share}/Trash/files"
changed_protected=0
echo "TuxMaid acceptance state, compared with $(head -n 1 "$state" | sed 's/.*(\(.*\))/\1/')"
# The build under test: the commit its packages were built from and the installed package file.
echo "build: $(cat /etc/tuxmaid-build 2>/dev/null || echo 'not recorded')"
grep -v '^#' "$state" | grep -E '^[0-9a-f]{64}  ' | while read -r sum path; do
    full="$HOME/${path#./}"
    name=$(basename "$full")
    if [ -f "$full" ]; then
        now=$(sha256sum "$full" | cut -d' ' -f1)
        if [ "$now" = "$sum" ]; then status="unchanged"; else status="CHANGED CONTENT"; fi
    elif ls "$trash" 2>/dev/null | grep -q .; then
        hit=$(find "$trash" -type f -name "$name" 2>/dev/null | while read -r t; do
            [ "$(sha256sum "$t" | cut -d' ' -f1)" = "$sum" ] && echo "$t" && break; done)
        if [ -n "$hit" ]; then status="in Trash (identical)"; else status="removed"; fi
    else
        status="removed"
    fi
    case "$path" in
    *keep-me.txt|*keep-photo.bin|*chromium/Default/History|*chromium/Default/Preferences|*demo-rust/Cargo.toml|*demo-rust/src/main.rs|*demo-node/package.json)
        [ "$status" = unchanged ] || { status="$status  <-- MUST NOT CHANGE"; } ;;
    esac
    printf '%-28s %s\n' "$status" "${path#./}"
done | tee /tmp/tuxmaid-accept-verify.txt
echo "-- system"
echo "hosts: $(sha256sum /etc/hosts | cut -d' ' -f1) (recorded $(grep '^hosts ' "$state" | cut -d' ' -f2))"
echo "service tuxmaid-fixture.service: $(systemctl is-active tuxmaid-fixture.service) $(systemctl is-enabled tuxmaid-fixture.service 2>/dev/null) (recorded $(grep '^service ' "$state" | cut -d' ' -f3-))"
if command -v dpkg-query >/dev/null; then
    for p in tuxmaid-vm-leaf tuxmaid-vm-dependent; do echo "package $p: $(dpkg-query -W -f '${Version} ${Status}' "$p" 2>/dev/null || echo not installed)"; done
    echo "apt cache: $(ls /var/cache/apt/archives/*.deb 2>/dev/null | wc -l) .deb files ($(grep '^apt-cache' "$state" | cut -d' ' -f2) recorded)"
elif command -v pacman >/dev/null; then
    for p in tree; do echo "package $p: $(pacman -Q "$p" 2>/dev/null | cut -d' ' -f2 || true)"; done
    echo "pacman cache: $(ls /var/cache/pacman/pkg | wc -l) files ($(grep '^pacman-cache' "$state" | cut -d' ' -f2) recorded)"
fi
grep -q "MUST NOT CHANGE" /tmp/tuxmaid-accept-verify.txt && exit 1
exit 0
