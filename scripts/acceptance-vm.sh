#!/bin/sh
# A disposable desktop virtual machine for the owner's manual acceptance test
# (docs/KABUL_REHBERI.md, docs/MANUAL_ACCEPTANCE_CHECKLIST.md).
#
#   scripts/acceptance-vm.sh start     ubuntu-24.04 [wayland|x11]   # open the VM in a window
#   scripts/acceptance-vm.sh start     archlinux-kde [wayland]
#   scripts/acceptance-vm.sh selfcheck ubuntu-24.04 [wayland|x11]   # headless check of the setup
#   scripts/acceptance-vm.sh dispose   ubuntu-24.04 [wayland|x11]   # delete this VM's disk
#
# PACKAGES=<dir> installs the package from that directory instead of build/packages, e.g. the
# published previous release first and this checkout's package on the next start (an upgrade).
#
# The VM's screen is 1280x800, a small laptop panel at which GNOME offers 125 % and 150 % and KDE
# any scale, so the small-screen and scaling steps of the checklist need no other setup.
# RESOLUTION=1920x1080 (or any WxH) starts it at another size; GNOME offers only 100 % at 1366x768.
#
# The VM is a copy-on-write overlay of the golden image that scripts/test-vm-desktop.sh
# provisions (run that once for the distribution first). On every boot the VM installs this
# checkout's package from build/packages; on the first login it creates synthetic test data in the
# throwaway user's home and records its initial state (scripts/vm/vm-accept.sh). The VM user is
# "tester" with the throwaway password "tuxmaidvm"; never type a real password into the VM.
# The overlay keeps the VM's state between starts until it is disposed of. Nothing is installed
# or changed on this machine; only the files below build/vm/acceptance are created and removed.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
action=${1:-}
distro=${2:-}
session=${3:-wayland}
vm="$root/build/vm"
dir="$vm/acceptance"
password=tuxmaidvm
packages=${PACKAGES:-build/packages}
case "$distro" in
ubuntu-24.04) package=$(ls "$packages"/tuxmaid_*_amd64.deb 2>/dev/null | tail -n 1) ;;
archlinux-kde) package=$(ls "$packages"/tuxmaid-[0-9]*-x86_64.pkg.tar.zst 2>/dev/null | tail -n 1) ;;
*) echo "usage: $0 start|selfcheck|dispose ubuntu-24.04|archlinux-kde [wayland|x11]" >&2; exit 2 ;;
esac
case "$session" in wayland|x11) ;; *) echo "session must be wayland or x11" >&2; exit 2 ;; esac
golden="$vm/golden-desktop-$distro.qcow2"
overlay="$dir/$distro-$session.qcow2"
seed="$dir/$distro-$session-seed.img"

if [ "$action" = dispose ]; then
    rm -f "$overlay" "$seed" "$dir/$distro-$session-monitor.sock" "$dir/$distro-$session-serial.log"
    echo "removed $overlay, its seed disk and its log"
    exit 0
fi
[ -f "$golden" ] || { echo "missing $golden: run scripts/test-vm-desktop.sh $distro $session once first" >&2; exit 2; }
[ -n "$package" ] && [ -f "$package" ] || { echo "no package for $distro in $packages (scripts/build-packages.sh)" >&2; exit 2; }
mkdir -p "$dir"

make_seed() { # image
    rm -f "$1"
    truncate -s 160M "$1"
    mkfs.vfat -n TUXSEED "$1" >/dev/null
    mcopy -i "$1" "$package" scripts/vm/vm-prepare.sh scripts/vm/vm-check.sh scripts/vm/vm-lifecycle.sh \
        scripts/vm/vm-accept.sh scripts/vm/vm-accept-verify.sh scripts/vm/accept-fixtures.sh \
        scripts/vm/accept-bulk.sh ::
    # Which commit the package was built from; the VM records it with the package's checksum.
    [ -f "$packages/BUILD-INFO" ] && mcopy -i "$1" "$packages/BUILD-INFO" ::
    return 0
}

resolution=${RESOLUTION:-1280x800}
case "$resolution" in [0-9]*x[0-9]*) ;; *) echo "RESOLUTION must look like 1280x800" >&2; exit 2 ;; esac
qemu_common="-enable-kvm -cpu host -m 6144 -smp 4 -nic user,model=virtio-net-pci -vga none -device VGA,edid=on,xres=${resolution%x*},yres=${resolution#*x},vgamem_mb=64"
case "$action" in
start)
    [ -f "$overlay" ] || qemu-img create -q -f qcow2 -b "$golden" -F qcow2 "$overlay"
    make_seed "$seed"
    # A window when this QEMU has its GTK display (Arch: package qemu-ui-gtk); otherwise the
    # screen is offered over VNC on this machine's loopback address only.
    if qemu-system-x86_64 -display help 2>/dev/null | grep -qx gtk; then
        display="-display gtk,zoom-to-fit=on"
        how="a QEMU window opens"
    else
        display="-display none -vnc 127.0.0.1:5"
        how="no QEMU window support here: connect a VNC viewer to 127.0.0.1:5905 (for example KRDC or TigerVNC), or install the QEMU GTK display (Arch: qemu-ui-gtk) and start again"
    fi
    echo "TuxMaid acceptance VM: $distro $session, screen $resolution ($(basename "$package"), $(cat "$packages/BUILD-INFO" 2>/dev/null || echo 'build commit not recorded'))"
    echo "  display: $how"
    echo "  user: tester   password (throwaway, VM only): $password   keyboard: US, then Turkish"
    echo "  Shut the VM down from its own menu to stop. State is kept until:"
    echo "  scripts/acceptance-vm.sh dispose $distro $session"
    # shellcheck disable=SC2086
    exec qemu-system-x86_64 $qemu_common $display \
        -monitor "unix:$dir/$distro-$session-monitor.sock,server,nowait" \
        -serial "file:$dir/$distro-$session-serial.log" \
        -drive "file=$overlay,if=virtio" -drive "file=$seed,if=virtio,format=raw" \
        -smbios "type=11,value=tuxmaid.session=$session" -smbios "type=11,value=tuxmaid.mode=acceptance"
    ;;
selfcheck)
    run=$(mktemp -d "$dir/selfcheck-XXXXXX")
    trap 'rm -rf "$run"' EXIT
    trap 'exit 130' INT TERM HUP
    qemu-img create -q -f qcow2 -b "$golden" -F qcow2 "$run/overlay.qcow2"
    make_seed "$run/seed.img"
    shots="$vm/shots/accept-$distro-$session"
    rm -rf "$shots"
    # shellcheck disable=SC2086
    python3 scripts/vm/vm-driver.py "$shots" "$run/serial.log" 1500 "$password" -- \
        $qemu_common -display none -drive "file=$run/overlay.qcow2,if=virtio" \
        -drive "file=$run/seed.img,if=virtio,format=raw" \
        -smbios "type=11,value=tuxmaid.session=$session" \
        -smbios "type=11,value=tuxmaid.mode=acceptance-selfcheck"
    ;;
*)
    echo "usage: $0 start|selfcheck|dispose ubuntu-24.04|archlinux-kde [wayland|x11]" >&2
    exit 2
    ;;
esac
