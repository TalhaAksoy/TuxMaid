# Final release preparation (2026-12-08)

> **Current candidate: 0.1.0-beta.2, the commit named in `build/packages/BUILD-INFO` (after `d24853b`).** Its results, packages and checksums are in
> [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md); this page stays as the record of the
> commit it names. `v0.1.0-beta.1` was tagged on 937c0ac but never released; no beta.2 tag exists.

**Verdict: BETA CANDIDATE, awaiting human acceptance. Not BETA READY.** Nothing was published:
no tag, no release, no upload. Version 0.1.0-beta.1 is unchanged.

## Final candidate

**`937c0ac`** (`937c0accc933e7f00d5d38847ebc0aafa639bdfd`), two commits after the verified
application candidate `3c067e1`:

| Commit | Change |
|---|---|
| `a86f657` | maintainer `DevOpen.io <contact@devopen.io>` in every package format; packaging test |
| `937c0ac` | the Arch build sets makepkg's `PACKAGER`, so the package no longer says "Unknown Packager" |

`git diff 3c067e1 937c0ac -- 'crates/*/src' Cargo.toml Cargo.lock deny.toml` is empty: the
application source and the dependencies are those of 3c067e1. Only packaging files, the build
script and one test file changed.

## Maintainer address

`maintainer@devopen.invalid` was replaced with `contact@devopen.io` (the owner's address, given
for this task) in `packaging/deb/control` and both `packaging/deb/changelog` entries. The same
address was also **added** where no address was before, for consistency; each can be dropped on
request:

- `packaging/deb/copyright`: `Upstream-Contact: DevOpen.io <contact@devopen.io>`;
- `packaging/arch/PKGBUILD`: the `# Maintainer:` comment, and makepkg's `PACKAGER` in
  `scripts/build-packages.sh` (the `packager` field of `.PKGINFO`);
- `packaging/rpm/tuxmaid.spec`: both `%changelog` entries;
- AppStream metainfo: `<update_contact>contact@devopen.io</update_contact>` (validated with
  `appstreamcli validate --pedantic`).

`Cargo.toml` already had `authors = ["DevOpen.io <contact@devopen.io>"]`.
`every_package_format_names_one_maintainer` checks all of them and fails with the old control
file.

## Metadata read back from the built artifacts

| Artifact | Read with | Result |
|---|---|---|
| deb | `dpkg-deb -f`, `changelog.Debian.gz`, `copyright`, metainfo | Maintainer, both changelog sign-offs, Upstream-Contact and update_contact: `contact@devopen.io`; version `0.1.0~beta.1-1`; homepage the repository |
| Arch | `.PKGINFO`, metainfo | `packager = DevOpen.io <contact@devopen.io>`, `pkgver = 0.1.0beta1-1`, url, licence MIT; update_contact |
| RPM | `rpm -qp`, `--changelog`, `rpm2cpio` (in a disposable container) | both changelog entries name the address; version `0.1.0~beta.1-1.fc45`, url, licence MIT; update_contact. `Packager` is empty, as Fedora's guidelines ask of a spec |
| AppImage | `unsquashfs` (in a disposable container) | metainfo carries update_contact |
| tar.gz archive | `tar` | metainfo carries update_contact |

Application id `io.devopen.tuxmaid`, licence MIT, repository URL and version agree everywhere, as
before (`desktop_entry_metainfo_and_window_share_one_application_id`, `cargo_lock_matches_workspace_version`).

## Checks on 937c0ac

