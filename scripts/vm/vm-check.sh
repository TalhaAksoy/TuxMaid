#!/bin/sh
# Runs inside a disposable test VM, in the autologged-in desktop session of the throwaway user
# "tester" (started from /etc/xdg/autostart by scripts/test-vm-desktop.sh's provisioning).
# Every line it prints to the serial console starts with "TUXMAID-VM"; the host driver
# (scripts/vm/vm-driver.py) answers "SCREENSHOT <name>" with a screendump and "AGENT <label>
# <keys>" by typing into the polkit agent's dialog: "cancel" (Escape), "wrong" (a wrong
# password, then Escape) or "password" (the VM user's throwaway password). The password is
# never seen by TuxMaid or by this script; it only goes to the desktop's own agent.
set -u
say() { echo "TUXMAID-VM $*" > /dev/ttyS0; }
result() { say "RESULT $*"; }

sleep 25
say "SESSION type=${XDG_SESSION_TYPE:-unknown} desktop=${XDG_CURRENT_DESKTOP:-unknown} selinux=$(getenforce 2>/dev/null || echo none)"
say "VERSIONS $(. /etc/os-release; echo "$PRETTY_NAME"), kernel $(uname -r), $(plasmashell --version 2>/dev/null || gnome-shell --version 2>/dev/null), $(pkexec --version 2>/dev/null | head -n 1)"
say "GRAPHICS dri=$(ls /dev/dri 2>/dev/null | tr '\n' ' ') kms=$(lsmod 2>/dev/null | grep -oE '^(bochs|simpledrm|virtio_gpu)' | tr '\n' ' ') gdm-runtime=$(cat /run/gdm3/custom.conf /run/gdm/custom.conf 2>/dev/null | tr '\n' ' ')"

# 1. The GUI starts in the real session and stays up.
tuxmaid >/tmp/tuxmaid.log 2>&1 &
pid=$!
sleep 25
if kill -0 "$pid" 2>/dev/null; then
    result "launch ok"
    # Which windowing library the running process loaded: libwayland-client for a native Wayland
    # window, libX11/libxcb only for X11 or XWayland.
    maps=$(cat /proc/$pid/maps 2>/dev/null)
    backend=unknown
    if echo "$maps" | grep -q libwayland-client; then backend=wayland; elif echo "$maps" | grep -q libX11; then backend=x11; fi
    result "window-backend $backend (session $XDG_SESSION_TYPE)"
else
    result "launch FAILED: $(tail -n 3 /tmp/tuxmaid.log | tr '\n' ' ')"
fi
say "SCREENSHOT gui-$XDG_SESSION_TYPE"
sleep 5
renderer=$(grep -m 1 -i "adapter\|renderer\|backend" /tmp/tuxmaid.log || true)
[ -n "$renderer" ] && say "LOG $renderer"
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null

backups() { ls /var/lib/tuxmaid/backups 2>/dev/null | wc -l; }
hosts_sum() { sha256sum /etc/hosts | cut -d' ' -f1; }

# One reviewed hosts change through pkexec and the real agent. $1 label, $2 agent action.
hosts_change() {
    before=$(hosts_sum)
    backups_before=$(backups)
    python3 -c 'import json,sys; print(json.dumps({"verb":"hosts-write","expected_sha256":sys.argv[1],"contents":open("/etc/hosts").read()+"10.0.2.99 tuxmaid-vm-"+sys.argv[2]+"\n"}))' \
        "$before" "$1" > /tmp/request.json
    say "AGENT $1 $2"
    pkexec /usr/lib/tuxmaid/tuxmaid-helper hosts-write < /tmp/request.json > /tmp/response.json 2>/tmp/pkexec.err
    rc=$?
    after=$(hosts_sum)
    if [ "$2" = password ]; then
        if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/response.json && [ "$after" != "$before" ] \
            && grep -q "tuxmaid-vm-$1" /etc/hosts && [ "$(backups)" -gt "$backups_before" ]; then
            result "$1 ok (pkexec status $rc, hosts changed, backup written)"
        else
            result "$1 FAILED (pkexec status $rc, $(cat /tmp/response.json /tmp/pkexec.err | tr '\n' ' '))"
        fi
    else
        if [ "$rc" != 0 ] && [ ! -s /tmp/response.json ] && [ "$after" = "$before" ] \
            && [ "$(backups)" = "$backups_before" ]; then
            result "$1 ok (pkexec status $rc, helper never ran, hosts unchanged, no backup)"
        else
            result "$1 FAILED (pkexec status $rc, response $(cat /tmp/response.json | tr '\n' ' '))"
        fi
    fi
}

