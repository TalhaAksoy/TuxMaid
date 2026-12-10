#!/bin/sh
# Upgrade from the published 0.1.0-beta.2 packages to this checkout's packages, each in a
# disposable container (scripts/package-upgrade.sh). Nothing is installed on this machine.
#
#   scripts/test-upgrade.sh <directory of the published beta.2 packages>
#   scripts/test-upgrade.sh <dir> deb:ubuntu:24.04       # kind:image
#
# The published packages are mounted read-only from the given directory (verified against its
# SHA256SUMS first); the new ones come from build/packages (scripts/build-packages.sh). In the
# container: install beta.2, give a user settings, a protection rule, a history and a Trash item,
# upgrade, then check the package manager's ordering, the version, the helper and polkit policy
# (present, root-owned, mode), that every user file is unchanged byte for byte, and that the new
# binary starts.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
old_dir=$(CDPATH= cd -- "$1" && pwd)
shift
new_dir="$root/build/packages"
cases=${*:-deb:ubuntu:24.04 deb:debian:12 rpm:fedora:latest arch:archlinux:latest}
(cd "$old_dir" && sha256sum --quiet -c SHA256SUMS) || { echo "published packages do not match their SHA256SUMS" >&2; exit 2; }

pick() { # dir kind
    case "$2" in
    deb) ls "$1"/tuxmaid_*_amd64.deb ;;
    rpm) ls "$1"/tuxmaid-[0-9]*.x86_64.rpm ;;
    arch) ls "$1"/tuxmaid-[0-9]*-x86_64.pkg.tar.zst ;;
    esac 2>/dev/null | tail -n 1
}

name="tuxmaid-upgrade-$$"
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM HUP
status=0
for case in $cases; do
    kind=${case%%:*}
    image=${case#*:}
    old=$(pick "$old_dir" "$kind")
    new=$(pick "$new_dir" "$kind")
    echo "== $kind on $image: $(basename "$old") -> $(basename "$new")"
    if [ -z "$old" ] || [ -z "$new" ]; then
        echo "-- SKIPPED: package missing"
        status=1
        continue
    fi
    docker run --rm --init --name "$name" \
        -v "$old:/pkg/old/$(basename "$old"):ro" -v "$new:/pkg/new/$(basename "$new"):ro" \
        -v "$root/scripts/package-upgrade.sh:/pkg/package-upgrade.sh:ro" \
        "$image" sh /pkg/package-upgrade.sh "$kind" || status=1
done
exit $status
