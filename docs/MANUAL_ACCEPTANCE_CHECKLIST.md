# Manual acceptance checklist

Automated tests drive the real application logic and its egui frames headlessly, and disposable
virtual machines exercise real desktops and polkit agents (see [BETA_VERIFICATION](BETA_VERIFICATION.md)).
What no automation here can claim is **a person using the real window**. This checklist is for the
project owner (or a tester) to perform once per beta candidate. Nothing in the project's reports
claims these steps were performed until a person records them below.

The step-by-step Turkish guide is [KABUL_REHBERI](KABUL_REHBERI.md).

## Rules

- Check the candidate first: `(cd build/release/0.2.0-beta.1 && sha256sum -c SHA256SUMS && cat BUILD-INFO)`.
- Work only in the **acceptance VM**
  (`PACKAGES=build/release/0.2.0-beta.1 scripts/acceptance-vm.sh start ubuntu-24.04` or
  `… start archlinux-kde`). Always give `PACKAGES`: `build/packages/` may not hold this candidate.
  It is a disposable copy of a test image with its own throwaway user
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
| C1 | Hosts | add `10.99.99.99 tuxmaid-accept.test`, review, **Cancel** in the password dialog | file unchanged, nothing in backups; the added line is **still in the editor** with "The change was not made. Your edits are kept…" | |
| C2 | Hosts | without retyping: **Review changes** again, wrong password, then cancel | file unchanged; the draft is still there | |
| C3 | Hosts | **Review changes** once more from the kept draft, password `tuxmaidvm` | line present; a backup listed; the note is gone; restoring the backup works the same way | |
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
| D4 | Keyboard only: Tab and Shift+Tab through Smart Clean, open a review, Tab in it | every control Tab reaches shows a focus ring and scrolls into view (a banner's **Dismiss** and "Clear all" too); the review opens with the focus on **Cancel**; Tab reaches **Authorize & Execute**, which shows a ring and keeps the focus | |
| D4a | In a review of test data, focus **Authorize & Execute** and press: Enter; then Esc (reopen); then Space held *before* Tab reaches the button, released only after; then one short Space | Enter does nothing (no authorization, no cancel); Esc cancels; the held Space and its repeats do nothing; a fresh Space press authorizes and the operation runs exactly as after a click | |
| D4b | Open a review and press and hold Space at once, while the button is still grey, for 3 s | nothing is authorized | |
| D5 | Long lists: Processes and Packages, scroll to the end | scrolling stays smooth; nothing overlaps | |
| D6 | Screen reader: Orca on GNOME (Super+Alt+S), Tab through a screen | buttons and headings are announced by name | |

## E. Beta.2 corrections

| # | Step | Expected | Result |
|---|---|---|---|
| E1 | Smart Clean: untick one safe item, review and authorize the rest; wait for the rescan | the hero reads "Last cleanup: Operation completed · … reclaimed" (never "Nothing deleted"); nothing is selected by itself; the unticked item is still there and unticked | |
| E2 | Smart Clean: open a review and Cancel; Scan again | "Last cleanup: Review cancelled. Nothing was deleted."; your selection is unchanged after the scan | |
| E3 | Cause a warning on one page (e.g. B1b's partial result), then run an operation on another page | the warning is still on its page until you dismiss it; each banner's colour and icon tell success, partial, failure, refusal and cancellation apart | |
| E4 | Run an operation on any page, then open History & Recovery without pressing Refresh | the operation is listed and counted; the counts match what you did | |
| E5 | Turkish: History & Recovery with a partially completed operation; restore an item | names read in Turkish ("Çöp Kutusundan Geri Yükle", "Geri yüklendi: …"); file names stay as they are; the "Kısmen tamamlandı" badge stays inside its column | |
| E6 | A review and Smart Clean's results with a long list (scroll bar visible) | the scroll bar has its own lane; sizes and badges are never covered | |
| E7 | Light theme: open any review | **Cancel** has a clearly visible outline | |
| E8 | KDE, 1280×800: TuxMaid opens maximised at 100 %, 125 % and 150 %; un-maximise it each time | at 125 % and 150 % the window stays on the screen; at 100 % it returns to 1180×790 and reaches under the panel (known limitation, KNOWN_LIMITATIONS) | |
| E9 | Trash moves (B3–B5): read the result banner | it says what was moved to the Trash, never "0 B reclaimed"; permanent deletions still say what they reclaimed | |
| E10 | Services and startup reviews | Recovery reads "Can be undone on this page", not "Permanent Action" | |

## F. 0.2.0-beta.1: scanning engine

Sections B1–B7 above already run on the engine (the VM has four CPUs, so the adaptive default
scans with two workers). First, in a VM terminal: `tuxmaid-accept-bulk` (creates `~/bulk-tree`,
100 000 small files, and `~/Documents/many-duplicates`, 1 500 duplicate pairs; nothing else).

| # | Step | Expected | Result |
|---|---|---|---|
| F1 | Storage Treemap → **Scan Home**; while it runs, scroll, hover, switch to another module and back | rows appear while the scan runs and fill in; the window stays responsive; note the final sizes of `bulk-tree` and `Documents` (allocated size; it depends on the filesystem) for F7 | |
| F2 | Treemap: open `bulk-tree`, then a `group-…` folder, then back with the breadcrumbs | 20 groups, then 100 folders; going back paints at once | |
| F3 | Treemap: **Scan Home** and, within a second, click into a folder | the scan stops; the folder is shown at once; nothing is left "measuring" | |
| F4 | Duplicate Finder → **Scan** (default 1 MB minimum) | about 1 500 more groups than before (`pair-…-a/b.bin`); scrolling to the end stays smooth | |
| F5 | Duplicate Finder → **Select Duplicates (Auto)** → **Move to Trash** → review → **Cancel** | every group keeps one copy unselected; the review lists exactly the selected files; Cancel changes nothing | |
| F6 | Select only `pair-0001-b.bin`, move it to the Trash, then restore it in History & Recovery | the file returns with identical bytes; `pair-0001-a.bin` never changed | |
| F7 | Quit TuxMaid; in a terminal `TUXMAID_SCAN_ENGINE=sequential tuxmaid`; Treemap → **Scan Home**; Duplicate Finder → **Scan** | the same sizes as F1 (`bulk-tree`, `Documents`) and the same number of groups as F4; only slower | |
| F8 | Terminal: `tuxmaid-accept-verify` | no line says `MUST NOT CHANGE` | |

## G. Upgrade from 0.1.0-beta.2 (a separate, freshly disposed VM)

| # | Step | Expected | Result |
|---|---|---|---|
| G1 | On the host: `gh release download v0.1.0-beta.2 -D build/beta2-packages` and check its `SHA256SUMS`; `scripts/acceptance-vm.sh dispose ubuntu-24.04`; `PACKAGES=build/beta2-packages scripts/acceptance-vm.sh start ubuntu-24.04` | `tuxmaid-accept-verify` names `tuxmaid_0.1.0-beta.2_amd64.deb` with the SHA-256 of the release's `SHA256SUMS` (the release has no BUILD-INFO, so the commit reads unknown) | |
| G2 | In 0.1.0-beta.2: Settings → Turkish and the light theme; do B3 (one duplicate copy to the Trash) | as in B3 | |
| G3 | Shut the VM down (do not dispose of it); on the host `PACKAGES=build/release/0.2.0-beta.1 scripts/acceptance-vm.sh start ubuntu-24.04` | `tuxmaid-accept-verify` now prints `commit=b69c1e6ec44063ee389f03da57b7557f118ad72b version=0.2.0-beta.1`, `tuxmaid_0.2.0-beta.1_amd64.deb` and its line of `build/release/0.2.0-beta.1/SHA256SUMS` | |
| G4 | Open TuxMaid | Turkish and the light theme are kept; History & Recovery lists the B3 operation from 0.1.0-beta.2 | |
| G5 | Restore the B3 copy from History & Recovery | restored with identical bytes | |
| G6 | A1 and C1–C3 again (helper and its password dialog) | `root:root 755`; the hosts change works after the upgrade | |

## Sign-off

Record the **installed** build, not the documents' commit: the `build:` line that
`tuxmaid-accept-verify` prints in the VM gives the commit the package was built from and the
package file's SHA-256. Both must equal `build/release/0.2.0-beta.1/BUILD-INFO`
(`commit=b69c1e6ec44063ee389f03da57b7557f118ad72b`) and the package's line in
`build/release/0.2.0-beta.1/SHA256SUMS`.

| Build commit (`build:` line) | Package SHA-256 (`build:` line) | Desktop / session | Package | Tester | Date | Verdict |
|---|---|---|---|---|---|---|
| | | | | | | |
