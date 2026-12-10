#!/bin/sh
# Storage Treemap performance: runs inside a disposable desktop test VM, in the autologged-in
# session of the throwaway user, when scripts/test-vm-desktop.sh is started with
# TUXMAID_VM_MODE=perf. The real application window (crates/tuxmaid-gui/examples/treemap_perf.rs)
# scans the synthetic dataset the first boot generated in ~/perf/data, once per configuration of
# /etc/tuxmaid-perf-configs (label:engine:workers:nice), interleaved, PERF_RUNS times. The first
# run of the boot meets a cold page cache; the others a warm one. Each run's JSON report goes to
# the host over the serial console. Nothing is deleted.
set -u
say() { echo "TUXMAID-VM $*" > /dev/ttyS0; }

sleep 25
say "SESSION type=${XDG_SESSION_TYPE:-unknown} desktop=${XDG_CURRENT_DESKTOP:-unknown}"
say "VERSIONS $(. /etc/os-release; echo "$PRETTY_NAME"), $(plasmashell --version 2>/dev/null || gnome-shell --version 2>/dev/null), cpus=$(nproc) mem=$(awk '/MemTotal/ {print $2}' /proc/meminfo)kB"
configs=$(cat /etc/tuxmaid-perf-configs 2>/dev/null)
[ -n "$configs" ] || configs="seq:sequential:-:0 par:parallel:-:0"
runs=$(cat /etc/tuxmaid-perf-runs 2>/dev/null)
[ -n "$runs" ] || runs=3
cache=cold
run=1
while [ "$run" -le "$runs" ]; do
    for config in $configs; do
        IFS=: read -r label engine workers nice <<CONFIG
$config
CONFIG
        out=/tmp/tuxmaid-perf-$label-$run.json
        worker_setting=""
        [ "$workers" = - ] || worker_setting="TUXMAID_SCAN_WORKERS=$workers"
        # shellcheck disable=SC2086
        env TUXMAID_PERF_PATH="$HOME/perf/data" TUXMAID_PERF_OUT="$out" TUXMAID_SCAN_ENGINE="$engine" \
            TUXMAID_SCAN_NICE="$nice" $worker_setting \
            timeout 900 /usr/local/bin/tuxmaid-treemap-perf > /tmp/tuxmaid-perf-$label-$run.log 2>&1
        status=$?
        if [ -s "$out" ]; then
            say "PERF $label $run cache=$cache $(python3 -c 'import json,sys; print(json.dumps(json.load(open(sys.argv[1])), separators=(",", ":")))' "$out")"
        else
            say "RESULT perf $label run $run FAILED (exit $status): $(tail -n 3 /tmp/tuxmaid-perf-$label-$run.log | tr '\n' ' ')"
        fi
        cache=warm
    done
    run=$((run + 1))
done
say "RESULT perf done configs=$(echo "$configs" | wc -w) runs=$runs"
say "DONE"
