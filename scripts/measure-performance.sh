#!/bin/sh
# Measure TuxMaid's start-up time, CPU and memory on this machine, the way docs/PERFORMANCE.md
# describes. It opens real windows (the capture example) on the current desktop session and only
# reads the system; nothing is cleaned or changed.
#
#   scripts/measure-performance.sh                 # cold start x6, idle 30 s, dashboard 60 s
#   MONITOR_SECONDS=1800 scripts/measure-performance.sh monitor   # long System Monitor run
#
# CPU is utime+stime (own) and cutime+cstime (children, e.g. nvidia-smi) from /proc/<pid>/stat
# over the window, as a percentage of one CPU. Memory is VmRSS, VmSwap (resident + swapped is the
# footprint; under memory pressure RSS alone shrinks) and VmHWM (peak RSS) from /proc/<pid>/status.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
cargo build --release -q -p tuxmaid-gui --example ui_capture
bin="$root/target/release/examples/ui_capture"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
hz=$(getconf CLK_TCK)

ticks() { awk '{print $14 + $15, $16 + $17}' "/proc/$1/stat"; }
status() { awk -v k="$2:" '$1 == k {print $2}' "/proc/$1/status"; }

# Run the capture example on tab $1, measure from second $2 for $3 seconds, print one line.
window() {
    tab=$1 warmup=$2 seconds=$3
    TUXMAID_CAPTURE_TAB=$tab TUXMAID_CAPTURE_DELAY_MS=$(( (warmup + seconds + 5) * 1000 )) \
        TUXMAID_CAPTURE_OUT="$out/$tab.png" "$bin" >/dev/null 2>&1 &
    pid=$!
    sleep "$warmup"
    set -- $(ticks $pid)
    own0=$1 child0=$2
    sleep "$seconds"
    set -- $(ticks $pid)
    own1=$1 child1=$2
    rss=$(status $pid VmRSS) hwm=$(status $pid VmHWM) swap=$(status $pid VmSwap)
    kill $pid 2>/dev/null || true
    wait $pid 2>/dev/null || true
    awk -v o=$((own1 - own0)) -v c=$((child1 - child0)) -v s="$seconds" -v hz="$hz" \
        -v rss="$rss" -v hwm="$hwm" -v swap="${swap:-0}" -v tab="$tab" 'BEGIN {
        printf "%-14s %4ds  own %.2f %%  children %.2f %%  VmRSS %d MiB  VmSwap %d MiB  VmHWM %d MiB\n",
            tab, s, 100 * o / hz / s, 100 * c / hz / s, rss / 1024, swap / 1024, hwm / 1024 }'
}

case "${1:-all}" in
    monitor)
        window systemmonitor 10 "${MONITOR_SECONDS:-1800}"
        ;;
    all)
        echo "cold start -> first frame saved and window closed (ms):"
        for i in 1 2 3 4 5 6; do
            start=$(date +%s%N)
            TUXMAID_CAPTURE_TAB=smartclean TUXMAID_CAPTURE_DELAY_MS=0 \
                TUXMAID_CAPTURE_OUT="$out/start.png" "$bin" >/dev/null 2>&1
            end=$(date +%s%N)
            printf ' %d' $(( (end - start) / 1000000 ))
        done
        echo
        window smartclean 10 30
        window dashboard 10 60
        ;;
esac
