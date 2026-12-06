#!/bin/sh
# Install TuxMaid from this archive. Run as root (sudo ./install.sh) after reading it.
# The privileged helper must live at /usr/lib/tuxmaid/tuxmaid-helper: its polkit policy names
# that exact path. Everything installed is recorded in /usr/lib/tuxmaid/installed-files, which
# uninstall.sh removes and nothing else.
set -eu
[ "$(id -u)" = 0 ] || { echo "run as root: sudo $0" >&2; exit 1; }
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
manifest=/usr/lib/tuxmaid/installed-files
put() { # put <mode> <source> <destination>
    install -Dm"$1" "$here/$2" "$3"
    echo "$3" >> "$manifest.new"
}
# A distribution package already owns these paths; the archive never installs over it.
if [ -e /usr/lib/tuxmaid/tuxmaid-helper ] && [ ! -f "$manifest" ]; then
    echo "TuxMaid is already installed by a distribution package; remove that first" >&2
    exit 1
fi
umask 022
install -d -m 755 -o root -g root /usr/lib/tuxmaid
: > "$manifest.new"
put 755 bin/tuxmaid /usr/local/bin/tuxmaid
put 755 lib/tuxmaid-helper /usr/lib/tuxmaid/tuxmaid-helper
put 644 share/io.devopen.tuxmaid.policy /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy
put 644 share/io.devopen.tuxmaid.desktop /usr/local/share/applications/io.devopen.tuxmaid.desktop
put 644 share/io.devopen.tuxmaid.metainfo.xml /usr/local/share/metainfo/io.devopen.tuxmaid.metainfo.xml
put 644 share/io.devopen.tuxmaid.svg /usr/local/share/icons/hicolor/scalable/apps/io.devopen.tuxmaid.svg
mv "$manifest.new" "$manifest"
echo "TuxMaid installed; remove it with $here/uninstall.sh"
