#!/bin/sh
# Run the real-window Treemap harness (crates/tuxmaid-gui/examples/treemap_perf.rs) over a matrix
# of worker policies, interleaved, several runs each. Every run writes one JSON report.
#
#   bench/scanbench/gui-matrix.sh <harness> <dataset> <out dir> <runs> "<cpus list>" <config>...
#
# A config is label:engine:workers:nice, e.g. seq:sequential:-:0 or half-n10:parallel:half:10
# (workers "-" keeps the default). "<cpus list>" restricts the process's CPU affinity with
# taskset, to stand in for machines with fewer CPUs ("all": no restriction); nothing inside the
# application is pinned. Read-only apart from the reports.
set -eu
harness=$1 dataset=$2 out=$3 runs=$4 cpus_list=$5
shift 5
configs="$*"
mkdir -p "$out"
for run in $(seq 1 "$runs"); do
    for cpus in $cpus_list; do
        for config in $configs; do
            IFS=: read -r label engine workers nice <<CONFIG
$config
CONFIG
            file="$out/cpu$cpus-$label-$run.json"
            affinity=""
            [ "$cpus" = all ] || affinity="taskset -c 0-$((cpus - 1))"
            worker_setting=""
            [ "$workers" = - ] || worker_setting="TUXMAID_SCAN_WORKERS=$workers"
            # shellcheck disable=SC2086
            timeout 900 env TUXMAID_PERF_PATH="$dataset" TUXMAID_PERF_OUT="$file" \
                TUXMAID_SCAN_ENGINE="$engine" TUXMAID_SCAN_NICE="$nice" $worker_setting \
                $affinity "$harness" > /dev/null 2>&1 || echo "run failed: $file" >&2
        done
    done
done
