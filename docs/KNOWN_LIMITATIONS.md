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
- Estimates count allocated blocks and count a hard-linked file only when every one of its names
  is inside the target. Reflinks, Btrfs shared extents and snapshots cannot be seen: data they
  share can stay allocated after deletion. (F4)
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
- A `.tuxmaid-removing-…` entry next to the original location (also inside a folder that was being
  emptied), when TuxMaid stopped during a permanent deletion after moving one entry to its private
  name and before checking and removing it. It is that entry, intact; TuxMaid never removes such an
  entry on its own. Rename it back to the name without the prefix if you need it, or delete it.
  (S7)
- An interrupted folder removal leaves the part not yet removed in place, including everything
  added after the review. Scanning again and reviewing again removes the rest.

## Partial results

- A permanent folder removal deletes only what the review recorded. Files added or replaced after
  the review, and the folders holding them, are kept; the item is reported as "partially
  completed" with the number of entries kept. The record is of objects, not contents: a reviewed
  file that a program rewrote in place (same file, new data) is still removed. A folder **moved to
  the Trash** goes whole, including files added after the review; it stays restorable.
  (S6, fixed in Phase 5)

- A permanently deleted Trash item whose `.trashinfo` could not be removed afterwards is reported
  as partially completed: the item is gone, the information file stays and the message says so.
  The file manager may show a stale entry; deleting that `.trashinfo` by hand is safe.
  (SECURITY_AUDIT F7b, reporting fixed in Phase 5)
- Ending a process: desktop-critical processes (compositors, shells, session managers of the
  common desktops) are protected by name and executable path; a desktop not in that list is not
  protected. A process that replaces itself with another program (`exec`) in the microseconds
  between the check and the signal is not detected. SIGTERM is sent after a review; SIGKILL only
  as a separate action with its own review and opt-in, never as an escalation. (A7)

## Interface

- Messages TuxMaid writes about a result or a refusal are explained in Turkish, with the original
  message kept below as a technical detail. Messages that come from the system (error text from a
  tool, a D-Bus or polkit error) and the less common TuxMaid messages are shown as they come,
  usually in English. (U6, partly fixed in Phase 5)
- Small and scaled screens (fixed in the pre-beta polish; see
  [SMALL_SCREEN_VERIFICATION](SMALL_SCREEN_VERIFICATION.md)): the window opens at its designed
  1180×790 where the screen has room for it and maximised otherwise, can shrink to 640×290
  logical pixels, and pages lay out down to 540×532 points and scroll down below that.
  What remains:
  - winit reports neither the desktop's work area nor, on Wayland, the window's position, so a
    window smaller than the designed size cannot be placed safely (0.1.0-beta.1 shrank it, and
    GNOME's placement ran it off a 125 % screen). Laptop screens up to about 1340×950 logical
    pixels therefore get a maximised window. Un-maximised, it returns to the designed size or,
    on a smaller screen, to the screen less 160 points each way (1120×640 on a 1280×800 screen);
    that margin stands in for the panels, which TuxMaid cannot see.
  - Very small logical screens (1366×768 at 200 %, 683×384 logical) leave the review dialog only a
    few lines for its list; it scrolls.
  - GNOME on X11 offers fractional scales only with Ubuntu's `x11-randr-fractional-scaling`
    feature; that is how they were tested. KDE Plasma on X11 was not tested.
  - At the narrowest widths the process table leaves out its history sparkline, and long names
    are shortened with an ellipsis.
- Keyboard: Cancel holds the focus when a review opens. Tab and Shift+Tab reach every control,
  each with a focus ring, and controls on the pages scroll into view. **Authorize & Execute**
  takes the focus like any button and is activated with **Space** — only as a fresh press after
  it has had the focus, armed and enabled; a held key, its repeats, a key pressed before the
  button armed and a press with a modifier never authorize. **Enter never authorizes.** Escape
  cancels. A screen reader's activation goes through the same checks. Orca was not verified by a
  person (see the acceptance report).
- On GNOME (Wayland) the title bar winit draws carries no title text. winit's title-drawing
  option runs `dbus-send`, `gsettings` and `fc-match` found on `PATH`, which TuxMaid's rule for
  external programs does not allow, so it is not enabled; the window's name is in the dock and
  the task switcher.
- Result banners: each page keeps its warnings until they are dismissed; a success replaces only
  an earlier success of its page. At most six banners are kept; if more warnings arrive, the
  oldest is removed and a banner says how many were. After a banner appears and moves the page,
  clicks on the page wait half a second.
- History lists operations by their names in the window's language; names of files and entries
  stay as they are. Its view reloads after any operation (when it is shown, or the next time it
  is opened); it does not watch the disk.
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
- Repository changes: enable/disable for DNF 5 (verified on Fedora 45 with GNOME's agent) and
  Zypper (verified against real Zypper 1.14.102 on openSUSE Tumbleweed, from a login session with
  a polkit rule instead of a desktop agent) only; APT and pacman repositories are read-only.
  Repositories with signature checking off are never enabled, judged by the manager's effective
  value and, for Zypper, also by the repository file's own value; keys are never imported.
- Two identical repository requests sent at the same moment can both pass their check before
  either is applied; both then report success. The end state is the one both reviews asked for
  and every backup is kept. Opposite requests cannot both pass (disabling needs the repository to
  be enabled).
- **Flatpak and Snap are listed only** (no removal). Snap needs a running snapd.

## Snapshots

- Btrfs + Snapper only: list, create, delete through Snapper. No rollback, no balance, no repair,
  no automatic deletion.
- **Timeshift is detected, not integrated**: its snapshots are never touched.
- Deletion is refused for snapshot 0, the running system, the default (boot) subvolume, snapshots
  marked important, mounted snapshots and snapshots holding other subvolumes.

## Platforms and hardware

- x86_64 only; **ARM64 is not built or tested**.
- **openSUSE:** no openSUSE package is built. The Fedora RPM was installed on Tumbleweed only to
  test the Zypper verbs; it is not a supported openSUSE install. On openSUSE `pkexec` is a separate
  package, which the RPM now requires by path.
- The AppImage started without any desktop integration (no `.desktop` file installed) shows a
  generic window icon in KDE Plasma's title bar on Wayland; the taskbar shows TuxMaid's icon.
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
