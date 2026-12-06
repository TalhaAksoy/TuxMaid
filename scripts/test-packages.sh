#!/bin/sh
# Install, launch, upgrade and uninstall the packages scripts/build-packages.sh left in
# build/packages, each in a disposable container (scripts/package-lifecycle.sh). Nothing is
# installed on this machine.
#
#   scripts/test-packages.sh                       # every case below
#   scripts/test-packages.sh deb:debian:12         # kind:image
#
# A container has no session bus, no polkit agent and no GPU: the GUI runs on Xvfb with Mesa's
# software renderer. Privileged changes through the installed helper are verified separately in
# scripts/test-system-services.sh; desktops in virtual machines (see COMPATIBILITY.md).
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
out="$root/build/packages"
cases=${*:-deb:ubuntu:24.04 deb:ubuntu:22.04 deb:debian:12 rpm:fedora:latest arch:archlinux:latest appimage:ubuntu:24.04 appimage:fedora:latest archive:debian:12}

pick() {
    case "$1" in
    deb) ls "$out"/tuxmaid_*_amd64.deb ;;
    rpm) ls "$out"/tuxmaid-[0-9]*.x86_64.rpm ;;
    arch) ls "$out"/tuxmaid-[0-9]*-x86_64.pkg.tar.zst ;;
    appimage) ls "$out"/TuxMaid-*-x86_64.AppImage ;;
    archive) ls "$out"/tuxmaid-*-x86_64.tar.gz ;;
    esac 2>/dev/null | tail -n 1
}

# The one named container this script runs at a time is removed if it is interrupted.
trap 'docker rm -f "tuxmaid-package-$$" >/dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM HUP

status=0
for case in $cases; do
    kind=${case%%:*}
    image=${case#*:}
    file=$(pick "$kind")
    echo "== $kind on $image"
    if [ -z "$file" ]; then
        echo "-- SKIPPED: no $kind package in $out (run scripts/build-packages.sh $kind)"
        status=1
        continue
    fi
    echo "   $(basename "$file")"
    if docker run --rm --init --name "tuxmaid-package-$$" -v "$out:/packages:ro" -v "$root/scripts/package-lifecycle.sh:/lifecycle.sh:ro" \
        "$image" sh /lifecycle.sh "$kind" "/packages/$(basename "$file")"; then
        echo "-- $kind on $image: passed"
    else
        echo "-- $kind on $image: FAILED"
        status=1
    fi
done
exit $status
