# TuxMaid Agent Rules

All contributors — human or agent — must follow the engineering standard in
[`CONTRIBUTING.md`](CONTRIBUTING.md). Read it before making changes.

TuxMaid is a **Rust-only native Linux desktop application** (egui/eframe on wgpu, Wayland and
X11). It is the Linux sibling of [MacMaid](https://github.com/DevOpen-io/MacMaid) and keeps its
architecture, Pure design language and safety model. The workspace contains:

- `crates/tuxmaid-linux` — typed, read-only Linux providers (procfs, sysfs, DRM, command runner,
  XDG). No policy.
- `crates/tuxmaid-core` — domain logic, safety boundaries, review authorization, mutation, Trash,
  audit log, i18n.
- `crates/tuxmaid-gui` — egui/eframe presentation; binary `tuxmaid`.

There is no Python runtime, Electron, localhost web UI, CLI or TUI product surface. Do not add them.

The `MacMaid/` checkout next to the workspace is a **read-only reference**. Never modify, commit
or push it. Stacer (GPL-3.0) is a functional reference only: never copy or translate its code.

## Mandatory quality gate

No change is ready while any of these commands fails:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

- Clippy warnings are errors. Do not add `#[allow(...)]` to hide a real problem.
- Do not weaken, delete or `#[ignore]` a safety test to make a change pass.
- Critical safety changes need a regression test that fails when the invariant is removed.

## Layering

- `tuxmaid-gui` → `tuxmaid-core` → `tuxmaid-linux`. Never the other way round.
- Views render state and return typed actions; they never mutate the system.
- Every destructive or privileged action is staged through `tuxmaid_core::operations::OperationService`
  as a `StagedOperation` (exact `ReviewPlan` + single-use token + typed action).
- External programs run only through `tuxmaid_linux::command` (absolute path from fixed system
  directories, argument vector, cleared environment, timeout, capped output). Never a shell.

## Safety contract

- Never run as root; the GUI refuses to start with uid/euid 0.
- A scan is not authorization. Discover → Validate → exact review plan → user authorization →
  revalidate → execute → verify → audit.
- Descriptor-anchored, no-follow filesystem operations; symlinked ancestors are refused.
- Trash moves follow the freedesktop.org specification: `O_EXCL` `.trashinfo` reservation, then
  `renameat2(RENAME_NOREPLACE)`. `EXDEV`/`EINVAL` fail closed — never copy-and-delete, never fall
  back to permanent deletion.
- Process signals use pidfd plus PID + start-time identity. SIGTERM never escalates to SIGKILL.
- Package and service mutations use the native manager / systemd interfaces only; never raw
  deletion of managed files, never automatic removal of orphans or disabling of services.
- If safety cannot be proven, fail closed and say why.

## Tests and destructive fixtures

Tests that write below a home directory must use `tests/support/isolated_home.rs` or
`tests/support/fake_home.rs`. Both pin `HOME` **and** `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
`XDG_STATE_HOME`, `XDG_CACHE_HOME` inside a disposable fixture. Never run a destructive test
against the developer's real home, real Trash, or a real system service or package.

## UI and localization

Every user-visible string is rendered through `translate()` and has English and Turkish entries in
`crates/tuxmaid-core/src/i18n.rs`. `crates/tuxmaid-gui/tests/i18n_coverage_tests.rs` scans the GUI
source and fails on a missing Turkish entry. Light and dark themes must both work. Enter is never
the default destructive action.

All icons come from `crates/tuxmaid-gui/src/icons.rs`. No emoji or third-party icon packs.

No fabricated metrics: a value the host does not expose is shown as unavailable, never invented.

## Versioning

Semantic Versioning, synchronized in `Cargo.toml`, `Cargo.lock` and the AppStream `<release>`.
Never create, move or push tags, and never publish a release without explicit approval.
