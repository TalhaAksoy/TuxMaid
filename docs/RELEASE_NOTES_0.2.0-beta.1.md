# Draft: TuxMaid 0.2.0-beta.1 (GitHub prerelease)

> **Draft, not published.** No `v0.2.0-beta.1` tag, release or artifact upload exists. Publishing
> needs the owner's explicit approval, and this beta is a BETA CANDIDATE until a person has
> completed the acceptance guide (see [CANDIDATE_0.2.0-beta.1](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/CANDIDATE_0.2.0-beta.1.md)).

**Proposed title:** TuxMaid 0.2.0-beta.1 — native scanning engine

**Proposed tag (not created):** `v0.2.0-beta.1`, marked as a pre-release, on the exact commit the
release artifacts were built from: the `commit=` in their `BUILD-INFO`, recorded with the
artifacts' checksums in the candidate report. `v0.1.0-beta.2` stays where it is.

The release body is everything from "About this beta" down.

## About this beta

TuxMaid is a native Linux system manager written in Rust: monitoring, reviewed cleanup, and
reviewed system administration. Every change it makes is shown as an exact review first and runs
only after you authorize it; it never runs as root. 0.2.0-beta.1 makes the modules that walk
folders faster on machines with several CPUs, without changing what they find or how cleanups are
reviewed. Please test it on machines and data you can afford to lose.

## What is new

- **Faster folder scanning.** A new scanning engine walks folders with several threads on machines
  with four or more CPUs: the Storage Treemap, Large & Old Files, Duplicate Finder, and the size
  estimates of Smart Clean, Project Purge, Developer Storage and Browser Privacy. It uses half the
  CPUs (at most eight), so the window stays responsive while a scan runs. On machines with fewer
  CPUs, TuxMaid keeps the previous one-at-a-time scanning.
- **Same results, same rules.** Folders are still opened without following symbolic links, a file
  with several names is counted once, Btrfs subvolumes, snapshots and other mounts are treated as
  before, and a scan that could not read everything says so. Every cleanup is still reviewed and
  checked again before it runs.
- **Safer duplicate checks.** Duplicate Finder reads a file only if it is still the same regular
  file the search found, and never waits on special files. Files that changed during the search
  are left out, and the page tells you how many.
- **Large duplicate results stay smooth.** The Duplicate Finder page draws only the groups on
  screen, so thousands of groups no longer slow the window down.

## Measured speed (not a promise)

On this project's synthetic test data, on one 20-thread machine with an NVMe SSD and a warm file
cache, compared with 0.1.0-beta.2:

| Module | 0.1.0-beta.2 | 0.2.0-beta.1 |
|---|---|---|
| Storage Treemap (1 million entries) | 1.28 s | 0.19 s |
| Large & Old Files (1 million entries) | 0.86 s | 0.10 s |
| Duplicate Finder (500 000 files) | 12.3 s | 1.2 s |
| Smart Clean (500 000-entry cache) | 0.82 s | 0.12 s |
| Project Purge, Developer Storage, Browser Privacy | 0.23–0.70 s | 0.04–0.12 s |

In virtual machines with four CPUs and no graphics card, Treemap scans were about 2.2–2.4 times
faster. Your results depend on your CPUs, storage and file cache. SATA SSDs and hard disks were not
tested; on a hard disk, parallel reading may not help.

## Turning it off

Start TuxMaid with `TUXMAID_SCAN_ENGINE=sequential` to use the previous scanning everywhere, for
example `TUXMAID_SCAN_ENGINE=sequential tuxmaid` from a terminal. Please mention it in a bug report
if that makes a difference.

## Upgrading from 0.1.0-beta.2

Install the new package over the old one. Settings, preferences, the operation history, the
recovery information of items in the Trash, the privileged helper and its polkit policy are kept.
0.1.0-beta.2's packages sort before 0.2.0-beta.1's in pacman, dpkg and rpm.

## Known limitations

See [KNOWN_LIMITATIONS](https://github.com/TalhaAksoy/TuxMaid/blob/main/docs/KNOWN_LIMITATIONS.md),
in particular "Scanning engine". In short: speedups depend on the machine; memory grows with the
size of the results; a folder that changes during a scan can be counted slightly differently than
a moment later.

## Packages

| File | For |
|---|---|
| `tuxmaid_0.2.0-beta.1_amd64.deb` | Ubuntu 22.04+, Debian 12 |
| `tuxmaid-0.2.0.beta.1-1.fc45.x86_64.rpm` (built as `tuxmaid-0.2.0~beta.1-1.fc45.x86_64.rpm`; GitHub does not allow `~` in asset names, the content is identical) | Fedora |
| `tuxmaid-0.2.0beta1-1-x86_64.pkg.tar.zst` | Arch Linux and derivatives |
| `TuxMaid-0.2.0-beta.1-x86_64.AppImage` | other distributions (needs FUSE) |
| `tuxmaid-0.2.0-beta.1-x86_64.tar.gz` | binary archive with `install.sh` |
| `tuxmaid-0.2.0-beta.1.tar.gz` | source |
| `SHA256SUMS`, `BUILD-INFO` | checksums; the commit the files were built from |

Check the download with `sha256sum -c SHA256SUMS`.

## How this beta was accepted

The project owner inspected installation, startup, the interface and general operation.
Cleanup, restoration, data integrity, privileged actions and the upgrade from 0.1.0-beta.2 were
verified by an agent driving the real window in disposable virtual machines, with checksums of
every affected file. This is a beta: please report anything unexpected.

## Feedback

Report problems at https://github.com/TalhaAksoy/TuxMaid/issues (the bug template asks for the
version, the package and the desktop). Project contact: contact@devopen.io.
