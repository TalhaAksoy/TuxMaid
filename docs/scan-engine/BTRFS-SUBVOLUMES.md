# Btrfs subvolumes: current behaviour and a future optional traversal

Status: design note only. Nothing in this document is implemented; the engine's behaviour on Btrfs
is unchanged by Phase 2.

## Current behaviour (both backends, verified in the filesystem VM)

Every Btrfs subvolume, including snapshots, reports its own `st_dev`. The engine compares the
device of each directory it opens (`statx` on the anchored descriptor) with the device of the root.

| Walk | Device rule | On a subvolume or snapshot below the root |
|---|---|---|
| Storage Treemap (`analyzer`, `stay_on_device: true`) | stays on the root's device | not entered; the row is reported, its size is not counted (as `du -x`) |
| Large & Old Files, Duplicate Finder discovery, `system::size_of` and the scans that use it (`stay_on_device: false`) | crosses devices, as their sequential walks always did | entered like a directory; inode identity is `(device, inode)`, so a snapshot's files are distinct files |

The parallel backend reproduces each sequential walk's rule exactly; it does not change which
subvolumes are visited. `scripts/vm/inner-scan-engine.sh` creates a subvolume, a nested subvolume,
read-only and writable snapshots and reflinked copies on a loop-mounted Btrfs image inside the
disposable VM, and compares both backends on it.

Two consequences worth stating plainly:

- **The Treemap under-reports a directory that contains subvolumes.** That is deliberate: the bytes
  belong to another subvolume, may be shared with snapshots, and deleting the visible names would
  not free them. The listing records the skipped directory and marks the row as a lower bound instead of guessing.
- **Size estimates of cleanup scans can count snapshot data.** A `~/.cache` that holds a snapshot
  (rare) is measured with the snapshot's files, the same as before Phase 2. Reflinked extents are
  counted once per file (the walk sees allocated blocks per inode, not shared extents), as `du`
  without `--apparent-size` on Btrfs does. Neither backend parses Btrfs metadata.

## What an optional subvolume traversal would need

A future option (off by default, per walk, never automatic) could let the Treemap enter subvolumes
that are part of the same Btrfs filesystem. Requirements, in order:

1. **Identify the filesystem, not the device.** Same filesystem = same `statx` `stx_mnt_id`
   *mount* or, for subvolumes reached without a separate mount, same Btrfs filesystem UUID through
   the documented `BTRFS_IOC_FS_INFO` ioctl on the directory descriptor (read-only, unprivileged).
   No parsing of on-disk structures, no `btrfs` command.
2. **Separate mounts stay separate.** A subvolume that is *mounted* elsewhere (its own entry in
   `/proc/self/mountinfo`) remains a mount boundary: the option would only cover subvolumes that
   appear as plain directories inside the walked tree.
3. **Snapshots are excluded unless asked for separately.** A read-only subvolume
   (`BTRFS_IOC_SUBVOL_GETFLAGS`, `BTRFS_SUBVOL_RDONLY`) is very likely a snapshot (Snapper,
   Timeshift); writable snapshots cannot be told apart reliably without the subvolume tree
   (`BTRFS_IOC_GET_SUBVOL_INFO` gives `parent_uuid`, which is non-empty for snapshots and is
   available to unprivileged callers on kernels ≥ 5.0). Snapper's `.snapshots` directories would
   be skipped by name as well.
4. **Sizes stay honest.** Data shared between a subvolume and its snapshots is not freed by
   deleting one name. Without quota groups (which need root and are often disabled), exclusive
   bytes cannot be known; the row would carry a "may share data with snapshots" note and never be
   offered as reclaimable space.
5. **Inode identity.** `(st_dev, st_ino)` already distinguishes subvolumes; no change in the
   ownership map is needed.
6. **Tests** would run only in the disposable filesystem VM (never on the host): subvolume inside
   the root, nested subvolume, read-only and writable snapshots, a subvolume mounted elsewhere, and
   a differential comparison against the sequential walk with the option on and off.

Until such an option exists and passes those tests, the Treemap does not descend into subvolumes.
