#!/bin/sh
# Build and test one commit of TuxMaid from source in clean containers of several distributions.
#
# The commit (default HEAD) is exported with `git archive`, so uncommitted edits never leak into a
# result. Each container installs a C toolchain, curl and user tools from the distribution, installs
# the current stable Rust with rustup (distribution Rust packages are usually older than the 1.95
# minimum), and then, as an unprivileged user with the source read-only:
#
#   cargo build --release --workspace --locked
#   cargo test --workspace --locked
#   cargo test -p tuxmaid-core --test package_inventory_tests -- --ignored
#       (reads that distribution's real package database; nothing is changed)
#
# This verifies the build, the automated tests and the package inventory on that distribution's
# userland. It does not verify the GUI on a real session, hardware access or privileged operations.
#
#   scripts/test-distros.sh                         # every image below, HEAD
#   COMMIT=fb18544 scripts/test-distros.sh fedora:latest
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
commit=$(git rev-parse --short "${COMMIT:-HEAD}")
images=${*:-ubuntu:24.04 ubuntu:22.04 debian:12 fedora:latest opensuse/tumbleweed opensuse/leap:15.6 archlinux:latest}
snapshot=$(mktemp -d)
# Only this run's snapshot and its one named container are removed, also when interrupted.
trap 'rm -rf "$snapshot"; docker rm -f "tuxmaid-distro-$$" >/dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM HUP
git archive "$commit" | tar -x -C "$snapshot"
chmod 755 "$snapshot"
echo "commit $commit"

status=0
for image in $images; do
    echo "== $image"
    if docker run --rm --init --name "tuxmaid-distro-$$" -v "$snapshot:/src:ro" "$image" sh -eu -c '
        if command -v apt-get >/dev/null; then
            export DEBIAN_FRONTEND=noninteractive
            apt-get update -qq >/dev/null
            apt-get install -y -qq --no-install-recommends build-essential curl ca-certificates \
                procps util-linux passwd >/dev/null 2>&1
        elif command -v dnf >/dev/null; then
            dnf install -y -q gcc curl procps-ng findutils util-linux shadow-utils gawk >/dev/null 2>&1
        elif command -v zypper >/dev/null; then
            zypper -n --gpg-auto-import-keys refresh >/dev/null 2>&1
            zypper -n --gpg-auto-import-keys install gcc curl procps findutils gzip tar util-linux shadow gawk >/dev/null 2>&1
        elif command -v pacman >/dev/null; then
            pacman -Sy --noconfirm --needed gcc curl procps-ng util-linux gawk >/dev/null 2>&1
        fi
        useradd -m builder
        setpriv --reuid=builder --regid=builder --init-groups \
            env -i PATH=/usr/bin:/bin HOME=/home/builder sh /src/scripts/distro-build-and-test.sh
        sh /src/scripts/distro-root-checks.sh /home/builder/target/release/tuxmaid-helper
    '; then
        echo "-- $image: build, tests and package inventory passed"
    else
        echo "-- $image: FAILED"
        status=1
    fi
done
exit $status
