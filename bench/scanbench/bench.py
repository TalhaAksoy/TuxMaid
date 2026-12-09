#!/usr/bin/env python3
"""Interleaved benchmark runner and summariser for scanbench.

  bench.py run  --out RESULTS.jsonl --datasets d100k,d1m --repeat 10 \
                --case "OLD:treemap-legacy" --case "NEW:treemap-parallel:8" ...
  bench.py summary RESULTS.jsonl

A case is BINARY_KEY:BACKEND[:THREADS[:WORKLOAD]], or EXEC:NAME for an external tool (fd, find,
du). Binary keys: OLD (the frozen 88c78e7 harness), NEW (this branch). Every repetition runs every
case once, in a rotated order, so slow drift (heat, background load) hits all cases alike. Every
run is kept, failed ones included; the summary reports median, mean, min, max and p95 (p95 only
with 20 or more runs).
"""
import argparse
import json
import os
import statistics
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
BINARIES = {
    "OLD": os.path.join(ROOT, "build", "scanbench-baseline-88c78e7"),
    "NEW": os.path.join(HERE, "target", "release", "scanbench"),
    # The engine reading directories through dup + fdopendir instead of getdents64 (A/B only).
    "STREAM": os.path.join(ROOT, "build", "scanbench-stream"),
    # The engine collecting each directory's names before handling them (A/B only).
    "VEC": os.path.join(ROOT, "build", "scanbench-vec"),
}
EXTERNAL = {
    # Equivalent policy: hidden included, no ignore files, no symlink following, one filesystem.
    "fd": lambda root: ["fd", "--hidden", "--no-ignore", "--one-file-system", "--unrestricted", ".", root],
    "find": lambda root: ["find", root, "-xdev"],
    "du": lambda root: ["du", "-s", "-x", "--block-size=1", root],
    # Text output through the same pipe sink as fd (level 5 of the fd comparison).
    "fd-j8": lambda root: ["fd", "-HI", "--one-file-system", "-j8", ".", root],
    "fd-filter-j8": lambda root: ["fd", "-HI", "--one-file-system", "-j8", "a", root],
    "engine-print": lambda root: [BINARIES["NEW"], "run", "--backend", "engine-print", "--root", root, "--threads", "8"],
    "ignore-print": lambda root: [BINARIES["NEW"], "run", "--backend", "ignore-print", "--root", root, "--threads", "8"],
}


def one(case, dataset_path, cancel_after=None):
    parts = case.split(":")
    if parts[0] == "EXEC":
        cmd = [BINARIES["NEW"], "exec", "--"] + EXTERNAL[parts[1]](dataset_path)
    else:
        binary, backend = BINARIES[parts[0]], parts[1]
        threads = parts[2] if len(parts) > 2 else "8"
        workload = parts[3] if len(parts) > 3 else "meta"
        cmd = [binary, "run", "--backend", backend, "--root", dataset_path,
               "--threads", threads, "--workload", workload]
        if cancel_after is not None:
            cmd += ["--cancel-after-ms", str(cancel_after)]
    started = time.time()
    proc = subprocess.run(cmd, capture_output=True, text=True)
    record = {"case": case, "started": started, "exit": proc.returncode}
    try:
        record.update(json.loads(proc.stdout.strip().splitlines()[-1]))
    except (ValueError, IndexError):
        record["error"] = proc.stderr[-500:]
    return record


def run(args):
    cases = args.case
    with open(args.out, "a") as out:
        for rep in range(args.repeat):
            for dataset in args.datasets.split(","):
                path = os.path.join(ROOT, "build", "datasets", dataset)
                order = cases[rep % len(cases):] + cases[:rep % len(cases)]
                for case in order:
                    record = one(case, path, args.cancel_after)
                    record.update({"dataset": dataset, "rep": rep})
                    out.write(json.dumps(record) + "\n")
                    out.flush()
                    print(f"rep {rep} {dataset} {case} {record.get('wall_ms', 'FAIL'):.1f} ms"
                          if "wall_ms" in record else f"rep {rep} {dataset} {case} FAIL",
                          file=sys.stderr)


def pct(values, q):
    values = sorted(values)
    if not values:
        return None
    k = (len(values) - 1) * q
    lo, hi = int(k), min(int(k) + 1, len(values) - 1)
    return values[lo] + (values[hi] - values[lo]) * (k - lo)


def summary(args):
    rows = {}
    for line in open(args.results):
        r = json.loads(line)
        rows.setdefault((r["dataset"], r["case"]), []).append(r)
    print("| dataset | case | runs | failed | median ms | mean | min | max | p95 | user ms | sys ms | peak RSS MiB | entries/s | allocated bytes | complete | first entry ms | cancel ms |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|")
    for (dataset, case), runs in sorted(rows.items()):
        ok = [r for r in runs if "wall_ms" in r]
        failed = len(runs) - len(ok)
        if not ok:
            print(f"| {dataset} | {case} | {len(runs)} | {failed} | – |")
            continue
        wall = [r["wall_ms"] for r in ok]
        med = lambda key: statistics.median([r[key] for r in ok if r.get(key) is not None]) if any(r.get(key) is not None for r in ok) else None
        found = ok[0].get("found", {})
        alloc = sorted({r.get("found", {}).get("allocated_bytes") for r in ok})
        complete = sorted({str(r.get("found", {}).get("complete")) for r in ok})
        p95 = f"{pct(wall, 0.95):.1f}" if len(wall) >= 20 else "n<20"
        first = med("first_row_ms") if any(r.get("first_row_ms") for r in ok) else med("first_entry_ms")
        cancel = med("cancel_latency_ms")
        eps = med("entries_per_s")
        print(f"| {dataset} | {case} | {len(runs)} | {failed} | {statistics.median(wall):.1f} | "
              f"{statistics.mean(wall):.1f} | {min(wall):.1f} | {max(wall):.1f} | {p95} | "
              f"{med('user_cpu_ms'):.0f} | {med('sys_cpu_ms'):.0f} | {med('peak_rss_kib') / 1024:.1f} | "
              f"{eps:.0f} | {','.join(str(a) for a in alloc)} | {','.join(complete)} | "
              f"{'' if first is None else f'{first:.1f}'} | {'' if cancel is None else f'{cancel:.1f}'} |"
              if eps is not None else
              f"| {dataset} | {case} | {len(runs)} | {failed} | {statistics.median(wall):.1f} | "
              f"{statistics.mean(wall):.1f} | {min(wall):.1f} | {max(wall):.1f} | {p95} | "
              f"{med('user_cpu_ms'):.0f} | {med('sys_cpu_ms'):.0f} | {med('peak_rss_kib') / 1024:.1f} | – | – | – | – | – |")


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("--out", required=True)
    r.add_argument("--datasets", required=True)
    r.add_argument("--repeat", type=int, default=10)
    r.add_argument("--case", action="append", required=True)
    r.add_argument("--cancel-after", type=int)
    s = sub.add_parser("summary")
    s.add_argument("results")
    a = p.parse_args()
    run(a) if a.cmd == "run" else summary(a)


if __name__ == "__main__":
    main()