| Check | Result |
|---|---|
| `cargo fmt --check`, `clippy --locked -D warnings`, `build --release --locked` | pass |
| `cargo test --workspace --locked` | **542 passed, 0 failed, 37 ignored** (541 + the new packaging test) |
| CI 48006831533 on 937c0ac (and 48006682588 on a86f657) | both quality gates and `cargo deny check` green |
| Package builds (`COMMIT=937c0ac scripts/build-packages.sh`) | all five kinds; makepkg `check()` and RPM `%check` ran the test suite; namcap, lintian and rpmlint show only the warnings recorded in [PACKAGING_VERIFICATION](PACKAGING_VERIFICATION.md) |
| `scripts/test-packages.sh` | **8/8** lifecycles (install, launch, refuse root, upgrade, uninstall) |
| Version order, in each distribution's own tool | `dpkg --compare-versions 0.1.0~beta.1-1 lt 0.1.0-1`, `rpm.vercmp` −1, pacman `vercmp 0.1.0beta1-1 0.1.0-1` −1 |
| Acceptance VM self-check, Ubuntu 24.04 GNOME | `BUILD commit=937c0ac… sha256=dbf6f76b…` (the deb in SHA256SUMS); accept-launch ok; accept-verify ok |
| Acceptance VM self-check, Arch + KDE Plasma | `BUILD commit=937c0ac… sha256=73a8b69f…` (the Arch package in SHA256SUMS); accept-launch ok; accept-verify ok |

**Reused, not re-run, because the application source and dependencies are unchanged since
3c067e1:** the isolated test run, the seven distribution containers, the filesystem, snapshot,
service and Zypper VMs, the four desktop VMs, the 78 layout configurations and the performance
measurements, all in [PRE_BETA_POLISH_REPORT](PRE_BETA_POLISH_REPORT.md) and
[TEST_REPORT](TEST_REPORT.md). Those results belong to 3c067e1 (541 tests at the time); the
binaries now shipped are rebuilt from the same source.

## Artifacts (not published)

`build/packages/SHA256SUMS`:

```
73a8b69f161fd35d0c9faf865732863a99f60bb6f9c09e400f5c839d66805514  tuxmaid-0.1.0beta1-1-x86_64.pkg.tar.zst
dbf6f76b84f87a26ad4426556e679238a3e4cf20999dc93960591d55cd28d9f8  tuxmaid_0.1.0-beta.1_amd64.deb
f3f3bb55eb3d167e1c3adeae9dcca940516a42287ae8e0e705a4dfb500e96a8d  tuxmaid-0.1.0~beta.1-1.fc45.x86_64.rpm
86874711a41097e2ab9433687857981d36e9e9e8f3584c4b9ef7a15f2aab3d25  TuxMaid-0.1.0-beta.1-x86_64.AppImage
3b2e32127570eb8acfb8b79dc2fb20b9c8d003343eb5c130e55d1a74a1c5a472  tuxmaid-0.1.0-beta.1-x86_64.tar.gz
7d07f09a81693771ce12f43344f8fb69760b54770da1b0cbc64be5730df00404  tuxmaid-0.1.0-beta.1.tar.gz
```

`build/packages/BUILD-INFO`: `commit=937c0accc933e7f00d5d38847ebc0aafa639bdfd version=0.1.0-beta.1`.
Every checksum differs from 3c067e1's. The source archive is
`git archive --prefix=tuxmaid-0.1.0-beta.1/ 937c0ac` run from the repository root and reproduces
its checksum. The prerelease notes and the list of files to attach are in
[RELEASE_NOTES_0.1.0-beta.1](RELEASE_NOTES_0.1.0-beta.1.md).

## Note on the tag target

The proposed tag is `937c0ac`, the commit the artifacts were built from. Its own `docs/` predate
this report: in that tree the release notes still name 3c067e1 and call the maintainer a
placeholder (the package metadata itself is correct). Two choices: tag 937c0ac and accept that,
or tag a later documentation commit and rebuild the packages from it (new checksums, same
application). Either needs the owner's decision; nothing is tagged.

## What the owner needs to do

1. Run the manual acceptance checklist in the VMs, the only blocker for BETA READY:
   `scripts/acceptance-vm.sh start ubuntu-24.04` and `… start archlinux-kde`; guide
   [KABUL_REHBERI](KABUL_REHBERI.md), checklist
   [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md) (empty: no step was done for you).
2. Enable GitHub's private vulnerability reporting (Settings → Code security → Private
   vulnerability reporting); SECURITY.md and the release notes point to it.
3. Approve publication explicitly; until then no tag, release or upload is made.
