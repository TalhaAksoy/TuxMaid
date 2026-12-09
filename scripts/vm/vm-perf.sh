#!/bin/sh
# Storage Treemap performance: runs inside a disposable desktop test VM, in the autologged-in
# session of the throwaway user, when scripts/test-vm-desktop.sh is started with
# TUXMAID_VM_MODE=perf. The real application window (crates/tuxmaid-gui/examples/treemap_perf.rs)
# scans the synthetic dataset the first boot generated in ~/perf/data, once per backend in the
# order this boot was given: the first run of the boot meets a cold page cache, the others a warm
# one. Each run's JSON report goes to the host over the serial console. Nothing is deleted.
set -u
say() { echo "TUXMAID-VM $*" > /dev/ttyS0; }

sleep 25
say "SESSION type=${XDG_SESSION_TYPE:-unknown} desktop=${XDG_CURRENT_DESKTOP:-unknown}"
say "VERSIONS $(. /etc/os-release; echo "$PRETTY_NAME"), $(plasmashell --version 2>/dev/null || gnome-shell --version 2>/dev/null), cpus=$(nproc) mem=$(awk '/MemTotal/ {print $2}' /proc/meminfo)kB"
say "RESULT renderer $(grep -m1 -o 'driver: [^,]*' /proc/driver/nvidia/version 2>/dev/null || echo "gpu=$(cat /sys/class/drm/card*/device/vendor 2>/dev/null | tr '\n' ' ')")"
order=$(cat /etc/tuxmaid-perf-order 2>/dev/null)
[ -n "$order" ] || order=sequential+parallel
runs=${TUXMAID_PERF_RUNS:-3}
cache=cold
for backend in $(echo "$order" | tr '+' ' '); do
    i=1
    while [ "$i" -le "$runs" ]; do
        out=/tmp/tuxmaid-perf-$backend-$i.json
        TUXMAID_PERF_PATH=$HOME/perf/data TUXMAID_PERF_OUT=$out TUXMAID_SCAN_ENGINE=$backend \
            TUXMAID_PERF_IDLE_MS=3000 timeout 900 /usr/local/bin/tuxmaid-treemap-perf \
            > /tmp/tuxmaid-perf-$backend-$i.log 2>&1
        status=$?
        if [ -s "$out" ]; then
            say "PERF cache=$cache run=$i $(python3 -c 'import json,sys; print(json.dumps(json.load(open(sys.argv[1])), separators=(",", ":")))' "$out")"
        else
            say "RESULT perf $backend run $i FAILED (exit $status): $(tail -n 3 /tmp/tuxmaid-perf-$backend-$i.log | tr '\n' ' ')"
        fi
        cache=warm
        i=$((i + 1))
    done
done
say "RESULT perf done order=$order"
say "DONE"
