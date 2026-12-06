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
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
image=${TUXMAID_TEST_IMAGE:-archlinux:latest}
name=tuxmaid-system-test-$$

binary=$(cargo test -p tuxmaid-core --test system_service_tests --no-run --message-format=json 2>/dev/null \
    | grep '"profile":{[^}]*"test":true' \
    | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | head -n 1)
[ -n "$binary" ] || { echo "test binary was not built" >&2; exit 2; }

cleanup() { docker rm -f "$name" >/dev/null 2>&1 || true; }
trap cleanup EXIT INT TERM

docker run -d --name "$name" --privileged --cgroupns=host \
    -v /sys/fs/cgroup:/sys/fs/cgroup:rw --tmpfs /run --tmpfs /run/lock --tmpfs /tmp \
    -v "$binary:/opt/tuxmaid/system_service_tests:ro" \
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
        systemctl restart polkit.service'
}

run_phase() {
    phase=$1
    reset_fixture
    echo "-- phase $phase"
    out=$(docker exec "$name" setpriv --reuid=1000 --regid=1000 --init-groups env -i \
        PATH=/usr/bin:/bin HOME=/home/tester TMPDIR=/tmp TUXMAID_POLKIT_PHASE="$phase" \
        /opt/tuxmaid/system_service_tests --ignored --test-threads=1 --nocapture 2>&1) && rc=0 || rc=$?
    if [ $rc = 0 ]; then
        printf '%s\n' "$out" | grep -E '^test |test result|RELOAD_DENIAL'
    else
        printf '%s\n' "$out" | grep -v '^$' | tail -n 25
    fi
    return $rc
}

status=0
set_rule </dev/null
run_phase no-agent || status=1

set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id.indexOf("org.freedesktop.systemd1.") == 0) {
        return polkit.Result.NO;
    }
});
EOF
run_phase deny || status=1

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
run_phase allow || status=1

set_rule <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user != "tester") { return polkit.Result.NOT_HANDLED; }
    if (action.id == "org.freedesktop.systemd1.manage-unit-files") { return polkit.Result.YES; }
    if (action.id == "org.freedesktop.systemd1.reload-daemon") { return polkit.Result.NO; }
    return polkit.Result.NOT_HANDLED;
});
EOF
run_phase no-reload || status=1

echo "system service verification: $([ $status = 0 ] && echo passed || echo FAILED)"
exit $status
