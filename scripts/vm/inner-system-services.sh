#!/bin/sh
# Runs as root inside the disposable test VM (scripts/vm/run-test-vm.sh), started by
# scripts/test-system-services.sh: system-scope service changes and the privileged helper
# against the guest's own systemd and polkit, in one polkit phase after another.
set -eu
. /payload/env
mkdir -p "$(dirname "$ROOT")"
ln -sfn /payload/src "$ROOT"
in_ctr() { sh -eu -c "$1"; }

# This runs as a service after multi-user.target: systemd is up; start polkit.
in_ctr 'systemctl start polkit.service'

in_ctr '
    useradd -m -u 1000 tester >/dev/null 2>&1 || true
    cat > /etc/systemd/system/tuxmaid-fixture.service <<EOF
[Unit]
Description=TuxMaid disposable fixture service
[Service]
ExecStart=/usr/bin/sleep infinity
[Install]
WantedBy=multi-user.target
EOF
    systemctl daemon-reload
    # A pacman cache like the one verified by hand: nano downloaded only, which installed.
    pacman -Q nano >/dev/null 2>&1 && pacman -R --noconfirm nano >/dev/null 2>&1
    pacman -Sw --noconfirm nano which >/dev/null 2>&1
    pacman -S --noconfirm --needed which >/dev/null 2>&1
    # Docker bind-mounts /etc/hosts; a real system has a plain file there, which the atomic
    # rename needs (over a mount point it fails closed with EBUSY).
    if mountpoint -q /etc/hosts; then
        cp /etc/hosts /tmp/hosts.orig && umount /etc/hosts && cp /tmp/hosts.orig /etc/hosts
        chmod 0644 /etc/hosts
    fi
    # The helper and its policy at the paths a package installs them to.
    install -Dm755 /payload/bin/tuxmaid-helper /usr/lib/tuxmaid/tuxmaid-helper
    install -Dm644 /payload/src/packaging/linux/io.devopen.tuxmaid.policy /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy
'

reset_fixture() { in_ctr 'systemctl enable --now tuxmaid-fixture.service >/dev/null 2>&1'; }

# Install the polkit rule read from stdin (empty: no rule) and restart polkit.
set_rule() {
    sh -eu -c '
        rm -f /etc/polkit-1/rules.d/50-tuxmaid-test.rules
        rule=$(cat)
        if [ -n "$rule" ]; then
            printf "%s\n" "$rule" > /etc/polkit-1/rules.d/50-tuxmaid-test.rules
        fi
        systemctl reset-failed polkit.service 2>/dev/null || true
        systemctl restart polkit.service'
}

# Run the given test binaries (names under /payload/bin) as the test user in one polkit phase.
run_phase() {
    phase=$1
    shift
    reset_fixture
    echo "-- phase $phase"
    phase_status=0
    for tests in "$@"; do
        # "binary" runs every ignored test of the binary; "binary:name" runs only that test.
        bin=${tests%%:*}
        filter=""
        [ "$bin" = "$tests" ] || filter="--exact ${tests#*:}"
        out=$(setpriv --reuid=1000 --regid=1000 --init-groups env -i \
            PATH=/usr/bin:/bin HOME=/home/tester TMPDIR=/tmp TUXMAID_POLKIT_PHASE="$phase" \
            $(ls /payload/bin/"$bin"-* | head -n 1) --ignored --test-threads=1 --nocapture $filter 2>&1) && rc=0 || rc=$?
        if [ $rc = 0 ]; then
            printf '%s\n' "$out" | grep -E '^test |test result|RELOAD_DENIAL'
        else
            printf '%s\n' "$out" | grep -v '^$' | tail -n 25
            phase_status=1
        fi
    done
    return $phase_status
}
both="system_service_tests privileged_helper_tests"

status=0
set_rule </dev/null
run_phase no-agent $both || status=1

set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id.indexOf("org.freedesktop.systemd1.") == 0) {
        return polkit.Result.NO;
    }
});
EOF
run_phase deny $both || status=1

