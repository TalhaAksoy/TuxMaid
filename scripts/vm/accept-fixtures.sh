#!/bin/sh
# Synthetic test data for the manual acceptance test, created in $HOME. Used by
# scripts/vm/vm-accept.sh inside the disposable acceptance VM and by the discovery test
# (crates/tuxmaid-gui/tests/acceptance_fixture_tests.rs) in a disposable home. It only creates
# files, never removes anything, and refuses unless the caller names this very home in
# TUXMAID_ACCEPT_FIXTURE_HOME.
#   TUXMAID_ACCEPT_LARGE_MIB  size of the large old file (default 520, above Large & Old Files'
#                             default 500 MiB minimum)
set -eu
[ "${TUXMAID_ACCEPT_FIXTURE_HOME:-}" = "$HOME" ] || { echo "refusing: TUXMAID_ACCEPT_FIXTURE_HOME must be \$HOME" >&2; exit 1; }
large_mib=${TUXMAID_ACCEPT_LARGE_MIB:-520}
days_ago() { touch -d "$1 days ago" "$2"; }
blob() { # path size-in-KiB
    mkdir -p "$(dirname "$1")"
    head -c "$(( $2 * 1024 ))" /dev/urandom > "$1"
}
# B1 Smart Clean: a user cache folder (permanent deletion) and thumbnails (contents deleted).
for n in 1 2 3; do blob "$HOME/.cache/tuxmaid-accept-cache/part$n/data.bin" 512; done
for n in 1 2 3 4; do blob "$HOME/.cache/thumbnails/normal/accept-$n.png" 64; done
# B2 Project Purge: build output of two projects (moved to the Trash).
mkdir -p "$HOME/Projects/demo-rust/src" "$HOME/Projects/demo-node"
printf '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2021"\n' > "$HOME/Projects/demo-rust/Cargo.toml"
printf 'fn main() {}\n' > "$HOME/Projects/demo-rust/src/main.rs"
blob "$HOME/Projects/demo-rust/target/debug/demo" 20480
printf '{"name":"demo","version":"1.0.0"}\n' > "$HOME/Projects/demo-node/package.json"
blob "$HOME/Projects/demo-node/node_modules/left-pad/index.js" 64
# B3 Duplicate Finder: two identical copies (one is moved to the Trash).
blob "$HOME/Documents/accept/duplicate.bin" 2048
cp "$HOME/Documents/accept/duplicate.bin" "$HOME/Documents/accept/duplicate-copy.bin"
# B4 Large & Old Files: one large file not used for over a year.
mkdir -p "$HOME/Documents/accept"
head -c "$(( large_mib * 1024 * 1024 ))" /dev/zero > "$HOME/Documents/accept/large-old.bin"
days_ago 400 "$HOME/Documents/accept/large-old.bin"
# B5 Smart Downloads: an old installer.
blob "$HOME/Downloads/accept-installer.deb" 1024
days_ago 60 "$HOME/Downloads/accept-installer.deb"
# B6 Developer Storage: a pip cache (its contents are deleted).
for n in 1 2 3; do blob "$HOME/.cache/pip/http-v2/accept/$n/body" 256; done
# B7 Browser Privacy: a Chromium profile with a cache (cleaned) and history (kept).
blob "$HOME/.cache/chromium/Default/Cache/Cache_Data/f_000001" 1024
blob "$HOME/.cache/chromium/Default/Cache/Cache_Data/f_000002" 1024
mkdir -p "$HOME/.config/chromium/Default"
printf '{"profile":{"name":"Accept"}}\n' > "$HOME/.config/chromium/Default/Preferences"
printf 'synthetic history, must survive\n' > "$HOME/.config/chromium/Default/History"
# Files no step may change.
mkdir -p "$HOME/Pictures"
printf 'keep me\n' > "$HOME/Documents/accept/keep-me.txt"
blob "$HOME/Pictures/keep-photo.bin" 300
days_ago 400 "$HOME/Pictures/keep-photo.bin"
