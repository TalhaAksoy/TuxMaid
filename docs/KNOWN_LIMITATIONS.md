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

## Interrupted operations

These cases occur only when TuxMaid is killed (`kill -9`, power loss) in the middle of a change.
None of them deletes or overwrites data; they leave a visible remainder for you to tidy up.

- A `.trashinfo` file in `Trash/info` without its item, when TuxMaid stopped between reserving the
  Trash name and moving the item. File managers ignore it or show it as a broken entry; deleting it
  is safe. (FINAL_SECURITY_AUDIT S5)
- A `.tuxmaid-removing-…` entry next to the original location, when TuxMaid stopped during a
  permanent deletion after moving the item to its private name. It is the reviewed item, intact;
  rename it back or delete it. (S7)
- Inside a reviewed folder, entries are checked for ownership, type and symlinks at deletion time
  but carry no identity of their own: a file that another program of yours moves *into* a reviewed
  cache folder while it is being deleted is deleted with it, as with any recursive delete. The
  folder itself is identity-checked. (S6)

## Partial results

- A cleanup of a folder that meets something it must not touch deep inside it (another user's
  file, a mount point) stops there and is reported as failed; what it had already removed before
  reaching it stays removed (in the Trash for Trash moves). (SECURITY_AUDIT F2b)
- A few failures are reported after the change happened, e.g. a service enabled whose systemd
  reload then failed, or a file deleted whose `.trashinfo` could not be removed. The report says
  failed although part of the change is in place. (F7b, A6)
- Ending a process: desktop-critical processes (compositors, shells, session managers of the
  common desktops) are protected by name and executable path; a desktop not in that list is not
  protected. A process that replaces itself with another program (`exec`) in the microseconds
  between the check and the signal is not detected. Only SIGTERM is sent, after a review. (A7)

## Interface

- Messages that come from the system (error text from a tool, a D-Bus or polkit error) are shown
  as they come, usually in English, inside the translated sentence. (U6)
- Some very long lists (thousands of processes or files) are drawn in full rather than
  virtualised; they stay responsive at the sizes measured in [PERFORMANCE](PERFORMANCE.md). (U8)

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
- Repository changes: enable/disable for DNF 5 (verified on Fedora 45) and Zypper (not yet run
  against a real Zypper) only; APT and pacman repositories are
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
- The **AppImage and the tar.gz archive** carry only TuxMaid itself: the desktop's own libraries
  (Wayland or X11 client libraries, libxkbcommon, libxcursor, a Vulkan or GL driver) must be
  present, as they are on any graphical desktop install. A minimal or server install may lack them.
- Desktops verified in virtual machines: see [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md).
  Cinnamon, XFCE, MATE, other compositors: not tested.
- SMART: NVMe verified on real hardware; ATA/SATA attributes and self-tests unverified.
- GPU monitoring reads what drivers expose; a value the host does not report is shown as
  unavailable, never estimated.

## Deferred until after the beta (feature freeze)

Full Timeshift integration; Flatpak and Snap removal; further package-manager mutations; further
distribution providers; ARM64; new desktop environments; automatic optimisation; new monitoring
modules; new cleanup categories.
