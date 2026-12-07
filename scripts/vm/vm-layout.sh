#!/bin/sh
# Small-screen and scaling check: runs inside a disposable desktop test VM, in the autologged-in
# session of the throwaway user, when scripts/test-vm-desktop.sh is started with
# TUXMAID_VM_MODE=layout. The VM's screen has the physical resolution under test as its native
# mode; this script sets each scale through the desktop's own interface (scripts/vm/vm-display.py),
# starts the installed tuxmaid, records the window geometry the application and, where the
# desktop exposes it, the window manager report, and asks the host driver for screenshots of the
# whole screen: the Dashboard, Smart Clean and Smart Clean's review dialog (opened and cancelled
# with the keyboard: Shift+Tab reaches "Review selected", Space opens it, Escape cancels it).
# Only synthetic files created here are scanned; nothing is deleted.
set -u
say() { echo "TUXMAID-VM $*" > /dev/ttyS0; }
result() { say "RESULT $*"; }

sleep 25
res=$(cat /etc/tuxmaid-layout-resolution 2>/dev/null || echo unknown)
say "SESSION type=${XDG_SESSION_TYPE:-unknown} desktop=${XDG_CURRENT_DESKTOP:-unknown} resolution=$res"
say "VERSIONS $(. /etc/os-release; echo "$PRETTY_NAME"), $(plasmashell --version 2>/dev/null || gnome-shell --version 2>/dev/null), $(cat /etc/tuxmaid-build 2>/dev/null)"

# Synthetic data so Smart Clean has something to review (a 1 MiB "large" file is enough here).
TUXMAID_ACCEPT_FIXTURE_HOME=$HOME TUXMAID_ACCEPT_LARGE_MIB=1 \
    sh /usr/local/lib/tuxmaid-vm/accept-fixtures.sh >/dev/null 2>&1
# Turkish (the longer texts) and the light theme.
mkdir -p "$HOME/.config/tuxmaid"
printf '{"language":"tr","theme":"light"}\n' > "$HOME/.config/tuxmaid/settings.json"

display() { python3 /usr/local/lib/tuxmaid-vm/vm-display.py "$@" 2>&1 | tail -n 1; }
say "DISPLAY start $(display state)"

# What the window manager reports, where it does: X11 frame and work area; KWin's frame geometry
# and the area a window may cover. GNOME on Wayland exposes neither to a client.
wm_geometry() {
    if [ "${XDG_SESSION_TYPE:-}" = x11 ]; then
        id=$(xwininfo -root -tree 2>/dev/null | awk '/"TuxMaid"/ {print $1; exit}')
        [ -n "$id" ] || { echo "wm=unavailable"; return; }
        geo=$(xwininfo -id "$id" 2>/dev/null | awk '/Absolute upper-left X/ {x=$NF} /Absolute upper-left Y/ {y=$NF} /^  Width/ {w=$NF} /^  Height/ {h=$NF} END {print w"x"h"+"x"+"y}')
        frame=$(xprop -id "$id" _NET_FRAME_EXTENTS 2>/dev/null | sed 's/.*= //; s/ //g')
        work=$(xprop -root _NET_WORKAREA 2>/dev/null | sed 's/.*= //; s/ //g' | cut -d, -f1-4)
        echo "wm-client=$geo frame-extents=$frame workarea=$work"
    elif echo "${XDG_CURRENT_DESKTOP:-}" | grep -q KDE; then
        script=/tmp/tuxmaid-geometry.js
        cat > "$script" <<'EOF'
for (const w of workspace.windowList()) {
    if (w.caption.indexOf("TuxMaid") === 0) {
        const f = w.frameGeometry;
        const a = workspace.clientArea(KWin.MaximizeArea, w);
        print("tuxmaid-kwin frame=" + f.width + "x" + f.height + "+" + f.x + "+" + f.y +
              " workarea=" + a.width + "x" + a.height + "+" + a.x + "+" + a.y);
    }
}
EOF
        id=$(gdbus call --session --dest org.kde.KWin --object-path /Scripting \
            --method org.kde.kwin.Scripting.loadScript "$script" "tuxmaidgeom$$" 2>/dev/null \
            | sed 's/[^0-9]//g')
        if [ -n "$id" ]; then
            gdbus call --session --dest org.kde.KWin --object-path "/Scripting/Script$id" \
                --method org.kde.kwin.Script.run >/dev/null 2>&1
            sleep 1
            gdbus call --session --dest org.kde.KWin --object-path /Scripting \
                --method org.kde.kwin.Scripting.unloadScript "tuxmaidgeom$$" >/dev/null 2>&1
        fi
        line=$(journalctl --user -b --since "-20s" -o cat 2>/dev/null | grep "tuxmaid-kwin" | tail -n 1)
        echo "${line:-wm=unavailable}" | sed 's/.*tuxmaid-kwin /wm-/'
    else
        echo "wm=not-exposed-by-gnome-wayland"
    fi
}

# The standard scales, then any other scale up to 200 % the desktop itself offers for this mode
# (GNOME offers e.g. 133 % and 167 % where 150 % and 175 % do not divide the mode evenly).
extra=$(python3 /usr/local/lib/tuxmaid-vm/vm-display.py offered 2>/dev/null | tr ' ' '\n' \
    | awk '$1 > 1.01 && $1 < 2.01 { for (i = 1; i <= 5; i++) { split("1 1.25 1.5 1.75 2", s, " "); if ($1 - s[i] < 0.02 && s[i] - $1 < 0.02) next } printf "%.4f ", $1 }')
for scale in 1 1.25 1.5 1.75 2 $extra; do
    name="$res-$scale"
    applied=$(display scale "$scale")
    case "$applied" in
    refused*)
        result "layout $name NOT-APPLICABLE ($applied)"
        continue
        ;;
    esac
    sleep 5
    # GNOME opens the session in its Activities overview; Escape leaves it so the keys below
    # reach the window.
    say "KEYS esc"
    sleep 2
    TUXMAID_LOG_GEOMETRY=1 tuxmaid >/tmp/tuxmaid-layout.log 2>&1 &
    pid=$!
    sleep 14
    if ! kill -0 "$pid" 2>/dev/null; then
        result "layout $name FAILED (tuxmaid exited: $(tail -n 3 /tmp/tuxmaid-layout.log | tr '\n' ' '))"
        continue
    fi
    say "SCREENSHOT layout-$name-1-dashboard"
    sleep 2
    say "KEYS ctrl-1"
    sleep 10
    say "SCREENSHOT layout-$name-2-smartclean"
    sleep 2
    say "KEYS shift-tab spc"
    sleep 6
    say "SCREENSHOT layout-$name-3-review"
    sleep 2
    wm=$(wm_geometry)
    say "KEYS esc"
    sleep 2
    app=$(grep tuxmaid-geometry /tmp/tuxmaid-layout.log | tail -n 1 | sed 's/tuxmaid-geometry //')
    alive=yes
    kill -0 "$pid" 2>/dev/null || alive=no
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    result "layout $name display[$applied] app[$app] $wm running=$alive"
done
display scale 1 >/dev/null
say "DONE"
