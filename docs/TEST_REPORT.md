# Test report

Results below come from actual runs on the reference system in `docs/PERFORMANCE.md`.

## Quality gate — 2026-12-06

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass (no warnings) |
| `cargo test --workspace` | **368 passed, 0 failed, 0 ignored** (later runs in this report add tests) |
| `cargo deny check` | not run locally (tool not installed). First CI run found: wildcard path deps (fixed: versions + `allow-wildcard-paths`), `chrono` unmaintained RUSTSEC-2026-0543 (fixed: replaced by a libc `gmtime_r`/`localtime_r` formatter), `quick-xml` 0.30 RUSTSEC-2026-0194/0195 via eframe→AccessKit AT-SPI (documented ignore; needs an eframe upgrade) |
| GitHub Actions (first run) | ubuntu-24.04: full gate **passed**; ubuntu-22.04: build and tests passed, desktop entry rejected (`SingleMainWindow` unknown to its validator — removed) |
| Real systemd D-Bus mutation | **pass** — transient `--user` unit created with `systemd-run`, restarted and stopped through TuxMaid's `busctl` path, nothing left behind (`systemd_user_unit_tests`) |
| UDisks2 SMART read (NVMe, no root) | **pass** on two real NVMe drives; ATA path unverified (no SATA hardware) |
| `scripts/build-linux.sh` | pass; archive checksum verified with `sha256sum -c` |
| `install.sh` / `uninstall.sh --purge-data` | pass with `PREFIX`, `HOME` and `XDG_*` in a scratch directory; uninstall leaves only the regenerated desktop/icon caches |
| `cargo build --release --workspace` | pass |
| `desktop-file-validate packaging/linux/io.devopen.tuxmaid.desktop` | pass |
| `appstreamcli validate --no-net packaging/linux/io.devopen.tuxmaid.metainfo.xml` | pass |

### Suites

| Crate / binary | Tests | Notes |
|---|---|---|
| tuxmaid-linux (unit) | 57+ | procfs/sysfs/os-release/mountinfo/smi parsers on fixtures; shell-free runner (no interpolation, minimal env, timeout, cancellation, output cap); pidfd signalling with real child processes incl. PID-reuse refusal; DRM/hwmon/power/zram/DMI fixtures; GPU never queried while suspended |
| tuxmaid-core (unit) | 67 | safety tables, freedesktop Trash encoding/reservation/mount-top rule, health thresholds, process service, scanner rules, i18n |
| tuxmaid-core integration | 117 in 12 binaries | ported MacMaid safety suite + new `trash_tests`; every destructive test runs in an isolated child process with `HOME` and all `XDG_*_HOME` pinned inside a disposable fixture |
| tuxmaid-gui (unit + integration) | 39 + 7 binaries | headless egui rendering of every view in both themes and languages, review modal (Enter never confirms, opt-in gating, token expiry), layout geometry, packaging invariants, i18n source scan |

### Safety-relevant tests (selection)

- Trash: same-name items never overwrite (`name`, `name.2`); a stale `.trashinfo` reservation is
  skipped and left intact; an orphan in `files/` is protected by `RENAME_NOREPLACE`; symlinked
  Trash/data-home directories fail closed; restore never overwrites, removes only its own
  `.trashinfo`; restore sources must be direct children of a Trash `files/` at a mount top.
- Paths: symlinked ancestors, `..` traversal, foreign owners, protected roots in any letter case,
  credential stores (`.kdbx`, `.p12`, `wallet.dat`, …) refused by every validator, including in a
  Downloads folder outside `$HOME`.
- Tokens: stale generation, changed plan, reuse, expiry, missing opt-in.
- Processes: PID reuse (changed start time) never signalled; SIGTERM never escalates; protected
  session processes refused even with an exact identity.
- Duplicates: every group keeps a copy; content re-verified before moving.
- Commands: Smart Clean refuses every command item; a planted marker command never runs.

### Tests removed with macOS-only features

App Uninstaller (5 tests: fake bundle, unmanaged app, pkg-owned app, Homebrew claim, direct
uninstall), Homebrew `brew cleanup` allowlist, GitHub release-page opener, App Uninstaller layout
geometry (3) and its click test, Health & Doctor rendering, AppKit icon tests, App Uninstaller
gate tests. Each feature was removed from the product; its Linux replacement gets its own tests.

### Bugs found by the port and fixed

1. Credential stores in a Downloads folder outside `$HOME` were accepted (`has_protected_component`).
2. `.Trash-$uid/files` anywhere inside a filesystem was accepted as a restore source (now requires a mount top).
3. Large & Old Files listed credential stores (now skipped).
4. Smart Downloads ignored `xdg-user-dirs` (now uses the configured Downloads folder).
5. Any depth below `/tmp` passed deletion validation (now only direct children).
6. Duplicate keeper preference ignored `xdg-user-dirs`; setuptools build fingerprint was macOS-only.

## Manual verification on the reference system

| Check | Result |
|---|---|
| Launch on KDE Wayland, renderer on Intel iGPU, no NVIDIA fd/library | pass |
| Smart Clean read-only scan of the real home (caches, thumbnails, browser, AUR helper caches) | pass (results shown, nothing deleted) |
| All 14 tabs render real host data (dark/English; Dashboard, Monitor, Hardware also light/Turkish; Dashboard at 960×640) | pass (captures in `build/ui-captures/`, not committed) |
| GPU monitoring leaves an **idle** dGPU free to suspend | **unverified** — the dGPU stayed `active` throughout because another client held it; the never-query-when-suspended rule is unit-tested on fixtures only |
| Settings capability detection | pass |
| Scan → review → **execute** on disposable data through the GUI | **not performed manually**; covered by isolated integration tests only |
| X11, GNOME, other distributions | **not performed** |
| Privileged operations | **not implemented** |
