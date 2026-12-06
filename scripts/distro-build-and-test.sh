#!/bin/sh
# Run inside a distribution container by scripts/test-distros.sh, as an unprivileged user, with the
# source read-only at /src. Installs stable Rust with rustup and builds and tests TuxMaid.
set -eu
cd "$HOME"
curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal >/dev/null 2>&1
. "$HOME/.cargo/env"
echo "rustc: $(rustc --version) | $(ldd --version 2>&1 | head -n 1)"
export CARGO_TARGET_DIR="$HOME/target"
cd /src

cargo build --release --workspace --locked -q
chmod o+x "$HOME" "$CARGO_TARGET_DIR" "$CARGO_TARGET_DIR/release"

tests=$(cargo test --workspace --locked 2>&1) && rc=0 || rc=$?
printf '%s\n' "$tests" | awk '/test result/{p+=$4; f+=$6; i+=$8} END{print "tests passed=" p " failed=" f " ignored=" i}'
if [ "$rc" != 0 ]; then
    printf '%s\n' "$tests" | grep -E 'FAILED|panicked' | head -n 20
    exit 1
fi

inventory=$(cargo test -q -p tuxmaid-core --test package_inventory_tests --locked -- --ignored --nocapture 2>&1) && rc=0 || rc=$?
printf '%s\n' "$inventory" | grep -E 'packages,|required by|lists [0-9]+ updates|^flatpak|^snap|SKIPPED|panicked' || true
printf '%s\n' "$inventory" | awk '/^test result/{p+=$4; f+=$6} /^SKIPPED/{s++} END{print "host checks passed=" p " failed=" f " skipped=" s+0}'
exit "$rc"
