# 0.1.0-beta.2 candidate report (2026-12-09)

## Final candidate: `fd5c3a4` (2026-12-09)

**Verdict: BETA CANDIDATE, published as a GitHub prerelease; not BETA READY** (no human
acceptance is recorded). `v0.1.0-beta.1` stays on 937c0ac, tagged but never released. This section is post-build evidence, kept out of the candidate commit so that the
candidate does not have to name its own checksums.

### Publication (2026-12-09, approved by the owner)

- Tag `v0.1.0-beta.2` (annotated) on `fd5c3a44dd98054b72f1b00089ee4d41f79ecf5a`.
- GitHub prerelease "TuxMaid 0.1.0-beta.2 — first public beta" with the six files and
  `SHA256SUMS`; its body is the release notes from "About this beta" down plus the checksums.
- GitHub does not allow `~` in a release file name: the RPM is attached as
  `tuxmaid-0.1.0.beta.2-1.fc45.x86_64.rpm` (same bytes, same SHA-256 `c0f3e824…`). The attached
  `SHA256SUMS` names it so; the build's own `SHA256SUMS` below keeps the built name. Every
  attached file was downloaded again and passed `sha256sum -c SHA256SUMS`.
- Human acceptance is still not recorded in the checklist: the release is a prerelease, not
  BETA READY.

### Candidate and artifacts

- Commit **`fd5c3a44dd98054b72f1b00089ee4d41f79ecf5a`**, version 0.1.0-beta.2. It contains the
  code and the product documentation (CHANGELOG, KNOWN_LIMITATIONS, release notes, checklist,
  Turkish guide). `build/packages/BUILD-INFO`: `commit=fd5c3a44dd98054b72f1b00089ee4d41f79ecf5a
  version=0.1.0-beta.2`.
- All six artifacts were built from that commit by `COMMIT=fd5c3a4 scripts/build-packages.sh` and
  `git archive --prefix=tuxmaid-0.1.0-beta.2/ -o tuxmaid-0.1.0-beta.2.tar.gz fd5c3a4`.
  `SHA256SUMS` holds exactly these lines:

```
03e171ebddc53a2e0769aef5da6ed2c940c418b1f092436f783b9326eb4a40bf  tuxmaid-0.1.0beta2-1-x86_64.pkg.tar.zst
7c447f791fece7f3a6b3f964b4edd9e02336636f2e516429773ddb2fff506378  tuxmaid_0.1.0-beta.2_amd64.deb
c0f3e8240ca94290903070d60edba57594c91dd0ffd68bcaef151bf29c7539c4  tuxmaid-0.1.0~beta.2-1.fc45.x86_64.rpm
f95cc53719d846ecc84ba2ae2068bfdea7a08caf80a0fbcfb8f69f0ac6636f1e  TuxMaid-0.1.0-beta.2-x86_64.AppImage
0c6318be8a20fe28dfefcc552a7ca374491ce466924359687cb480af0bc5ff36  tuxmaid-0.1.0-beta.2-x86_64.tar.gz
70d3a630a67bddeb88bb9eea29f4cbbf640840dba8c487fbe448a7559d50a139  tuxmaid-0.1.0-beta.2.tar.gz
```

- **Proposed tag (not created):** `v0.1.0-beta.2` on `fd5c3a44dd98054b72f1b00089ee4d41f79ecf5a`,
  the exact source of the artifacts above. This evidence commit and later ones are not part of
  the tag.
- Maintainer in every package: `DevOpen.io <contact@devopen.io>` (packaging test).

### Commits since d24853b

| Commit | Change |
|---|---|
| `591ce1d` | keyboard authorization (Space on the focused, armed button only; Enter never); Smart Clean result and selection; hosts draft kept; History reload, Turkish names, badge width; per-page banners; scroll bar lanes; light Cancel outline; Trash moves no longer "0 B reclaimed"; service/startup recovery wording |
| `243f4f9` | warnings kept until dismissed (bounded, dropped ones announced); refusals told apart by their real messages; file names never rewritten by translation; focus ring on Dismiss and heading links |
| `b151355` | documentation of the above (candidate of the first agent pass) |
| `fd5c3a4` | after that pass: every page list gets a scroll bar lane (hosts list); "Restored from Trash" in Turkish; a closed password dialog reported as "Not authorized"; the restore size sent before maximising removed again (KWin ignored it) |

### Gates (fd5c3a4)

