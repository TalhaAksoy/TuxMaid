#!/bin/sh
# Verify the snapshot verbs of tuxmaid-helper against real Snapper and btrfs-progs, on a
# Btrfs image the guest of a disposable virtual machine creates and mounts itself
# (scripts/vm/run-test-vm.sh, scripts/vm/inner-snapshots.sh). Nothing on this machine is mounted,
# attached, created or deleted. The helper is called the way pkexec starts it (root, PKEXEC_UID of an ordinary user);
# polkit itself is verified in scripts/test-system-services.sh.
#
# Checks, each printed as PASS or FAIL:
#   create through the helper; bad descriptions and unknown configs refused
#   the listing reports the config, its snapshots and the image's subvolumes
#   delete refused for: #0, an important snapshot, a changed (not reviewed) snapshot,
#     the default subvolume, a snapshot mounted elsewhere, a snapshot holding a nested subvolume
#   delete of an ordinary snapshot removes exactly that snapshot
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
stage=$(mktemp -d "$root/build/snapshot-payload-XXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 130' INT TERM HUP
scripts/vm/stage-payload.sh "$stage" scripts/vm/inner-snapshots.sh
scripts/vm/run-test-vm.sh "$stage" 1800
