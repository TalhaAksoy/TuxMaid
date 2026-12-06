#!/bin/sh
# Verify system-scope service operations against real systemd and real polkit, inside a
# disposable virtual machine (scripts/vm/run-test-vm.sh, scripts/vm/inner-system-services.sh).
# Nothing on this machine is started, stopped or configured: the only unit changed is
# tuxmaid-fixture.service, which exists only in the guest, and the guest is thrown away.
#
# The guest has no graphical session or interactive polkit agent, so "the user cancels the
# dialog" is covered by scripts/test-vm-desktop.sh, not here.
#
#   phase no-agent   no polkit rule and no agent: systemd must refuse
#   phase deny       a polkit rule refuses the test user
#   phase allow      a polkit rule allows the fixture unit only
#   later phases     one rule per TuxMaid action (hosts, cache, journal, snapshots, removal):
#                    each allows its own action and nothing else
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
stage=$(mktemp -d "$root/build/system-payload-XXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 130' INT TERM HUP
scripts/vm/stage-payload.sh "$stage" scripts/vm/inner-system-services.sh
scripts/vm/run-test-vm.sh "$stage" 2400
