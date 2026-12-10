# KDE Plasma (Arch Linux, Wayland, 4 vCPU) — agent-driven, package tuxmaid-0.2.0beta1-1-x86_64.pkg.tar.zst sha256 24a63e63… commit b69c1e6
A1 PASS helper root:root 755 (serial); baseline verify rc=0, all fixtures recorded; hosts/service/tree/pacman cache as recorded
A2 PASS opened from the Plasma launcher search (TuxMaid · System Manager); window title 'TuxMaid' with penguin icon; opens maximised above the panel (a2)
A3 PASS task manager shows the TuxMaid penguin icon (a2)
A4 PASS pkexec /usr/bin/tuxmaid with the KDE polkit agent (password) -> 'TuxMaid must run as your normal user, never with sudo/root', EXIT=2 (a4dlg, a4)
B1 PASS Smart Clean: Clear all, expanded User caches (10 items), ticked only tuxmaid-accept-cache; review 1 item Permanent, focus on Cancel; Enter -> cancelled; verify unchanged; review again + click Authorize -> 'Operation completed · 1.5 MB reclaimed'; verify: only part1-3/data.bin removed (b1rev, b1done)
B1b PASS rescan, review of Thumbnails only; while open: touch late.png (Konsole); authorize -> amber 'Operation partially completed · 256.0 KB reclaimed · 1 kept (added or changed after the review) … (normal/late.png)'; verify: accept-1..4.png removed, late.png kept; the B1 green banner stays above it (b1bdone)
B2 PASS Project Purge: demo-rust target 20 MB + demo-node node_modules 64 KB; review 1 item Reversible via Trash; Esc -> unchanged; authorize -> '20.0 MB moved to Trash'; target in Trash (identical), sources untouched (b2rev, b2done)
B3 PASS Duplicate Finder: 1 group; copy ticked; review with personal-files consent; Esc -> unchanged; consent+authorize -> '2.0 MB moved to Trash'; duplicate-copy.bin in Trash (identical) (b3rev, b3done)
B4 PASS Large & Old: large-old.bin 520.0 MB 2025-11-05; review with consent; Esc -> unchanged; authorize -> moved to Trash (identical) (b4rev2, b4done)
B5 PASS Smart Downloads: accept-installer.deb 60 days 1.0 MB; review with consent; Esc -> unchanged; authorize -> moved to Trash (identical) (b5rev2, b5done)
B6 PASS Developer Storage: pip Cache 768 KB; review Permanent; Esc -> unchanged; final authorization by a short Space (see D4a) -> "Operation completed · 768.0 KB reclaimed"; only pip accept/1-3 removed (b6done)
D4a PASS-with-note: Tab moves focus Cancel -> Authorize (ring) ; Enter on Authorize does nothing (b6enter); Esc cancels; Space held from before the Tabs: run 1 the review closed while Space was held (auto-repeat landed on Cancel = a cancel, nothing changed); run 2 stepped with screenshots: Space held, Tab -> Cancel focused, Tab -> Authorize focused, release -> nothing authorized, review open (h2–h4); then one short Space authorized exactly like a click
D4b PASS-with-note: review opened and Space held 3 s at once while Authorize was grey: focus was on Cancel, the held Space cancelled the review; nothing authorized (d4b0, d4b1)
B7 PASS Browser Privacy: Chromium Default (Browser closed), Cache 2.0 MB; review Permanent "App closure required: chromium"; cancelled (D4b) -> unchanged; authorize -> "2.0 MB reclaimed"; only Cache_Data f_000001/2 removed; History/Preferences unchanged (b7done)
E4 PASS History & Recovery without Refresh: 8 operations, 4.5 MB reclaimed, Restore from Trash (4) (b8)
B8 PASS blocker file at duplicate-copy.bin -> "Refused: Original path already exists"; after rm: restore review (1 item, never replaces) -> "Restored: …"; all four restored (b8block, b8rev, b8r1, b8r3)
B9 PASS verify rc=0: Trash items restored byte-identical; only reviewed caches removed; keep-me/keep-photo/History/Preferences unchanged; no MUST NOT CHANGE
C1 PASS Hosts: added 10.99.99.99 tuxmaid-accept.test -> review "Add line", Backup kept -> KDE polkit agent "Authentication is required to apply the reviewed change to /etc/hosts" -> Esc -> banner "Not authorized: … (the password dialog was closed, …); nothing was changed", draft kept with "The change was not made. Your edits are kept…" (KDE's pkexec returns a different status than GNOME's, so the wording differs) (c1pk, c1after)
C2 PASS wrong password -> agent "Authentication failure, please try again." -> Esc -> nothing changed, draft kept; hosts hash = recorded (c2pk, c2after)
C3 PASS correct password -> "/etc/hosts updated, previous version saved as …hosts-1796930923.bak"; backup listed; note gone; Review restore -> "Remove line" -> password -> hosts back to recorded hash (c3, c3b, c3rr, c3r2)
C4 PASS Services: tuxmaid-fixture Stop -> review 'Can be undone on this page' -> KDE agent password -> 'now inactive / enabled'; Start -> password -> 'now active / enabled'; systemd-journald 'Protected (core systemd service)', all actions disabled (c4stop, c4start, c4prot)
C5 PASS Startup Apps: add 'Accept Test' /usr/bin/true (review 'Can be undone on this page') -> wrote ~/.config/autostart/tuxmaid-accept-test.desktop; listed 'Yours · Enabled'; Disable -> Disabled; Enable -> Enabled; Remove -> moved to ~/.local/share/Trash/files/tuxmaid-accept-test.desktop (c5rev, c5dis, c5en, c5rm2)
D5 PASS (Packages): 599 pacman packages, scroll-bar drag to the end (zimg … zxing-cpp) smooth, nothing overlaps (d5pkg)
C6 PASS Remove… tree -> review exactly that package ('No other installed package needs it'), Permanent, consent checkbox; password -> 'pacman removed tree'; 599 -> 598 (c6rev, c6done). C6b n/a on Arch (no fixture dependency pair).
C9 PASS Review cache cleaning -> Authorize -> KDE agent closed with Esc -> 'Not authorized … nothing was changed' (c9b)
C7 PASS Review cache cleaning lists exactly the 2 cached files of the removed tree package (installed packages' files stay); password -> 'Operation completed · 43.8 KB reclaimed · pacman removed 2 files from /var/cache/pacman/pkg' (c7rev, c7done)
C8 N/A (ext4, no Snapper)
D1 PASS-with-note: un-maximised, Meta+right-drag to the minimum (≈640×290 + title bar): icons-only sidebar, wrapped banners, page scrolls under the banners with a thin bar (d1min, d1s); same banner-height note as GNOME
E8 PASS (100 %): un-maximise -> back to 1180×790 and the bottom reaches under the panel (known limitation, KNOWN_LIMITATIONS) (d1u); 125 % and 150 %: TuxMaid (restarted at each scale via kscreen-doctor) opens maximised; un-maximised it stays on the screen (e8-125, e8-150)
D2 PASS (KDE 125 %, 150 %, 175 %): restarted at each scale: opens maximised inside the work area above the panel, crisp, nothing overlaps (s125, s150, s175)
D2a PASS (150 %): Smart Clean review (9 items) fits, list scrolls, Enter note, Cancel and Authorize visible (d2a)
D2b PASS (150 %): icon tooltip "Storage Treemap" on hover; Ctrl+3 switches module (d2b-hover, d2b-c3)
E7 PASS Light theme review: Cancel clearly outlined (e7)
D3 PASS Light + Türkçe: Ayarlar, İşlem Geçmişi readable ("Tamamlandı", "Başarısız" badges in their column), switched back to English/Dark (trhist, back*)
E5 PARTLY (KDE): History viewed in Turkish (no Turkish restore done on KDE); the C9 cancelled pacman cache operation is listed as "Başarısız"/Failed (same as GNOME)
D2c NOT REPEATED on KDE (done on GNOME; same code path)
D4 (KDE) covered by D4a/D4b focus checks; full Tab walk done on GNOME only
D6 NOT TESTED (screen reader speech cannot be observed by the agent)
E1/E2/E6/E9/E10: E9 and E10 seen on KDE (Trash moves report "moved to Trash"; Services/Startup reviews "Can be undone on this page"); E1/E2/E6 done on GNOME only
F0 tuxmaid-accept-bulk: created ~/bulk-tree (100000 files) and ~/Documents/many-duplicates (1500 pairs); VM-only drop_caches through pkexec (tester is not in sudoers on Arch)
F1 PASS Treemap → Scan Home (adaptive, 4 vCPU) after drop_caches: "Scanning storage… ~/.config", tiles and "Measuring…" rows fill in; scrolled the list, hovered (Documents 535.7 MB 52.2 %), switched to Large & Old and back during the scan; complete ~2–4 s: tester 18 items 1.0 GB; Documents 535.7 MB, bulk-tree 390.6 MB, .local 52.2 MB (g1–g7)
F2 PASS bulk-tree -> 20 groups (19.5 MB each, 390.6 MB); group-00 -> 100 folders (200 KB each); breadcrumb back paints at once (f2a, f2b, f2back)
F3 PASS after drop_caches: Scan Home, then within ~0.3 s double-click on a row -> Public/ opened at once (0 items), scan stopped; back to tester: complete (18 items · 1.0 GB), no "Measuring…" rows (f3b, f3d)
F4 PASS Find Duplicates: 1 501 groups, 1.5 GB waste; scrolled to #1500/#1501 smoothly (f4, f4end)
F5 PASS Select Duplicates (Auto) -> 1 501 items, one 'Kept copy' per group; review '1501 items · 1.5 GB · Reversible via Trash'; Cancel -> 3 000 files intact (f5rev)
F6 PASS (pair-0886-b.bin, the visible last group): one copy, consent -> moved to Trash; trashed sha256 = kept copy; History → Restore -> 'Restored: …/set-08/pair-0886-b.bin'; sha256 identical (ffec8dd1…) (f6rev, f6h, f6r2)
F7 PASS `TUXMAID_SCAN_ENGINE=sequential setsid tuxmaid` (command checked on screen before Enter; /proc/<pid>/environ shows TUXMAID_SCAN_ENGINE=sequential): Treemap -> Documents 535.7 MB, bulk-tree 390.6 MB (same as F1; .local grew 52.2 -> 53.0 MB from desktop activity); Duplicate Finder -> 1 501 groups, 1.5 GB (same as F4) (f7tm, f7df)
F8 PASS verify rc=0, no MUST NOT CHANGE: only the reviewed caches removed, tree removed, pacman cache 857 -> 855 (the 2 reviewed files), hosts and service as recorded