| Check | Result |
|---|---|
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo build --release --workspace --locked` | pass |
| `cargo test --workspace --locked` | 586 passed, 0 failed, 37 ignored (554 on d24853b) |
| `cargo deny check` | pass in CI (not installed locally) |
| CI run 48277835176 (quality gate on Ubuntu 22.04 and 24.04, dependency and license audit) | success |

Tests whose assertions changed with the owner's decision (none weakened for a safety property):
`enter_key_never_confirms_safety_review_modal` walks the focus with Enter only (Space has its own
rules and tests in `keyboard_authorization_tests.rs`); the app test on review focus now expects
Authorize & Execute to take the focus with a ring (`tab_reaches_both_review_buttons_…`); the
banner test expects a Trash move to report what it moved instead of "0 B reclaimed".

New regression tests, each checked to fail without its fix: `keyboard_authorization_tests.rs`
(13: Cancel's initial focus, Authorize's ring and kept focus, fresh Space, Enter, held key, key
held through the arming delay, repeats, the Space in the focus-changing frame, modifiers, disabled
button and AccessKit click on it, expired token, Escape, Dismiss/heading-link rings); the Smart
Clean workflow (result line, selection kept, nothing selected by itself); hosts draft across a
failed authorization; History reload; banner store, refusal kinds and the 0.5 s click hold
(real frames); History badge column and Turkish names; every plan title in Turkish; file names
never rewritten; scroll bar lanes (review, Smart Clean, a source test for every page list);
light Cancel outline contrast; service/startup recovery label.

### Verification matrix (fd5c3a4 packages, every step first try)

| Step | Result |
|---|---|
| isolated tests, ignored host tests (5 groups), filesystem VM, snapshot VM, system-service VM | pass |
| desktop VMs: Ubuntu 24.04 Wayland and X11, Fedora 45 Wayland, Arch + KDE Wayland | pass |
| package lifecycle (8) | pass |
| distro containers: Ubuntu 24.04 and 22.04, Debian 12, Fedora, openSUSE Tumbleweed, Arch, Leap 15.6 | pass |
| Zypper VM | pass |
| layout VMs: KDE Wayland, Ubuntu Wayland and X11, Fedora Wayland | pass |
| acceptance VM self-checks (Ubuntu, KDE) | pass |
| performance | pass (warm start about 200 ms, 79–83 MiB resident) |

### Agent passes (not human acceptance)

1. **Full pass on `b151355`** in fresh Ubuntu GNOME and Arch KDE VMs. No safety defect,
   `MUST NOT CHANGE` never printed, History's count and total matched each agent's own log
   (Ubuntu 23 operations, KDE 24 including 3 refused authorizations). Keyboard authorization
   (Enter nothing, Esc cancels, held Space during a focus change nothing, short Space authorizes),
   the hosts draft across a cancelled and a wrong password, and section E passed. Its findings
   were fixed in `fd5c3a4` or documented in KNOWN_LIMITATIONS (KDE un-maximise at 100 %, the
   remaining remarks). Results not re-run later are reused: `b151355` → `fd5c3a4` changed only
   scroll bar placement on page lists, two translations and the not-authorized banner, and
   reverted the window-fit change.
2. **Focused re-check on `fd5c3a4`** in fresh VMs, both build lines matching the checksums above
   (`build: commit=fd5c3a44… sha256=7c447f79…` / `…03e171eb…`): keyboard authorization, Smart
   Clean's result line and empty selection, the hosts draft and banner after a cancelled dialog
   ("Cancelled" on GNOME, "Not authorized … the password dialog was closed" on KDE, both neutral),
   the hosts, Packages and Services scroll bars beside the content, Turkish History after a
   restore, the KDE window at 100 % (reaches under the panel, documented) and 125 % (fits);
   final verify without `MUST NOT CHANGE`. All passed.
   Remaining cosmetic remarks: History marks a refused authorization "Failed"; the English
   not-authorized banner reads "Not authorized: not authorized (…)"; banners keep the language
   they were written in; Turkish banners keep the technical detail in English.
3. **Orca:** started in the Ubuntu VM (Super+Alt+S); Tab navigation worked with it on, and an
   AT-SPI dump showed the review's "Cancel" and "Authorize & Execute" and the other controls by
   name. Speech could not be observed: Orca is **not verified**.

Screenshots: [screenshots/agent-pass-final](screenshots/agent-pass-final/).

### Acceptance VMs

```sh
scripts/acceptance-vm.sh start ubuntu-24.04      # GNOME Wayland, VNC 127.0.0.1:5905
scripts/acceptance-vm.sh start archlinux-kde     # KDE Plasma Wayland (one VM at a time on 5905)
scripts/acceptance-vm.sh dispose <distro>        # delete a VM's disk
```

Both install the `fd5c3a4` packages from `build/packages` (no VM disk exists now, so `start`
creates fresh ones). In the VM, `tuxmaid-accept-verify` prints the installed build:
`commit=fd5c3a44…` and the package's SHA-256 above.

### Owner actions

1. Perform the manual checklist in the two VMs and sign it off with the installed build line.
2. Decide on the GNOME title text (needs winit's Adwaita title bar, which runs `PATH` programs).
3. Enable GitHub private vulnerability reporting (Settings → Security).
4. Approve, explicitly, the `v0.1.0-beta.2` tag on `fd5c3a4` and the prerelease with the six
   files and `SHA256SUMS`.

## Earlier candidate: d24853b

The owner then decided that pointer-only authorization is not acceptable and that the remaining
interface remarks are fixed before publication; what follows is the record of `d24853b`.

## Candidate

**`d24853b`** (`d24853b71d183e6cc80f024087a0fb29c4c938ee`), version 0.1.0-beta.2. It fixes what
two agent-driven acceptance passes found ([AGENT_ACCEPTANCE_PASS](AGENT_ACCEPTANCE_PASS.md)):

| Commit | Change |
|---|---|
| `b2f5279` | fixes from the pass on 937c0ac; version 0.1.0-beta.2 |
| `e3bb748` | a screen without room for the designed window opens it maximised |
| `c54300c` | the maximise request is repeated until the desktop honours it (GNOME on X11); a service result names its action |
| `79a3f11` | fixes from the pass on c54300c: History counts every cleanup; Turkish wording; no size on non-cleanup reviews; a new review starts at its top; error banners stay on their page |
| `d24853b` | `serde` 1.0.230 (1.0.229 was yanked upstream) |

**Tag target: the owner's choice.** Commits after d24853b change documentation only (no file
outside `docs/`, `CHANGELOG.md` and `ROADMAP.md`).

- **Tag d24853b** (proposed): GitHub's source archive of the tag has the same content as the
  artifacts below, which were built from it. Its tree still carries the 0.1.0-beta.1 changelog and
  known limitations; the release notes and the up-to-date documents are on `main`.
- **Tag the latest documentation commit**: the tag's tree carries the beta.2 changelog and
  documents; the binaries are the same code, but the source archive below and the one the Arch and
  RPM packages were built from would differ from the tag's in documentation files, so they would
  be rebuilt from that commit first.

## Automated checks on d24853b

| Check | Result |
|---|---|
| fmt, clippy (`-D warnings`), release build | pass |
| `cargo test --workspace` | 554 passed, 0 failed, 37 ignored (each ignored test needs a real resource and is run below) |
| CI 48196850910 on d24853b: quality gate on Ubuntu 22.04 and 24.04, dependency and licence audit (`cargo deny`) | pass |
| host read-only ignored tests: CPU history, package inventory, repositories and package engine | pass |
| race regression, 9 000 and 30 000 iterations | pass |
| `test-isolated`, `test-filesystems`, `test-snapshots`, `test-system-services` (disposable VMs) | pass |
| desktop VMs: Ubuntu 24.04 GNOME Wayland and X11, Fedora 45 GNOME Wayland, Arch Linux + KDE Plasma Wayland | pass |
| package lifecycles (install, refuse root, upgrade, uninstall): deb on Ubuntu 24.04/22.04 and Debian 12, rpm on Fedora, Arch, AppImage on Ubuntu and Fedora, archive on Debian | 8/8 pass |
| distribution containers: Ubuntu 24.04 and 22.04, Debian 12, Fedora, openSUSE Tumbleweed and Leap 15.6, Arch Linux | 7/7 pass |
| Zypper repository changes (openSUSE VM) | pass |
| layout VMs (every resolution and scale the desktop offers): KDE Wayland, Ubuntu Wayland and X11, Fedora Wayland | 4/4 pass |
| acceptance VM self-checks, Ubuntu and KDE | pass |
| performance: warm start 184–194 ms, cold start 199–331 ms, 80–86 MiB resident | unchanged |

Every row ran once on d24853b and passed on its first run. On c54300c two runs had to be repeated:
the Ubuntu 22.04 container failed before printing anything (cause not captured; it passed on the
retry), and the Fedora layout VM could not resolve the Fedora mirror for one resolution, so the
package was not installed there (it passed on the retry). Neither recurred on d24853b.

## Agent re-check in the acceptance VMs (not human acceptance)

Two agents drove the real window in fresh acceptance VMs with the d24853b packages, Ubuntu 24.04
GNOME Wayland and Arch Linux + KDE Plasma 6 Wayland, both at 1280×800. Both reported the build
line `commit=d24853b…` with the package checksums below, and `tuxmaid-accept-verify` never printed
`MUST NOT CHANGE`. Each agent kept its own log of the operations it authorized:

| | Ubuntu GNOME | KDE Plasma |
|---|---|---|
| operations authorized | 16 (two failed: a cancelled password dialog, a restore whose path was taken after the review) | 15 (one failed: a cancelled password dialog; two partial) |
| History's count / reclaimed total (after Refresh: History does not reload after operations on other pages) | 16 / 4.5 MB | 15 / 4.5 MB |
| History rows: own row per Smart Clean run, "Restored", Trash moves with their size, occupied path refused | pass | pass |
| Turkish: "Çöp Kutusuna taşındı", "Seçimi Kaldır" on all five pages, Enter warning names "Yetkilendir ve Çalıştır", sidebar labels fit | pass | pass |
| Hosts, service and startup reviews: no size in the summary ("1 item · Backup kept"), no cleanup wording | pass | pass |
| a new review of the same plan starts at its top | pass | pass |
| success and error banners stay on their page | pass (that a partial warning returns to its page could not be confirmed: a later result replaced it) | pass |
| D1 minimum window, D2 at 125 % (and 150 % on KDE) opens maximised, D4 keyboard (Cancel ringed; Authorize never activated by keys), C4 service banner, C6b refusal text, "1 unit" | pass | pass |

Screenshots: [screenshots/agent-pass-beta2](screenshots/agent-pass-beta2/). Remarks the agents
made that remain open are listed under "Interface" in
[KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md); none touches data. Both VMs were disposed of
afterwards, so the owner's `scripts/acceptance-vm.sh start` creates fresh ones.

## Artifacts

Built from d24853b by `scripts/build-packages.sh`; `build/packages/BUILD-INFO` reads
`commit=d24853b71d183e6cc80f024087a0fb29c4c938ee version=0.1.0-beta.2`. `SHA256SUMS`:

```
dcaa47786c375bac221734e4f9e5918f16eecda7961df83aa29da331aa1c12ea  tuxmaid-0.1.0beta2-1-x86_64.pkg.tar.zst
84dd1c87049b7de9646c71eb51fc1dbb0be97f6ee6526a53c17ac7e4d5a1fd32  tuxmaid_0.1.0-beta.2_amd64.deb
1f326c4c5fb3bfcbc06ed514cdb497738348662f3199445e10fa2b33a8f18577  tuxmaid-0.1.0~beta.2-1.fc45.x86_64.rpm
11f6d443aa76ffde9a888d8a0f92f582e6bc8591282c81d8b2255a7fed242683  TuxMaid-0.1.0-beta.2-x86_64.AppImage
5465faa3953ac88229c9c2b47e24bfff2379cf10282b721c1e4d15cb571fb7be  tuxmaid-0.1.0-beta.2-x86_64.tar.gz
69c72cd68899b4e68566f15911ece3f4b38225d0005b54260b2266b160ca8a55  tuxmaid-0.1.0-beta.2.tar.gz
```

The source archive is `git archive --prefix=tuxmaid-0.1.0-beta.2/ -o tuxmaid-0.1.0-beta.2.tar.gz
d24853b`, run from the repository root; it reproduces this checksum. The release notes are
[RELEASE_NOTES_0.1.0-beta.2](RELEASE_NOTES_0.1.0-beta.2.md).

## What the owner still has to do

1. Complete the [manual acceptance checklist](MANUAL_ACCEPTANCE_CHECKLIST.md) in the acceptance
   VMs, following [KABUL_REHBERI](KABUL_REHBERI.md). This is the only condition left for BETA
   READY.
2. Enable GitHub's private vulnerability reporting (repository Settings → Security), which
   [SECURITY](../SECURITY.md) and the release notes point to.
3. Approve tagging `v0.1.0-beta.2` on d24853b and publishing the prerelease explicitly; until then
   nothing is tagged, released or uploaded.
