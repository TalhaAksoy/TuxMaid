#!/usr/bin/env python3
"""Summarise treemap_perf version-2 reports (bench/scanbench/gui-matrix.sh output).

    gui-summary.py <report dir or files...> [--runs] [--cold]

Per configuration (CPU count, label): medians over runs of each run's values in the observed
phases (refresh-*, scroll, resize, navigate-during-scan, cancel; every one observed for the same
fixed window). Long frames and stalls are totals over those phases and runs, with the number of
frames they come from. --runs prints one row per run as well.
"""
import glob
import json
import os
import statistics
import sys

args = [a for a in sys.argv[1:] if not a.startswith("--")]
per_run = "--runs" in sys.argv
files = []
for a in args:
    files += sorted(glob.glob(os.path.join(a, "*.json"))) if os.path.isdir(a) else [a]

OBSERVED = ("refresh-", "scroll", "resize", "navigate-during-scan", "cancel", "background-modules")


def med(values):
    values = [v for v in values if v is not None]
    return statistics.median(values) if values else None


def fmt(v, digits=1):
    return "–" if v is None else f"{v:.{digits}f}"


rows = {}
for f in files:
    r = json.load(open(f))
    if r.get("version") != 2:
        continue
    # The first run of a VM boot meets a cold page cache: reported apart (--cold), never pooled.
    if (r.get("cache") == "cold") != ("--cold" in sys.argv):
        continue
    cpus = r["cpus"]
    label = os.path.basename(f).rsplit("-", 1)[0].split("-", 1)[1]
    phases = [p for p in r["phases"] if p["phase"].startswith(OBSERVED)]
    refresh = [p for p in r["phases"] if p["phase"].startswith("refresh-") and p["phase"] != "refresh-before-cancel"]
    frames = sum(p["interval_ms"]["n"] for p in phases if p["interval_ms"])
    long_ = sum(p["interval_ms"]["over_33ms"] for p in phases if p["interval_ms"])
    stalls = sum(p["interval_ms"]["over_100ms"] for p in phases if p["interval_ms"])
    run = {
        "file": os.path.basename(f),
        "adapter": r.get("adapter"),
        "session": f"{r.get('desktop')}/{r.get('session')}",
        "workers": r["workers"],
        "nice": r["nice"],
        "scan_ms": med([p["final_ms"] for p in refresh]),
        "first_row_ms": med([p["first_row_ms"] for p in refresh]),
        "p50": med([p["interval_ms"]["p50"] for p in phases if p["interval_ms"]]),
        "p95": med([p["interval_ms"]["p95"] for p in phases if p["interval_ms"]]),
        "p99": med([p["interval_ms"]["p99"] for p in phases if p["interval_ms"]]),
        "max": max([p["interval_ms"]["max"] for p in phases if p["interval_ms"]], default=None),
        "input_p95": med([p["input_ms"]["p95"] for p in phases if p["input_ms"]]),
        "frames": frames,
        "long": long_,
        "stalls": stalls,
        "scroll": next(((p["scroll_consumed"], p["wheel_events"]) for p in r["phases"] if p["phase"] == "scroll"), None),
        "shutdown_ms": next((p["shutdown_ms"] for p in r["phases"] if p["phase"] == "cancel"), None),
        "modules_ms": next((p["final_ms"] for p in r["phases"] if p["phase"] == "background-modules"), None),
        "cpu_ms": med([p["cpu_ms"] for p in refresh]),
        "rss_mib": max(p["peak_rss_kib"] for p in r["phases"]) / 1024,
        "threads": max(p["peak_threads"] for p in r["phases"]),
        "fds": max(p["peak_fds"] for p in r["phases"]),
    }
    rows.setdefault((cpus, label), []).append(run)

head = ("| CPUs | config | runs | workers | nice | scan ms | first row ms | frame p50 | p95 | p99 | max | "
        "input p95 | long frames (>33 ms) | stalls (>100 ms) | scroll consumed | cancel → workers gone ms | "
        "CPU ms per refresh | peak RSS MiB | threads | fds |")
print(head)
print("|" + "---|" * 20)
for (cpus, label), runs in sorted(rows.items()):
    frames = sum(r["frames"] for r in runs)
    long_ = sum(r["long"] for r in runs)
    stalls = sum(r["stalls"] for r in runs)
    scroll = [r["scroll"] for r in runs if r["scroll"]]
    print(f"| {cpus} | {label} | {len(runs)} | {runs[0]['workers']} | {runs[0]['nice']} | "
          f"{fmt(med([r['scan_ms'] for r in runs]))} | {fmt(med([r['first_row_ms'] for r in runs]))} | "
          f"{fmt(med([r['p50'] for r in runs]))} | {fmt(med([r['p95'] for r in runs]))} | "
          f"{fmt(med([r['p99'] for r in runs]))} | {fmt(max(r['max'] or 0 for r in runs), 0)} | "
          f"{fmt(med([r['input_p95'] for r in runs]), 2)} | {long_}/{frames} ({100 * long_ / max(frames, 1):.1f} %) | "
          f"{stalls} | {sum(s[0] for s in scroll)}/{sum(s[1] for s in scroll)} | "
          f"{fmt(med([r['shutdown_ms'] for r in runs]))} | {fmt(med([r['cpu_ms'] for r in runs]), 0)} | "
          f"{fmt(max(r['rss_mib'] for r in runs))} | {max(r['threads'] for r in runs)} | {max(r['fds'] for r in runs)} |")
adapters = sorted({str(r["adapter"]) + " " + r["session"] for runs in rows.values() for r in runs})
print()
print("Renderer/session:", "; ".join(adapters))
if per_run:
    print()
    print("| run | scan ms | p95 | p99 | long/frames | stalls | input p95 | cancel ms |")
    print("|---|---|---|---|---|---|---|---|")
    for (cpus, label), runs in sorted(rows.items()):
        for r in runs:
            print(f"| {r['file']} | {fmt(r['scan_ms'])} | {fmt(r['p95'])} | {fmt(r['p99'])} | "
                  f"{r['long']}/{r['frames']} | {r['stalls']} | {fmt(r['input_p95'], 2)} | {fmt(r['shutdown_ms'])} |")
