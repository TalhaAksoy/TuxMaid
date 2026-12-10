#!/bin/sh
# Remove one generated dataset (and its manifest). Only paths below build/datasets/ of this
# checkout are accepted; the dataset's unreadable test directory is made readable first.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
for d in "$@"; do
    case "$(realpath -m -- "$d")" in
    "$root"/build/datasets/?*) ;;
    *) echo "refusing $d: not below $root/build/datasets" >&2; exit 2 ;;
    esac
    [ -e "$d" ] || continue
    find "$d" -type d ! -perm -u+rwx -exec chmod u+rwx {} \;
    rm -rf -- "$d" "$d.manifest.json"
done
