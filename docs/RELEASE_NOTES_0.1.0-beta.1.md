# Draft: TuxMaid 0.1.0-beta.1 (GitHub prerelease)

> **Draft, not published.** No tag, release or artifact upload exists. Publishing needs the
> owner's explicit approval, and the beta is not BETA READY until the manual acceptance checklist
> has been completed by a person (see [PHASE5_FINAL_REPORT](PHASE5_FINAL_REPORT.md)).

**Proposed title:** TuxMaid 0.1.0-beta.1 — first public beta

**Proposed tag (not created):** `v0.1.0-beta.1`, marked as a pre-release.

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

## What changed since the Phase 4 candidate

- A permanent folder removal now removes only what the review listed. Files added or replaced
  after the review are kept and reported (security audit S6).
- A deletion whose metadata cleanup failed is reported as partially completed, not as failed.
- TuxMaid's own result messages are explained in Turkish, with the original message kept as a
  technical detail.
- Version 0.1.0-beta.1. Distribution package versions sort before 0.1.0, so the stable release
  upgrades them.
- Small and scaled screens: the window fits laptop screens at 125–200 % scaling (it opens fitted,
  or maximised on very small screens), can shrink to 560×290, pages scroll instead of clipping,
  the sidebar collapses to icons, and the review dialog keeps its warnings and buttons in view.
- Preparing a review of large folders no longer freezes the window; it can be cancelled.

## Supported environments

See [SUPPORTED_PLATFORMS](SUPPORTED_PLATFORMS.md) for the exact versions and results. Labels used
there:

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
| Arch Linux (verified); Arch-based distributions such as CachyOS (not verified) | `sudo pacman -U tuxmaid-0.1.0beta1-1-x86_64.pkg.tar.zst` |
| Ubuntu 22.04/24.04, Debian 12 | `sudo apt install ./tuxmaid_0.1.0-beta.1_amd64.deb` |
| Fedora | `sudo dnf install ./tuxmaid-0.1.0~beta.1-1.fc45.x86_64.rpm` |
| Other x86_64 distributions | `chmod +x TuxMaid-0.1.0-beta.1-x86_64.AppImage && ./TuxMaid-0.1.0-beta.1-x86_64.AppImage` |
| Archive | `tar -xzf tuxmaid-0.1.0-beta.1-x86_64.tar.gz`, read and then run `sudo ./install.sh` |

Notes on the formats:

- **AppImage:** needs FUSE 3, which most desktops include. It runs without installing, but system
  changes stay disabled because it ships no privileged helper.
- **Archive:** read `install.sh` before running it. `uninstall.sh` removes exactly what was
  installed.

The packages and the archive install a small root helper
(`/usr/lib/tuxmaid/tuxmaid-helper`) and a polkit policy. TuxMaid itself always runs as your user.

## Artifacts

Built from commit `ab381c5`. The `SHA256SUMS` file holds exactly these lines:

```
62b6836acea6bae22fb9879dca4b53122922a7e1fcd221613792c1b618b61cda  tuxmaid-0.1.0beta1-1-x86_64.pkg.tar.zst
ec6f3fe020a3603aa6dfe5947272086f54eed113954fee10a688c6b5e87684fa  tuxmaid_0.1.0-beta.1_amd64.deb
93fa96fa36d69e15f548fa1dae6eedbaf91ad66d3d281823386b6108e9341cdb  tuxmaid-0.1.0~beta.1-1.fc45.x86_64.rpm
d603824f0ca85cd6a1755b91f30ce0ae5eeaeeb03e597e5876d8a7492f663f18  TuxMaid-0.1.0-beta.1-x86_64.AppImage
e1fb17ae9ea78da09492a12f72e3e63ee0446cf071b86f53c6e1c13d566940f8  tuxmaid-0.1.0-beta.1-x86_64.tar.gz
0985b1911ee56c242a9f50631de9a3f03fa25293ea251468f94df0609bb37e84  tuxmaid-0.1.0-beta.1.tar.gz
```

The last file is the source: `git archive --prefix=tuxmaid-0.1.0-beta.1/` of `ab381c5`, which
reproduces this checksum. The packages are not signed; verify the checksum before installing. The
package maintainer field is still the placeholder `DevOpen.io <maintainer@devopen.invalid>` and
must be replaced with a real contact before publishing.

## Known limitations

The complete list is in [KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md). The most important ones:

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
- Messages from system tools are shown as they come, usually in English.
- On Wayland a window learns neither its position nor the desktop's work area; with an unusual
  panel layout a free window can reach under a panel (moving or maximising it fixes that).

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
- Details are in [SECURITY](../SECURITY.md).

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
structured run can follow [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) in a
virtual machine.
