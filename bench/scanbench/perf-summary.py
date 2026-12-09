#!/usr/bin/env python3
"""Summarise Treemap performance reports (crates/tuxmaid-gui/examples/treemap_perf.rs).

Input: JSON report files, or perf.txt files from scripts/test-vm-desktop.sh (TUXMAID_VM_MODE=perf),
whose lines are `cache=<cold|warm> run=<n> <json>`. Output: one Markdown table per environment,
medians over the runs of each backend and cache state.
"""
import json
import statistics
import sys


def reports(paths):
    for path in paths:
        if path.endswith(".json"):
            yield "warm?", json.load(open(path))
            continue
        for line in open(path):
            head, _, body = line.strip().partition(" run=")
            cache = head.replace("cache=", "")
            yield cache, json.loads(body.split(" ", 1)[1])


def med(values):
    values = [v for v in values if v is not None]
    return round(statistics.median(values), 1) if values else None


rows = {}
for cache, report in reports(sys.argv[1:]):
    phases = {p["phase"]: p for p in report["phases"]}
    key = (report["backend"], cache)
    rows.setdefault(key, []).append((report, phases))

print("| backend | cache | runs | startup ms | first row ms | first scan final ms | refresh final ms | "
      "ui ms median / p95 (scan) | frame interval p95 (scan) | input ms p95 (scan) | frames (scan) | frames > 33 ms (scan) | idle CPU % | "
      "peak RSS MiB | RSS after refreshes MiB | peak threads | peak fds | into child ms | back ms | cancel ms |")
print("|" + "---|" * 20)
adapters = sorted({str(r.get("adapter")) for items in rows.values() for r, _ in items})
for (backend, cache), items in sorted(rows.items()):
    def ph(name, field, sub=None):
        out = []
        for _, phases in items:
            p = phases.get(name)
            if p is None:
                continue
            v = p.get(field)
            if sub and isinstance(v, dict):
                v = v.get(sub)
            out.append(v)
        return out
    refresh = [v for i in (1, 2, 3) for v in ph(f"refresh-{i}", "final_ms")]
    print(f"| {backend} | {cache} | {len(items)} | {med([r['startup_ms'] for r, _ in items])} | "
          f"{med(ph('first-scan', 'first_row_ms'))} | {med(ph('first-scan', 'final_ms'))} | {med(refresh)} | "
          f"{med(ph('first-scan', 'ui_ms', 'median'))} / {med(ph('first-scan', 'ui_ms', 'p95'))} | "
          f"{med(ph('first-scan', 'interval_ms', 'p95'))} | {med(ph('first-scan', 'input_ms', 'p95'))} | "
          f"{sum(v or 0 for v in ph('first-scan', 'interval_ms', 'n'))} | "
          f"{sum(v or 0 for v in ph('first-scan', 'interval_ms', 'over_33ms'))} | "
          f"{med([v * 100 for v in ph('idle', 'cpu_utilization')])} | "
          f"{med([v / 1024 for v in ph('first-scan', 'peak_rss_kib')])} | "
          f"{med([v / 1024 for v in ph('refresh-3', 'rss_end_kib')])} | "
          f"{max(ph('first-scan', 'peak_threads') + ph('refresh-1', 'peak_threads'), default=None)} | "
          f"{max(ph('first-scan', 'peak_fds') + ph('refresh-1', 'peak_fds'), default=None)} | "
          f"{med(ph('navigate-into-child', 'final_ms'))} | {med(ph('navigate-back-to-parent', 'final_ms'))} | "
          f"{med(ph('cancel-refresh', 'final_ms'))} |")
print()
print("Adapter:", "; ".join(adapters), "— medians over runs; p95 values are per-run p95s, medianed.")
