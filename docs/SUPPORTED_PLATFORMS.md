# Supported platforms — Phase 4 beta candidate

Every result below is from commit **358300b** (2026-12-07) unless a row says otherwise. Results
from older commits are not counted for this candidate. "Verified" means the check was run; what
was not run is listed as not verified.

## Readiness labels

| Label | Meaning |
|---|---|
| **BETA READY** | Every criterion of [RELEASE_READINESS](RELEASE_READINESS.md) met, **including** the [manual acceptance checklist](MANUAL_ACCEPTANCE_CHECKLIST.md) run by a person on a real desktop. **No environment has this label yet.** |
| **BETA CANDIDATE** | Every automated criterion met on the final commit (build, tests, package install/upgrade/uninstall, privileged changes through the desktop's real polkit agent in a VM); the manual acceptance checklist and real-desktop checks (resizing, fractional scaling, keyboard navigation) are outstanding |
| **ALPHA READY** | Build and tests pass and the safety model was exercised there, but at least one candidate criterion is unverified on that environment |
| **NOT TESTED** | Never run |

## Per environment

| Environment | Build + 499 tests | Package install → uninstall | Desktop session | Polkit with the desktop's agent | Label |
|---|---|---|---|---|---|
| **Ubuntu 24.04, GNOME, Wayland** | ✅ container | ✅ deb | ✅ VM (cloud image + `ubuntu-desktop-minimal`, bochs KMS) | ✅ all scenarios (VM) | **BETA CANDIDATE** |
| **Ubuntu 24.04, GNOME, X11** | ✅ container | ✅ deb | ✅ VM | ✅ all scenarios (VM) | **BETA CANDIDATE** |
| **Fedora 45, GNOME, Wayland, SELinux enforcing** | ✅ container (+ rpm `%check`) | ✅ rpm | ✅ VM (cloud image + GNOME) | ✅ all scenarios (VM) | **BETA CANDIDATE** |
| CachyOS, KDE Plasma, Wayland (reference machine) | ✅ host + bubblewrap | not installed on the host (P0: no host packages) | ✅ real desktop (earlier commits; read-only use) | ⚠️ only the SMART self-test through KDE's agent, on an earlier commit; no polkit scenario on 358300b | ALPHA READY |
| Arch Linux | ✅ container (+ makepkg `check()`) | ✅ Arch package (container) | ❌ no desktop VM | ✅ every helper verb, no-agent/deny/allow rules (VM, no desktop agent) | ALPHA READY |
| Ubuntu 22.04 | ✅ container + CI | ✅ deb (container) | ❌ | ❌ | ALPHA READY |
| Debian 12 | ✅ container | ✅ deb, archive (container) | ❌ | ❌ | ALPHA READY |
| openSUSE Tumbleweed | ✅ container | no package built | ❌ | ❌ | ALPHA READY |
| openSUSE Leap 15.6 | ✅ container | no package built | ❌ | ❌ | ALPHA READY |
| Cinnamon, XFCE, MATE, other compositors; ARM64 | — | — | — | — | NOT TESTED |

The VM desktops are cloud images with the desktop added, not the distributions' Desktop or
Workstation installers. The real-filesystem suite (ext4, Btrfs, XFS, vfat, tmpfs, ramfs) and the
Snapper and helper-verb suites run in an Arch guest; their kernel-level results carry over to
other distributions only as far as the kernel behaves the same.

## Desktop VM scenarios (scripts/test-vm-desktop.sh, packages and test binary of 358300b)

The VM user's password is throwaway and typed only into the desktop's own agent.

| Scenario | Ubuntu GNOME Wayland | Ubuntu X11 | Fedora GNOME Wayland |
|---|---|---|---|
| Installed package: helper root:root 0755, policy root:root 0644 | ✅ | ✅ | ✅ |
| TuxMaid starts in the session and stays up (screen captured) | ✅ | ✅ | ✅ |
| Hosts change, **Cancel** in the agent → pkexec 126, helper never ran, file unchanged, no backup | ✅ | ✅ | ✅ |
| Hosts change, **wrong password** → 126, nothing changed | ✅ | ✅ | ✅ |
| Hosts change, **correct password** → changed, backup written | ✅ | ✅ | ✅ |
| `snapshots-list` keeps its authorization; `snapshot-create` asks again (cancelled, helper never ran) | ✅ | ✅ | ✅ |
| **Denied by an administrator rule** → 127, no dialog, helper never ran | ✅ | ✅ | ✅ |
| **No agent** (request from outside the session) | not applicable: GNOME's agent also answered it (cancelled; nothing ran) | same | same |
| System service change through TuxMaid's own code: cancelled → refused, unchanged, audited | ✅ | ✅ | ✅ |
| Same, authorized: stop, start, disable, enable of a VM-only service applied and audited | ✅ | ✅ | ✅ |
| Repository (DNF 5) with a disposable signed local repository: **enable** with the correct password → enabled, nothing else changed | not applicable (APT repositories are read-only) | not applicable | ✅ |
| Same repository **disabled** again → disabled, backup of DNF's override file written | — | — | ✅ |
| Enabling a repository with signature checks **off** → refused by the helper after authorization, still disabled | — | — | ✅ |
| Package removal: a package another installed package needs → refused by the manager's own check after authorization, nothing removed | ✅ dpkg (throwaway package pair built in the VM) | ✅ | ✅ rpm (`libXau`, needed by gdm) |
| Package removal of a leaf package → that package alone removed, the count drops by exactly one | ✅ dpkg | ✅ | ✅ rpm (`tree`) |
| APT cache cleaning with a review that no longer matches the cache → refused, nothing removed | ✅ | ✅ | not applicable (DNF caches are shown only) |
| APT cache cleaning with the current review → `apt-get clean` ran, every cached `.deb` gone | ✅ | ✅ | — |
| Session recorded | `wayland`, GNOME | `x11`, GNOME | `wayland`, GNOME, SELinux `Enforcing` |

The "no agent" case is covered by the Arch VM suite (`scripts/test-system-services.sh`, phase
`no-agent`), where no agent runs. Screens are kept in `build/vm/shots/` (not committed).

The repository and package rows were added after the first matrix pass (guest scripts
`vm-prepare.sh` and `vm-check.sh` only; TuxMaid package and test binary still 358300b). All three
desktops were then run again with the final scripts and passed every row above.

## Not verified in Phase 4

- On a real desktop: window resizing, fractional scaling, scrolling, keyboard navigation and both
  themes were checked **headlessly** (layout tests at several sizes, the AccessKit tree, both
  themes and languages), not by a person on a desktop. That is part of the manual checklist.
- A screen reader (Orca) was not run; accessibility was verified through the AccessKit tree.
- KDE's polkit agent on the final commit.
- Repository enable/disable with **Zypper** (openSUSE): parsed and unit-tested, not run against a
  real Zypper.
- An authorized journal vacuum on Ubuntu or Fedora: run only in the Arch VM (the desktops check
  that an administrator rule denies it).
- The discrete GPU staying asleep (it was already awake in every Phase 4 run; see PERFORMANCE).
