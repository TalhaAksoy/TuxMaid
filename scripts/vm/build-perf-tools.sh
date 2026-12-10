#!/bin/sh
# Build the Treemap performance harness (crates/tuxmaid-gui/examples/treemap_perf.rs) and the
# dataset generator (bench/scanbench) for the desktop test VMs, in an unprivileged Ubuntu 22.04
# container, so the binaries run on every guest (glibc floor of 22.04). The source is this
# checkout's tracked files, including uncommitted changes to them.
#
#   scripts/vm/build-perf-tools.sh        -> build/perf-tools/{treemap_perf,scanbench}
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$root"
out="$root/build/perf-tools"
mkdir -p "$out"
work=$(mktemp -d)
name="tuxmaid-perf-build-$$"
# Only this run's directory and its one named container are removed, also when interrupted.
trap 'rm -rf "$work"; docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM HUP
chmod 755 "$work"
git ls-files -z | tar --null -T - -czf "$work/source.tar.gz"
docker run --rm --init --name "$name" -v "$work:/work" ubuntu:22.04 sh -eu -c '
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq >/dev/null
    apt-get install -y -qq --no-install-recommends build-essential curl ca-certificates \
        util-linux >/dev/null 2>&1
    useradd -m builder
    setpriv --reuid=builder --regid=builder --init-groups env -i PATH=/usr/bin:/bin \
        HOME=/home/builder sh -eu -c "
        cd \$HOME
        curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal >/dev/null 2>&1
        . \$HOME/.cargo/env
        mkdir src && cd src && tar -xzf /work/source.tar.gz
        cargo build --release --locked -q -p tuxmaid-gui --example treemap_perf --example module_smoke
        cd bench/scanbench && cargo build --release -q --features engine
    "
    src=/home/builder/src
    strip --strip-unneeded $src/target/release/examples/treemap_perf $src/target/release/examples/module_smoke $src/bench/scanbench/target/release/scanbench
    cp $src/target/release/examples/treemap_perf $src/target/release/examples/module_smoke $src/bench/scanbench/target/release/scanbench /work/
    echo "glibc floor: $(objdump -T /work/treemap_perf | grep -o "GLIBC_[0-9.]*" | sort -Vu | tail -n 1)"
'
cp "$work/treemap_perf" "$work/module_smoke" "$work/scanbench" "$out/"
echo "built: ${out#"$root"/}/treemap_perf ${out#"$root"/}/scanbench"