hosts_change cancel cancel
hosts_change wrong-password wrong
hosts_change authorized password

# 2. snapshots-list keeps its authorization briefly; snapshot-create must still ask.
say "AGENT snapshots-list password"
echo '{"verb":"snapshots-list"}' | pkexec /usr/lib/tuxmaid/tuxmaid-helper snapshots-list > /tmp/list.json 2>/tmp/pkexec.err
rc=$?
if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/list.json; then
    result "snapshots-list ok (pkexec status $rc)"
else
    result "snapshots-list FAILED (pkexec status $rc, $(cat /tmp/list.json /tmp/pkexec.err | tr '\n' ' '))"
fi
say "AGENT snapshot-create-not-kept cancel"
echo '{"verb":"snapshot-create","config":"root","description":"vm test"}' \
    | pkexec /usr/lib/tuxmaid/tuxmaid-helper snapshot-create > /tmp/create.json 2>/tmp/pkexec.err
rc=$?
if [ "$rc" != 0 ] && [ ! -s /tmp/create.json ]; then
    result "snapshot-create-not-kept ok (asked again; cancelled; pkexec status $rc; helper never ran)"
else
    result "snapshot-create-not-kept FAILED (pkexec status $rc, $(cat /tmp/create.json | tr '\n' ' '))"
fi

# 3. Denied by an administrator's polkit rule: no dialog, nothing runs.
echo '{"verb":"journal-vacuum","max_bytes":67108864}' > /tmp/journal.json
pkexec /usr/lib/tuxmaid/tuxmaid-helper journal-vacuum < /tmp/journal.json > /tmp/denied.json 2>/tmp/pkexec.err
rc=$?
if [ "$rc" != 0 ] && [ ! -s /tmp/denied.json ]; then
    result "denied-by-rule ok (pkexec status $rc, no dialog, helper never ran: $(head -c 120 /tmp/pkexec.err | tr '\n' ' '))"
else
    result "denied-by-rule FAILED (pkexec status $rc, $(cat /tmp/denied.json | tr '\n' ' '))"
fi

# 4. No authentication agent: the same request from outside the login session.
#    If a dialog appears anyway, the driver captures and cancels it; the result says so.
before=$(hosts_sum)
say "AGENT no-agent cancel"
timeout 60 systemd-run --user --wait --pipe --quiet sh -c \
    'pkexec /usr/lib/tuxmaid/tuxmaid-helper hosts-write < /tmp/request.json' > /tmp/noagent.json 2>/tmp/noagent.err </dev/null
rc=$?
if [ "$rc" != 0 ] && [ ! -s /tmp/noagent.json ] && [ "$(hosts_sum)" = "$before" ] \
    && grep -q "dismissed" /tmp/noagent.err; then
    result "no-agent NOT-APPLICABLE (this desktop's agent also answered a request from outside the session; cancelled, helper never ran, hosts unchanged)"
elif [ "$rc" != 0 ] && [ ! -s /tmp/noagent.json ] && [ "$(hosts_sum)" = "$before" ]; then
    result "no-agent ok (status $rc, helper never ran, hosts unchanged: $(head -c 120 /tmp/noagent.err | tr '\n' ' '))"
else
    result "no-agent FAILED (status $rc, $(cat /tmp/noagent.json /tmp/noagent.err | tr '\n' ' '))"
fi

