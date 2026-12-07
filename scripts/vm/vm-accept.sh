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
days_ago() { touch -d "$1 days ago" "$2"; }
blob() { # path size-in-KiB
    mkdir -p "$(dirname "$1")"
    head -c "$(( $2 * 1024 ))" /dev/urandom > "$1"
}

if [ ! -f "$state/initial-state.txt" ]; then
    mkdir -p "$state"
    # B1 Smart Clean: a user cache folder (permanent deletion) and thumbnails (contents deleted).
    for n in 1 2 3; do blob "$HOME/.cache/tuxmaid-accept-cache/part$n/data.bin" 512; done
    for n in 1 2 3 4; do blob "$HOME/.cache/thumbnails/normal/accept-$n.png" 64; done
    # B2 Project Purge: build output of two projects (moved to the Trash).
    mkdir -p "$HOME/Projects/demo-rust/src" "$HOME/Projects/demo-node"
    printf '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2021"\n' > "$HOME/Projects/demo-rust/Cargo.toml"
    printf 'fn main() {}\n' > "$HOME/Projects/demo-rust/src/main.rs"
    blob "$HOME/Projects/demo-rust/target/debug/demo" 20480
    printf '{"name":"demo","version":"1.0.0"}\n' > "$HOME/Projects/demo-node/package.json"
    blob "$HOME/Projects/demo-node/node_modules/left-pad/index.js" 64
    # B3 Duplicate Finder: two identical copies (one is moved to the Trash).
    blob "$HOME/Documents/accept/duplicate.bin" 2048
    cp "$HOME/Documents/accept/duplicate.bin" "$HOME/Documents/accept/duplicate-copy.bin"
    # B4 Large & Old Files: one large file not used for over a year.
    blob "$HOME/Documents/accept/large-old.bin" 204800
    days_ago 400 "$HOME/Documents/accept/large-old.bin"
    # B5 Smart Downloads: an old installer.
    cp "$HOME/Documents/accept/duplicate.bin" "$HOME/Downloads/accept-setup.AppImage"
    days_ago 60 "$HOME/Downloads/accept-setup.AppImage"
    # B6 Developer Storage: a pip cache (its contents are deleted).
    for n in 1 2 3; do blob "$HOME/.cache/pip/http-v2/accept/$n/body" 256; done
    # B7 Browser Privacy: a Chromium profile with a cache (cleaned) and history (kept).
    blob "$HOME/.cache/chromium/Default/Cache/Cache_Data/f_000001" 1024
    blob "$HOME/.cache/chromium/Default/Cache/Cache_Data/f_000002" 1024
    mkdir -p "$HOME/.config/chromium/Default"
    printf '{"profile":{"name":"Accept"}}\n' > "$HOME/.config/chromium/Default/Preferences"
    printf 'synthetic history, must survive\n' > "$HOME/.config/chromium/Default/History"
    # Files no step may change.
    mkdir -p "$HOME/Pictures"
    printf 'keep me\n' > "$HOME/Documents/accept/keep-me.txt"
    blob "$HOME/Pictures/keep-photo.bin" 300
    days_ago 400 "$HOME/Pictures/keep-photo.bin"

    {
        echo "# TuxMaid acceptance VM: initial state ($(date -u +%Y-%m-%dT%H:%M:%SZ))"
        echo "# sha256  path (relative to $HOME)"
        (cd "$HOME" && find .cache/tuxmaid-accept-cache .cache/thumbnails/normal Projects Documents/accept \
            Downloads/accept-setup.AppImage .cache/pip/http-v2/accept .cache/chromium .config/chromium Pictures \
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
