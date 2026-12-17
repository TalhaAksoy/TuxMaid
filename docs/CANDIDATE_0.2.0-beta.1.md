# TuxMaid 0.2.0-beta.1 — release candidate report

**Verdict: BETA RELEASED** (2026-12-17): published as a GitHub prerelease,
https://github.com/TalhaAksoy/TuxMaid/releases/tag/v0.2.0-beta.1 — annotated tag `v0.2.0-beta.1`
(`8470e46`) → `b69c1e6`; the six artifacts, `SHA256SUMS` and `BUILD-INFO` uploaded, downloaded back and
verified (`sha256sum -c` all OK). The RPM is published as `tuxmaid-0.2.0.beta.1-1.fc45.x86_64.rpm`
(GitHub does not allow `~`); the release's `SHA256SUMS` names it so, same content and checksum.
`v0.1.0-beta.2` and its release are unchanged.

**Final acceptance decision (2026-12-17): accepted for publication as a beta prerelease.** The
owner personally inspected installation, application startup, visual interface and general
operation and reported them satisfactory; detailed destructive-operation and data-integrity
verification was performed by the agent, which the owner authorized as part of the beta
acceptance decision ([FINAL_ACCEPTANCE_0.2.0-beta.1](FINAL_ACCEPTANCE_0.2.0-beta.1.md)). The
manual checklist is not signed and complete human acceptance of every item is not claimed.
Merged into `main` (`5b7f443`); the release tag goes on `b69c1e6`.

