#!/bin/sh
# Run TuxMaid in a real desktop session of a disposable virtual machine and drive the desktop's
# own polkit agent.
#
#   scripts/test-vm-desktop.sh ubuntu-24.04 wayland
#   scripts/test-vm-desktop.sh ubuntu-24.04 x11
#   scripts/test-vm-desktop.sh fedora-45 wayland       # Fedora's GNOME has no X11 session
#   scripts/test-vm-desktop.sh archlinux-kde wayland   # Arch Linux with KDE Plasma (not CachyOS)
#   TUXMAID_VM_MODE=layout scripts/test-vm-desktop.sh archlinux-kde wayland
#       small screens and scaling instead of the scenarios: one boot per physical resolution in
#       RESOLUTIONS (default 1280x720 1280x800 1366x768 1920x1080 2560x1440), every scale from
#       100 % to 200 % the desktop offers, window geometry and screenshots (scripts/vm/vm-layout.sh)
#
# Scenarios (scripts/vm/vm-check.sh, in the autologged-in session of a throwaway user):
#   the GUI starts and stays up (screen captured)            hosts change: cancel, wrong
#   password, correct password                                snapshots-list keeps its
#   authorization, snapshot-create still asks                 journal vacuum denied by an
#   administrator rule (no dialog)                            no authentication agent (request
#   from outside the session)                                 a system service change through
#   TuxMaid's own code: cancelled, then authorized (a service that exists only in the VM)
#
# The golden image (cloud-init: GNOME only) is provisioned once per distribution; every run uses a
# throwaway overlay plus a seed disk with this run's package and scripts, installed before the
# display manager starts (scripts/vm/vm-prepare.sh). The VM user's password is throwaway and only
# ever typed into the desktop's agent. Nothing runs in this machine's own session.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
distro=$1
session=${2:-wayland}
case "$session" in wayland|x11) ;; *) echo "unknown session $session (wayland or x11)" >&2; exit 2 ;; esac
vm="$root/build/vm"
cache="$vm/cache"
password=tuxmaidvm
case "$distro" in
ubuntu-24.04)
    base="$cache/noble-server-cloudimg-amd64.img"
    package=$(ls build/packages/tuxmaid_*_amd64.deb | tail -n 1)
    # linux-generic brings the newest kernel with its extra modules (bochs DRM): without a KMS
    # device GDM cannot run Wayland. The guest boots into it from the next start on.
    desktop="apt-get install -y ubuntu-desktop-minimal dmidecode python3 linux-generic"
    admin_group=sudo
    quiet="systemctl disable apt-daily.timer apt-daily-upgrade.timer unattended-upgrades.service || true"
    shell_check="command -v gnome-shell"
    ;;
archlinux-kde)
    # Arch Linux with KDE Plasma from Arch's own repositories. It is the closest disposable stand-in
    # for CachyOS, which publishes no cloud image; results here are Arch + Plasma results.
    base="$cache/Arch-Linux-x86_64-cloudimg-20261201.633489.qcow2"
    package=$(ls build/packages/tuxmaid-[0-9]*-x86_64.pkg.tar.zst | tail -n 1)
    desktop="pacman -Syu --noconfirm --needed plasma-desktop sddm polkit-kde-agent konsole mesa dmidecode python tree libarchive zstd && systemctl enable sddm"
    admin_group=wheel
    quiet="true"
    shell_check="command -v plasmashell"
    ;;
fedora-45)
    base="$cache/Fedora-Cloud-Base-Generic-45-1.4.x86_64.qcow2"
    package=$(ls build/packages/tuxmaid-[0-9]*.x86_64.rpm | tail -n 1)
    desktop="dnf install -y @gnome-desktop gdm dmidecode python3 && { dnf install -y kernel-modules-\$(uname -r) || true; }"
    admin_group=wheel
    quiet="systemctl disable dnf-makecache.timer || true"
    shell_check="command -v gnome-shell"
    ;;
*)
    echo "unknown distribution $distro" >&2
    exit 2
    ;;
