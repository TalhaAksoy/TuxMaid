# Agent acceptance pass — candidate 937c0ac (2026-12-08)

**This is not human acceptance.** At the owner's request, two Claude agents walked through
[MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) in the acceptance VMs, driving the
real window through screenshots, keyboard and pointer events. The human checklist and its sign-off
stay empty; BETA READY still needs a person.

- Ubuntu 24.04 GNOME Wayland, `tuxmaid_0.1.0-beta.1_amd64.deb` (sha256 `dbf6f76b…`)
- Arch Linux + KDE Plasma 6 Wayland, `tuxmaid-0.1.0beta1-1-x86_64.pkg.tar.zst` (sha256 `73a8b69f…`)
- Both VMs at 1280×800, both reported `build: commit=937c0ac…`.

Selected screenshots are in [screenshots/agent-pass](screenshots/agent-pass/); the full sets (about
270 and 160 images) were kept only on the build machine.

## Results

| # | Ubuntu GNOME | KDE Plasma |
|---|---|---|
| A1–A4 installation, menu, icon, refuses root | pass | pass |
| B1–B7 destructive workflows (cancel, authorize, verify) | pass | pass |
| B1b partial result (`late.png` kept) | pass | pass |
| B8 History & Recovery, restore, occupied path refused | pass (defects below) | pass (defects below) |
| B9 nothing that must not change changed | pass | pass |
| Enter never confirms / confirm delay / exact list | pass / pass / pass | pass / pass / pass |
| C1–C3 hosts: cancel, wrong password, authorize, restore backup | pass | pass |
| C4 services, protected unit offers nothing | pass | pass |
| C5 startup apps | pass | pass |
| C6 remove leaf package / C6b refuse needed package | pass / pass | pass / n/a |
| C7 package cache | pass | pass |
| C8 snapshots | n/a (ext4) | n/a (ext4) |
| C9 dialog dismissed | pass | pass |
| D1 minimum size and maximise | **fail**: primary buttons cut off at the right until scrolled sideways | pass with the same remark |
| D2 scaling | **fail at 125 %**: the window opened wider than the screen, close button off-screen; 150 % fine | pass (125/150/175 %) |
| D2a review at 150 % | pass | pass |
| D2b sidebar toggle, Ctrl+1…9 | pass | pass |
| D2c "Preparing the review…" | not observed | not observed |
| D3 themes and languages | **fail (minor)**: Turkish labels cut off; Turkish Enter warning names a button that does not exist | same |
| D4 keyboard only | **fail**: no visible focus on the review's Cancel / Authorize | **fail**: same; focus lost in the results list |
| D5 long lists | reach the end, no overlap; smoothness not judged | same |
| D6 Orca | not done (speech not observable) | n/a |

No data-safety failure: in both VMs only the reviewed items changed, restores returned identical
files, and `tuxmaid-accept-verify` never printed `MUST NOT CHANGE`.

## Defects found (TuxMaid)

Ordered by how much a tester would notice them.

1. **Window larger than the screen** at GNOME 125 % on 1280×800, started right after changing the
   scale (Ubuntu D2; `ubuntu-D2-125.png`). The layout VMs had passed this configuration, so the
   difference (changing the scale live, then starting) is not yet understood.
2. **Restored Trash items read "Emptied"** ("Çöp Boşaltıldı") in History (both;
   `ubuntu-B8-restored-all.png`, `kde-B8-restore1-after.png`).
3. **History counts every operation twice** (e.g. 16 operations / 9.0 MB for 8 / about 4.5 MB),
   Trash moves show size 0 B (both; `ubuntu-B8-history.png`).
4. **Raw D-Bus reply in the Services banner**: `{"type":"o","data":["/org/freedesktop/systemd1/job/…"]}`
   (both; `*-C4-stopped.png`). Ubuntu's package refusal shows raw dpkg stderr including an unrelated
   `needrestart` line.
5. **No visible keyboard focus** on the review's Cancel and Authorize & Execute; the sidebar and
   Smart Clean's list do not scroll to the focused item (both; `ubuntu-D4-review-t1.png`).
6. **Primary actions cut off at the minimum window** until scrolled sideways (both;
   `ubuntu-D1-min.png`, `kde-D1-min-crop.png`).
7. **Turkish**: the Enter warning says "Onayla ve Çalıştır" but the button is "Yetkilendir ve
   Çalıştır"; "Clear all" is "Temizle"; sidebar labels such as "Başlangıç Uygulamal…" are cut;
   "Çöp Sepeti" and "Çöp Kutusu" both used (both; `ubuntu-D3-TL-review.png`,
   `kde-D3-tr-light-review.png`).
8. **Cleanup wording on non-cleanup reviews** (hosts, services, startup apps, restore): "Review the
   proposed cleanup", "Estimated Reclaim 0 B", "0 B reclaimed" in every banner, "Permanent Action"
   for a hosts edit that keeps a backup.
9. Smaller: Smart Clean re-selects everything and keeps saying "Nothing deleted" after a deletion;
   banners and scroll positions carry over between pages and reviews; the hosts draft is lost after
   a cancelled authorization; "1 units", "1 categories"; scroll bars over the size column; the
   "Partially completed" badge overflows; light-theme Cancel has almost no button outline; on
   GNOME the title bar shows no title text.

## Checklist problems (not TuxMaid)

- **D2c cannot be done after B1**: B1 deletes the cache, and a folder of 500 000 empty files weighs
  0 bytes, so Smart Clean does not offer it. Both agents added a 1 MiB file; the review then opened
  within about half a second with no "Preparing" dialog visible, which the 150 ms threshold allows,
  so D2c stayed inconclusive. The step needs non-empty files and a slower trigger.
- The Ubuntu fixture packages' names are inverted against their roles (`tuxmaid-vm-dependent` is the
  removable leaf, `tuxmaid-vm-leaf` the one needed).
- The KDE image has no Display Configuration page (kscreen's settings module is missing); scaling
  was set with `kscreen-doctor`.

## State

Nothing was changed in the repository's code. Both VMs were left at 100 %, English, dark, with the
test data consumed; they must be disposed of (`scripts/acceptance-vm.sh dispose …`) before a person
runs the checklist.
