# Draft: TuxMaid 0.1.0-beta.1 (GitHub prerelease)

> **Superseded.** `v0.1.0-beta.1` was tagged on 937c0ac but not released. Its acceptance pass
> found defects fixed in 0.1.0-beta.2; the notes to publish are
> [RELEASE_NOTES_0.1.0-beta.2](RELEASE_NOTES_0.1.0-beta.2.md). This page stays as the record.

> **Draft, not published.** No release or artifact upload exists (the tag above was made on
> the owner's approval). Publishing needs the
> owner's explicit approval, and the beta is not BETA READY until the manual acceptance checklist
> has been completed by a person (see [FINAL_RELEASE_PREP](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/FINAL_RELEASE_PREP.md)).

**Proposed title:** TuxMaid 0.1.0-beta.1 — first public beta

**Proposed tag (not created):** `v0.1.0-beta.1` on commit
`937c0accc933e7f00d5d38847ebc0aafa639bdfd`, marked as a pre-release. Tagging that commit (not a
later documentation commit) keeps GitHub's own source archive identical in content to the
artifacts below, which were built from it.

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
- The packages name `DevOpen.io <contact@devopen.io>` as their maintainer.

## Supported environments

See [SUPPORTED_PLATFORMS](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/SUPPORTED_PLATFORMS.md) for the exact versions and results. Labels used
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

Built from commit `937c0ac` (`937c0accc933e7f00d5d38847ebc0aafa639bdfd`). The `SHA256SUMS` file
holds exactly these lines:

```
73a8b69f161fd35d0c9faf865732863a99f60bb6f9c09e400f5c839d66805514  tuxmaid-0.1.0beta1-1-x86_64.pkg.tar.zst
dbf6f76b84f87a26ad4426556e679238a3e4cf20999dc93960591d55cd28d9f8  tuxmaid_0.1.0-beta.1_amd64.deb
f3f3bb55eb3d167e1c3adeae9dcca940516a42287ae8e0e705a4dfb500e96a8d  tuxmaid-0.1.0~beta.1-1.fc45.x86_64.rpm
86874711a41097e2ab9433687857981d36e9e9e8f3584c4b9ef7a15f2aab3d25  TuxMaid-0.1.0-beta.1-x86_64.AppImage
3b2e32127570eb8acfb8b79dc2fb20b9c8d003343eb5c130e55d1a74a1c5a472  tuxmaid-0.1.0-beta.1-x86_64.tar.gz
7d07f09a81693771ce12f43344f8fb69760b54770da1b0cbc64be5730df00404  tuxmaid-0.1.0-beta.1.tar.gz
```

The last file is the source: `git archive --prefix=tuxmaid-0.1.0-beta.1/` of `937c0ac`, run from
the repository root, which reproduces this checksum. The packages are not signed; verify the
checksum before installing. The maintainer is `DevOpen.io <contact@devopen.io>` in every package.

**Files to attach to the prerelease** (seven, nothing else):

| File | What it is |
|---|---|
| `tuxmaid-0.1.0beta1-1-x86_64.pkg.tar.zst` | Arch Linux package |
| `tuxmaid_0.1.0-beta.1_amd64.deb` | Ubuntu 22.04/24.04, Debian 12 package |
| `tuxmaid-0.1.0~beta.1-1.fc45.x86_64.rpm` | Fedora package |
| `TuxMaid-0.1.0-beta.1-x86_64.AppImage` | AppImage (no system changes) |
| `tuxmaid-0.1.0-beta.1-x86_64.tar.gz` | binary archive with `install.sh` / `uninstall.sh` |
| `tuxmaid-0.1.0-beta.1.tar.gz` | source archive |
| `SHA256SUMS` | the checksums above |

`build/packages` also holds `BUILD-INFO` (the build commit, for the test VMs) and the RPM build's
`debuginfo` and `debugsource` packages; they are not release artifacts. GitHub adds its own source
archives of the tag; the `tuxmaid-0.1.0-beta.1.tar.gz` above is the one the checksums and the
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
