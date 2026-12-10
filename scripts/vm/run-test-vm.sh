#!/bin/sh
# Run one test payload as root inside a disposable Arch Linux virtual machine.
#
#   scripts/vm/run-test-vm.sh <payload dir> [timeout seconds]
#
# <payload dir> must hold run.sh; it is executed as root in the guest with the payload mounted
# at /payload, and its output is read back from the guest's serial console. The guest kernel
# owns every loop device, mount, cgroup, systemd unit and polkit rule the test touches: nothing
# of this machine's /dev, /sys, mounts, services or packages is shared with it. (Privileged
# containers are not isolation enough for storage and system tests; see AGENTS.md.)
#
# Resources this script creates, and the only ones it removes:
#   build/vm/golden-arch-test.qcow2   provisioned once (cloud-init), then only read
#   build/vm/runs/<id>/               this run's overlay, payload image and serial log
# An interrupted run leaves at most its own runs/<id>/ directory; the next run never touches
# another run's directory. The QEMU process this script started is the only one it stops.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
payload=$1
timeout=${2:-3600}
[ -f "$payload/run.sh" ] || { echo "run-test-vm: $payload/run.sh missing" >&2; exit 2; }
[ -w /dev/kvm ] || { echo "run-test-vm: /dev/kvm is not usable" >&2; exit 2; }

vm="$root/build/vm"
base="$vm/cache/Arch-Linux-x86_64-cloudimg-20261201.633489.qcow2"
base_sha256=5f4797b16fa8a3eb8a0fcb1bb14ba779e5f229122a23c605715ad43a4d57f361
golden="$vm/golden-arch-test.qcow2"
qemu_common="-enable-kvm -cpu host -m 4096 -smp 4 -display none -vga none"
# Provisioning downloads packages; test runs get no network device at all (every package a test
# needs is installed or cached in the golden image).
net_provision="-nic user,model=virtio-net-pci"
net_run="-nic none"

