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

# 1. The GUI starts in the real session and stays up.
tuxmaid >/tmp/tuxmaid.log 2>&1 &
pid=$!
sleep 25
if kill -0 "$pid" 2>/dev/null; then
    result "launch ok"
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

say "DONE"
