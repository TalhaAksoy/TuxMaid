#!/bin/sh
# Regenerate the crate tables of THIRD_PARTY_NOTICES.md from `cargo metadata --locked`: every
# normal and build dependency of the workspace, for all target platforms. The text above the
# "## Rust crates linked into the release binary" heading is kept as it is.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
cargo metadata --format-version 1 --locked | python3 -I -c '
import json, sys
from collections import Counter

meta = json.load(sys.stdin)
nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
members = set(meta["workspace_members"])
seen, stack = set(), list(members)
while stack:
    current = stack.pop()
    if current in seen:
        continue
    seen.add(current)
    for dep in nodes[current]["deps"]:
        if any(kind["kind"] in (None, "build") for kind in dep["dep_kinds"]):
            stack.append(dep["pkg"])

crates = sorted(
    (p for p in meta["packages"] if p["id"] in seen and p["id"] not in members),
    key=lambda p: (p["name"], p["version"]),
)
licenses = Counter((p["license"] or "UNKNOWN") for p in crates)

path = "THIRD_PARTY_NOTICES.md"
text = open(path, encoding="utf-8").read()
heading = "## Rust crates linked into the release binary"
head = text[: text.index(heading)]
out = [head + heading, "",
       "Generated from `cargo metadata --locked` (normal and build dependencies of the workspace,",
       "all target platforms) by `scripts/update-third-party-notices.sh`. Regenerate after",
       "dependency changes.", "",
       "### License summary", "", "| License expression | Crates |", "|---|---|"]
for expression, count in sorted(licenses.items(), key=lambda item: (-item[1], item[0])):
    out.append(f"| {expression} | {count} |")
out += ["", "### Crates", "", "| Crate | Version | License | Repository |", "|---|---|---|---|"]
for p in crates:
    name, version = p["name"], p["version"]
    license, repository = p["license"] or "UNKNOWN", p.get("repository") or ""
    out.append(f"| {name} | {version} | {license} | {repository} |")
open(path, "w", encoding="utf-8").write("\n".join(out) + "\n")
print(f"{len(crates)} crates, {len(licenses)} license expressions")
'
