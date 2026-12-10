# Agent-driven acceptance — TuxMaid 0.2.0-beta.1

**This is not human acceptance.** It records what an agent did in disposable virtual machines by
driving the real application window with injected keyboard and pointer events and reading
screenshots. It does not fill in or sign [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md);
the release verdict stays **BETA CANDIDATE** until a person completes that checklist.

| | |
|---|---|
| Date | 2026-12-10 |
| Package source commit | `b69c1e6ec44063ee389f03da57b7557f118ad72b` (`BUILD-INFO`) |
| Packages | `build/release/0.2.0-beta.1/`, all six lines of `SHA256SUMS` OK |
| GNOME VM | Ubuntu 24.04.5, GNOME on Wayland, 4 vCPU, 6 GiB, 1280×800 — `tuxmaid_0.2.0-beta.1_amd64.deb` `48a0a09a…` |
| KDE VM | Arch Linux, Plasma on Wayland, 4 vCPU, 6 GiB, 1280×800 — `tuxmaid-0.2.0beta1-1-x86_64.pkg.tar.zst` `24a63e63…` |
| Upgrade VM | Ubuntu 24.04.5 GNOME; published `v0.1.0-beta.2` (`tuxmaid_0.1.0-beta.2_amd64.deb` `7c447f79…`), then the candidate on the same disk |
| Engine | adaptive default (4 CPUs → parallel, 2 workers); F7 forced `TUXMAID_SCAN_ENGINE=sequential` |

## How it was driven

Each VM is a copy-on-write overlay of the golden desktop image, booted in acceptance mode exactly
as `scripts/acceptance-vm.sh` does (same seed files, same in-VM preparation, same test data), but
headless with a QMP socket so the agent can send events. Pointer: an absolute USB tablet
(`input-send-event`). Keyboard: QMP `send-key`. Screen: `screendump`. Terminal steps of the
checklist (`tuxmaid-accept-verify`, `tuxmaid-accept-bulk`, `touch`, `sha256sum`) were typed into the
desktop's own terminal; their output was written to the VM's serial console and read from there.
The driver is kept as [agent-vm-driver.py.txt](scan-engine/results/rc-0.2.0-beta.1/agent-acceptance/agent-vm-driver.py.txt).
Nothing ran on the host except QEMU and the driver; afterwards only the driver's own directory (overlays, seed disks, logs, screenshots) was deleted, the golden images untouched and no QEMU left running.

## Result

| Section | GNOME | KDE | Notes |
|---|---|---|---|
| A Installation (A1–A4) | 4/4 pass | 4/4 pass | root refusal via the desktop's polkit agent |
| B Destructive workflows (B1–B9, B1b) | 10/10 pass | 10/10 pass | cancel → verify → authorize → verify → History → restore for every row; restore refused onto an occupied path |
| C Privileged workflows | C1–C7, C6b, C9 pass; C8 n/a | C1–C7, C9 pass; C6b, C8 n/a | hosts cancel / wrong password / authorize / backup restore; services; startup; package removal; cache cleaning |
| D Desktop, keyboard, accessibility | D2, D2a–D2c, D3, D4, D5 pass; D1, D4a, D4b pass with note; **D6 not tested** | D2 (125/150/175 %), D2a, D2b, D3, D5 pass; D1, D4a, D4b pass with note; D2c not repeated; **D6 not tested** | Enter never authorizes; a held Space never authorized; a fresh short Space does. D4a note: in the checklist's literal sequence the held Space, starting with focus on Cancel, closed the review (observation 8); it did nothing only once focus was first cleared |
| E Beta.2 corrections | E1, E2, E4–E7, E9, E10 pass; E3 pass with note (observation 5); E8 is a KDE row | E4, E7, E8, E9, E10 pass; E5 partly (Turkish History viewed, no Turkish restore); E1/E2/E6 GNOME only | |
| F Scanning engine (F1–F8) | 8/8 pass | 8/8 pass | same sizes and group counts in adaptive and sequential runs |
| G Upgrade from beta.2 (G1–G6) | 6/6 pass (one VM, two boots) | — | settings, history and Trash survive; restore byte-identical; helper and polkit work after the upgrade |

Every step's observed result, with screenshot names, is in
[gnome.md](scan-engine/results/rc-0.2.0-beta.1/agent-acceptance/gnome.md),
[kde.md](scan-engine/results/rc-0.2.0-beta.1/agent-acceptance/kde.md) and
[upgrade.md](scan-engine/results/rc-0.2.0-beta.1/agent-acceptance/upgrade.md); a selection of
screenshots (half size) is in [shots/](scan-engine/results/rc-0.2.0-beta.1/agent-acceptance/shots/),
the serial-console logs next to them.

### Scanning engine (F) in numbers