# 5. A system service change through TuxMaid's own code (OperationService, audit) with the real
#    agent: cancelled first (refused, nothing changes), then authorized (stop/start/disable/
#    enable of a service that exists only in this VM).
services() { # phase
    env HOME=/home/tester TMPDIR=/tmp TUXMAID_POLKIT_PHASE="$1" \
        /usr/local/lib/tuxmaid-vm/system_service_tests --ignored --exact \
        a_system_service_change_follows_the_polkit_decision --test-threads=1 > /tmp/services-$1.log 2>&1
}
if [ -x /usr/local/lib/tuxmaid-vm/system_service_tests ]; then
    say "AGENT services-cancel cancel"
    if services deny; then result "services-cancel ok (refused, unchanged, audited)"; \
    else result "services-cancel FAILED $(grep -E 'panicked|assert' /tmp/services-deny.log | head -n 3 | tr '\n' ' ')"; fi
    say "AGENT services-allow password-repeat"
    if services allow; then result "services-allow ok (stop, start, disable, enable applied and audited)"; \
    else result "services-allow FAILED $(grep -E 'panicked|assert' /tmp/services-allow.log | head -n 3 | tr '\n' ' ')"; fi
    # Protected and terminating units (D-Bus, logind, reboot, poweroff, emergency) are refused
    # before any review exists, so no dialog appears.
    if env HOME=/home/tester TMPDIR=/tmp TUXMAID_POLKIT_PHASE=protected \
        /usr/local/lib/tuxmaid-vm/system_service_tests --ignored --exact \
        protected_and_terminating_units_are_refused_before_polkit_is_asked --test-threads=1 > /tmp/services-protected.log 2>&1; then
        result "services-protected-refused ok (dbus, logind, reboot, poweroff, emergency refused before review)"
    else
        result "services-protected-refused FAILED $(grep -E 'panicked|assert' /tmp/services-protected.log | head -n 3 | tr '\n' ' ')"
    fi
else
    result "services SKIPPED (test binary not in the seed)"
fi

