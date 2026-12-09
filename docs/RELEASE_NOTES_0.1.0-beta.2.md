# Draft: TuxMaid 0.1.0-beta.2 (GitHub prerelease)

> **Draft, not published.** No `v0.1.0-beta.2` tag, release or artifact upload exists. Publishing needs the
> owner's explicit approval, and the beta is not BETA READY until the manual acceptance checklist
> has been completed by a person (see [BETA2_CANDIDATE_REPORT](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/BETA2_CANDIDATE_REPORT.md)).

**Proposed title:** TuxMaid 0.1.0-beta.2 — first public beta

**Proposed tag (not created):** `v0.1.0-beta.2`, marked as a pre-release, on the exact commit the
release artifacts were built from: the `commit=` in their `BUILD-INFO`, recorded with the
artifacts' checksums in [BETA2_CANDIDATE_REPORT](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/BETA2_CANDIDATE_REPORT.md).
That commit holds this text and the rest of the product documentation, so GitHub's own source
archive of the tag matches the attached source archive. `v0.1.0-beta.1` (937c0ac) was tagged but
never released; it stays as it is.

The release body is everything from "About this beta" down; its links are absolute so they work
when pasted into GitHub.

## About this beta

TuxMaid is a native Linux system manager written in Rust: monitoring, reviewed cleanup, and
reviewed system administration. Every change it makes is shown as an exact review first and runs
only after you authorize it. It never runs as root. This is the first beta: please test it on
machines and data you can afford to lose, and report what you find.

## Features

- **Overview:** Dashboard, System Monitor (CPU, memory, network, disks, GPUs), Processes (with
  a reviewed SIGTERM and a separate reviewed SIGKILL), Hardware & Health (SMART through UDisks2,
  sensors, battery).
- **Cleanup:**
  - Smart Clean (caches, thumbnails, AUR helper caches, browser caches, old installers, crash
    reports, old temporary files, the Trash);
  - Project Purge;
  - Developer Storage, including systemd journal and Docker build cache;
  - Storage Treemap, Duplicate Finder, Large & Old Files, Smart Downloads, Browser Privacy.
- **Recovery:** History & Recovery lists every operation and restores items TuxMaid moved to the
  Trash.
- **System:**
  - Services (systemd);
  - Startup Apps;
  - Packages: pacman, APT/dpkg and DNF/RPM listing, reviewed removal that never cascades, and
    reviewed pacman/APT cache cleaning;
  - repositories, with reviewed enable/disable on DNF 5 and Zypper;
  - Hosts editor with backups;
  - Btrfs/Snapper snapshots: reviewed creation and deletion.
- English and Turkish; light and dark themes; Wayland and X11.

## What changed since 0.1.0-beta.1

0.1.0-beta.1 was tagged but not released. 0.1.0-beta.2 fixes what an acceptance pass of it found:

- On a laptop screen without room for the designed window (for example 1280×800 at 125 %), the
  window opens maximised; beta.1 shrank it and the desktop could place it partly off the screen.
  The minimum window is 640×290 and no page scrolls sideways.
- History & Recovery: a restored item reads "Restored" (not "Emptied"), each operation is counted
  once (Smart Clean, Developer Storage and Browser Privacy included), the reclaimed total adds up
  what permanent deletions freed, and Trash moves show their size.
- Service changes report the unit's new state instead of systemd's raw reply; refused package
  removals show the package manager's reason without unrelated lines.
- Reviews of hosts, service, startup and package changes no longer speak of cleanup or
  reclaimable space and state no size; hosts and repository edits say a backup is kept.
- Keyboard: a review opens with the focus on Cancel; Tab reaches every control with a focus ring,
  and controls on the pages scroll into view. **Authorize & Execute** is activated with Space —
  only as a fresh press on the focused, armed button (a held key, its repeats or a key pressed
  before the button armed never authorize). Enter never authorizes; Escape cancels.
