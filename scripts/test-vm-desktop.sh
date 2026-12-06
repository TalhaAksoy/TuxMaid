#!/bin/sh
# Run TuxMaid in a real desktop session of a disposable virtual machine and drive the desktop's
# own polkit agent: cancel, wrong password, correct password, and a kept authorization that
# must not carry over to another action.
#
#   scripts/test-vm-desktop.sh ubuntu-24.04 wayland
#   scripts/test-vm-desktop.sh ubuntu-24.04 x11
#   scripts/test-vm-desktop.sh fedora-45 wayland       # Fedora's GNOME has no X11 session
#
# Needs KVM and qemu-system-x86_64 (std VGA, no display: the screen is read with screendump),
# the cloud images in build/vm/cache (verified against the distributions' checksums), and the
# distribution package from scripts/build-packages.sh. The first run provisions a golden image
# (cloud-init installs GNOME and the package, then powers off); every scenario runs on a
# throwaway overlay of it. Nothing runs on this machine's own session, and the VM user's
# password is a throwaway one that exists only inside the VM.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
distro=$1
session=${2:-wayland}
vm="$root/build/vm"
cache="$vm/cache"
password=tuxmaidvm
case "$distro" in
ubuntu-24.04)
    base="$cache/noble-server-cloudimg-amd64.img"
    package=$(ls build/packages/tuxmaid_*_amd64.deb | tail -n 1)
    install_package="apt-get install -y /mnt/$(basename "$package")"
    desktop="apt-get install -y ubuntu-desktop-minimal dmidecode python3 linux-modules-extra-\$(uname -r)"
    admin_group=sudo
    quiet="systemctl disable apt-daily.timer apt-daily-upgrade.timer unattended-upgrades.service || true"
    ;;
fedora-45)
    base="$cache/Fedora-Cloud-Base-Generic-45-1.4.x86_64.qcow2"
    package=$(ls build/packages/tuxmaid-[0-9]*.x86_64.rpm | tail -n 1)
    install_package="dnf install -y /mnt/$(basename "$package")"
    desktop="dnf install -y @gnome-desktop gdm dmidecode python3 kernel-modules-\$(uname -r)"
    admin_group=wheel
    quiet="systemctl disable dnf-makecache.timer || true"
    ;;
*)
    echo "unknown distribution $distro" >&2
    exit 2
    ;;
esac
[ -f "$base" ] || { echo "missing $base (download and verify it first)" >&2; exit 2; }
[ -f "$package" ] || { echo "no package for $distro in build/packages" >&2; exit 2; }
qemu_common="-enable-kvm -cpu host -m 6144 -smp 4 -vga std -display none -nic user,model=virtio-net-pci"
golden="$vm/golden-$distro.qcow2"

if [ ! -f "$golden" ]; then
    echo "== provisioning $golden (GNOME and $(basename "$package"))"
    seeddir=$(mktemp -d)
    cat > "$seeddir/meta-data" <<EOF
instance-id: tuxmaid-$distro
local-hostname: tuxmaid-vm
EOF
    cat > "$seeddir/user-data" <<EOF
#cloud-config
users:
  - default
  - name: tester
    groups: [$admin_group, dialout]
    shell: /bin/bash
    lock_passwd: false
    plain_text_passwd: $password
ssh_pwauth: false
package_update: true
write_files:
  - path: /etc/dconf/profile/user
    content: |
      user-db:user
      system-db:local
  - path: /etc/dconf/db/local.d/00-tuxmaid-vm
    content: |
      [org/gnome/desktop/session]
      idle-delay=uint32 0
      [org/gnome/desktop/screensaver]
      lock-enabled=false
      [org/gnome/desktop/notifications]
      show-banners=false
  - path: /etc/xdg/autostart/tuxmaid-vm-check.desktop
    content: |
      [Desktop Entry]
      Type=Application
      Name=TuxMaid VM check
      Exec=/usr/local/bin/tuxmaid-vm-check
      X-GNOME-Autostart-enabled=true
  - path: /etc/systemd/system/tuxmaid-vm-session.service
    content: |
      [Unit]
      Description=Choose the desktop session type for this TuxMaid test boot
      Before=display-manager.service
      [Service]
      Type=oneshot
      ExecStart=/usr/local/bin/tuxmaid-vm-session
      [Install]
      WantedBy=multi-user.target
runcmd:
  - mkdir -p /mnt && mount -L CIDATA /mnt
  - install -m 755 /mnt/vm-check.sh /usr/local/bin/tuxmaid-vm-check
  - install -m 755 /mnt/vm-session.sh /usr/local/bin/tuxmaid-vm-session
  - sh -c "$desktop" > /var/log/tuxmaid-desktop-install.log 2>&1
  - sh -c "$install_package" > /var/log/tuxmaid-package-install.log 2>&1
  - dconf update
  - systemctl enable tuxmaid-vm-session.service
  - systemctl set-default graphical.target
  - sh -c "$quiet"
  - mkdir -p /home/tester/.config
  - sh -c 'echo yes > /home/tester/.config/gnome-initial-setup-done'
  - chown -R tester:tester /home/tester/.config
  - sh -c 'test -x /usr/lib/tuxmaid/tuxmaid-helper && test -x /usr/bin/tuxmaid && echo TUXMAID-PROVISIONED > /dev/ttyS0 || echo TUXMAID-PROVISION-FAILED > /dev/ttyS0'
  - poweroff
EOF
    truncate -s 64M "$seeddir/seed.img"
    mkfs.vfat -n CIDATA "$seeddir/seed.img" >/dev/null
    mcopy -i "$seeddir/seed.img" "$seeddir/user-data" "$seeddir/meta-data" \
        scripts/vm/vm-check.sh scripts/vm/vm-session.sh "$package" ::
    qemu-img create -q -f qcow2 -b "$base" -F qcow2 "$golden.tmp"
    qemu-img resize -q "$golden.tmp" 24G
    log="$vm/provision-$distro.log"
    # shellcheck disable=SC2086
    timeout 5400 qemu-system-x86_64 $qemu_common \
        -drive "file=$golden.tmp,if=virtio" -drive "file=$seeddir/seed.img,if=virtio,format=raw" \
        -serial "file:$log" || true
    rm -rf "$seeddir"
    if grep -q TUXMAID-PROVISIONED "$log"; then
        mv "$golden.tmp" "$golden"
        echo "-- provisioned"
    else
        rm -f "$golden.tmp"
        tail -n 40 "$log"
        echo "-- provisioning FAILED (log: $log)"
        exit 1
    fi
fi

echo "== $distro $session"
overlay="$vm/run-$distro-$session.qcow2"
rm -f "$overlay"
qemu-img create -q -f qcow2 -b "$golden" -F qcow2 "$overlay"
status=0
# shellcheck disable=SC2086
python3 scripts/vm/vm-driver.py "$vm/shots/$distro-$session" "$vm/serial-$distro-$session.log" 1800 \
    "$password" -- $qemu_common -drive "file=$overlay,if=virtio" \
    -smbios "type=11,value=tuxmaid.session=$session" || status=1
rm -f "$overlay"
echo "-- $distro $session: $([ $status = 0 ] && echo passed || echo FAILED) (screens: build/vm/shots/$distro-$session)"
exit $status
