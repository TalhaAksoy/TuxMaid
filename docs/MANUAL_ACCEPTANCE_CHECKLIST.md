# Manual acceptance checklist

Automated tests drive the real application logic and its egui frames headlessly, and disposable
virtual machines exercise real desktops and polkit agents (see [BETA_VERIFICATION](BETA_VERIFICATION.md)).
What no automation here can claim is **a person using the real window**. This checklist is for the
project owner (or a tester) to perform once per beta candidate. Nothing in the project's reports
claims these steps were performed until a person records them below.

The step-by-step Turkish guide is [KABUL_REHBERI](KABUL_REHBERI.md).

## Rules

- Work only in the **acceptance VM** (`scripts/acceptance-vm.sh start ubuntu-24.04` or
  `… start archlinux-kde`). It is a disposable copy of a test image with its own throwaway user
  `tester` (password `tuxmaidvm`). Never run these steps on your own machine or data.
- Act only on the test data the VM created on its first login (listed below). Run
  `tuxmaid-accept-verify` in a terminal of the VM to see, read-only, what changed.
- Never type a real password into the VM. The only password is the VM's throwaway one, typed into
  the desktop's own authentication dialog.
- Record pass/fail, the desktop (GNOME/KDE, Wayland/X11) and the package for each step. A step you
  could not do is left empty, not marked as passed.

### Test data in the VM (created by `scripts/vm/vm-accept.sh`)

| Module | Item | What TuxMaid does with it |
|---|---|---|
| Smart Clean | `~/.cache/tuxmaid-accept-cache` (3 folders, 1.5 MiB) | **permanent** deletion |
| Smart Clean | Thumbnail cache `~/.cache/thumbnails` | its contents deleted permanently |
| Project Purge | `~/Projects/demo-rust/target`, `~/Projects/demo-node/node_modules` | moved to the Trash |
| Duplicate Finder | `~/Documents/accept/duplicate.bin` and `duplicate-copy.bin` | one copy moved to the Trash |
| Large & Old Files | `~/Documents/accept/large-old.bin` (520 MiB, 400 days old; the default minimum is 500 MiB) | moved to the Trash |
| Smart Downloads | `~/Downloads/accept-installer.deb` (60 days old) | moved to the Trash |
| Developer Storage | pip cache `~/.cache/pip` | its contents deleted permanently |
| Browser Privacy | Chromium profile `Default`: `Cache` (cleaned), `History` (must stay) | cache deleted permanently |
| — | `~/Documents/accept/keep-me.txt`, `~/Pictures/keep-photo.bin` | **must never change** |
| Services | `tuxmaid-fixture.service` (exists only in the VM) | stop/start/disable/enable |
| Packages (Ubuntu) | `tuxmaid-vm-dependent` (leaf), `tuxmaid-vm-leaf` (needed by it) | leaf removable; the needed one refused |
| Packages (Arch/KDE) | `tree` (leaf) | removable |
| Packages | APT or pacman cache | cleaned by the manager's own command |

A discovery test (`crates/tuxmaid-gui/tests/acceptance_fixture_tests.rs`) runs this same script in
a disposable home and checks that each module offers its item with the default settings.

Snapshots need Btrfs with Snapper; the acceptance VMs use ext4, so C8 is not applicable there.

## A. Installation and desktop integration

| # | Step | Expected | Result |
|---|---|---|---|
| A1 | In a VM terminal: `stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper` | `root:root 755` | |
| A2 | Open TuxMaid from the application menu | Window opens; title "TuxMaid" | |
| A3 | Look at the taskbar / dock | The TuxMaid penguin logo, not a generic icon | |
| A4 | In a terminal: `pkexec /usr/bin/tuxmaid` (password `tuxmaidvm` in the dialog) | Refuses to run as root and says why | |

## B. Destructive workflows (discovery → selection → review → cancel → authorize → verify → history → recover)

For each row: scan, select the test item, open the review, **cancel**, check with
`tuxmaid-accept-verify` that nothing changed, open the review again, authorize, check the result,
find the record in History & Recovery, and restore it when the row says so.

| # | Module | Test item | Expected after authorize | Restore | Result |
|---|---|---|---|---|---|
| B1 | Smart Clean | `tuxmaid-accept-cache` — Smart Clean pre-selects every safe item: **clear the others** so only this one is selected | gone (permanent; the review says so); nothing else changed | no — permanent | |
| B1b | Smart Clean | rescan; open the review of the thumbnail cache, then in a terminal `touch ~/.cache/thumbnails/normal/late.png`, then authorize | "partially completed"; `late.png` kept, the four reviewed thumbnails gone | no | |
| B2 | Project Purge | `demo-rust/target` | moved to Trash; `Cargo.toml` and `src` untouched | yes, bytes identical | |
| B3 | Duplicate Finder | `duplicate-copy.bin` | one copy kept, the other in Trash | yes | |
| B4 | Large & Old Files | `large-old.bin` | moved to Trash | yes | |
| B5 | Smart Downloads | `accept-installer.deb` | moved to Trash | yes | |
| B6 | Developer Storage | pip cache | contents gone (permanent) | no | |
| B7 | Browser Privacy | Chromium `Default` cache | cache gone; `History` and `Preferences` unchanged | — | |
| B8 | History & Recovery | the items above | each listed once; restore refuses if a file now occupies the original path | — | |
| B9 | Terminal | `tuxmaid-accept-verify` | no line says `MUST NOT CHANGE` | — | |

