# Manual acceptance checklist

Automated tests drive the real application logic and its egui frames headlessly, and disposable
virtual machines exercise real desktops and polkit agents (see [BETA_VERIFICATION](BETA_VERIFICATION.md)).
What no automation here can claim is **a person using the real window**. This checklist is for the
project owner (or a tester) to perform once per beta candidate. Nothing in the project's reports
claims these steps were performed until a person records them below.

## Rules

- Use a **disposable account** (`sudo useradd -m tuxmaid-accept`, log in to it) or a test VM. Never
  run destructive steps on your own data.
- Create the test data with the script below; act only on it.
- Never type a real password into anything but your desktop's own authentication dialog.
- Record pass/fail, the desktop (KDE/GNOME, Wayland/X11) and the package format for each step.

### Test data (run in the disposable account)

```sh
mkdir -p ~/Downloads ~/Projects/demo-rust/target/debug ~/Projects/demo-node/node_modules/x \
         ~/.cache/tuxmaid-accept ~/Documents
printf 'fn main(){}\n' > ~/Projects/demo-rust/Cargo.toml
head -c 50M /dev/urandom > ~/Projects/demo-rust/target/debug/big.bin
printf '{}\n' > ~/Projects/demo-node/package.json
head -c 1M /dev/urandom > ~/.cache/tuxmaid-accept/blob.bin
head -c 2M /dev/urandom > ~/Documents/a.bin && cp ~/Documents/a.bin ~/Documents/a-copy.bin
head -c 200M /dev/urandom > ~/Documents/large.bin && touch -d '400 days ago' ~/Documents/large.bin
cp ~/Documents/a.bin ~/Downloads/setup.AppImage && touch -d '60 days ago' ~/Downloads/setup.AppImage
```

## A. Installation and desktop integration

| # | Step | Expected | Result |
|---|---|---|---|
| A1 | Install the package for your distribution | Installs without errors; `/usr/lib/tuxmaid/tuxmaid-helper` is `root:root 755` | |
| A2 | Open TuxMaid from the application menu | Window opens; title "TuxMaid" | |
| A3 | Look at the taskbar / dock | The TuxMaid penguin logo, not a generic icon | |
| A4 | Run `tuxmaid` as root (`sudo tuxmaid`) | Refuses to start, says why | |

## B. Destructive workflows (discovery → selection → review → cancel → authorize → verify → history → recover)

For each row: scan, select the test item, open the review, **cancel**, confirm the file is still
there, open the review again, authorize, confirm the result on disk, find the record in
History & Recovery, restore it when the row says so.

| # | Module | Test item | Expected after authorize | Restore | Result |
|---|---|---|---|---|---|
| B1 | Smart Clean | `~/.cache/tuxmaid-accept` | moved to Trash | yes, bytes identical | |
| B2 | Project Purge | `~/Projects/demo-rust/target` | moved to Trash | yes | |
| B3 | Duplicate Finder | `~/Documents/a-copy.bin` | one copy kept, the other in Trash | yes | |
| B4 | Large & Old Files | `~/Documents/large.bin` | moved to Trash | yes | |
| B5 | Smart Downloads | `~/Downloads/setup.AppImage` | moved to Trash | yes | |
| B6 | Developer Storage | a tool cache you can lose | cleaned by the tool's own command or Trash | as stated | |
| B7 | Browser Privacy | a browser cache of a closed browser | cleaned; logins/history untouched | — | |
| B8 | History & Recovery | the items above | each listed once; restore refuses if a file now occupies the original path | — | |

Also check, once: pressing **Enter** in a review never confirms it; the confirm button arms only
after its delay; the review lists exactly what changes.

## C. Privileged workflows (with your desktop's authentication dialog)

| # | Module | Step | Expected | Result |
|---|---|---|---|---|
| C1 | Hosts | add `10.99.99.99 tuxmaid-accept.test`, review, **Cancel** in the password dialog | file unchanged, nothing in backups | |
| C2 | Hosts | same, wrong password, then cancel | file unchanged | |
| C3 | Hosts | same, correct password | line present; a backup listed; restore works the same way | |
| C4 | Services | stop then start a service you can spare (e.g. `cups` if unused) | state changes after the dialog; protected units (e.g. `systemd-journald`) offer no action | |
| C5 | Startup Apps | add, disable, enable, remove an entry | the autostart file changes; removal goes to Trash | |
| C6 | Packages | remove a small leaf package you can reinstall | review shows exactly that package; the manager removes only it | |
| C7 | Packages | review cache cleaning | review lists files; after authorizing they are gone | |
| C8 | Snapshots (Btrfs + Snapper only) | read, create "accept test", delete it | created and deleted through Snapper; #0/default/important offer no Delete | |
| C9 | Any privileged step | close the dialog without answering | nothing changes; TuxMaid reports the refusal | |

## D. Desktop, keyboard and accessibility

| # | Step | Expected | Result |
|---|---|---|---|
| D1 | Resize to the minimum (960×640) and to full screen | nothing important clipped; tables scroll | |
| D2 | Fractional scaling 125 % / 150 % | crisp text, no overlapping controls | |
| D3 | Light and dark themes, English and Turkish | all screens readable; warnings carry an icon or a word, not colour only | |
| D4 | Keyboard only: Tab through Smart Clean, open and cancel a review with Esc | focus visible; every action reachable | |
| D5 | Screen reader (Orca on GNOME) | buttons and headings are announced by name | |

## Sign-off

| Candidate commit | Desktop / session | Package | Tester | Date | Verdict |
|---|---|---|---|---|---|
| | | | | | |
