# TuxMaid architecture

TuxMaid is a three-crate Rust workspace. The desktop application is the only product surface.

```text
┌──────────────────────────────────────────────────────────────────────┐
│                    tuxmaid-gui  (egui / eframe on wgpu)              │
│ sidebar · views · review modal · bounded worker channel · settings   │
│ renderer.rs: low-power adapter, keeps a sleeping dGPU out of the app │
└────────────────────────────────┬─────────────────────────────────────┘
                                 │ typed calls, typed actions
┌────────────────────────────────▼─────────────────────────────────────┐
│                           tuxmaid-core                               │
│ operations ─ review (HMAC single-use tokens) ─ cleaner ─ recovery    │
│     │             │                    │            │                │
│     ├ scanner     ├ safety (policy)    ├ fs_ops     ├ reporting      │
│     ├ purge       ├ config (whitelist) ├ trash (freedesktop)         │
│     ├ developer / duplicates / large files / downloads / analyzer    │
│     ├ browser_storage · health (warnings from measured values)       │
│     └ memory (process sampler, verified termination)                  │
└────────────────────────────────┬─────────────────────────────────────┘
                                 │
┌────────────────────────────────▼─────────────────────────────────────┐
│                          tuxmaid-linux (no policy)                   │
│ command (shell-free runner) · procfs · process (pidfd) · gpu (DRM)   │
│ host (os-release, uname, session, capabilities) · xdg (+ user-dirs)  │
│ monitor (rates) · cpu · sensors (hwmon) · power · storage · dmi      │
└──────────────────────────────────────────────────────────────────────┘
```

## Dependency direction

`tuxmaid-gui` → `tuxmaid-core` → `tuxmaid-linux`. Core never imports GUI code; the Linux crate
imports neither. Views render state and return typed actions; they perform no mutation.

## Mutation lifecycle

```text
Discover → Classify (category, risk, size, recoverability)
  → Validate (lexical, protected roots, allow-roots, owner, whitelist, symlink ancestors)
  → Build exact ReviewPlan → issue plan-bound, single-use token (5 min)
  → User reviews; extra opt-in for user data / permanent deletion / SIGKILL
  → Consume token → revalidate every target against its scanner's rule
  → Execute through descriptor-anchored, no-follow operations
  → Verify post-conditions (identity of moved object, source gone)
  → Append item and summary records to the audit log
```

`OperationService` is the only destructive entry point the GUI uses. A `StagedOperation` owns the
plan, the token and the typed action together, so the GUI cannot substitute another action after
review.

## Linux specifics

- **Trash** (`core/src/trash.rs`): freedesktop.org Trash 1.0. Home Trash in `$XDG_DATA_HOME/Trash`;
  other filesystems use `$topdir/.Trash/$uid` (sticky, admin-provided) or `$topdir/.Trash-$uid`.
  Name reservation by `O_EXCL` creation of `info/<name>.trashinfo`, then
  `renameat2(RENAME_NOREPLACE)` into `files/`. Btrfs subvolumes have their own device number, so an
  item on a subvolume without a usable Trash is refused rather than moved across subvolumes.
- **Processes** (`linux/src/process.rs`, `core/src/memory.rs`): identity is PID + start time in
  clock ticks; signals go through `pidfd_open` + `pidfd_send_signal`, so a PID reused between the
  check and the signal is never signalled. Session, display and authentication processes, kernel
  threads, other users' processes and TuxMaid's own ancestors are protected.
- **Commands** (`linux/src/command.rs`): absolute programs from fixed system directories only,
  argument vectors (no shell), `env_clear` + `LC_ALL=C`, own process group, timeout, capped output.
- **GPU** (`linux/src/gpu.rs`): DRM enumeration; metrics only when `power/runtime_status` says the
  device is awake. `gui/src/renderer.rs` hides an offload NVIDIA GPU from TuxMaid's own renderer.
- **XDG** (`linux/src/xdg.rs`): base directories (absolute values only) and `user-dirs.dirs`.

## UI threading

Scans and operations run on worker threads. One bounded channel (capacity 256) returns typed
messages; the render loop drains at most 64 per frame. Long work never runs on the render thread.
That includes staging a review that records whole folders (Smart Clean, Developer Storage, Browser
Privacy): it runs on a worker with a cancellation token, a "Preparing the review…" dialog with
Cancel appears after 150 ms, and a cancelled preparation, or one whose list was rescanned
meanwhile, is dropped without a review and without a token.
The process sampler and the live monitor run only while their tabs are visible. The monitor keeps
fixed 120-point histories (`gui/src/monitoring.rs`); GPU queries run on their own clock (5 s
floor, backing off to 60 s while an awake GPU is idle) and never on a suspended GPU.

## Data layout

- `$XDG_CONFIG_HOME/tuxmaid/{settings.json,whitelist}`
- `$XDG_STATE_HOME/tuxmaid/operations.jsonl` (0600, no-follow)
- freedesktop.org Trash

TuxMaid's own config and state directories are protected from every cleanup.
