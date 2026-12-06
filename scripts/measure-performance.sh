#!/bin/sh
# Measure TuxMaid's start-up time, CPU and memory on this machine, the way docs/PERFORMANCE.md
# describes. It opens real windows (the capture example) on the current desktop session and only
# reads the system; nothing is cleaned or changed.
#
#   scripts/measure-performance.sh                 # starts, idle 30 s, dashboard/processes/packages 60 s
#   MONITOR_SECONDS=1800 scripts/measure-performance.sh monitor   # long System Monitor run
#   scripts/measure-performance.sh scans           # scan throughput and cancellation latency
#
# "Start" is measured twice: with the binary's pages evicted from the page cache first (`dd
# iflag=nocache`; dropping the whole cache would need root, so shared libraries and fonts may
# still be cached) and warm. Every window also records the runtime power state of each discrete
# GPU (/sys/bus/pci/devices/*/power/runtime_status) before, during and after, so a GPU that
# TuxMaid wakes is visible.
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
trap 'exit 130' INT TERM HUP
hz=$(getconf CLK_TCK)

ticks() { awk '{print $14 + $15, $16 + $17}' "/proc/$1/stat"; }
# Runtime power state of every non-boot display controller (a discrete GPU), e.g. "01:00.0=suspended".
dgpu() {
    states=""
    for dev in /sys/bus/pci/devices/*; do
        class=$(cat "$dev/class" 2>/dev/null) || continue
        case "$class" in 0x0300*|0x0302*|0x0380*) ;; *) continue ;; esac
        [ "$(cat "$dev/boot_vga" 2>/dev/null)" = 1 ] && continue
        states="$states ${dev##*/0000:}=$(cat "$dev/power/runtime_status" 2>/dev/null || echo unknown)"
    done
    echo "${states:- none}"
}
status() { awk -v k="$2:" '$1 == k {print $2}' "/proc/$1/status"; }

# Run the capture example on tab $1, measure from second $2 for $3 seconds, print one line.
window() {
    tab=$1 warmup=$2 seconds=$3
    TUXMAID_CAPTURE_TAB=$tab TUXMAID_CAPTURE_DELAY_MS=$(( (warmup + seconds + 5) * 1000 )) \
        TUXMAID_CAPTURE_OUT="$out/$tab.png" "$bin" >/dev/null 2>&1 &
    pid=$!
    gpu_before=$(dgpu)
    sleep "$warmup"
    set -- $(ticks $pid)
    own0=$1 child0=$2
    rss0=$(status $pid VmRSS)
    # Sample memory once a minute (or at the end) to show growth over long windows.
    elapsed=0 samples="" gpu_during=""
    while [ "$elapsed" -lt "$seconds" ]; do
        step=$(( seconds - elapsed < 60 ? seconds - elapsed : 60 ))
        sleep "$step"
        elapsed=$((elapsed + step))
        samples="$samples $(( $(status $pid VmRSS) / 1024 ))"
        gpu_during="$gpu_during$(dgpu)"
    done
    set -- $(ticks $pid)
    own1=$1 child1=$2
    rss=$(status $pid VmRSS) hwm=$(status $pid VmHWM) swap=$(status $pid VmSwap)
    kill $pid 2>/dev/null || true
    wait $pid 2>/dev/null || true
    awk -v o=$((own1 - own0)) -v c=$((child1 - child0)) -v s="$seconds" -v hz="$hz" \
        -v rss="$rss" -v hwm="$hwm" -v swap="${swap:-0}" -v tab="$tab" 'BEGIN {
        printf "%-14s %4ds  own %.2f %%  children %.2f %%  VmRSS %d MiB  VmSwap %d MiB  VmHWM %d MiB\n",
            tab, s, 100 * o / hz / s, 100 * c / hz / s, rss / 1024, swap / 1024, hwm / 1024 }'
    echo "               VmRSS at start of window $((rss0 / 1024)) MiB, per minute:$samples MiB"
    echo "               dGPU before:$gpu_before  during:$(echo "$gpu_during" | tr ' ' '\n' | sort -u | tr '\n' ' ')  after:$(dgpu)"
}

case "${1:-all}" in
    monitor)
        window systemmonitor 10 "${MONITOR_SECONDS:-1800}"
        ;;
    scans)
        cargo test -q --release -p tuxmaid-core --test performance_tests -- --ignored --nocapture \
            --test-threads=1 2>&1 | grep -vE '^(running|$|test )'
        ;;
    all)
        start_once() {
            start=$(date +%s%N)
            TUXMAID_CAPTURE_TAB=smartclean TUXMAID_CAPTURE_DELAY_MS=0 \
                TUXMAID_CAPTURE_OUT="$out/start.png" "$bin" >/dev/null 2>&1
            end=$(date +%s%N)
            printf ' %d' $(( (end - start) / 1000000 ))
        }
        echo "dGPU at start: $(dgpu)"
        echo "start with the binary evicted from the page cache -> first frame saved, window closed (ms):"
        for i in 1 2 3 4 5 6; do
            dd if="$bin" iflag=nocache count=0 status=none
            start_once
        done
        echo
        echo "warm start (ms):"
        for i in 1 2 3 4 5 6; do start_once; done
        echo
        window smartclean 10 30
        window dashboard 10 60
        window memorymanagement 10 60
        window packages 10 60
        ;;
esac