esac
[ -f "$base" ] || { echo "missing $base (download and verify it first)" >&2; exit 2; }
[ -f "$package" ] || { echo "no package for $distro in build/packages" >&2; exit 2; }
mode=${TUXMAID_VM_MODE:-}
# A layout run starts no service tests and needs less memory, so several can run side by side.
memory=6144
[ "$mode" = layout ] && memory=4096
# A Treemap performance run measures a low-memory machine: 3 GiB, 4 vCPUs.
[ "$mode" = perf ] && memory=${PERF_MEMORY:-3072}
cpus=4
[ "$mode" = perf ] && cpus=${PERF_CPUS:-4}
qemu_base="-enable-kvm -cpu host -m $memory -smp $cpus -display none -nic user,model=virtio-net-pci"
qemu_common="$qemu_base -vga std"
# TUXMAID_VM_MODE=layout runs the small-screen and scaling check (scripts/vm/vm-layout.sh) once per
# resolution in RESOLUTIONS instead of the scenarios below.
case "$mode" in ""|layout|perf|smoke) ;; *) echo "unknown TUXMAID_VM_MODE $mode" >&2; exit 2 ;; esac
golden="$vm/golden-desktop-$distro.qcow2"

# What this script starts or creates, and nothing else, is stopped or removed on exit, Ctrl-C,
# TERM or HUP.
child=""
seeddir=""
run=""
cleanup() {
    if [ -n "$child" ]; then
        kill "$child" 2>/dev/null || true
        wait "$child" 2>/dev/null || true
    fi
    [ -n "$seeddir" ] && rm -rf "$seeddir"
    [ -n "$run" ] && rm -rf "$run"
    rm -f "$golden.tmp.$$"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

# The service test binary, built against glibc 2.35 (Ubuntu 22.04) so it runs in both guests.
service_tests="$vm/bin/system_service_tests-$(git rev-parse --short HEAD)"
# A layout or perf run starts no service scenario and needs no test binary.
if [ "$mode" != layout ] && [ "$mode" != perf ] && [ "$mode" != smoke ] && [ ! -x "$service_tests" ]; then
    mkdir -p "$vm/bin"
    snapshot=$(mktemp -d)
    git archive HEAD | tar -x -C "$snapshot"
    chmod -R a+rX "$snapshot"
    docker run --rm --init --name "tuxmaid-vmbin-$$" -v "$snapshot:/src:ro" -v "$vm/bin:/out" ubuntu:22.04 sh -eu -c '
        export DEBIAN_FRONTEND=noninteractive
        apt-get update -qq >/dev/null
        apt-get install -y -qq --no-install-recommends build-essential curl ca-certificates >/dev/null 2>&1
        curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal >/dev/null 2>&1
        . $HOME/.cargo/env
        cp -r /src /build && cd /build
        cargo test -q --locked -p tuxmaid-core --test system_service_tests --no-run --message-format=json 2>/dev/null \
            | grep "\"test\":true" | sed -n "s/.*\"executable\":\"\([^\"]*\)\".*/\1/p" | head -n 1 > /tmp/bin
        cp "$(cat /tmp/bin)" /out/built-system_service_tests-$0
        chmod 755 /out/built-system_service_tests-$0' "$$"
    rm -rf "$snapshot"
    mv "$vm/bin/built-system_service_tests-$$" "$service_tests"
fi

if [ ! -f "$golden" ]; then
    echo "== provisioning $golden (desktop)"
    seeddir=$(mktemp -d)
    cat > "$seeddir/meta-data" <<EOF
instance-id: tuxmaid-desktop-$distro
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
  - path: /etc/xdg/kscreenlockerrc
    content: |
      [Daemon]
      Autolock=false
      LockOnResume=false
  - path: /etc/xdg/autostart/tuxmaid-vm-check.desktop
    content: |
      [Desktop Entry]
      Type=Application
      Name=TuxMaid VM check
      Exec=/usr/local/bin/tuxmaid-vm-check
      X-GNOME-Autostart-enabled=true
  - path: /usr/local/sbin/tuxmaid-vm-bootstrap
    permissions: "0755"
    content: |
      #!/bin/sh
      # Runs this boot's seed disk preparation, if a seed disk is attached.
      mkdir -p /run/tuxmaid-seed
      mount -o ro LABEL=TUXSEED /run/tuxmaid-seed || exit 0
      sh /run/tuxmaid-seed/vm-prepare.sh
  - path: /etc/systemd/system/tuxmaid-vm-bootstrap.service
    content: |
      [Unit]
      Description=Prepare this TuxMaid desktop test run
      After=local-fs.target network-online.target
      Wants=network-online.target
      Before=display-manager.service
      [Service]
      Type=oneshot
      ExecStart=/usr/local/sbin/tuxmaid-vm-bootstrap
      TimeoutStartSec=900
      [Install]
      WantedBy=multi-user.target
runcmd:
  - sh -c "$desktop" > /var/log/tuxmaid-desktop-install.log 2>&1 || tail -n 25 /var/log/tuxmaid-desktop-install.log > /dev/ttyS0
  - sh -c "command -v dconf >/dev/null && dconf update || true"
  - systemctl enable tuxmaid-vm-bootstrap.service
  - systemctl set-default graphical.target
  - sh -c "$quiet"
  - mkdir -p /home/tester/.config
  - sh -c 'echo yes > /home/tester/.config/gnome-initial-setup-done'
  - chown -R tester:tester /home/tester/.config
  - touch /etc/cloud/cloud-init.disabled
  - sh -c '$shell_check >/dev/null && echo TUXMAID-PROVISIONED > /dev/ttyS0 || echo TUXMAID-PROVISION-FAILED > /dev/ttyS0'
  - poweroff
EOF
    truncate -s 16M "$seeddir/seed.img"
    mkfs.vfat -n CIDATA "$seeddir/seed.img" >/dev/null
    mcopy -i "$seeddir/seed.img" "$seeddir/user-data" "$seeddir/meta-data" ::
    qemu-img create -q -f qcow2 -b "$base" -F qcow2 "$golden.tmp.$$"
    qemu-img resize -q "$golden.tmp.$$" 24G
    log="$vm/provision-$distro.log"
    # shellcheck disable=SC2086
    qemu-system-x86_64 $qemu_common \
        -drive "file=$golden.tmp.$$,if=virtio" -drive "file=$seeddir/seed.img,if=virtio,format=raw" \
        -serial "file:$log" &
    child=$!
    waited=0
    while kill -0 "$child" 2>/dev/null && [ "$waited" -lt 5400 ]; do sleep 5; waited=$((waited + 5)); done
    kill "$child" 2>/dev/null || true
    wait "$child" 2>/dev/null || true
    child=""
    rm -rf "$seeddir"
    seeddir=""
    if grep -q TUXMAID-PROVISIONED "$log"; then
        mv "$golden.tmp.$$" "$golden"
        echo "-- provisioned"
    else
        tail -n 40 "$log"
        echo "-- provisioning FAILED (log: $log)"
        exit 1
    fi
fi

echo "== $distro $session ($(basename "$package"))${mode:+ $mode}"
mkdir -p "$vm/runs"
status=0

# One boot of a throwaway overlay with this run's seed disk; $1 shots directory, $2 serial log copy,
# $3 timeout (s), further arguments are extra QEMU arguments.
boot() {
    shots_dir=$1 serial_copy=$2 limit=$3
    shift 3
    run=$(mktemp -d "$vm/runs/desktop-XXXXXX")
    qemu-img create -q -f qcow2 -b "$golden" -F qcow2 "$run/overlay.qcow2"
    truncate -s 160M "$run/seed.img"
    mkfs.vfat -n TUXSEED "$run/seed.img" >/dev/null
    mcopy -i "$run/seed.img" "$package" scripts/vm/vm-check.sh scripts/vm/vm-prepare.sh \
        scripts/vm/vm-lifecycle.sh scripts/vm/vm-layout.sh scripts/vm/vm-display.py \
        scripts/vm/accept-fixtures.sh ::
    if [ -x "$service_tests" ]; then
        cp "$service_tests" "$run/system_service_tests"
        mcopy -i "$run/seed.img" "$run/system_service_tests" ::
    fi
    # Which commit the packages were built from (scripts/build-packages.sh).
    [ -f build/packages/BUILD-INFO ] && mcopy -i "$run/seed.img" build/packages/BUILD-INFO ::
    # The AppImage of this checkout, if built, is started through FUSE at the end of the check.
    appimage=$(ls build/packages/TuxMaid-*-x86_64.AppImage 2>/dev/null | tail -n 1)
    [ -n "$appimage" ] && [ -z "$mode" ] && mcopy -i "$run/seed.img" "$appimage" ::
    # shellcheck disable=SC2086
    python3 scripts/vm/vm-driver.py "$shots_dir" "$run/serial.log" "$limit" \
        "$password" -- $qemu_common -drive "file=$run/overlay.qcow2,if=virtio" \
        -drive "file=$run/seed.img,if=virtio,format=raw" \
        -smbios "type=11,value=tuxmaid.session=$session" "$@" &
    child=$!
    wait "$child" || status=1
    child=""
    cp "$run/serial.log" "$serial_copy"
    rm -rf "$run"
    run=""
}

if [ "$mode" = smoke ]; then
    # The seven engine modules in the real window with the installed package's default backend,
    # then once with TUXMAID_SCAN_ENGINE=sequential (scripts/vm/vm-smoke.sh). Synthetic data only.
    tools="$root/build/perf-tools"
    [ -x "$tools/module_smoke" ] && [ -x "$tools/scanbench" ] \
        || { echo "run scripts/vm/build-perf-tools.sh first" >&2; exit 2; }
    results="$vm/smoke/$distro-$session"
    rm -rf "$results"
    mkdir -p "$results"
    run=$(mktemp -d "$vm/runs/smoke-XXXXXX")
    qemu-img create -q -f qcow2 -b "$golden" -F qcow2 "$run/overlay.qcow2"
    truncate -s 200M "$run/seed.img"
    mkfs.vfat -n TUXSEED "$run/seed.img" >/dev/null
    mcopy -i "$run/seed.img" "$package" scripts/vm/vm-prepare.sh scripts/vm/vm-lifecycle.sh \
        scripts/vm/vm-smoke.sh scripts/vm/accept-fixtures.sh "$tools/module_smoke" \
        "$tools/scanbench" ::
    [ -f build/packages/BUILD-INFO ] && mcopy -i "$run/seed.img" build/packages/BUILD-INFO ::
    # shellcheck disable=SC2086
    python3 scripts/vm/vm-driver.py "$results" "$run/serial.log" 3600 "$password" -- \
        $qemu_common -drive "file=$run/overlay.qcow2,if=virtio" \
        -drive "file=$run/seed.img,if=virtio,format=raw" \
        -smbios "type=11,value=tuxmaid.session=$session" \
        -smbios "type=11,value=tuxmaid.mode=smoke" &
    child=$!
    wait "$child" || status=1
    child=""
    cp "$run/serial.log" "$results/serial.log"
    grep -a "TUXMAID-VM SMOKE " "$results/serial.log" | sed 's/.*TUXMAID-VM SMOKE //' > "$results/smoke.txt" || true
    grep -a "TUXMAID-VM BUILD" "$results/serial.log" | head -n 1 | sed 's/.*TUXMAID-VM //' >> "$results/smoke.txt" || true
    rm -rf "$run"
    run=""
    [ "$(grep -c '^default\|^sequential' "$results/smoke.txt")" -ge 2 ] || status=1
    echo "-- $distro $session smoke: $([ $status = 0 ] && echo passed || echo FAILED) (${results#"$root"/}/smoke.txt)"
    exit $status
fi

if [ "$mode" = perf ]; then
    # Storage Treemap performance of the real window (scripts/vm/vm-perf.sh). One overlay is kept
    # for this run's two boots: the first generates the dataset and powers off, so the measuring
    # boot starts with a cold page cache (its first run is the cold one); the measuring boot runs
    # every configuration of PERF_CONFIGS (label:engine:workers:nice, space-separated), interleaved,
    # PERF_RUNS times. PERF_CPUS and PERF_MEMORY size the guest (default 4 vCPUs, 3 GiB). The
    # binaries come from scripts/vm/build-perf-tools.sh. The overlay is removed at the end.
    tools="$root/build/perf-tools"
    [ -x "$tools/treemap_perf" ] && [ -x "$tools/scanbench" ] \
        || { echo "run scripts/vm/build-perf-tools.sh first" >&2; exit 2; }
    results="$vm/perf/${PERF_LABEL:-$distro-$session}"
    rm -rf "$results"
    mkdir -p "$results"
    run=$(mktemp -d "$vm/runs/perf-XXXXXX")
    qemu-img create -q -f qcow2 -b "$golden" -F qcow2 "$run/overlay.qcow2"
    truncate -s 200M "$run/seed.img"
    mkfs.vfat -n TUXSEED "$run/seed.img" >/dev/null
    echo "${PERF_CONFIGS:-seq:sequential:-:0 par:parallel:-:0}" | tr ' ' '\n' > "$run/perf-configs.txt"
    echo "${PERF_RUNS:-3}" > "$run/perf-runs.txt"
    mcopy -i "$run/seed.img" "$package" scripts/vm/vm-prepare.sh scripts/vm/vm-lifecycle.sh \
        scripts/vm/vm-perf.sh "$tools/treemap_perf" "$tools/scanbench" "$run/perf-configs.txt" \
        "$run/perf-runs.txt" ::
    [ -f build/packages/BUILD-INFO ] && mcopy -i "$run/seed.img" build/packages/BUILD-INFO ::
    perf_boot() {
        label=$1 limit=$2
        shift 2
        # Each boot's own serial log: the driver must not read the previous boot's DONE.
        rm -f "$run/serial.log"
        # shellcheck disable=SC2086
        python3 scripts/vm/vm-driver.py "$results" "$run/serial.log" "$limit" "$password" -- \
            $qemu_common -drive "file=$run/overlay.qcow2,if=virtio" \
            -drive "file=$run/seed.img,if=virtio,format=raw" \
            -smbios "type=11,value=tuxmaid.session=$session" "$@" &
        child=$!
        wait "$child" || status=1
        child=""
        cp "$run/serial.log" "$results/serial-$label.log"
    }
    echo "-- generate ${PERF_ENTRIES:-500000} entries"
    perf_boot generate 2400 -smbios "type=11,value=tuxmaid.mode=perfgen" \
        -smbios "type=11,value=tuxmaid.perf-entries=${PERF_ENTRIES:-500000}"
    echo "-- measure: ${PERF_CONFIGS:-default configs}, ${PERF_RUNS:-3} runs, $cpus vCPUs, $memory MiB"
    perf_boot measure ${PERF_LIMIT:-7200} -smbios "type=11,value=tuxmaid.mode=perf"
    grep -h "TUXMAID-VM PERF " "$results"/serial-measure.log \
        | sed 's/.*TUXMAID-VM PERF //' > "$results/perf.txt" || true
    # One JSON file per run (cpu<N>-<label>-<run>.json) for bench/scanbench/gui-summary.py.
    mkdir -p "$results/runs"
    python3 - "$results/perf.txt" "$results/runs" <<'SPLIT'
import json, sys
for line in open(sys.argv[1]):
    label, run, cache, body = line.rstrip("\n").split(" ", 3)
    report = json.loads(body)
    report["cache"] = cache.split("=", 1)[1]
    with open(f"{sys.argv[2]}/cpu{report['cpus']}-{label}-{run}.json", "w") as out:
        json.dump(report, out)
SPLIT
    # One report per configuration and run.
    expected=$(( $(echo "${PERF_CONFIGS:-a b}" | wc -w) * ${PERF_RUNS:-3} ))
    [ "$(wc -l < "$results/perf.txt")" -ge "$expected" ] || status=1
    rm -rf "$run"
    run=""
    echo "-- $distro $session perf: $([ $status = 0 ] && echo passed || echo FAILED) ($(wc -l < "$results/perf.txt") reports: ${results#"$root"/}/perf.txt)"
    exit $status
fi

if [ "$mode" = layout ]; then
    # The physical resolution under test is the screen's native mode (QEMU's EDID offers it as
    # the preferred mode); each boot checks every scale the desktop offers for it.
    shots="$vm/shots/layout-$distro-$session"
    rm -rf "$shots"
    for res in ${RESOLUTIONS:-1280x720 1280x800 1366x768 1920x1080 2560x1440}; do
        w=${res%x*} h=${res#*x}
        echo "-- $res"
        qemu_common="$qemu_base -vga none -device VGA,edid=on,xres=$w,yres=$h,vgamem_mb=64"
        boot "$shots" "$vm/serial-layout-$distro-$session-$res.log" 1500 \
            -smbios "type=11,value=tuxmaid.mode=layout" \
            -smbios "type=11,value=tuxmaid.resolution=$res"
    done
else
    shots="$vm/shots/$distro-$session"
    rm -rf "$shots"
    boot "$shots" "$vm/serial-$distro-$session.log" 2400
fi
echo "-- $distro $session${mode:+ $mode}: $([ $status = 0 ] && echo passed || echo FAILED) (screens: ${shots#"$root"/})"
exit $status
