#!/bin/sh
# Runs as root before the display manager on every boot of the disposable test VM: chooses
# Wayland or X11 for this boot from the SMBIOS OEM string the host passes
# (-smbios type=11,value=tuxmaid.session=x11) and logs "tester" in automatically.
session=wayland
dmidecode -t 11 2>/dev/null | grep -q "tuxmaid.session=x11" && session=x11
wayland=true
[ "$session" = x11 ] && wayland=false
for conf in /etc/gdm3/custom.conf /etc/gdm/custom.conf; do
    [ -d "$(dirname "$conf")" ] || continue
    cat > "$conf" <<CONF
[daemon]
AutomaticLoginEnable=true
AutomaticLogin=tester
WaylandEnable=$wayland
CONF
done
