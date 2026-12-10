#!/bin/sh
# Large synthetic data for the scanning-engine steps of the acceptance test (docs/KABUL_REHBERI.md,
# section F), installed in the disposable acceptance VM as `tuxmaid-accept-bulk`. Run by the
# tester after the earlier steps, as the VM user. It only creates files below $HOME, in two new
# folders, and refuses if either exists:
#   ~/bulk-tree                    100 000 small files in 2 000 folders (Storage Treemap)
#   ~/Documents/many-duplicates    1 500 duplicate pairs: 1 MiB sparse files whose first 4 KiB
#                                  differ per pair (Duplicate Finder's 1 MB minimum, 4 KiB on disk)
set -eu
[ "$(id -u)" -ne 0 ] || { echo "run as the VM user, not root" >&2; exit 1; }
for d in "$HOME/bulk-tree" "$HOME/Documents/many-duplicates"; do
    [ ! -e "$d" ] || { echo "$d already exists; nothing created" >&2; exit 1; }
done
python3 - "$HOME" <<'PY'
import os, sys
home = sys.argv[1]
tree = os.path.join(home, "bulk-tree")
for d in range(2000):
    path = os.path.join(tree, f"group-{d // 100:02d}", f"folder-{d:04d}")
    os.makedirs(path)
    for f in range(50):
        with open(os.path.join(path, f"file-{f:02d}.txt"), "wb") as out:
            out.write(b"x" * (100 + (d * 50 + f) % 3000))
dups = os.path.join(home, "Documents", "many-duplicates")
for g in range(1500):
    folder = os.path.join(dups, f"set-{g // 100:02d}")
    os.makedirs(folder, exist_ok=True)
    head = f"duplicate pair {g:05d}\n".encode().ljust(4096, b".")
    for copy in ("a", "b"):
        with open(os.path.join(folder, f"pair-{g:04d}-{copy}.bin"), "wb") as out:
            out.write(head)
            out.truncate(1024 * 1024)
print("created ~/bulk-tree (100000 files) and ~/Documents/many-duplicates (1500 pairs)")
PY
