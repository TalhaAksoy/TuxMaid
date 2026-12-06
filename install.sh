#!/bin/sh
# Install TuxMaid for the current user (default prefix: ~/.local). No root, no sudo.
#
#   ./install.sh                 build in release mode and install into ~/.local
#   PREFIX=/opt/x ./install.sh   install somewhere else you own
set -eu

if [ "$(id -u)" -eq 0 ]; then
    echo "install.sh installs for one user; run it as that user, not as root." >&2
    exit 1
fi

root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
prefix=${PREFIX:-"$HOME/.local"}
cd "$root"

cargo build --release --locked -p tuxmaid-gui

install -Dm755 target/release/tuxmaid "$prefix/bin/tuxmaid"
install -Dm644 packaging/linux/io.devopen.tuxmaid.desktop \
    "$prefix/share/applications/io.devopen.tuxmaid.desktop"
install -Dm644 packaging/linux/io.devopen.tuxmaid.metainfo.xml \
    "$prefix/share/metainfo/io.devopen.tuxmaid.metainfo.xml"
install -Dm644 packaging/icons/io.devopen.tuxmaid.svg \
    "$prefix/share/icons/hicolor/scalable/apps/io.devopen.tuxmaid.svg"
for size in 32 48 64 128 256 512; do
    install -Dm644 "packaging/icons/io.devopen.tuxmaid-$size.png" \
        "$prefix/share/icons/hicolor/${size}x${size}/apps/io.devopen.tuxmaid.png"
done

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$prefix/share/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" >/dev/null 2>&1 || true
fi
echo "TuxMaid installed to $prefix/bin/tuxmaid"
