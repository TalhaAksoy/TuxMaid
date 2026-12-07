#!/bin/sh
# Runs in the autologged-in desktop session of the throwaway user "tester" inside a disposable
# acceptance VM (scripts/acceptance-vm.sh). On the first login it creates synthetic test data in
# this user's home and records its initial state; it never touches anything else. In the
# headless self-check mode it then verifies the data and powers the VM off.
set -u
say() { echo "TUXMAID-VM $*" > /dev/ttyS0 2>/dev/null || true; }
[ -f /etc/tuxmaid-disposable-test-vm ] || { echo "not a disposable test VM; nothing created" >&2; exit 1; }
[ "$(id -un)" = tester ] || { echo "runs only as the VM's throwaway user" >&2; exit 1; }
state="$HOME/tuxmaid-acceptance"
if [ ! -f "$state/initial-state.txt" ]; then
    mkdir -p "$state"
    TUXMAID_ACCEPT_FIXTURE_HOME="$HOME" sh /usr/local/lib/tuxmaid-vm/accept-fixtures.sh
    {
        echo "# TuxMaid acceptance VM: initial state ($(date -u +%Y-%m-%dT%H:%M:%SZ))"
        echo "# sha256  path (relative to $HOME)"
        (cd "$HOME" && find .cache/tuxmaid-accept-cache .cache/thumbnails/normal Projects Documents/accept \
            Downloads/accept-installer.deb .cache/pip/http-v2/accept .cache/chromium .config/chromium Pictures \
            -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum)
        echo "# system"
        echo "hosts $(sha256sum /etc/hosts | cut -d' ' -f1)"
        echo "service tuxmaid-fixture.service $(systemctl is-active tuxmaid-fixture.service) $(systemctl is-enabled tuxmaid-fixture.service 2>/dev/null)"
        if command -v dpkg-query >/dev/null; then
            for p in tuxmaid tuxmaid-vm-leaf tuxmaid-vm-dependent; do echo "package $p $(dpkg-query -W -f '${Version} ${Status}' "$p" 2>/dev/null)"; done
            echo "apt-cache $(ls /var/cache/apt/archives/*.deb 2>/dev/null | wc -l) .deb files"
        elif command -v pacman >/dev/null; then
            for p in tree tuxmaid; do echo "package $p $(pacman -Q "$p" 2>/dev/null | cut -d' ' -f2)"; done
            echo "pacman-cache $(ls /var/cache/pacman/pkg | wc -l) files"
        fi
    } > "$state/initial-state.txt"
    say "ACCEPT fixtures created"
fi

if [ -f /etc/tuxmaid-acceptance-selfcheck ]; then
    # Headless self-check of the preparation: the window starts, the data is as recorded.
    tuxmaid >/tmp/tuxmaid.log 2>&1 &
    pid=$!
    sleep 25
    kill -0 "$pid" 2>/dev/null && say "RESULT accept-launch ok" || say "RESULT accept-launch FAILED"
    say "SCREENSHOT accept-gui"
    sleep 5
    kill "$pid" 2>/dev/null
    /usr/local/bin/tuxmaid-accept-verify > /tmp/verify.txt 2>&1
    rc=$?
    while IFS= read -r line; do say "VERIFY $line"; done < /tmp/verify.txt
    [ "$rc" = 0 ] && say "RESULT accept-verify ok (every fixture as recorded, nothing else touched)" \
        || say "RESULT accept-verify FAILED (status $rc)"
    say "DONE"
fi