| | GNOME adaptive | GNOME sequential | KDE adaptive | KDE sequential |
|---|---|---|---|---|
| `Documents` | 535.7 MB | 535.7 MB | 535.7 MB | 535.7 MB |
| `bulk-tree` (100 000 files) | 390.6 MB | 390.6 MB | 390.6 MB | 390.6 MB |
| Duplicate groups | 1 501 | 1 501 | 1 501 | 1 501 |
| Duplicate waste | 1.5 GB | 1.5 GB | 1.5 GB | 1.5 GB |

A cold Treemap scan of the home folder (after a VM-only `drop_caches`) filled rows in while it
ran and finished in about 2–4 s; scrolling, hovering and switching modules during the scan kept
working; opening a folder during the scan stopped it and showed the folder at once, with no row
left "Measuring…". The 1 501-group duplicate list scrolled to its end smoothly; auto-selection
kept one copy per group and the review listed exactly the 1 501 selected copies.

### Upgrade (G)

`gh release download v0.1.0-beta.2`, `sha256sum -c SHA256SUMS` OK, VM booted with the published
package; in the real 0.1.0-beta.2 window: Turkish + light theme, one duplicate moved to the Trash
through the review. The VM was shut down, its disk kept, and booted again with the candidate:
dpkg logged `upgrade tuxmaid:amd64 0.1.0~beta.2-1 0.2.0~beta.1-1`, `dpkg --verify tuxmaid` clean,
`BUILD commit=b69c1e6… sha256=48a0a09a…`. `settings.json` and `operations.jsonl` were byte-identical
to before the upgrade; 0.2.0-beta.1 opened in Turkish with the light theme, listed the beta.2
operation and restored its Trash item byte-identically; the hosts change worked through the
helper and the polkit dialog (cancel, wrong password, authorize).

## Not tested, and why

- **D6 screen reader (both desktops):** an agent cannot hear Orca's speech; with Orca running,
  QEMU key injection produced stuck modifiers, so Orca was switched off again.
- **KDE:** D2c (large-cache "Preparing the review…") not repeated (passed on GNOME, same code);
  the full D4 Tab walk, E1, E2, E6 done on GNOME only; E8 un-maximise checked at 100/125/150 %,
  not at 175 %.
- **C6b on KDE, C8 on both:** not applicable in these VMs (no dependency fixture on Arch; ext4
  without Snapper).
- **F6** used `pair-0886-b.bin` instead of `pair-0001-b.bin` (groups are listed in hash order; the
  visible last group was used — same scenario).

## Observations (none is a safety or correctness regression; none blocks the candidate)

1. **Banners and very small windows:** result banners sit above the page's scroll area; at the
   640×290 minimum with three banners on screen the page itself was hidden until they were
   dismissed.
2. **Language switch:** a banner created while the UI was Turkish kept its Turkish text after
   switching back to English.
3. **History status of a declined authorization:** an operation whose polkit dialog was closed is
   listed as "Failed"/"Başarısız" rather than "Cancelled".
4. **Sparse duplicate:** moving a sparse 1 MiB duplicate reported "4.0 KB moved to Trash"
   (allocated size) while the review showed 1.0 MB (apparent size).
5. **Banner replacement:** on Packages a green success banner was replaced by the next result,
   while refusal and cancellation banners stayed until dismissed.
6. **Helper text in Turkish UI:** the helper's own result detail ("/etc/hosts updated, previous
   version saved as …", "Teknik ayrıntı: …") is shown in English.
7. **Cancel wording differs by desktop:** GNOME's agent yields "Cancelled: … nothing was changed",
   KDE's "Not authorized: … nothing was changed" (pkexec returns different statuses).
8. **Held Space with focus on Cancel** activates Cancel (closing the review). Nothing is ever
   authorized by a held Space; whether a held key should also not cancel is a design choice.

**None of them comes from this candidate's changes.** `git diff 88c78e7 b69c1e6` (published
beta.2 → package source) is empty for the code behind them: `banners.rs`, `modals/` (review dialog
and its focus), `localize.rs`, `views/history.rs`, `views/hosts.rs`, `operations.rs` (operation
results, history status, Trash-move sizes), `review.rs` and the whole `tuxmaid-linux` crate (polkit,
pkexec). For observation 4 the duplicate size is `metadata.len()` (apparent size) in both
versions, and the Trash-move result still comes from the unchanged `operations.rs`. They are
candidates for the post-release backlog, not changes to this candidate.

## Environment notes (agent harness, not TuxMaid)

- Ubuntu's Software Updater started on its own in both Ubuntu VMs, downloaded packages into the
  APT cache and once inhibited shutdown; it was stopped. It explains the APT cache count
  (971 → 1035) before C7.
- `tester` is not in sudoers on Arch; the VM-only `drop_caches` there went through `pkexec`.
- Some injected keystrokes were occasionally dropped; every command whose result mattered was
  read back from the serial console or checked on screen before Enter (one F7 launch with a
  dropped key was redone).
