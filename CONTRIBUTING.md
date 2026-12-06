# Contributing to TuxMaid

TuxMaid is a Linux cleanup, monitoring and maintenance application. It removes user files, terminates
processes and will invoke package-manager and systemd interfaces. Safety and correctness take priority over
code size, abstraction, or convenience.

Read [`AGENTS.md`](AGENTS.md) for the mandatory quality gate.

## Engineering priorities

1. Safety
2. Correctness
3. Backward-compatible behavior
4. Testability
5. Readability and maintainability
6. Performance
7. Code size

A refactor is successful only when behavior is preserved and guarantees are not weakened.

## Architecture

The product is a three-crate Rust workspace:

```text
crates/tuxmaid-linux  typed Linux providers (procfs, sysfs, commands, XDG)
crates/tuxmaid-core   domain logic, safety, authorization, mutation
crates/tuxmaid-gui    egui desktop views and threading adapters
```

Dependency direction is one-way: GUI → core → linux.

- No Python, Web UI, HTTP server, CLI or TUI.
- No business logic in views.
- No direct destructive calls from a view.
- All destructive work goes through `tuxmaid_core::operations::OperationService`.
- `StagedOperation` binds the reviewed plan, token and typed action together.

## Safety contract

Preserve:

- normal-user execution only
- fail-closed behavior
- exact review plans and single-use tokens
- execution-time revalidation
- whitelist ownership/symlink checks
- descriptor-anchored deletion
- exclusive, non-overwriting Trash moves
- restore collision refusal
- PID plus start-time identity
- manager-first application/runtime removal
- no auto-escalation from SIGTERM to SIGKILL
- audit logging

Do not add a broad recursive fallback after a manager command fails.

## Change discipline

- Work in small stages.
- Run focused tests after each stage.
- Do not combine a safety refactor with unrelated UI work.
- Do not weaken or delete a failing test until you establish whether the production code or the documented contract is wrong.
- Do not use `#[allow(...)]` to silence Clippy.
- Do not add unsafe code without a narrow safety proof and negative tests.
- New user-visible text must be added to the English/Turkish catalog and rendered through `translate()`.
- New icons belong in `crates/tuxmaid-gui/src/icons.rs`.

## Testing standard

A test must be capable of rejecting incorrect code.

Critical safety changes require this cycle:

1. Correct implementation → pass.
2. Reintroduce the target bug temporarily → failing test.
3. Restore implementation → pass.

Useful mutations include:

- remove an ownership check
- allow a symlinked ancestor
- reuse a review token
- skip plan fingerprint validation
- allow every duplicate copy to be removed
- let SIGTERM escalate to SIGKILL
- accept a changed process start time (reused PID)
- remove the per-group surviving-copy check
- turn a cancelled scan into a successful report
- replace exclusive rename with overwrite-capable rename

Temporary mutations must never remain in committed code.

Use focused integration tests with temporary directories. Do not execute destructive operations
against real user data.

### Where each kind of test runs

| Kind | Environment | Script |
|---|---|---|
| Unit and fixture integration tests | host, or bubblewrap with an empty `/home` | `cargo test`, `scripts/test-isolated.sh` |
| Real filesystems (ext4, Btrfs, XFS, vfat, tmpfs, ramfs, bind mounts, second user) | disposable Arch VM | `scripts/test-filesystems.sh` |
| Btrfs/Snapper helper verbs | disposable Arch VM | `scripts/test-snapshots.sh` |
| systemd, polkit phases, root helper | disposable Arch VM | `scripts/test-system-services.sh` |
| Build, tests and package-manager checks per distribution | unprivileged containers | `scripts/test-distros.sh` |
| Package builds and install/upgrade/uninstall | unprivileged containers | `scripts/build-packages.sh`, `scripts/test-packages.sh` |
| Desktop sessions and graphical polkit agents | disposable desktop VMs | `scripts/test-vm-desktop.sh` |

Host protection is mandatory: read "Host protection (P0)" in [AGENTS.md](AGENTS.md) before
writing or running any script. Never share the host's `/dev`, cgroup tree or namespaces with a
test, never use `losetup` on the host, never clean up resources a test did not create.
`host_isolation_tests` enforces this on every script.

## Required verification

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

For packaging changes:

```sh
./scripts/build-linux.sh
```

Manual smoke test before release:

1. Launch the app as a normal user.
2. Run a read-only scan.
3. Open a review and cancel.
4. Execute one operation against a disposable test file/directory.
5. Confirm the audit record and Trash result.
6. Restore the disposable item from History.

## Documentation

If behavior changes, update at least one of:

- `README.md`
- `SECURITY.md`
- `ARCHITECTURE_DIAGRAM.md`
- `FALLBACK_POLICY.md`
- this file

Do not leave historical architecture documents that describe removed Python/Web/CLI/TUI surfaces.

## Versioning

Use Semantic Versioning. For `0.x`:

- incompatible behavior: increment MINOR and reset PATCH
- compatible fix/feature: increment PATCH for fixes, MINOR for features

Keep `Cargo.toml` and `Cargo.lock` synchronized. Never create or move release tags.

## Pull request summary

Include:

- problem
- why existing behavior is insufficient
- invariants preserved
- safety implications
- tests and mutation proof
- verification commands
- remaining risks

## Linux-specific rules

- Never run destructive tests against your real home, real Trash, real packages or real services.
  Use the isolated/fake home harnesses (they pin `HOME` and every `XDG_*` base directory) or a VM.
- Privileged paths (package removal, service control, hosts file) must be exercised in a disposable
  VM before they are called verified. Mocked tests do not count as Linux integration verification.
- Detect capabilities (running systemd, installed tools, sandbox) instead of branching on the
  distribution name.
- Stacer is GPL-3.0. Do not copy, translate or paraphrase its source; implement from Linux
  interfaces and their documentation.
