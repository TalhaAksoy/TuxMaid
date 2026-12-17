# Final acceptance — TuxMaid 0.2.0-beta.1

**Decision: accepted for publication as a beta prerelease** on the basis of the owner's own
inspection plus agent-driven objective verification, which the owner authorized as part of the
final beta acceptance decision (2026-12-17). This is **not** a complete human acceptance of every
checklist item: [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) is not signed, and
nothing below claims that the owner performed a step they did not report.

| | |
|---|---|
| Package source commit | `b69c1e6ec44063ee389f03da57b7557f118ad72b` (`BUILD-INFO`) |
| `main` at decision | `2da60fa` (merge of PR #1 at `5b7f443`) |
| Product source and packaging since `b69c1e6` | unchanged (`git diff b69c1e6 main` touches only `docs/`, `ROADMAP.md` and the test script `scripts/package-upgrade.sh`) |
| Release artifacts | `build/release/0.2.0-beta.1/`, all six lines of `SHA256SUMS` OK |
| `main` CI | green on `2da60fa`, `5b7f443` and the earlier branch heads |
| Private vulnerability reporting | enabled (`GET /repos/…/private-vulnerability-reporting` → `{"enabled":true}`) |

## 1. Human observations (reported by the owner)

> The project owner personally inspected installation, application startup, visual interface and
> general operation, and reported that they appeared satisfactory. Detailed destructive-operation
> and data-integrity verification was performed by the agent.

The owner reported no other test steps; none is attributed to them.

## 2. Automated verification (reused; the source has not changed)

From [CANDIDATE_0.2.0-beta.1](CANDIDATE_0.2.0-beta.1.md), all on `b69c1e6`: format, clippy and
the test suite in the default, forced-sequential and forced-parallel configurations (639 passed,
0 failed); `cargo deny`; isolated-runner tests; seven distribution containers; eight package
lifecycles; four upgrades from the published beta.2 packages; filesystem VM suites; privileged
desktop checks on GNOME and KDE; and CI on every later commit, including `main`.

## 3. Agent-driven desktop acceptance

The agent drove the real application window in disposable VMs (QEMU, overlays of the golden
images, synthetic test data only; nothing ran against the host's home, packages or services).

### 3a. Earlier pass (2026-12-10), reused

[AGENT_ACCEPTANCE_0.2.0-beta.1](AGENT_ACCEPTANCE_0.2.0-beta.1.md): sections A–F on GNOME (Ubuntu
24.04) and KDE (Arch), and G1–G6 as an actual same-disk upgrade from the published 0.1.0-beta.2
on GNOME. Reused because the package, its source and the upgrade scripts are unchanged.

### 3b. Final pass (2026-12-17), new

Evidence: [final-acceptance/](scan-engine/results/rc-0.2.0-beta.1/final-acceptance/) (step log,
serial logs, helper scripts, screenshots).

**Destructive operations with independent integrity checks (KDE, fresh VM).** Before and after
every step the agent took an inventory of every file in the fixture areas (Documents, Pictures,
Projects, Downloads, Chromium profile and cache, pip cache, thumbnails, the Smart Clean fixture,
the autostart folder and the Trash) with SHA-256, size, mode and modification time, and diffed it;
system state was read with the system's own tools (`sha256sum /etc/hosts`, the backup folder,
`systemctl`, `pacman -Q`, the pacman cache listing). Application banners were not used as evidence.

| Step | Cancel | Authorized result, as measured |
|---|---|---|
| B1 Smart Clean | inventory identical | exactly the 3 reviewed files deleted permanently (not in Trash) |
| B1b file added while the review was open | — | the 4 reviewed thumbnails deleted; the added `late.png` kept, same SHA-256 |
| B2 Project Purge | identical | `target/debug/demo` in the Trash, SHA-256/size/mode/mtime identical, `.trashinfo` written; sources unchanged |
| B3 Duplicate Finder | identical | the selected copy in the Trash, identical; the kept copy unchanged |
| B4 Large & Old Files | identical | the 520 MB file in the Trash, identical |
| B5 Smart Downloads | identical | the installer in the Trash, identical |
| B6 Developer Storage | identical | exactly the 3 reviewed pip files deleted |
| B7 Browser Privacy | identical | exactly the 2 cache files deleted; `History`, `Preferences` unchanged |
| B8 restore onto an existing file | — | refused ("Original path already exists"); the blocking file and the Trash unchanged |
| B8 restore | — | all four items back at their original paths, SHA-256/size/mode/mtime identical, Trash and `.trashinfo` empty |
| B9 whole run | — | baseline vs end: only the 12 reviewed permanent deletions differ (plus the kept `late.png`); `tuxmaid-accept-verify` rc=0, nothing "MUST NOT CHANGE" |
| Duplicate survivor | — | with every copy of a group ticked, "At least one copy in every group is preserved." and Move to Trash disabled; click and keyboard did nothing; both files unchanged |
| C1 hosts, dialog cancelled | — | `/etc/hosts` SHA-256 unchanged, no backup |
| C2 wrong password, then cancel | — | unchanged, no backup |
| C3 password | — | exactly the added line; the backup's SHA-256 equals the original `/etc/hosts` |
| C4 service | review cancelled: active | stop → `systemctl` inactive; start → active |
| C5 startup entry | — | desktop file written; disable `Hidden=true`; enable `Hidden=false`; remove → in the Trash |
| C6 package removal | still installed | `pacman -Q tree` → not found |
| C9 dialog closed | — | pacman cache unchanged (857 files, same listing) |
| C7 cache cleaning | — | exactly the 2 reviewed files gone (857 → 855) |

Permanent deletion and Trash moves were distinguished both in the reviews ("Permanent Action" /
"Permanent delete" versus "Reversible via Trash" / "Move to Trash") and on disk (deleted files
absent from the Trash; Trash moves present there with identical content).

**Remaining gaps closed on KDE:** D2c (500 000-file cache: "Preparing the review…" with Cancel;
Cancel closed it without opening a review and nothing was deleted; the next attempt opened the
review), D4 (full Tab walk with focus rings, including a banner's Dismiss), E1 (unticked item kept
on disk and unticked after the rescan; "1.9 GB reclaimed"), E2 (selection kept after a cancelled
review and a rescan), E5 (restore in Turkish, file back in place), E6 (review list scroll bar in
its own lane), E8 at 175 % (un-maximised window stays on screen).

**Accessibility (GNOME).** The AT-SPI tree, read with `python3-gi` in the VM, exposes TuxMaid's
controls by name and role (for example "Hide module names" push button, every module as a toggle
button, "Light", "Open System Monitor", "Scan with Smart Clean"). **Orca** was run for real
(`orca --debug-file`), and its speech log records what it said while the agent pressed Tab:
"Hide module names push button.", "Dashboard toggle button pressed.", "System Monitor toggle
button not pressed.", …; on a review: "dialog Safety Review … ", "Cancel push button.", then
"Authorize & Execute push button.". **Limitation:** the VM has no audio device, so the speech was
not heard; the evidence is Orca's own speech log. This is an agent observation, not a person
listening with a screen reader.

## 4. Scanning engine (F1–F8) and upgrade (G1–G6)

Reused from 3a without change: F1–F8 passed on GNOME and KDE (same sizes and group counts in
adaptive and sequential runs, responsive navigation, cancellation, 1 501-group lists, safe
automatic selection, byte-identical Trash restoration); G1–G6 passed as an actual same-disk
upgrade (language, theme, settings and operation history byte-identical; Trash item restored
byte-identically; helper and polkit working). The implementation, packages and upgrade scripts are
unchanged, so no new run was required.

## 5. Not tested / limitations

- No person listened to Orca; the screen-reader result is from Orca's speech log (see above).
- Snapshots (C8) need Btrfs with Snapper; not applicable in the acceptance VMs.
- Physical SATA SSDs and rotating disks, non-Intel GPUs and ARM remain untested
  ([CANDIDATE_0.2.0-beta.1](CANDIDATE_0.2.0-beta.1.md), "Not verified").
- The eight non-blocking usability observations (all in code unchanged since 0.1.0-beta.2) are in
  the [ROADMAP](../ROADMAP.md) backlog; [KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md) applies.

No unexpected deletion, unauthorized modification, failed recovery or data loss was found.
