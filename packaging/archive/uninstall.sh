#!/bin/sh
# Remove exactly the files install.sh recorded. Run as root. Settings and the audit log in each
# user's home and the backups in /var/lib/tuxmaid are left alone.
set -eu
[ "$(id -u)" = 0 ] || { echo "run as root: sudo $0" >&2; exit 1; }
manifest=/usr/lib/tuxmaid/installed-files
[ -f "$manifest" ] || { echo "no TuxMaid archive installation found ($manifest)" >&2; exit 1; }
# Only these exact paths are ever removed, whatever the manifest says.
allowed="/usr/local/bin/tuxmaid
/usr/lib/tuxmaid/tuxmaid-helper
/usr/share/polkit-1/actions/io.devopen.tuxmaid.policy
/usr/local/share/applications/io.devopen.tuxmaid.desktop
/usr/local/share/metainfo/io.devopen.tuxmaid.metainfo.xml
/usr/local/share/icons/hicolor/scalable/apps/io.devopen.tuxmaid.svg"
while IFS= read -r file; do
    if printf '%s\n' "$allowed" | grep -qxF -- "$file" && [ ! -L "$file" ]; then
        rm -f -- "$file"
    else
        echo "skipping unexpected manifest entry: $file" >&2
    fi
done < "$manifest"
rm -f -- "$manifest"
rmdir /usr/lib/tuxmaid 2>/dev/null || true
echo "TuxMaid removed"
