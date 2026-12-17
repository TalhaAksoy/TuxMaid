# Final verification run — KDE Plasma (Arch, Wayland, 4 vCPU), fresh disposable VM, 2026-12-17
Package tuxmaid-0.2.0beta1-1-x86_64.pkg.tar.zst sha256 24a63e63… commit b69c1e6 (BUILD line on serial).
Method: before and after every step an inventory of every file under the fixture areas (Documents, Pictures, Projects, Downloads, .config/chromium, .config/autostart, .cache/{chromium,pip,thumbnails,tuxmaid-accept-cache}, .local/share/Trash) with sha256, size, mode and mtime, diffed step by step; system state (/etc/hosts sha256, /var/lib/tuxmaid/backups, systemctl state of the fixture unit, pacman -Q tree, pacman cache listing) read with the system's own tools. Success banners were not taken as evidence.

Baseline s0: 25 files; hosts 10189cc7…; no backups; fixture active/enabled; tree 2.3.2-1; pacman cache 857 files.
B1 Smart Clean (only tuxmaid-accept-cache): review 1 item 1.5 MB Permanent; cancel -> inventory identical; authorize -> exactly part1-3/data.bin (3 files) gone, not in Trash; 22 other files identical.
B1b review of the thumbnail cache open, late.png written in Konsole, authorize -> exactly accept-1..4.png gone; late.png kept (same sha256); banner "partially completed … 1 kept".
B2 Project Purge: cancel -> identical; authorize -> target/debug/demo moved to Trash/files with identical sha256/size/mode/mtime + target.trashinfo; Cargo.toml, src unchanged.
B3 Duplicate Finder: cancel -> identical; authorize (consent) -> duplicate-copy.bin moved to Trash identical + trashinfo; duplicate.bin unchanged.
B4 Large & Old: cancel -> identical; authorize -> large-old.bin (545 259 520 B) moved to Trash identical (mtime 2025-11 kept).
B5 Smart Downloads: cancel -> identical; authorize -> accept-installer.deb moved to Trash identical.
B6 Developer Storage: cancel -> identical; authorize -> exactly pip accept/1-3 body gone (permanent).
B7 Browser Privacy: cancel -> identical; authorize -> exactly Cache_Data f_000001/2 gone; History and Preferences unchanged.
B8 History & Recovery: 8 operations listed; blocker file at Documents/accept/duplicate-copy.bin -> "Refused: Original path already exists", blocker and Trash unchanged (inventory identical); blocker removed; all four restored: each file back at its original path with identical sha256/size/mode/mtime, Trash files and .trashinfo gone.
B9 baseline s0 vs final: the only differences are the 12 reviewed permanent deletions and the kept late.png; tuxmaid-accept-verify rc=0, 0 MUST NOT CHANGE.
Duplicate survivor: two new identical 1.5 MiB files; both copies ticked -> warning "At least one copy in every group is preserved." and Move to Trash disabled; click and keyboard did nothing; both files unchanged (sha256 9c3bf71c…), Trash empty.
C1 hosts change cancelled in the KDE polkit dialog -> hosts sha256 unchanged, no backup.
C2 wrong password, then cancel -> hosts unchanged, no backup.
C3 password -> hosts sha256 28b8b1f6…, line 5 "10.99.99.99 tuxmaid-accept.test"; backup hosts-1797533753.bak whose sha256 equals the original hosts (10189cc7…).
C4 fixture service: review cancelled -> active; stop (password) -> systemctl inactive/enabled; start -> active/enabled.
C5 Startup: add -> ~/.config/autostart/tuxmaid-accept-test.desktop (Exec=/usr/bin/true); disable -> Hidden=true; enable -> Hidden=false; remove -> autostart empty, file in Trash.
C6 tree: review cancelled -> still installed; authorize -> pacman -Q tree "not found"; pacman cache unchanged (857).
C9 cache cleaning: password dialog closed -> pacman cache unchanged (857, same listing hash).
C7 cache cleaning: review lists exactly the 2 tree files; password -> cache 855, no tree file left.
E5 Turkish restore of the startup entry ("Güvenlik İncelemesi", "Yetkilendir ve Çalıştır", "İşlem tamamlandı · Geri yüklendi: …"); file back in ~/.config/autostart, Trash empty.
D2c 500 000-file cache (1.9 GB, 11 items); VM-only drop_caches through pkexec; Review selected -> "Preparing the review… [Cancel]"; run 1 let it finish (review opened, Esc); run 2 Cancel while preparing -> dialog closed, no review, "Review cancelled. Nothing was deleted.", 11/11 still selected.
E2 Scan again after the cancelled review -> selection 11/11 kept.
E6 the 10-item review list has its own scroll-bar lane right of the sizes; badges and sizes not covered.
E1 unticked event-sound-cache, authorized the other 10 -> "Operation completed · 1.9 GB reclaimed"; event-sound-cache unchanged (size, mtime); tuxmaid-accept-cache gone; after the automatic rescan nothing selected (0/1), the unticked item still listed.
D4 full keyboard walk on Smart Clean: Tab visits the sidebar button, every sidebar entry (sidebar scrolls the focused entry into view), the theme toggle, the banner's Dismiss, Scan again, Safe/Deep/Developer…; every focused control shows a ring. (A Tab+Enter in an earlier step had toggled the sidebar to icons — Enter activates a focused ordinary button; this is not a review.)
E8 175 %: TuxMaid restarted at 175 % opens maximised above the panel; un-maximised it stays on the screen.
Accessibility tree: not checkable on this Arch image (no Python GObject/AT-SPI bindings) — done on GNOME.
Also seen: a banner created in English stayed English after switching to Turkish (observation 2, known).
