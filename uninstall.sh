#!/bin/sh
# Remove a per-user TuxMaid installation (default prefix: ~/.local).
#
#   ./uninstall.sh               remove the program, desktop entry, metadata and icons
#   ./uninstall.sh --purge-data  also remove settings, whitelist and operation history
#
# Files TuxMaid moved to the Trash stay in the Trash.
set -eu

prefix=${PREFIX:-"$HOME/.local"}
purge=0
for arg in "$@"; do
    case "$arg" in
        --purge-data) purge=1 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

rm -f "$prefix/bin/tuxmaid" \
      "$prefix/share/applications/io.devopen.tuxmaid.desktop" \
      "$prefix/share/metainfo/io.devopen.tuxmaid.metainfo.xml" \
      "$prefix/share/icons/hicolor/scalable/apps/io.devopen.tuxmaid.svg"
for size in 32 48 64 128 256 512; do
    rm -f "$prefix/share/icons/hicolor/${size}x${size}/apps/io.devopen.tuxmaid.png"
done

if [ "$purge" -eq 1 ]; then
    config_home=${XDG_CONFIG_HOME:-"$HOME/.config"}
    state_home=${XDG_STATE_HOME:-"$HOME/.local/state"}
    case "$config_home" in /*) ;; *) config_home="$HOME/.config" ;; esac
    case "$state_home" in /*) ;; *) state_home="$HOME/.local/state" ;; esac
    rm -rf -- "$config_home/tuxmaid" "$state_home/tuxmaid"
    echo "Removed TuxMaid settings and operation history."
fi
echo "TuxMaid removed from $prefix."
