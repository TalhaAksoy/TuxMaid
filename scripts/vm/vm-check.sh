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
say "GRAPHICS dri=$(ls /dev/dri 2>/dev/null | tr '\n' ' ') kms=$(lsmod 2>/dev/null | grep -oE '^(bochs|simpledrm|virtio_gpu)' | tr '\n' ' ') gdm-runtime=$(cat /run/gdm3/custom.conf /run/gdm/custom.conf 2>/dev/null | tr '\n' ' ')"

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

say "DONE"
