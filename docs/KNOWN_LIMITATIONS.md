# Known limitations

TuxMaid is in **feature freeze** for its first beta. The items below are deliberate limits, not
bugs; each says what happens instead. Safety limits always fail closed: when TuxMaid cannot prove
that an action is safe, it refuses and says why.

## Disk space and the Trash

- **Moving to the Trash does not free disk space.** The data stays on the same filesystem until
  the Trash is emptied. TuxMaid's sizes for Trash moves are "space you can reclaim by emptying
  the Trash later", not space freed now.
- Emptying the Trash is done per reviewed item (permanent deletion); TuxMaid never empties a
  whole Trash at once, so an item added after the review is never deleted by it.
- Estimates count only data a deletion actually frees: hard links shared with files outside the
  target, reflinks and Btrfs shared extents or snapshots can keep data allocated after deletion.
- Permanent deletion is refused on filesystems that cannot tell a recreated file from the
  reviewed one (no inode generation and no birth time, e.g. ramfs). Trash moves still work there.

## Recovery

- History can restore only items TuxMaid itself moved to the Trash, to their recorded original
  path, while the Trash still holds that very object, and never over an existing file.
- **A disk reconnected under a different device number** (removable drive, some Btrfs mounts):
  restore refuses, because the recorded identity includes the device number. Fail-closed; the
  file is still in that filesystem's Trash and can be restored with a file manager. See
  [FINAL_SECURITY_AUDIT](FINAL_SECURITY_AUDIT.md) for the investigation.
- Permanent deletions and privileged changes cannot be undone by TuxMaid (the hosts editor keeps
  the previous ten versions of `/etc/hosts`; repository changes keep a backup of the file).

## Privileged operations

- System changes (hosts file, package removal and cache cleaning, journal vacuum, snapshots,
  repository enable/disable) need the root helper **installed by a package** (or the archive's
  `install.sh`), owned by root, with its polkit policy. Without it — **AppImage**, the archive run
  without installing, a development build — these buttons are disabled with an explanation.
- Every privileged action asks for an administrator password each time (polkit `auth_admin`),
  except listing snapshots, which keeps its authorization for a few minutes.
- polkit shows a fixed message per action; the dialog does not show the exact reviewed content.
  The review inside TuxMaid is the place where the exact change is shown.

## Packages and repositories

- Package removal never cascades: removing something another package needs is refused by the
  native manager, and TuxMaid offers no "remove with dependencies".
- Orphan detection is pacman-only. dpkg and rpm show install reasons but no orphan list.
- Cache cleaning: pacman (`pacman -Sc`) and APT (`apt-get clean`) only, and only when the manager
  is configured with exactly one cache directory. DNF and Zypper caches are shown, not cleaned.
- Updates are **listed** from metadata already on the computer and never refreshed or installed;
  Arch-based systems must be upgraded as a whole with the distribution's tools.
- Repository changes: enable/disable for DNF 5 and Zypper only; APT and pacman repositories are
  read-only. Repositories with signature checking off are never enabled; keys are never imported.
- **Flatpak and Snap are listed only** (no removal). Snap needs a running snapd.

## Snapshots

- Btrfs + Snapper only: list, create, delete through Snapper. No rollback, no balance, no repair,
  no automatic deletion.
- **Timeshift is detected, not integrated**: its snapshots are never touched.
- Deletion is refused for snapshot 0, the running system, the default (boot) subvolume, snapshots
  marked important, mounted snapshots and snapshots holding other subvolumes.

## Platforms and hardware

- x86_64 only; **ARM64 is not built or tested**.
- Desktops verified in virtual machines: see [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md).
  Cinnamon, XFCE, MATE, other compositors: not tested.
- SMART: NVMe verified on real hardware; ATA/SATA attributes and self-tests unverified.
- GPU monitoring reads what drivers expose; a value the host does not report is shown as
  unavailable, never estimated.

## Deferred until after the beta (feature freeze)

Full Timeshift integration; Flatpak and Snap removal; further package-manager mutations; further
distribution providers; ARM64; new desktop environments; automatic optimisation; new monitoring
modules; new cleanup categories.
