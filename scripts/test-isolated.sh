#!/bin/sh
# Run every workspace test binary inside a bubblewrap sandbox:
#
#   - the whole host filesystem is mounted READ-ONLY,
#   - /home is replaced by an empty tmpfs (the developer's files are not visible at all),
#   - /tmp and /var/tmp are private tmpfs mounts,
#   - HOME is a fresh directory in that tmpfs and every XDG_* variable is unset,
#   - /run is a private tmpfs (no session or system bus socket, no systemd control socket),
#   - private IPC, network, UTS and cgroup namespaces.
# The host's process table stays visible (no PID namespace): process-signal tests rely on PID 1
# belonging to another user, and they only ever signal children they spawn themselves.
#
# A test that escaped its fixture could therefore neither see nor change a real file. This is the
# runner for destructive integration tests on a developer machine (no root needed: bubblewrap uses
# an unprivileged user namespace). Tests marked #[ignore] (real systemd user manager) are not run
# here, because the sandbox deliberately has no session bus.
#
#   scripts/test-isolated.sh            # all test binaries
#   scripts/test-isolated.sh -p tuxmaid-core
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
command -v bwrap >/dev/null 2>&1 || { echo "bubblewrap (bwrap) is required" >&2; exit 2; }

packages="${*:---workspace}"
# shellcheck disable=SC2086
binaries=$(cargo test $packages --no-run --message-format=json 2>/dev/null \
    | grep '"profile":{[^}]*"test":true' \
    | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p')
[ -n "$binaries" ] || { echo "no test binaries were built" >&2; exit 2; }

total_pass=0
total_fail=0
total_ignored=0
failed_binaries=""
for binary in $binaries; do
    output=$(bwrap \
        --ro-bind / / \
        --dev /dev \
        --proc /proc \
        --tmpfs /tmp \
        --tmpfs /var/tmp \
        --tmpfs /home \
        --tmpfs /run \
        --unshare-ipc --unshare-net --unshare-uts --unshare-cgroup-try \
        --ro-bind "$root" "$root" \
        --dir /home/tester \
        --setenv HOME /home/tester \
        --setenv TMPDIR /tmp \
        --unsetenv XDG_CONFIG_HOME --unsetenv XDG_DATA_HOME \
        --unsetenv XDG_STATE_HOME --unsetenv XDG_CACHE_HOME \
        --unsetenv DBUS_SESSION_BUS_ADDRESS --unsetenv XDG_RUNTIME_DIR \
        --chdir "$root" \
        --die-with-parent \
        --new-session \
        "$binary" 2>&1) || true
    summary=$(printf '%s\n' "$output" | grep -E '^test result:' | tail -n 1)
    pass=$(printf '%s' "$summary" | sed -n 's/.* \([0-9]*\) passed.*/\1/p')
    fail=$(printf '%s' "$summary" | sed -n 's/.* \([0-9]*\) failed.*/\1/p')
    ignored=$(printf '%s' "$summary" | sed -n 's/.* \([0-9]*\) ignored.*/\1/p')
    total_pass=$((total_pass + ${pass:-0}))
    total_fail=$((total_fail + ${fail:-0}))
    total_ignored=$((total_ignored + ${ignored:-0}))
    if [ -z "$summary" ] || [ "${fail:-0}" != 0 ]; then
        failed_binaries="$failed_binaries $(basename "$binary")"
        printf '%s\n' "$output" | grep -E 'FAILED|panicked|error' | head -n 20
    fi
done
echo "isolated: passed=$total_pass failed=$total_fail ignored=$total_ignored"
if [ -n "$failed_binaries" ]; then
    echo "failing binaries:$failed_binaries" >&2
    exit 1
fi
