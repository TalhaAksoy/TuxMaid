# 0.1.0-beta.2 candidate report (2026-12-09)

> **Superseded by the final beta.2 candidate.** After this report the owner decided that
> pointer-only authorization is not acceptable and that the remaining interface remarks are fixed
> before publication (CHANGELOG, "final interface corrections"). The final candidate's commit,
> checksums and verification results are added to this report after its artifacts are built; what
> follows is the record of `d24853b`.

**Verdict: BETA CANDIDATE, awaiting human acceptance. Not BETA READY.** Nothing was published:
no `v0.1.0-beta.2` tag, no release, no upload. `v0.1.0-beta.1` stays on 937c0ac, tagged but
never released.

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
