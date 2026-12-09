#!/bin/sh
# Download (not install) the Arch Linux packages the filesystem VM needs for exFAT and NTFS3
# (exfatprogs, ntfsprogs for mkntfs, ntfs-3g and their missing dependencies) in an unprivileged container, into
# build/vm/test-pkgs. scripts/test-scan-engine.sh puts them on the VM's payload disk; they are
# installed only inside the disposable guest. Nothing is installed on this machine.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
out="$root/build/vm/test-pkgs"
work=$(mktemp -d)
name="tuxmaid-test-pkgs-$$"
# Only this run's directory and its one named container are removed, also when interrupted.
trap 'rm -rf "$work"; docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM HUP
chmod 777 "$work"
docker run --rm --init --name "$name" -v "$work:/out" archlinux:latest sh -eu -c '
    pacman -Syw --noconfirm --cachedir /out exfatprogs ntfs-3g ntfsprogs >/dev/null
    rm -f /out/*.sig
'
mkdir -p "$out"
rm -f "$out"/*.pkg.tar.zst
cp "$work"/*.pkg.tar.zst "$out/"
ls "$out"
