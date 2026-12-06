#!/bin/sh
# Stage a test payload for scripts/vm/run-test-vm.sh in <dir>:
#   <dir>/bin/   every workspace test binary (debug info stripped) and tuxmaid-helper
#   <dir>/src/   the tracked source tree (fixtures are read from it)
#   <dir>/env    ROOT=<this checkout's absolute path>; run.sh links src/ there, because test
#                binaries read fixtures through paths fixed at build time
#   <dir>/run.sh copied from <inner script>
#
#   scripts/vm/stage-payload.sh <dir> <inner script>
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
dir=$1
inner=$2
cd "$root"
mkdir -p "$dir/bin" "$dir/src"
cargo build -q -p tuxmaid-helper
cargo test --workspace --no-run --message-format=json 2>/dev/null \
    | grep '"profile":{[^}]*"test":true' \
    | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' \
    | while read -r binary; do
        objcopy --strip-debug "$binary" "$dir/bin/$(basename "$binary")"
    done
objcopy --strip-debug target/debug/tuxmaid-helper "$dir/bin/tuxmaid-helper"
git ls-files -z | tar --null -T - -cf - | tar -xf - -C "$dir/src"
echo "ROOT=$root" > "$dir/env"
cp "$inner" "$dir/run.sh"
