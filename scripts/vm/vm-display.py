#!/usr/bin/env python3
"""Set or read the display scale of a disposable test VM's desktop session, through the desktop's
own interface: Mutter's org.gnome.Mutter.DisplayConfig on GNOME (Wayland and X11), kscreen-doctor on
KDE Plasma. Used by scripts/vm/vm-layout.sh inside the VM only.

  vm-display.py state          print "mode=<WxH> scale=<s> logical=<WxH> scales=<s,s,...>"
  vm-display.py offered        the scales GNOME offers for the current mode (empty on KDE)
  vm-display.py scale <s>      apply scale <s> to the current mode; prints the new state, or
                               "refused <reason>" (exit 3) when the desktop does not offer it
"""
import json
import os
import subprocess
import sys


def gnome():
    from gi.repository import Gio, GLib

    proxy = Gio.DBusProxy.new_for_bus_sync(
        Gio.BusType.SESSION, Gio.DBusProxyFlags.NONE, None,
        "org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig",
        "org.gnome.Mutter.DisplayConfig", None)

    def current():
        serial, monitors, logical, props = proxy.call_sync(
            "GetCurrentState", None, Gio.DBusCallFlags.NONE, -1, None).unpack()
        monitor = monitors[0]
        connector = monitor[0][0]
        mode = next(m for m in monitor[1] if m[6].get("is-current"))
        scale = logical[0][2]
        return serial, connector, mode, scale, props

    def describe():
        serial, connector, mode, scale, props = current()
        width, height = mode[1], mode[2]
        # Logical layout: the logical size is the mode divided by the scale. X11 lays out in
        # physical pixels with integer scales only.
        logical = f"{round(width / scale)}x{round(height / scale)}"
        scales = ",".join(f"{s:.4f}" for s in mode[5])
        return f"mode={width}x{height} scale={scale:.4f} logical={logical} scales={scales}"

    if sys.argv[1] == "state":
        print(describe())
        return 0
    if sys.argv[1] == "offered":
        print(" ".join(f"{s:.4f}" for s in current()[2][5]))
        return 0
    wanted = float(sys.argv[2])
    serial, connector, mode, current_scale, props = current()
    if abs(current_scale - wanted) < 0.02:
        print(describe())
        return 0
    # Mutter offers scales that divide the mode into whole logical pixels, e.g. 1.2500 or
    # 1.7500 rounded to fit; the closest offered scale within 0.02 counts as the requested one.
    offered = [s for s in mode[5] if abs(s - wanted) < 0.02]
    if not offered:
        print(f"refused GNOME does not offer {wanted:g} for {mode[1]}x{mode[2]} "
              f"(offers {', '.join(f'{s:.2f}' for s in mode[5])})")
        return 3
    scale = offered[0]
    layout_mode = props.get("layout-mode", 1)
    config = GLib.Variant(
        "(uua(iiduba(ssa{sv}))a{sv})",
        (serial, 1, [(0, 0, scale, 0, True, [(connector, mode[0], {})])],
         # Only a desktop that may change its layout mode accepts the property (not X11).
         {"layout-mode": GLib.Variant("u", layout_mode)}
         if props.get("supports-changing-layout-mode") else {}))
    try:
        proxy.call_sync("ApplyMonitorsConfig", config, Gio.DBusCallFlags.NONE, -1, None)
    except GLib.Error as error:
        print(f"refused {error.message}")
        return 3
    print(describe())
    return 0


def kde():
    def outputs():
        data = json.loads(subprocess.run(["kscreen-doctor", "-j"], capture_output=True,
                                         text=True, check=True).stdout)
        return [o for o in data["outputs"] if o.get("enabled")]

    def describe():
        output = outputs()[0]
        mode = next(m for m in output["modes"] if m["id"] == output["currentModeId"])
        width, height = mode["size"]["width"], mode["size"]["height"]
        scale = output["scale"]
        return (f"mode={width}x{height} scale={scale:.4f} "
                f"logical={round(width / scale)}x{round(height / scale)} scales=any")

    if sys.argv[1] == "state":
        print(describe())
        return 0
    if sys.argv[1] == "offered":
        print("")  # KDE offers any scale; the standard list covers it
        return 0
    wanted = float(sys.argv[2])
    name = outputs()[0]["name"]
    subprocess.run(["kscreen-doctor", f"output.{name}.scale.{wanted:g}"],
                   capture_output=True, check=False)
    applied = outputs()[0]["scale"]
    if abs(applied - wanted) > 0.01:
        print(f"refused KDE kept scale {applied:g} instead of {wanted:g}")
        return 3
    print(describe())
    return 0


def main():
    desktop = os.environ.get("XDG_CURRENT_DESKTOP", "")
    if "KDE" in desktop:
        return kde()
    return gnome()


sys.exit(main())
