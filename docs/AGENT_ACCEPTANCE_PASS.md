# Agent acceptance passes — 937c0ac, c54300c and d24853b (2026-12-08/09)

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

## Fixed in 0.1.0-beta.2 (candidate d24853b)

| Defect | Fix | Test that fails without it |
|---|---|---|
| 1. Window off the screen at GNOME 125 % | a screen without room for 1180×790 opens the window maximised; a size the desktop clamps also maximises. Re-checked in the acceptance VM at 125 % with other windows open: maximised to the 950×576-point work area | `a_screen_without_room_for_the_default_window_opens_it_maximised`, `a_window_the_desktop_shrinks_is_maximised` |
| 2. "Emptied" on a restored item | "Restored" / "No longer in Trash" | `a_restored_move_reads_restored_and_a_later_reuse_of_its_path_does_not`, the History round trip through the GUI |
| 3. History counted twice, Trash moves 0 B | one count per reviewed operation, cleanups included; the total adds up what permanent deletions freed; rows show the size handled | `history_counts_each_operation_once`, the GUI round trip (it counted 4 for 2), the Smart Clean GUI workflow and `reviewed_cleanup_executes_once_and_audits_a_disposable_cache` (they counted 0 for a cleanup) |
| 4. Raw D-Bus reply; dpkg hook noise | the unit's state only; dpkg's and pacman's own reason | `a_package_refusal_keeps_the_managers_reason_and_drops_hook_noise` (the service reply is checked in the desktop VMs) |
| 5. No focus on the review's buttons; focus off screen | Cancel has a focus ring; Tab scrolls the focused control into view. **Authorize & Execute is not changed**: it cannot be activated with the keyboard by design, and the Tab step on it shows no ring. Whether that is acceptable is the owner's decision | `tab_reaches_a_reviews_cancel_with_a_visible_ring_and_never_authorize` |
| 6. Buttons cut off at the minimum window | minimum width 640 | `the_minimum_window_lays_out_the_page_without_sideways_scrolling` |
| 7. Turkish | button-named Enter warning, "Seçimi Kaldır" everywhere, "Çöp Kutusu" everywhere, shorter module names | `every_module_name_fits_the_sidebar_in_both_languages`, `the_trash_and_deselection_read_the_same_everywhere_in_turkish` (a text with two translations stops the tests); the minimum-window review test checks the warning names the button |
| 8. Cleanup wording on other changes | wording, the reclaim figure and the summary line's size follow the kind of change | `the_result_banner_reports_reclaimed_space_only_for_cleanups`, `a_review_that_handles_no_data_shows_no_size` (covers the new summary-line function; there is no older code to run it against) |
| 9. Scroll and banners carried over; "1 units" | per-page scroll; every new review starts at its top; each banner stays on its page; singular nouns | `a_new_review_of_the_same_plan_opens_at_its_top`, `an_error_banner_stays_on_the_page_where_it_arrived`; checked in both VMs on d24853b (below) |

The checklist's D2c step now creates non-empty files and empties the page cache first; the guide
tells how to scale KDE's VM without a settings page. Still open: the Ubuntu fixture packages'
inverted names (`scripts/vm/accept-fixtures.sh`), harmless but confusing.

## Second pass, on c54300c (2026-12-09)

The same agents, in fresh VMs, re-checked the rows that had failed. Fixed and confirmed: the
window at 125 % and 150 % (maximised), "Restored", one count per Trash move or restore, the
service banner, the dpkg and pacman refusals, the focus ring on Cancel, the minimum window, the
sidebar labels, "1 unit". Still wrong, and fixed in 79a3f11:

- History left Smart Clean, Developer Storage and Browser Privacy operations out of its count and
  read "0 B reclaimed" after real deletions (a regression of the first fix);
- "çöp sepetine taşındı" in the Turkish Trash-move banner; "Seçimi Temizle" in Duplicate Finder;
- "· 0 B ·" in the summary line of hosts, service and startup reviews;
- a new Smart Clean review opened at the previous review's scroll position;
- error and partial-result banners followed the user to every page.

## Third pass, on d24853b (2026-12-09)

Fresh VMs with the d24853b packages; each agent logged every operation it authorized and compared
History with its log. All rows passed on both desktops; the table is in
[BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md) and the screenshots in
[screenshots/agent-pass-beta2](screenshots/agent-pass-beta2/). History read 16 operations /
4.5 MB reclaimed on Ubuntu and 15 / 4.5 MB on KDE, each matching its log. `MUST NOT CHANGE` never
appeared. The remarks that stay open (none touches data) are in
[KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md) under "Interface".

The two agents shared a helper script name for a moment, so one Enter keypress meant for the KDE
VM reached the Ubuntu VM; it landed on a terminal prompt before TuxMaid had been started and
changed nothing.

## After the third pass

The owner decided that pointer-only authorization (defect 5) is not acceptable and that the
remaining remarks are fixed before publication; those fixes and a fourth pass on the final
candidate are recorded in [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md).

## State

The agents changed nothing in the repository; the fixes between the passes were made separately
and are in the commits named above. After the third pass both VMs were disposed of, so
`scripts/acceptance-vm.sh start` creates fresh ones with the candidate's packages and new test
data.
