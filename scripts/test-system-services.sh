#!/bin/sh
# Verify system-scope service operations against real systemd and real polkit, inside a
# disposable container that boots systemd as PID 1. Nothing on the host is started, stopped or
# configured: the only unit changed is tuxmaid-fixture.service, which exists only in the
# container, and the container is removed at the end.
#
# This is a container, not a virtual machine: the kernel is the host's, and there is no graphical
# session or interactive polkit agent, so "the user cancels the dialog" is not covered here.
#
#   phase no-agent   no polkit rule and no agent: systemd must refuse
#   phase deny       a polkit rule refuses the test user
#   phase allow      a polkit rule allows the fixture unit only
#   later phases     one rule per TuxMaid action (hosts, cache, journal, snapshots, removal):
#                    each allows its own action and nothing else
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
image=${TUXMAID_TEST_IMAGE:-archlinux:latest}
name=tuxmaid-system-test-$$

test_binary() {
    cargo test -p tuxmaid-core --test "$1" --no-run --message-format=json 2>/dev/null \
        | grep '"profile":{[^}]*"test":true' \
        | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | head -n 1
}
binary=$(test_binary system_service_tests)
helper_tests=$(test_binary privileged_helper_tests)
cargo build -q -p tuxmaid-helper
helper="$root/target/debug/tuxmaid-helper"
[ -n "$binary" ] && [ -n "$helper_tests" ] && [ -x "$helper" ] || { echo "test binaries were not built" >&2; exit 2; }

cleanup() { docker rm -f "$name" >/dev/null 2>&1 || true; }
trap cleanup EXIT INT TERM

docker run -d --name "$name" --privileged --cgroupns=host \
    -v /sys/fs/cgroup:/sys/fs/cgroup:rw --tmpfs /run --tmpfs /run/lock --tmpfs /tmp \
    -v "$binary:/opt/tuxmaid/system_service_tests:ro" \
    -v "$helper_tests:/opt/tuxmaid/privileged_helper_tests:ro" \
    -v "$helper:/opt/tuxmaid/tuxmaid-helper:ro" \
    -v "$root/packaging/linux/io.devopen.tuxmaid.policy:/opt/tuxmaid/io.devopen.tuxmaid.policy:ro" \
    "$image" sh -c 'pacman -Sy --noconfirm --needed polkit >/dev/null 2>&1 && exec /usr/lib/systemd/systemd' >/dev/null

in_ctr() { docker exec "$name" sh -eu -c "$1"; }

# Wait for systemd and polkit.
i=0
until in_ctr 'systemctl is-system-running >/dev/null 2>&1 || [ "$(systemctl is-system-running)" = degraded ]' 2>/dev/null; do
    i=$((i + 1)); [ $i -lt 120 ] || { echo "systemd did not come up" >&2; exit 1; }
    sleep 1
done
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
    pacman -Sw --noconfirm nano which >/dev/null 2>&1
    pacman -S --noconfirm --needed which >/dev/null 2>&1
    # Docker bind-mounts /etc/hosts; a real system has a plain file there, which the atomic
    # rename needs (over a mount point it fails closed with EBUSY).
    if mountpoint -q /etc/hosts; then
        cp /etc/hosts /tmp/hosts.orig && umount /etc/hosts && cp /tmp/hosts.orig /etc/hosts
        chmod 0644 /etc/hosts
    fi
    # The helper and its policy at the paths a package installs them to.
    install -Dm755 /opt/tuxmaid/tuxmaid-helper /usr/lib/tuxmaid/tuxmaid-helper
    install -Dm644 /opt/tuxmaid/io.devopen.tuxmaid.policy /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy
'

reset_fixture() { in_ctr 'systemctl enable --now tuxmaid-fixture.service >/dev/null 2>&1'; }

# Install the polkit rule read from stdin (empty: no rule) and restart polkit.
set_rule() {
    docker exec -i "$name" sh -eu -c '
        rm -f /etc/polkit-1/rules.d/50-tuxmaid-test.rules
        rule=$(cat)
        if [ -n "$rule" ]; then
            printf "%s\n" "$rule" > /etc/polkit-1/rules.d/50-tuxmaid-test.rules
        fi
        systemctl reset-failed polkit.service 2>/dev/null || true
        systemctl restart polkit.service'
}

# Run the given test binaries (names under /opt/tuxmaid) as the test user in one polkit phase.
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
        out=$(docker exec "$name" setpriv --reuid=1000 --regid=1000 --init-groups env -i \
            PATH=/usr/bin:/bin HOME=/home/tester TMPDIR=/tmp TUXMAID_POLKIT_PHASE="$phase" \
            "/opt/tuxmaid/$bin" --ignored --test-threads=1 --nocapture $filter 2>&1) && rc=0 || rc=$?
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

echo "system service verification: $([ $status = 0 ] && echo passed || echo FAILED)"
exit $status