- Smart Clean shows the last cleanup's result (never "Nothing deleted" after a deletion) and no
  longer selects every remaining item after a cleanup or a rescan: only your own selection stays.
- The hosts editor keeps your edits when the password dialog is cancelled or the password is
  wrong, so you can review them again.
- Result banners: a warning stays until you dismiss it; success, partial result, failure,
  refusal and cancellation look different; clicks wait half a second after a banner moves the
  page. Trash moves say what was moved, not "0 B reclaimed".
- History & Recovery reloads after operations on other pages, names operations in Turkish too,
  and keeps the "Partially completed" badge inside its column.
- Scroll bars no longer cover the size column of reviews and Smart Clean; the light theme's
  Cancel button has a visible outline; a maximised window un-maximises to a size that fits the
  screen; service and startup reviews say the change can be undone on their page.
- Turkish wording: consistent "Çöp Kutusu", "Seçimi Kaldır", shorter module names that fit the
  sidebar, and an Enter warning that names the real button.
- Each page keeps its own scroll position and every new review starts at its top; a result or
  error message stays on the page where it appeared.

Earlier changes (all in 0.1.0-beta.1, unchanged): reviewed folder removal removes only what the
review listed; partial results are reported as such; small and scaled screens; review preparation
of large folders runs in the background and can be cancelled.

## Supported environments

The checks run on this build, per distribution and desktop, are in
[BETA2_CANDIDATE_REPORT](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/BETA2_CANDIDATE_REPORT.md):
Ubuntu 24.04 GNOME (Wayland and X11), Fedora 45 GNOME (Wayland) and Arch Linux + KDE Plasma
(Wayland) passed every automated check including the desktop VMs; Ubuntu 22.04, Debian 12,
Fedora, openSUSE Tumbleweed and Leap 15.6 and Arch Linux passed build, tests and package checks in
containers. [SUPPORTED_PLATFORMS](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/SUPPORTED_PLATFORMS.md)
gives the exact versions and the earlier detail. Labels used there:

- **BETA CANDIDATE** — every automated check passed on the final commit.
- **ALPHA READY** — builds, passes its tests, and the safety model was exercised there; some
  candidate check has not been run on it.
- **NOT TESTED** — never run.

No environment is **BETA READY** until a person has completed the manual checklist on it.

## Installation

Download the file for your distribution and check it against `SHA256SUMS` first:

```sh
sha256sum -c SHA256SUMS --ignore-missing
```

| Distribution | Command |
|---|---|
| Arch Linux (verified); Arch-based distributions such as CachyOS (not verified) | `sudo pacman -U tuxmaid-0.1.0beta2-1-x86_64.pkg.tar.zst` |
| Ubuntu 22.04/24.04, Debian 12 | `sudo apt install ./tuxmaid_0.1.0-beta.2_amd64.deb` |
| Fedora | `sudo dnf install ./tuxmaid-0.1.0~beta.2-1.fc45.x86_64.rpm` |
| Other x86_64 distributions | `chmod +x TuxMaid-0.1.0-beta.2-x86_64.AppImage && ./TuxMaid-0.1.0-beta.2-x86_64.AppImage` |
| Archive | `tar -xzf tuxmaid-0.1.0-beta.2-x86_64.tar.gz`, read and then run `sudo ./install.sh` |

Notes on the formats:

- **AppImage:** needs FUSE 3, which most desktops include. It runs without installing, but system
  changes stay disabled because it ships no privileged helper.
- **Archive:** read `install.sh` before running it. `uninstall.sh` removes exactly what was
  installed.

The packages and the archive install a small root helper
(`/usr/lib/tuxmaid/tuxmaid-helper`) and a polkit policy. TuxMaid itself always runs as your user.

## Artifacts