# 6. Repository enable/disable (DNF 5 only; APT repositories are read-only in TuxMaid), with the
#    disposable local repositories vm-prepare.sh created: the signed one is enabled and then
#    disabled again, each with the real agent; the unsigned one is refused after authorization.
repo_enabled() { dnf5 repo list --enabled -C 2>/dev/null | grep -q "^$1 "; }
repo_backups() { ls /var/lib/tuxmaid/backups 2>/dev/null | grep -c repositories; }
repo_change() { # label id enabled(true|false)
    echo "{\"verb\":\"repo-set-enabled\",\"manager\":\"dnf\",\"id\":\"$2\",\"enabled\":$3}" > /tmp/repo.json
    say "AGENT $1 password"
    pkexec /usr/lib/tuxmaid/tuxmaid-helper repo-set-enabled < /tmp/repo.json > /tmp/repo-out.json 2>/tmp/pkexec.err
}
if command -v dnf5 >/dev/null && [ -f /etc/yum.repos.d/tuxmaid-vm-signed.repo ]; then
    repo_change repo-enable tuxmaid-vm-signed true
    rc=$?
    if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/repo-out.json && repo_enabled tuxmaid-vm-signed \
        && ! repo_enabled tuxmaid-vm-unsigned; then
        result "repo-enable ok (pkexec status $rc, signed repository enabled, nothing else changed)"
    else
        result "repo-enable FAILED (pkexec status $rc, $(cat /tmp/repo-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
    backups_before=$(repo_backups)
    repo_change repo-disable tuxmaid-vm-signed false
    rc=$?
    if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/repo-out.json && ! repo_enabled tuxmaid-vm-signed \
        && [ "$(repo_backups)" -gt "$backups_before" ]; then
        result "repo-disable ok (pkexec status $rc, disabled again, backup of the override file written)"
    else
        result "repo-disable FAILED (pkexec status $rc, $(cat /tmp/repo-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
    repo_change repo-unsigned-refused tuxmaid-vm-unsigned true
    rc=$?
    if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/repo-out.json && grep -q -i "signature" /tmp/repo-out.json \
        && ! repo_enabled tuxmaid-vm-unsigned; then
        result "repo-unsigned-refused ok (helper refused: $(grep -o '"message":"[^"]*' /tmp/repo-out.json | cut -c12-130))"
    else
        result "repo-unsigned-refused FAILED (pkexec status $rc, $(cat /tmp/repo-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
else
    result "repo NOT-APPLICABLE (no DNF 5 here; APT repositories are read-only in TuxMaid)"
fi

# 7. Package removal through the helper with the real agent: a package another one needs is
#    refused (nothing removed), a leaf package is removed alone; on Ubuntu, APT's cache is cleaned
#    only while it still is exactly as reviewed.
remove_request() { # label manager name version
    echo "{\"verb\":\"package-remove\",\"manager\":\"$2\",\"targets\":[{\"name\":\"$3\",\"version\":\"$4\",\"bytes\":null}]}" > /tmp/remove.json
    say "AGENT $1 password"
    pkexec /usr/lib/tuxmaid/tuxmaid-helper package-remove < /tmp/remove.json > /tmp/remove-out.json 2>/tmp/pkexec.err
}
if command -v dpkg-query >/dev/null && dpkg-query -W tuxmaid-vm-dependent >/dev/null 2>&1; then
    manager=dpkg
    installed() { dpkg-query -W -f '${Status}' "$1" 2>/dev/null | grep -q "install ok installed"; }
    version() { dpkg-query -W -f '${Version}' "$1"; }
    needed=tuxmaid-vm-leaf
    leaf=tuxmaid-vm-dependent
elif command -v pacman >/dev/null && pacman -Q tree >/dev/null 2>&1; then
    manager=pacman
    installed() { pacman -Q "$1" >/dev/null 2>&1; }
    version() { pacman -Q "$1" | cut -d' ' -f2; }
    needed=""
    # A library another installed package depends on.
    for candidate in libxau libxdmcp libxcb; do
        if installed "$candidate" && pacman -Qi "$candidate" | grep "^Required By" | grep -qv "None"; then
            needed=$candidate
            break
        fi
    done
    leaf=tree
elif command -v rpm >/dev/null && rpm -q tree >/dev/null 2>&1; then
    manager=rpm
    installed() { rpm -q "$1" >/dev/null 2>&1; }
    version() { rpm -q --qf '%{EPOCH}:%{VERSION}-%{RELEASE}' "$1" | sed 's/^(none)://'; }
    needed=""
    # A library another installed package needs: something requires one of its capabilities.
    for candidate in libXau libxcb libyaml pcre2; do
        if installed "$candidate" && rpm -q --whatrequires $(rpm -q --provides "$candidate" | sed 's/ .*//') \
            2>/dev/null | grep -v "no package requires" | grep -qv "^$candidate-"; then
            needed=$candidate
            break
        fi
    done
    leaf=tree
else
    manager=""
fi
installed_count() {
    case "$manager" in
    dpkg) dpkg-query -W -f '${Status}\n' | grep -c "install ok installed" ;;
    pacman) pacman -Q | wc -l ;;
    *) rpm -qa | wc -l ;;
    esac
}
# A package of the base system: refused by the helper as root, after authorization.
case "$manager" in
dpkg) essential=dpkg ;;
pacman) essential=pacman ;;
rpm) essential=rpm ;;
*) essential="" ;;
esac
if [ -n "$essential" ] && installed "$essential"; then
    remove_request remove-essential-refused "$manager" "$essential" "$(version "$essential")"
    rc=$?
    if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/remove-out.json && installed "$essential"; then
        result "remove-essential-refused ok ($essential kept: $(grep -o '"message":"[^"]*' /tmp/remove-out.json | cut -c12-120))"
    else
        result "remove-essential-refused FAILED (pkexec status $rc, $(cat /tmp/remove-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
fi
if [ -n "$manager" ] && [ -n "$needed" ]; then
    count_before=$(installed_count)
    remove_request remove-needed-refused "$manager" "$needed" "$(version "$needed")"
    rc=$?
    if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/remove-out.json && installed "$needed" && installed "$leaf"; then
        result "remove-needed-refused ok ($needed kept: $(grep -o '"message":"[^"]*' /tmp/remove-out.json | cut -c12-120))"
    else
        result "remove-needed-refused FAILED (pkexec status $rc, $(cat /tmp/remove-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
    remove_request remove-leaf "$manager" "$leaf" "$(version "$leaf")"
    rc=$?
    count_after=$(installed_count)
    if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/remove-out.json && ! installed "$leaf" && installed "$needed" \
        && [ "$count_after" = "$((count_before - 1))" ]; then
        result "remove-leaf ok ($leaf removed alone, $needed kept, $count_before -> $count_after packages)"
    else
        result "remove-leaf FAILED (pkexec status $rc, $count_before -> $count_after, $(cat /tmp/remove-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
else
    result "package-remove SKIPPED (no prepared packages: manager=$manager needed=$needed)"
fi

cache=/var/cache/apt/archives
if [ "$manager" = dpkg ] && ls "$cache"/tuxmaid-vm-*.deb >/dev/null 2>&1; then
    # The review's fingerprint: every regular file of the cache as "name<TAB>size", sorted.
    fingerprint() { (cd "$cache" && find . -maxdepth 1 -type f -printf '%f\t%s\n' | LC_ALL=C sort | sha256sum | cut -d' ' -f1); }
    debs_before=$(ls "$cache"/*.deb | wc -l)
    echo '{"verb":"package-cache-clean","manager":"apt","expected_sha256":"0000000000000000000000000000000000000000000000000000000000000000"}' > /tmp/cache.json
    say "AGENT cache-stale-refused password"
    pkexec /usr/lib/tuxmaid/tuxmaid-helper package-cache-clean < /tmp/cache.json > /tmp/cache-out.json 2>/tmp/pkexec.err
    rc=$?
    if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/cache-out.json && [ "$(ls "$cache"/*.deb | wc -l)" = "$debs_before" ]; then
        result "cache-stale-refused ok (a review that no longer matches the cache removes nothing)"
    else
        result "cache-stale-refused FAILED (pkexec status $rc, $(cat /tmp/cache-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
    echo "{\"verb\":\"package-cache-clean\",\"manager\":\"apt\",\"expected_sha256\":\"$(fingerprint)\"}" > /tmp/cache.json
    say "AGENT cache-clean password"
    pkexec /usr/lib/tuxmaid/tuxmaid-helper package-cache-clean < /tmp/cache.json > /tmp/cache-out.json 2>/tmp/pkexec.err
    rc=$?
    if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/cache-out.json && ! ls "$cache"/*.deb >/dev/null 2>&1; then
        result "cache-clean ok ($debs_before .deb files removed by apt-get clean: $(grep -o '"message":"[^"]*' /tmp/cache-out.json | cut -c12-120))"
    else
        result "cache-clean FAILED (pkexec status $rc, $(cat /tmp/cache-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
elif [ "$manager" = pacman ]; then
    cache=/var/cache/pacman/pkg
    # The review's fingerprint for pacman: the cache's regular files as "name<TAB>size", then the
    # sync databases (pacman -Sc also removes unused ones) as "sync<TAB>name", each sorted.
    fingerprint() {
        { (cd "$cache" && find . -maxdepth 1 -type f -printf '%f\t%s\n' | LC_ALL=C sort)
          ls /var/lib/pacman/sync | LC_ALL=C sort | sed 's/^/sync\t/'; } | sha256sum | cut -d' ' -f1
    }
    files_before=$(ls "$cache" | wc -l)
    echo '{"verb":"package-cache-clean","manager":"pacman","expected_sha256":"0000000000000000000000000000000000000000000000000000000000000000"}' > /tmp/cache.json
    say "AGENT cache-stale-refused password"
    pkexec /usr/lib/tuxmaid/tuxmaid-helper package-cache-clean < /tmp/cache.json > /tmp/cache-out.json 2>/tmp/pkexec.err
    rc=$?
    if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/cache-out.json && [ "$(ls "$cache" | wc -l)" = "$files_before" ]; then
        result "cache-stale-refused ok (a review that no longer matches the cache removes nothing)"
    else
        result "cache-stale-refused FAILED (pkexec status $rc, $(cat /tmp/cache-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
    # pacman -Sc keeps the files of installed packages and removes the rest, here the leaf
    # package removed above.
    echo "{\"verb\":\"package-cache-clean\",\"manager\":\"pacman\",\"expected_sha256\":\"$(fingerprint)\"}" > /tmp/cache.json
    say "AGENT cache-clean password"
    pkexec /usr/lib/tuxmaid/tuxmaid-helper package-cache-clean < /tmp/cache.json > /tmp/cache-out.json 2>/tmp/pkexec.err
    rc=$?
    if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/cache-out.json && ! ls "$cache"/tree-[0-9]*.pkg.tar.* >/dev/null 2>&1 \
        && ls "$cache"/plasma-desktop-[0-9]*.pkg.tar.* >/dev/null 2>&1; then
        result "cache-clean ok (uninstalled package files removed, installed ones kept: $(grep -o '"message":"[^"]*' /tmp/cache-out.json | cut -c12-120))"
    else
        result "cache-clean FAILED (pkexec status $rc, $(cat /tmp/cache-out.json /tmp/pkexec.err | tr '\n' ' '))"
    fi
else
    result "cache-clean NOT-APPLICABLE (TuxMaid cleans only pacman and APT caches)"
fi

# 7b. The real window in Turkish and the light theme, at 125 % and 150 % scale, with keyboard focus
#     moved by Tab: screenshots for inspection (build/vm/shots). X11 scales through winit's
#     factor; KDE Wayland through kscreen-doctor; GNOME Wayland's scale is not set here.
mkdir -p "$HOME/.config/tuxmaid"
printf '{"language":"tr","theme":"light"}\n' > "$HOME/.config/tuxmaid/settings.json"
output=$(kscreen-doctor -o 2>/dev/null | sed -n 's/^Output: [0-9]* \([^ ]*\).*/\1/p' | head -n 1)
for scale in 1.25 1.5; do
    if [ "$XDG_SESSION_TYPE" = x11 ]; then
        env WINIT_X11_SCALE_FACTOR=$scale tuxmaid >/tmp/tuxmaid-ui.log 2>&1 &
    elif [ -n "$output" ]; then
        kscreen-doctor "output.$output.scale.$scale" >/dev/null 2>&1
        tuxmaid >/tmp/tuxmaid-ui.log 2>&1 &
    else
        result "ui-scale-$scale NOT-APPLICABLE (no scale control for this session here)"
        continue
    fi
    upid=$!
    sleep 20
    say "SCREENSHOT ui-tr-light-$scale-$XDG_SESSION_TYPE"
    say "KEYS tab tab tab tab tab tab"
    sleep 6
    say "SCREENSHOT ui-focus-$scale-$XDG_SESSION_TYPE"
    sleep 4
    if kill -0 "$upid" 2>/dev/null; then
        result "ui-scale-$scale ok (window up in Turkish, light theme; screenshots taken)"
    else
        result "ui-scale-$scale FAILED ($(tail -n 3 /tmp/tuxmaid-ui.log | tr '\n' ' '))"
    fi
    kill "$upid" 2>/dev/null
    wait "$upid" 2>/dev/null
done
[ -n "$output" ] && kscreen-doctor "output.$output.scale.1" >/dev/null 2>&1
rm -f "$HOME/.config/tuxmaid/settings.json"

# 8. Package upgrade and uninstall, as root through pkexec (the VM's own administrator rule asks
#    the agent for the throwaway password). Last, because it removes TuxMaid.
if [ -x /usr/local/sbin/tuxmaid-vm-lifecycle ] && command -v pacman >/dev/null; then
    say "AGENT lifecycle password"
    pkexec /usr/local/sbin/tuxmaid-vm-lifecycle
fi

# 9. The AppImage, started the way a user starts it: through FUSE (no extraction), as this user.
#    It ships no helper; whether a trusted system helper is present is recorded (after step 8 on
#    Arch it is not, because the package was uninstalled).
appimage=$(ls /run/tuxmaid-seed/TuxMaid-*.AppImage 2>/dev/null | head -n 1)
if [ -n "$appimage" ]; then
    cp "$appimage" /tmp/TuxMaid.AppImage && chmod 755 /tmp/TuxMaid.AppImage
    /tmp/TuxMaid.AppImage > /tmp/appimage.log 2>&1 &
    apid=$!
    sleep 25
    mnt=$(awk '$2 ~ /\/\.mount_TuxMai/ {print $2; exit}' /proc/mounts)
    fstype=$(awk -v m="$mnt" '$2 == m {print $3; exit}' /proc/mounts)
    inside=no
    [ -n "$mnt" ] && find "$mnt" -name 'tuxmaid-helper*' 2>/dev/null | grep -q . && inside=yes
    system_helper=absent
    [ -e /usr/lib/tuxmaid/tuxmaid-helper ] && system_helper="present ($(stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper))"
    if kill -0 "$apid" 2>/dev/null && [ -n "$mnt" ] && [ "${fstype#fuse}" != "$fstype" ] && [ "$inside" = no ]; then
        result "appimage ok (running from a $fstype mount, no helper inside the AppImage, system helper $system_helper)"
    else
        result "appimage FAILED (alive=$(kill -0 "$apid" 2>/dev/null && echo yes || echo no) mount=$mnt type=$fstype helper-inside=$inside: $(tail -n 3 /tmp/appimage.log | tr '\n' ' '))"
    fi
    say "SCREENSHOT appimage-$XDG_SESSION_TYPE"
    sleep 5
    kill "$apid" 2>/dev/null
    wait "$apid" 2>/dev/null
fi

say "DONE"
