# Supported platforms — Phase 5 beta candidate (0.1.0-beta.1)

> **Current candidate: 0.2.0-beta.1** — results, packages and checksums in
> [CANDIDATE_0.2.0-beta.1](CANDIDATE_0.2.0-beta.1.md). The rows below are the 0.1.0 beta record.
>
> **Previous candidate: 0.1.0-beta.2, the commit named in `build/packages/BUILD-INFO` (after `d24853b`).** Its results, packages and checksums are in
> [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md); this page stays as the record of the
> commit it names. `v0.1.0-beta.1` was tagged on 937c0ac but never released; no beta.2 tag exists.

Every result below is from commit **3c067e1** (2026-12-08, the pre-beta polish candidate) unless a row says otherwise. The final candidate 937c0ac changes only packaging metadata (the maintainer address); its packages passed the 8/8 lifecycles and both acceptance VM self-checks ([FINAL_RELEASE_PREP](FINAL_RELEASE_PREP.md)). Results
from older commits are not counted for this candidate. "Verified" means the check was run; what
was not run is listed as not verified. **No person has tested this candidate.**

## Readiness labels

| Label | Meaning |
|---|---|
| **BETA READY** | Every criterion of [RELEASE_READINESS](RELEASE_READINESS.md) met, **including** the [manual acceptance checklist](MANUAL_ACCEPTANCE_CHECKLIST.md) completed by a person. **No environment has this label.** |
| **BETA CANDIDATE** | Every automated criterion met on the final commit (build, tests, package install/upgrade/uninstall, privileged changes through the desktop's real polkit agent in a VM); the manual acceptance checklist is outstanding |
| **ALPHA READY** | Build and tests pass and the safety model was exercised there, but at least one candidate criterion is unverified on that environment |
| **NOT TESTED** | Never run |

## Per environment

| Environment (exact versions in the VM) | Build + 541 tests | Package install → upgrade → uninstall | Desktop session | Polkit with the desktop's agent | Label |
|---|---|---|---|---|---|
| **Ubuntu 24.04.5, GNOME Shell 46.0, Wayland** | ✅ container | ✅ deb | ✅ VM | ✅ every scenario | **BETA CANDIDATE** |
| **Ubuntu 24.04.5, GNOME Shell 46.0, X11** | ✅ container | ✅ deb | ✅ VM | ✅ every scenario | **BETA CANDIDATE** |
| **Fedora 45, GNOME Shell 51.1, Wayland, SELinux enforcing** | ✅ container (+ rpm `%check`) | ✅ rpm | ✅ VM | ✅ every scenario | **BETA CANDIDATE** |
| **Arch Linux + KDE Plasma 6.8.4, Wayland** (kernel 7.3.7) | ✅ container (+ makepkg `check()`) | ✅ Arch package (container and VM) | ✅ VM | ✅ every scenario, including no agent | **BETA CANDIDATE** |
| CachyOS, KDE Plasma, Wayland (reference machine) | ✅ host + bubblewrap | not installed on the host (P0: no host packages) | real desktop, read-only use (earlier commits) | none on this commit | ALPHA READY — the Arch + Plasma VM is the closest stand-in; CachyOS-specific behaviour (its kernels and repositories) is not verified |
| Ubuntu 22.04 | ✅ container + CI | ✅ deb (container) | ❌ | ❌ | ALPHA READY |
| Debian 12 | ✅ container | ✅ deb, archive (container) | ❌ | ❌ | ALPHA READY |
| openSUSE Tumbleweed | ✅ container | no openSUSE package (Fedora RPM used only for the Zypper test) | ❌ | Zypper verbs verified with polkit rules, no agent | ALPHA READY |
| openSUSE Leap 15.6 | ✅ container (541 passed) | no package | ❌ | ❌ | ALPHA READY |
| Cinnamon, XFCE, MATE, other compositors; ARM64 | — | — | — | — | NOT TESTED |

The VM desktops are cloud images with the desktop added, not the distributions' installer images.
Small screens and scaling (1280×720 to 2560×1440, 100–200 %) were verified on the four BETA
CANDIDATE desktops: [SMALL_SCREEN_VERIFICATION](SMALL_SCREEN_VERIFICATION.md).
The real-filesystem suite (ext4, Btrfs, XFS, vfat, tmpfs, ramfs), Snapper and helper-verb suites
run in an Arch guest.

## Desktop VM scenarios (scripts/test-vm-desktop.sh, packages of 3c067e1)

The VM user's password is throwaway and typed only into the desktop's own agent.

| Scenario | Ubuntu GNOME Wayland | Ubuntu X11 | Fedora GNOME Wayland | Arch + Plasma Wayland |
|---|---|---|---|---|
| Installed package: helper root:root 0755, policy root:root 0644 | ✅ | ✅ | ✅ | ✅ |
| TuxMaid starts and stays up; native window backend | ✅ Wayland | ✅ X11 | ✅ Wayland | ✅ Wayland |
| Hosts change: **Cancel** → nothing ran, unchanged, no backup | ✅ | ✅ | ✅ | ✅ |
| **Wrong password** → nothing changed | ✅ | ✅ | ✅ | ✅ |
| **Correct password** → changed, backup written | ✅ | ✅ | ✅ | ✅ |
| `snapshots-list` keeps its authorization; `snapshot-create` asks again | ✅ | ✅ | ✅ | ✅ |
| **Denied by an administrator rule** → no dialog, nothing ran | ✅ | ✅ | ✅ | ✅ |
| **No agent** (request from outside the session) | n/a: GNOME's agent answered it | n/a | n/a | ✅ refused, nothing ran |
| Service change via TuxMaid's code: cancelled → refused; authorized → stop/start/disable/enable | ✅ | ✅ | ✅ | ✅ |
| Protected units (D-Bus, logind, reboot, poweroff, emergency) refused before review | ✅ | ✅ | ✅ | ✅ |
| Repository enable/disable (DNF 5) and unsigned refused | n/a (APT read-only) | n/a | ✅ | n/a (pacman read-only) |
| Essential package refused after authorization | ✅ dpkg | ✅ | ✅ rpm | ✅ pacman |
| Needed package refused; leaf removed alone | ✅ dpkg | ✅ | ✅ rpm | ✅ pacman |
| Cache cleaning: stale review refused; current review cleaned | ✅ APT | ✅ | n/a (DNF shown only) | ✅ pacman |
| Package upgrade (repack) and uninstall as root through the agent | container (test-packages) | container | container | ✅ VM |
| AppImage through FUSE, no helper inside | ✅ | ✅ | ✅ | ✅ (system helper also absent) |
| Turkish + light theme at 125 %/150 % with Tab focus (screenshots) | not set (GNOME Wayland) | ✅ (window larger than the 1280×800 screen at 150 %: see KNOWN_LIMITATIONS) | not set | not set (no kscreen-doctor) |
| Session recorded | Wayland | X11 | Wayland, SELinux Enforcing | Wayland |

On Arch, `pam_faillock` locked the throwaway account after the wrong-password scenario; the test
VMs (and the acceptance VM) disable the lockout. Screens are kept in `build/vm/shots/` (not
committed).

## openSUSE Tumbleweed: Zypper repository changes (scripts/test-vm-zypper.sh)

zypper 1.14.102 / libzypp 17.38.17, SELinux enforcing; requests from a real login session of an
ordinary user, polkit rules allow one user and refuse another.

| Scenario | Result |
|---|---|
| Install (pulls `pkexec` through `/usr/bin/pkexec`) | ✅ |
| Enable one repository: only it changed | ✅ |
| Backup of the repository file, byte-identical to the file before | ✅ |
| Disable again: original state | ✅ |
| Signature checks off: `gpgcheck=0`; `pkg_gpgcheck=0` in the file (Zypper reports 1); repository and package checks off in the file | ✅ all three refused |
| State changed since the review | ✅ refused, nothing changed |
| Another repository whose name is the requested ID | ✅ refused |
| Missing repository | ✅ refused |
| Authorization refused by polkit | ✅ helper never ran |
| Two identical requests at once | ✅ both reported success; final state as reviewed, nothing else changed, both backups present |

## Not verified in Phase 5

- By a person: the whole [manual acceptance checklist](MANUAL_ACCEPTANCE_CHECKLIST.md).
- Fractional scaling and small screens: verified after Phase 5 in the pre-beta polish (GNOME
  Wayland and X11, KDE Wayland; see [SMALL_SCREEN_VERIFICATION](SMALL_SCREEN_VERIFICATION.md)).
  Interactive resizing by a person is a checklist step (D1).
- A screen reader (Orca): not run; accessibility verified through the AccessKit tree.
- CachyOS itself (only Arch + Plasma).
- An authorized journal vacuum outside the Arch VM.
- The discrete GPU staying asleep (not observed on suspended hardware).
- The SMART self-test on this candidate.
