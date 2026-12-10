#!/bin/sh
# Smoke test of the seven scanning-engine modules: runs inside a disposable desktop test VM, in
# the autologged-in session of the throwaway user, when scripts/test-vm-desktop.sh is started with
# TUXMAID_VM_MODE=smoke. Synthetic data only (the acceptance fixtures and a 100 000-entry tree in
# ~/Documents/bulk); the real window runs crates/tuxmaid-gui/examples/module_smoke.rs with the
# installed package's default backend, then with TUXMAID_SCAN_ENGINE=sequential. Nothing is
# deleted or staged.
set -u
say() { echo "TUXMAID-VM $*" > /dev/ttyS0; }
sleep 25
say "SESSION type=${XDG_SESSION_TYPE:-unknown} desktop=${XDG_CURRENT_DESKTOP:-unknown} cpus=$(nproc)"
TUXMAID_ACCEPT_FIXTURE_HOME=$HOME TUXMAID_ACCEPT_LARGE_MIB=64 \
    sh /usr/local/lib/tuxmaid-vm/accept-fixtures.sh > /tmp/fixtures.log 2>&1 \
    || say "RESULT fixtures FAILED: $(tail -n 2 /tmp/fixtures.log | tr '\n' ' ')"
/usr/local/bin/tuxmaid-scanbench gen --out "$HOME/Documents/bulk" --seed 42 --entries 100000 --plain \
    > /dev/null 2>&1 || say "RESULT bulk data FAILED"
sync
for label in default sequential; do
    out=/tmp/smoke-$label.json
    if [ "$label" = sequential ]; then
        TUXMAID_SCAN_ENGINE=sequential TUXMAID_SMOKE_OUT=$out timeout 1800 /usr/local/bin/tuxmaid-module-smoke > /tmp/smoke-$label.log 2>&1
    else
        TUXMAID_SMOKE_OUT=$out timeout 1800 /usr/local/bin/tuxmaid-module-smoke > /tmp/smoke-$label.log 2>&1
    fi
    status=$?
    if [ -s "$out" ]; then
        say "SMOKE $label $(python3 -c 'import json,sys; print(json.dumps(json.load(open(sys.argv[1])), separators=(",", ":")))' "$out")"
    else
        say "RESULT smoke $label FAILED (exit $status): $(tail -n 3 /tmp/smoke-$label.log | tr '\n' ' ')"
    fi
done
say "DONE"