All six files are built from one commit, the one named in `BUILD-INFO`. `SHA256SUMS` holds one
line for each of them and nothing else; the values for this candidate are listed in
[BETA2_CANDIDATE_REPORT](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/BETA2_CANDIDATE_REPORT.md),
which is written after the build so that the candidate commit does not have to contain its own
checksums. The source archive is `git archive --prefix=tuxmaid-0.1.0-beta.2/` of that commit, run
from the repository root, which reproduces its checksum. The packages are not signed; verify the
checksum before installing. The maintainer is `DevOpen.io <contact@devopen.io>` in every package.

**Files to attach to the prerelease** (seven, nothing else):

| File | What it is |
|---|---|
| `tuxmaid-0.1.0beta2-1-x86_64.pkg.tar.zst` | Arch Linux package |
| `tuxmaid_0.1.0-beta.2_amd64.deb` | Ubuntu 22.04/24.04, Debian 12 package |
| `tuxmaid-0.1.0~beta.2-1.fc45.x86_64.rpm` | Fedora package |
| `TuxMaid-0.1.0-beta.2-x86_64.AppImage` | AppImage (no system changes) |
| `tuxmaid-0.1.0-beta.2-x86_64.tar.gz` | binary archive with `install.sh` / `uninstall.sh` |
| `tuxmaid-0.1.0-beta.2.tar.gz` | source archive |
| `SHA256SUMS` | the checksums above |

`build/packages` also holds `BUILD-INFO` (the build commit, for the test VMs) and the RPM build's
`debuginfo` and `debugsource` packages; they are not release artifacts. GitHub adds its own source
archives of the tag; the `tuxmaid-0.1.0-beta.2.tar.gz` above is the one the checksums and the
Arch and RPM packages were built from.

## Known limitations

The complete list is in [KNOWN_LIMITATIONS](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/KNOWN_LIMITATIONS.md). The most important ones:

- Permanent deletions and privileged changes cannot be undone by TuxMaid. The hosts editor and
  repository changes keep backups.
- System changes need the installed package (or the archive installed as root). The AppImage and a
  per-user build show them disabled.
- Restoring an item from the Trash is refused if the disk's device number changed since it was
  moved, for example after a reboot with a different disk order.
- Timeshift is detected but never driven.
- Flatpak and Snap are listed but never removed.
- x86_64 only; no ARM64 build.
- A sleeping discrete GPU staying asleep while TuxMaid runs has not been observed on suspended
  hardware.
- The SMART self-test was not run on the final candidate.
- On screens without room for the designed 1180×790 window, TuxMaid opens maximised.
- Messages from system tools are shown as they come, usually in English.
- On GNOME the title bar drawn for TuxMaid shows no title text.
- Orca was not verified by a person; AccessKit's activation of the buttons is tested.

## Security model

- TuxMaid refuses to start as root.
- A scan is never authorization. Every change is staged as an exact review, protected by a
  single-use token valid for five minutes, revalidated just before it runs, and recorded in an
  audit log.
- Files are removed through descriptor-anchored, no-follow operations, and only the reviewed
  objects are removed.
- Trash moves never overwrite and never fall back to permanent deletion.
- System changes go through `pkexec`, with one polkit action per kind of change, to a helper that
  accepts only typed requests and checks every request again as root.
- Details are in [SECURITY](https://github.com/TalhaAksoy/TuxMaid/blob/main/SECURITY.md).

## Reporting bugs

Use the issue templates for:

- bug reports;
- distribution or desktop compatibility;
- performance issues;
- feature requests.

Include the version, the distribution, the desktop and the session. Remove personal information
from logs and screenshots.

**Security problems must not go into a public issue.** Report them privately through GitHub's
"Report a vulnerability" on the repository's Security tab.

## Feedback from testers

Tell us which distribution and desktop you used, which modules you tried, and anything that
surprised you, including messages that were unclear or untranslated. Testers who want a
structured run can follow [MANUAL_ACCEPTANCE_CHECKLIST](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/MANUAL_ACCEPTANCE_CHECKLIST.md) in a
virtual machine.
