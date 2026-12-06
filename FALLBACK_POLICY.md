# TuxMaid fallback policy

Fallbacks are not permission to delete more aggressively. The order is:

1. **Owning manager or native Linux interface** (package manager, systemd D-Bus, freedesktop Trash)
2. **A narrower reviewed operation with its own review token**
3. **Skip / fail closed**

A failed manager command never becomes an arbitrary recursive deletion.

| Area | Primary | Fallback | Decision |
|---|---|---|---|
| Trash moves | freedesktop Trash on the item's own filesystem (home Trash or `$topdir/.Trash-$uid`) | None | `EXDEV`/`EINVAL` or no usable Trash fails closed. Never copy-and-delete, never permanent deletion instead. |
| Trash emptying | Per-entry deletion of the entries listed in the review (plus their `.trashinfo`) | None | Never combined with Trash moves; later entries are untouched. |
| Smart Clean items | Item produced by its scanner | None | Revalidated against that scanner's rule at staging and execution. No external commands. |
| Developer caches | Known download/build cache root of the owning tool | Info only | Stores environments depend on (pnpm, uv, Go modules, Maven, Pub, Podman) show the tool's own clean command. |
| Project artifacts | Move known generated artifact to Trash | None | Marker and artifact name must still match at execution; `build/` and `dist/` also need tool evidence. |
| Browser caches | Disposable cache descendants from the current inventory | None | Persistent site data excluded; browser must be closed. |
| User files | Move selected file to Trash | None | Ownership, scope, symlink ancestors and duplicate-group survival rechecked. |
| Trash recovery | Exclusive restore of the exact item TuxMaid moved | None | Device/inode must match the audit record; destination never overwritten. |
| Process control | SIGTERM via pidfd with PID/start-time identity | Separate SIGKILL review | Never escalates automatically. |
| GPU metrics | Driver interface while the device is awake | Report "asleep"/"unavailable" | Never wakes a suspended GPU deliberately. |
| System package cache | Package manager with authorization (planned) | Report size only | Never deleted directly. |