set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user != "tester") { return polkit.Result.NOT_HANDLED; }
    if (action.id == "org.freedesktop.systemd1.manage-units"
        && action.lookup("unit") == "tuxmaid-fixture.service") {
        return polkit.Result.YES;
    }
    if (action.id == "org.freedesktop.systemd1.manage-unit-files"
        || action.id == "org.freedesktop.systemd1.reload-daemon") {
        return polkit.Result.YES;
    }
    return polkit.Result.NOT_HANDLED;
});
EOF
run_phase allow $both || status=1

set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user != "tester") { return polkit.Result.NOT_HANDLED; }
    if (action.id == "org.freedesktop.systemd1.manage-unit-files") { return polkit.Result.YES; }
    if (action.id == "org.freedesktop.systemd1.reload-daemon") { return polkit.Result.NO; }
    return polkit.Result.NOT_HANDLED;
});
EOF
run_phase no-reload $both || status=1

# Only the hosts action is allowed: the hosts change goes through, nothing else is unlocked.
set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id == "io.devopen.tuxmaid.hosts-write") {
        return polkit.Result.YES;
    }
    return polkit.Result.NOT_HANDLED;
});
EOF
run_phase hosts-allow privileged_helper_tests || status=1

# Only the cache action is allowed (last, because it changes the cache for good).
set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id == "io.devopen.tuxmaid.package-cache-clean") {
        return polkit.Result.YES;
    }
    return polkit.Result.NOT_HANDLED;
});
EOF
run_phase cache-allow privileged_helper_tests || status=1

# Only the journal vacuum is allowed.
set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id == "io.devopen.tuxmaid.journal-vacuum") {
        return polkit.Result.YES;
    }
    return polkit.Result.NOT_HANDLED;
});
EOF
run_phase journal-allow privileged_helper_tests:the_journal_vacuum_verb_follows_its_own_polkit_action || status=1

# Only the snapshot listing is allowed: creation and deletion stay refused.
set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id == "io.devopen.tuxmaid.snapshots-list") {
        return polkit.Result.YES;
    }
    return polkit.Result.NOT_HANDLED;
});
EOF
run_phase snapshots-allow privileged_helper_tests:the_snapshot_verbs_follow_their_own_polkit_actions || status=1

# Only package removal is allowed (last: it uninstalls `which` for good).
set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id == "io.devopen.tuxmaid.package-remove") {
        return polkit.Result.YES;
    }
    return polkit.Result.NOT_HANDLED;
});
EOF
run_phase remove-allow privileged_helper_tests:package_removal_follows_polkit_and_never_cascades || status=1

# A helper the user could replace is never trusted: system changes are refused before polkit.
set_rule </dev/null
chown 1000:1000 /usr/lib/tuxmaid/tuxmaid-helper
run_phase helper-user-owned privileged_helper_tests:the_helper_is_trusted_only_when_root_owned_and_installed || status=1
chown 0:0 /usr/lib/tuxmaid/tuxmaid-helper

# User-manager tests (transient user units only) against the guest user's own systemd --user.
echo "-- user manager"
loginctl enable-linger tester
i=0
until [ -S /run/user/1000/bus ] || [ $i -ge 60 ]; do sleep 1; i=$((i + 1)); done
for bin in services_tests systemd_user_unit_tests; do
    out=$(setpriv --reuid=1000 --regid=1000 --init-groups env -i PATH=/usr/bin:/bin \
        HOME=/home/tester TMPDIR=/tmp XDG_RUNTIME_DIR=/run/user/1000 \
        DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus \
        $(ls /payload/bin/"$bin"-* | head -n 1) --ignored --test-threads=1 2>&1) && rc=0 || rc=$?
    printf '%s\n' "$out" | grep -E '^test |test result'
    [ $rc = 0 ] || { printf '%s\n' "$out" | tail -n 20; status=1; }
done

echo "system service verification: $([ $status = 0 ] && echo passed || echo FAILED)"
exit $status