| | |
|---|---|
| Candidate commit (packages built from it) | `b69c1e6ec44063ee389f03da57b7557f118ad72b` |
| Version | 0.2.0-beta.1 (Cargo), 0.2.0beta1 (pacman), 0.2.0~beta.1 (dpkg, rpm, AppStream) |
| Base | `main` = `88c78e7` (0.1.0-beta.2 line); an ancestor of the branch, no conflicts |
| Pull request | https://github.com/TalhaAksoy/TuxMaid/pull/1 — merged 2026-12-10 with a merge commit |
| Merge into `main` | `5b7f443c173a840334c2662b9701b62569d7ce4e` (parents `88c78e7`, `dd6f35e`); `b69c1e6` is in `main`'s ancestry; `main`'s CI green on `5b7f443` |
| Tag | `v0.2.0-beta.1` (annotated, `8470e46`) on `b69c1e6` (the packages' source, not the merge commit) |

Later commits on the branch change only this report, its evidence and the upgrade test script
(`scripts/package-upgrade.sh`); the product source and packaging metadata are those of `b69c1e6`.

## Release artifacts (not published)

Built by `scripts/build-packages.sh` from `b69c1e6`; kept in `build/release/0.2.0-beta.1/` of the
branch's worktree. The source archive was recreated with `git archive` and is bit-identical to the
one the build used (checksum in the build log). The DEB and Arch packages installed in the GNOME
and KDE VMs have exactly these checksums.

| File | SHA-256 |
|---|---|
| `tuxmaid-0.2.0beta1-1-x86_64.pkg.tar.zst` | `24a63e635b0b03498f845389949bf4bc622d135d0404e37e5bdbd3bcdbd25f97` |
| `tuxmaid_0.2.0-beta.1_amd64.deb` | `48a0a09a37072b8f7b46d33f3484d6ad937540ea3b14dfaca80f2c5e27fe2372` |
| `tuxmaid-0.2.0~beta.1-1.fc45.x86_64.rpm` | `539e5db147df5cbcc8940e02be05e255346e51e18199116839857d1340463cc0` |
| `TuxMaid-0.2.0-beta.1-x86_64.AppImage` | `f7b9dcdfb62bb640a335bba3aa55e57ce19eb680452753bacc0612a5e2cc92bd` |
| `tuxmaid-0.2.0-beta.1-x86_64.tar.gz` | `bb6ece963a736823768696923c79b619740ebf2b1ff54898df407996c1f2dbd2` |
| `tuxmaid-0.2.0-beta.1.tar.gz` (source) | `5290f70a0a51355b4074bbf86f7383bdee9e76cb06429bcebaa9210fabd457e9` |

`SHA256SUMS` and `BUILD-INFO` (`commit=b69c1e6… version=0.2.0-beta.1`) are next to them and in
[results/rc-0.2.0-beta.1/](scan-engine/results/rc-0.2.0-beta.1/). GitHub renames the RPM on upload
(`tuxmaid-0.2.0.beta.1-1.fc45.x86_64.rpm`); its line in `SHA256SUMS` must be renamed the same way
when the release is published (as for beta.2).

The merge changed no product source: the tree of `5b7f443` equals the verified branch head
`dd6f35e`, whose source and packaging metadata are those of `b69c1e6`. The packages, `BUILD-INFO`
and `SHA256SUMS` above remain valid and were re-checked after the merge (all six OK).

## Verification of `b69c1e6`

New evidence, all on this commit (logs in [results/rc-0.2.0-beta.1/](scan-engine/results/rc-0.2.0-beta.1/)):

| Check | Result |
|---|---|
| `cargo fmt --check`, `clippy --workspace --all-targets --locked -D warnings`, `build --release --locked` | pass |
| `cargo test --workspace --locked` with `TUXMAID_SCAN_ENGINE` unset / `=sequential` / `=parallel` | 639 passed, 0 failed, 37 ignored — each |
| `cargo deny check` (unprivileged container) | advisories, bans, licenses, sources ok |
| Isolated runner (bubblewrap: read-only host, empty /home) | 639 passed, 0 failed |
| Distribution containers: Ubuntu 24.04, 22.04, Debian 12, Fedora, openSUSE Tumbleweed, Arch (build, tests, package inventory) | 6 / 6 pass |
| openSUSE Leap 15.6 | pass (rerun: the first run stalled for over an hour on one openSUSE mirror download inside the container, which was then removed; `test-distros-leap-rerun.txt`) — 7 / 7 distributions |
| Package lifecycle (install, launch, refuse root, upgrade, uninstall): deb ×3, rpm, Arch, AppImage ×2, archive | 8 / 8 pass |
| Upgrade from the published 0.1.0-beta.2 packages (their SHA256SUMS checked): Ubuntu 24.04, Debian 12, Fedora, Arch — ordering, upgrade, helper `root:root 755`, polkit policy `root:root 644`, user settings / protection rule / history / Trash files byte-identical, every installed file verified by the package manager | 4 / 4 pass |
| User state written by 0.1.0-beta.2's own code (settings, rule, a reviewed move to the Trash) read by the candidate: settings and rule kept, history read, the item restored byte-identical, new operations recorded (`bench/upgrade-state`) | pass |
| Module smoke in the real window, GNOME 46 Wayland and Plasma Wayland (4 vCPU, default backend = engine with 2 workers), then with `TUXMAID_SCAN_ENGINE=sequential` | every module finished; Duplicate Finder (3 365 groups), Large & Old Files, Project Purge, Developer Storage, Browser Privacy and Treemap rows identical to the sequential path; Smart Clean 6/8 (GNOME) and 9/10 (KDE) items equal — the differing ones are cache folders the running desktop writes to; navigation during the Duplicate Finder scan; a cancelled Treemap refresh settled in 71–84 ms; no module scan frame over 100 ms (the first frames after launch excepted, with either backend) |
| Privileged desktop checks (GNOME Wayland, Plasma Wayland): polkit cancel / wrong password / authorized, denial rule, services, protected units, package removal refusals and leaf removal, package cache, snapshots, AppImage | pass (2 / 2) |
| Acceptance VM self-checks (GNOME, KDE): launch, fixtures as recorded | pass (2 / 2) |
| Filesystem VM: engine parity on 11 filesystems (incl. exFAT, NTFS3), module parity 18 / 18, 20 walks under concurrent changes | pass |
| CI on every push of the branch | success |

The upgrade test script needed corrections before it passed (minimal images lack `strings` and
`cmp`; `rpmdev-vercmp` exits 11 for "newer"; Arch's image does not extract documentation); the
product did not change. Its first check of the binary's version string was replaced by the package
manager's own file verification: **the application does not display its version anywhere** (as in
0.1.0-beta.2).

Reused, unchanged since (Phase 3, [REPORT-PHASE3](scan-engine/REPORT-PHASE3.md)): the performance
and responsiveness matrices on the host and in GNOME Wayland/X11, Fedora and Plasma VMs, simulated
storage, Duplicate Finder memory. Since `bc68721` only Developer Storage's revalidation measurement
and the Treemap's low-descriptor note changed; neither affects those measurements.

## Agent-driven acceptance (not human acceptance)

Sections A–G were driven by an agent in the real window of disposable GNOME and KDE VMs and an
actual beta.2 → candidate upgrade VM: [AGENT_ACCEPTANCE_0.2.0-beta.1](AGENT_ACCEPTANCE_0.2.0-beta.1.md).
All applicable steps passed, some with notes, except D6 (screen reader, not testable by an agent); eight
non-blocking observations, all in code unchanged since beta.2, are listed there. It does not
replace the owner's checklist.

## Not verified

- Human acceptance (sections A–G of the checklist).
- Physical SATA SSDs and rotating disks; GPUs other than the host's Intel iGPU; ARM.
- Fedora and X11 smoke in this round (covered by Phase 3's real-window matrix on the same code paths).
- The documentation inside `b69c1e6` links to this report, which was committed after the build;
  in a source archive of the tag that link is dangling (it resolves on `main`).

## Owner actions

1. ~~Perform the acceptance guide~~ — replaced for this beta by the owner's own inspection plus
   agent-driven verification ([FINAL_ACCEPTANCE_0.2.0-beta.1](FINAL_ACCEPTANCE_0.2.0-beta.1.md));
   the checklist itself remains unsigned.
2. ~~Decide on the merge of PR #1~~ — done: merged with a merge commit (`5b7f443`), so `b69c1e6`
   stays in `main`'s history and the tag can name the exact source of the packages.
3. ~~Approve the tag `v0.2.0-beta.1` on `b69c1e6` and the prerelease~~ — approved by the owner on
   2026-12-17, conditional on the final gates.