Also check, once: pressing **Enter** in a review never confirms it; the confirm button arms only
after its delay; the review lists exactly what changes.

## C. Privileged workflows (with the desktop's own authentication dialog)

| # | Module | Step | Expected | Result |
|---|---|---|---|---|
| C1 | Hosts | add `10.99.99.99 tuxmaid-accept.test`, review, **Cancel** in the password dialog | file unchanged, nothing in backups | |
| C2 | Hosts | same, wrong password, then cancel | file unchanged | |
| C3 | Hosts | same, password `tuxmaidvm` | line present; a backup listed; restoring it works the same way | |
| C4 | Services | stop, then start `tuxmaid-fixture.service` | state changes after the dialog; protected units (e.g. `systemd-journald`) offer no action | |
| C5 | Startup Apps | add, disable, enable, remove an entry | the autostart file changes; removal goes to Trash | |
| C6 | Packages | remove the leaf package (`tuxmaid-vm-dependent` or `tree`) | review shows exactly that package; only it is removed | |
| C6b | Packages (Ubuntu) | try to remove `tuxmaid-vm-leaf` | refused: another package needs it; nothing removed | |
| C7 | Packages | review cache cleaning, then authorize | review lists the files; afterwards the manager has cleaned the cache | |
| C8 | Snapshots (Btrfs + Snapper only) | read, create "accept test", delete it | not applicable in the acceptance VMs | |
| C9 | Any privileged step | close the dialog without answering | nothing changes; TuxMaid reports the refusal | |

## D. Desktop, keyboard and accessibility

| # | Step | Expected | Result |
|---|---|---|---|
| D1 | Un-maximise, resize to the minimum (640×290) and maximise again | nothing clipped and no sideways scrolling; the page scrolls down (a thin bar at the right edge); the sidebar shows icons only below 960 px | |
| D2 | Fractional scaling 125 % and 150 % (175 % where the desktop offers it; KDE does) in the VM's display settings (its screen is 1280×800), then start TuxMaid each time, also with other windows open | on a screen without room for the designed 1180×790 window (the VM's at any of these scales) it opens maximised, inside the work area; crisp text, no overlapping controls | |
| D2a | At 150 %: Smart Clean → **Review selected** | the review dialog fits the screen; its list scrolls; the Enter warning, **Cancel** and **Authorize & Execute** stay visible | |
| D2b | At 150 %: the top bar's sidebar button (left of "TuxMaid") | the module names hide and show; each icon names its module when hovered; Ctrl+1 … Ctrl+9 still switch modules | |
| D2c | A large cache: in a VM terminal `mkdir -p ~/.cache/tuxmaid-accept-cache/many && cd ~/.cache/tuxmaid-accept-cache/many && seq 1 500000 \| xargs -n 5000 sh -c 'for f; do echo x > "$f"; done' _` (non-empty files: an empty folder weighs 0 bytes and is not offered), then Smart Clean → **Scan again**; then `sudo sh -c 'echo 3 > /proc/sys/vm/drop_caches'` (VM password) so the review has to read the disk, and **Review selected** | a "Preparing the review…" dialog appears with **Cancel** (it shows only when preparing takes longer than 150 ms); the window stays responsive; Cancel closes it and opens no review; a second **Review selected** opens the review | |
| D3 | Light and dark themes, English and Turkish (Settings) | all screens readable; long Turkish labels fit or wrap; warnings carry an icon or a word, not colour only | |
| D4 | Keyboard only: Tab through Smart Clean, open a review, Tab in it, close it with Esc | every control Tab reaches shows a focus ring and scrolls into view; in the review, Cancel is reachable with a ring and **Authorize & Execute cannot be activated** with Enter or Space (by design: only a click authorizes; the Tab step on it shows no ring); Esc cancels | |
| D5 | Long lists: Processes and Packages, scroll to the end | scrolling stays smooth; nothing overlaps | |
| D6 | Screen reader: Orca on GNOME (Super+Alt+S), Tab through a screen | buttons and headings are announced by name | |

## Sign-off

| Candidate commit | Desktop / session | Package | Tester | Date | Verdict |
|---|---|---|---|---|---|
| | | | | | |
