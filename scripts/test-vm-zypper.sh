#!/bin/sh
# Verify TuxMaid's Zypper repository enable/disable against real Zypper in a disposable openSUSE
# Tumbleweed virtual machine.
#
#   scripts/test-vm-zypper.sh
#
# One boot of a throwaway overlay on the verified cloud image: cloud-init installs this run's RPM
# from a seed disk and runs scripts/vm/vm-zypper-check.sh as root, which creates repositories that
# exist only in this VM and drives the installed helper through pkexec as an ordinary user. polkit
# rules in the VM decide authorization (no agent: the dialog itself is covered by the desktop VMs).
# Results are read from the serial console; the VM powers itself off. Nothing runs on this machine
# besides QEMU, and only the files this script creates are removed.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
vm="$root/build/vm"
base="$vm/cache/openSUSE-Tumbleweed-Minimal-VM.x86_64-Cloud.qcow2"
package=$(ls build/packages/tuxmaid-[0-9]*.x86_64.rpm 2>/dev/null | tail -n 1)
[ -f "$base" ] || { echo "missing $base (download it and check it against tumbleweed-SHA256)" >&2; exit 2; }
[ -f "$package" ] || { echo "no RPM in build/packages (run scripts/build-packages.sh rpm)" >&2; exit 2; }

child=""
run=""
cleanup() {
    if [ -n "$child" ]; then
        kill "$child" 2>/dev/null || true
        wait "$child" 2>/dev/null || true
    fi
    [ -n "$run" ] && rm -rf "$run"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

mkdir -p "$vm/runs"
run=$(mktemp -d "$vm/runs/zypper-XXXXXX")
qemu-img create -q -f qcow2 -b "$base" -F qcow2 "$run/overlay.qcow2"
qemu-img resize -q "$run/overlay.qcow2" 12G
cat > "$run/meta-data" <<META
instance-id: tuxmaid-zypper-$$
local-hostname: tuxmaid-zypper-vm
META
cat > "$run/user-data" <<'USER'
#cloud-config
users:
  - default
  - name: tester
    shell: /bin/bash
  - name: other
    shell: /bin/bash
runcmd:
  - echo "disposable TuxMaid Zypper test VM" > /etc/tuxmaid-disposable-test-vm
  - mkdir -p /run/tuxmaid-seed
  - mount -o ro LABEL=TUXSEED /run/tuxmaid-seed
  - sh /run/tuxmaid-seed/vm-zypper-check.sh > /var/log/tuxmaid-zypper-check.log 2>&1
  - poweroff
USER
truncate -s 16M "$run/cidata.img"
mkfs.vfat -n CIDATA "$run/cidata.img" >/dev/null
mcopy -i "$run/cidata.img" "$run/user-data" "$run/meta-data" ::
truncate -s 64M "$run/seed.img"
mkfs.vfat -n TUXSEED "$run/seed.img" >/dev/null
mcopy -i "$run/seed.img" "$package" scripts/vm/vm-zypper-check.sh ::
echo "== openSUSE Tumbleweed ($(basename "$base")), $(basename "$package")"
qemu-system-x86_64 -enable-kvm -cpu host -m 4096 -smp 4 -display none \
    -nic user,model=virtio-net-pci \
    -drive "file=$run/overlay.qcow2,if=virtio" \
    -drive "file=$run/cidata.img,if=virtio,format=raw" \
    -drive "file=$run/seed.img,if=virtio,format=raw" \
    -serial "file:$run/serial.log" &
child=$!
waited=0
while kill -0 "$child" 2>/dev/null && [ "$waited" -lt 2400 ]; do sleep 5; waited=$((waited + 5)); done
kill "$child" 2>/dev/null || true
wait "$child" 2>/dev/null || true
child=""
cp "$run/serial.log" "$vm/serial-zypper.log"
grep "TUXMAID-VM" "$run/serial.log" | sed 's/.*TUXMAID-VM //'
if grep -q "TUXMAID-VM DONE" "$run/serial.log" && ! grep -q "TUXMAID-VM RESULT .*FAILED" "$run/serial.log"; then
    echo "-- zypper: passed"
else
    echo "-- zypper: FAILED (serial log: build/vm/serial-zypper.log)"
    exit 1
fi
