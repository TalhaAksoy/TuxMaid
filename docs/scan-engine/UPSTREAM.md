# Upstream traversal research (source code, 2026-12-09)

Shallow clones, read from source; no code was copied into TuxMaid.

| Project | Commit | License | Parallel | Opens directories | Anchored to parent fd | Mount boundary |
|---|---|---|---|---|---|---|
| sharkdp/fd | 5c8c8050820e7d52294023dacbf1b93b8be119ca | MIT OR Apache-2.0 | yes, through `ignore::WalkParallel` | by full path | no | `same_file_system` passed to ignore |
| BurntSushi/ripgrep, crate `ignore` | 3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f | Unlicense OR MIT | scoped threads, per-thread crossbeam LIFO deques with stealing | `fs::read_dir(path)` (walk.rs:1660) | no | `st_dev` of each directory's path (walk.rs:2233-2244) |
| BurntSushi/walkdir | bb6dbca7b471660a19899fb28f391ac8dbc686f5 (3.1.0) | Unlicense OR MIT | no | `openat(parent, name, O_NOFOLLOW\|O_DIRECTORY)` (os/unix/dir.rs:146-162), getdents64 (os/linux/dir.rs:345) | yes, `max_open` bounds held fds | `fstat` of the opened fd |
| Byron/jwalk | a5b1ea634fcacee06f7ef6e9411e0cfecfccb128 | MIT | rayon, unbounded channels, strict depth-first output ordering | `fs::read_dir(path)` (lib.rs:451) | no | none |

## What TuxMaid takes from them (as engineering ideas, implemented independently)

- **ignore / fd**: a fixed set of scoped worker threads; work stays local (LIFO, depth-first) and
  idle workers take work from others; termination when the count of active workers reaches zero
  (walk.rs:2011-2037); an atomic quit flag checked before every item (walk.rs:1994-1998);
  results handed over in batches of up to 256 through a channel bounded to 2 × threads
  (fd walk.rs:79-120, 447-455, 621). fd's default thread count is
  `available_parallelism().min(64)` and ignore's `min(12)` (fd cli.rs:809-821, ignore walk.rs:1581).
- **walkdir 3**: open each child relative to its parent's descriptor with `O_NOFOLLOW`, read
  with getdents into a reused buffer, bound the descriptors that are held open.
- **all**: the entry type comes from `d_type`; a `DT_UNKNOWN` needs a stat.

## Why none of them is the backend

The Storage Treemap's walk opens every directory from its parent's descriptor with
`O_NOFOLLOW` and compares the opened directory's identity, so a directory replaced by a symlink
or another directory during the walk is refused instead of followed. ignore (and so fd) and
jwalk open by full path; walkdir 3 is anchored but single-threaded and not yet the version this
workspace locks (2.5). They are measured as references; the engine is a bounded pool over
TuxMaid's own `AnchoredDirectory`.