# Everything this script creates is tracked here and removed (and its QEMU stopped) on exit,
# Ctrl-C, TERM or HUP; nothing else is touched.
qemu_pid=""
seed=""
run=""
cleanup() {
    if [ -n "$qemu_pid" ]; then
        kill "$qemu_pid" 2>/dev/null || true
        wait "$qemu_pid" 2>/dev/null || true
    fi
    [ -n "$seed" ] && rm -rf "$seed"
    [ -n "$run" ] && rm -rf "$run"
    [ -n "$golden" ] && rm -f "$golden.tmp.$$"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

# Start QEMU in the background and wait for it to power off, at most $1 seconds.
run_qemu() {
    limit=$1
    shift
    qemu-system-x86_64 "$@" &
    qemu_pid=$!
    waited=0
    while kill -0 "$qemu_pid" 2>/dev/null && [ "$waited" -lt "$limit" ]; do
        sleep 5
        waited=$((waited + 5))
    done
    if kill -0 "$qemu_pid" 2>/dev/null; then
        kill "$qemu_pid"
        wait "$qemu_pid" 2>/dev/null || true
        qemu_pid=""
        return 124
    fi
    wait "$qemu_pid" 2>/dev/null || true
    qemu_pid=""
}

if [ ! -f "$base" ]; then
    mkdir -p "$vm/cache"
    curl -fsSL -o "$base.part" \
        "https://geo.mirror.pkgbuild.com/images/latest/$(basename "$base")"
    mv "$base.part" "$base"
fi
echo "$base_sha256  $base" | sha256sum -c --quiet - || {
    echo "run-test-vm: $base does not match its published SHA-256" >&2
    exit 2
}

if [ ! -f "$golden" ]; then
    echo "run-test-vm: provisioning $golden"
    seed=$(mktemp -d)
    cat > "$seed/meta-data" <<EOF
instance-id: tuxmaid-test-vm
local-hostname: tuxmaid-test-vm
EOF
    cat > "$seed/user-data" <<'EOF'
#cloud-config
users:
  - name: tester
    uid: 1000
    shell: /bin/bash
    lock_passwd: true
  - name: other
    uid: 1001
    shell: /bin/bash
    lock_passwd: true
write_files:
  - path: /etc/tuxmaid-disposable-test-vm
    content: "disposable TuxMaid test VM (scripts/vm/run-test-vm.sh)\n"
  - path: /usr/local/bin/tuxmaid-test-runner
    permissions: "0755"
    content: |
      #!/bin/sh
      # Runs the payload disk's run.sh once; its output and exit status are written to the
      # payload disk (read back by the host with debugfs), then the guest powers off.
      i=0
      until [ -e /dev/disk/by-label/TUXPAYLOAD ] || [ $i -ge 30 ]; do sleep 1; i=$((i + 1)); done
      [ -e /dev/disk/by-label/TUXPAYLOAD ] || exit 0
      dmesg -n 1
      systemctl stop serial-getty@ttyS0.service 2>/dev/null
      systemctl mask --runtime --now serial-getty@ttyS0.service 2>/dev/null
      mkdir -p /payload
      mount LABEL=TUXPAYLOAD /payload || { echo "TUXMAID-TEST-EXIT 125" > /dev/ttyS0; systemctl poweroff; exit 0; }
      ( cd /payload && sh ./run.sh ) > /payload/output.log 2>&1
      code=$?
      echo "$code" > /payload/exit-status
      sync
      umount /payload
      echo "TUXMAID-TEST-EXIT $code" > /dev/ttyS0
      systemctl poweroff
  - path: /etc/systemd/system/tuxmaid-test-runner.service
    content: |
      [Unit]
      Description=Run the TuxMaid test payload
      # The guest has no network during a run; the network waits are masked at provisioning, so
      # multi-user.target is reached and the system is fully up when the payload starts.
      After=multi-user.target
      [Service]
      Type=oneshot
      ExecStart=/usr/local/bin/tuxmaid-test-runner
      [Install]
      WantedBy=multi-user.target
runcmd:
  - pacman -Syu --noconfirm --needed btrfs-progs dosfstools xfsprogs snapper polkit which util-linux e2fsprogs > /var/log/tuxmaid-provision.log 2>&1
  - pacman -Sw --noconfirm nano which >> /var/log/tuxmaid-provision.log 2>&1
  - systemctl enable tuxmaid-test-runner.service
  - systemctl mask systemd-time-wait-sync.service systemd-networkd-wait-online.service
  - touch /etc/cloud/cloud-init.disabled
  - sh -c 'command -v mkfs.btrfs && command -v snapper && command -v pkexec && echo TUXMAID-PROVISIONED > /dev/ttyS0 || echo TUXMAID-PROVISION-FAILED > /dev/ttyS0'
  - poweroff
EOF
    truncate -s 16M "$seed/seed.img"
    mkfs.vfat -n CIDATA "$seed/seed.img" >/dev/null
    mcopy -i "$seed/seed.img" "$seed/user-data" "$seed/meta-data" ::
    qemu-img create -q -f qcow2 -b "$base" -F qcow2 "$golden.tmp.$$"
    qemu-img resize -q "$golden.tmp.$$" 12G
    # shellcheck disable=SC2086
    run_qemu 2400 $qemu_common $net_provision \
        -drive "file=$golden.tmp.$$,if=virtio" -drive "file=$seed/seed.img,if=virtio,format=raw" \
        -serial "file:$seed/serial.log" || true
    if grep -q TUXMAID-PROVISIONED "$seed/serial.log"; then
        mv "$golden.tmp.$$" "$golden"
    else
        tail -n 30 "$seed/serial.log"
        echo "run-test-vm: provisioning failed" >&2
        exit 1
    fi
    rm -rf "$seed"
    seed=""
fi

mkdir -p "$vm/runs"
run=$(mktemp -d "$vm/runs/run-XXXXXX")

qemu-img create -q -f qcow2 -b "$golden" -F qcow2 "$run/overlay.qcow2"
size=$(( $(du -sm "$payload" | cut -f1) * 13 / 10 + 256 ))
truncate -s "${size}M" "$run/payload.img"
mkfs.ext4 -q -L TUXPAYLOAD -d "$payload" "$run/payload.img"

# TUXMAID_VM_DATA_DISK=<size> adds an empty raw disk (the guest's /dev/vdc) for a payload that
# needs its own block device, e.g. simulated storage: TUXMAID_VM_DATA_THROTTLE adds QEMU drive
# throttling options (throttling.iops-total=150,...). cache=none keeps this machine's page cache
# out of the measurement. The disk lives in this run's directory and goes with it.
data_disk=""
if [ -n "${TUXMAID_VM_DATA_DISK:-}" ]; then
    truncate -s "$TUXMAID_VM_DATA_DISK" "$run/data.img"
    data_disk="-drive file=$run/data.img,if=virtio,format=raw,cache=none,aio=threads${TUXMAID_VM_DATA_THROTTLE:+,$TUXMAID_VM_DATA_THROTTLE}"
fi

# shellcheck disable=SC2086
if ! run_qemu "$timeout" $qemu_common $net_run \
    -drive "file=$run/overlay.qcow2,if=virtio" -drive "file=$run/payload.img,if=virtio,format=raw" \
    $data_disk -serial "file:$run/serial.log"; then
    echo "run-test-vm: timed out after $timeout s; the payload's output so far:"
    debugfs -R "cat /output.log" "$run/payload.img" 2>/dev/null | tail -n 40
    exit 124
fi
# Everything run.sh printed, read from the payload image without mounting it.
debugfs -R "cat /output.log" "$run/payload.img" 2>/dev/null
code=$(debugfs -R "cat /exit-status" "$run/payload.img" 2>/dev/null | tr -dc '0-9')
[ -n "$code" ] || { echo "run-test-vm: the payload never reported an exit status"; tail -n 40 "$run/serial.log"; exit 1; }
exit "$code"
