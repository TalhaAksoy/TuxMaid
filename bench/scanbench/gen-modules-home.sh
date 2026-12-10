#!/bin/sh
# A disposable synthetic home for the module benchmarks (Project Purge, Developer Storage, Browser
# Privacy, Smart Downloads): projects with node_modules and target folders, developer caches, a
# Chromium profile cache and a Downloads folder. Everything is created below the given directory,
# which must not exist yet; nothing else is touched.
#
#   bench/scanbench/gen-modules-home.sh build/datasets/modhome
set -eu
out=$1
[ ! -e "$out" ] || { echo "$out exists; remove it with bench/scanbench/remove-dataset.sh first" >&2; exit 2; }
gen=$(dirname "$0")/target/release/scanbench
[ -x "$gen" ] || { echo "build bench/scanbench first" >&2; exit 2; }
mkdir -p "$out"
seed=100
g() { seed=$((seed + 1)); "$gen" gen --out "$1" --seed "$seed" --entries "$2" --plain > /dev/null; }
for i in $(seq 1 20); do
    p="$out/Projects/web-$i"
    mkdir -p "$p"
    echo '{"name":"web"}' > "$p/package.json"
    g "$p/node_modules" 15000
done
for i in $(seq 1 5); do
    p="$out/Projects/rust-$i"
    mkdir -p "$p/src"
    printf '[package]\nname = "r"\n' > "$p/Cargo.toml"
    g "$p/target" 20000
done
g "$out/.cargo/registry/cache" 100000
g "$out/.npm/_cacache" 100000
mkdir -p "$out/.config/google-chrome/Default"
echo '{}' > "$out/.config/google-chrome/Default/Preferences"
g "$out/.cache/google-chrome/Default/Cache" 100000
g "$out/.cache/google-chrome/Default/Code Cache" 20000
mkdir -p "$out/Downloads"
for i in $(seq 1 1000); do
    for ext in deb zip part iso; do
        head -c $((i * 37 % 9000 + 100)) /dev/zero > "$out/Downloads/file-$i.$ext"
    done
done
du -s --apparent-size "$out" | cut -f1 | xargs printf 'modhome: %s KiB apparent, '
find "$out" | wc -l | xargs printf '%s entries\n'
