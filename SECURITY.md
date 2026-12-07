# TuxMaid security model

TuxMaid is destructive software. A cleanup candidate is never sufficient authorization to delete
a path, signal a process or change the system.

## Reporting a vulnerability

Do not open a public issue for a security problem. Report it through GitHub Security Advisories
on `TalhaAksoy/TuxMaid`. Include the TuxMaid version, distribution, desktop/session type, impact
and the smallest reproduction you can provide.

## Execution invariants

1. The application refuses to run with uid or euid 0.
2. Every mutation is staged as an exact review plan before execution.
3. Review tokens are HMAC-SHA256 signed, plan-fingerprint-bound, scope-generation-bound, valid for
   five minutes and single-use. A rescan of a scope invalidates its tokens.
4. The token and the typed operation are stored together in core; the UI cannot substitute
   another action.
5. Targets are revalidated against the rule of the scanner that produced them, at staging and
   immediately before execution.
6. Symlinked ancestors and non-user-owned targets are rejected; an ancestor that cannot be
   inspected fails closed.
7. Deletion walks with `openat(O_NOFOLLOW | O_DIRECTORY | O_CLOEXEC)` descriptors, compares
   device, inode, owner and type of every directory it enters and never crosses a filesystem
   boundary. A folder removed permanently is removed entry by entry, and only the entries the
   review recorded (inode and birth time under their reviewed parent folder and name): each name
   is moved to a private name, checked there, and only the recorded object is removed. Entries
   added or replaced after the review are kept and reported; the removal of a folder is never
   presented as atomic. A filesystem without birth times refuses permanent folder removal.
8. Trash moves reserve `info/<name>.trashinfo` with `O_CREAT | O_EXCL | O_NOFOLLOW` and rename with
   `renameat2(RENAME_NOREPLACE)`; restores use the same exclusive rename and never overwrite.
9. Source/destination identity is verified after every move.
10. Failures and skipped targets are written to the audit log; an operation does not start if its
    audit record cannot be written.
11. External programs: absolute path from fixed system directories, no shell, cleared environment,
    timeout, output cap. No arbitrary command execution exists anywhere in the product.

## Protected scopes

Never deletion targets:

- System roots: `/`, `/bin`, `/boot`, `/dev`, `/efi`, `/etc`, `/home`, `/lib*`, `/media`, `/mnt`,
  `/nix`, `/opt`, `/proc`, `/root`, `/run`, `/sbin`, `/snap`, `/srv`, `/sys`, `/tmp`, `/usr`,
  `/var`, `/var/tmp`, `/var/cache`, `/var/lib`, `/var/log`.
- The home directory itself and the XDG user directories (Desktop, Downloads, Documents, …) as
  whole folders.
- Credentials, keys, history and wallets: `~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.kube`, `~/.docker`,
  `~/.azure`, `~/.gcloud`, `~/.password-store`, `~/.local/share/keyrings`, `~/.pki`, `~/.netrc`,
  `~/.npmrc`, `~/.pypirc`, `~/.git-credentials`, `~/.gitconfig`, `~/.vault-token`, shell histories
  and profiles, Cargo/Gradle/Maven credentials, wallet directories, VM stores (`~/.lima`,
  `~/.colima`, `~/.minikube`, `VirtualBox VMs`, `~/.vagrant.d`), `~/.ollama`, `~/.wine`.
- Application data and settings: `$XDG_CONFIG_HOME`, `$XDG_DATA_HOME`, `$XDG_STATE_HOME`,
  `~/.mozilla`, `~/.thunderbird`, `~/.var/app` (Flatpak), `~/snap`, except exact disposable cache
  leaves of Chromium-family browsers and listed Electron applications.
- Credential files anywhere (`.kdbx`, `.kdb`, `.keystore`, `.jks`, `.p12`, `.pfx`, `.ovpn`,
  `wallet.dat`) are never user-file cleanup candidates.
- TuxMaid's own config and state directories, and the Trash itself (it is emptied only per
  reviewed entry).
- Browser cookies, sessions, history, logins, local storage, IndexedDB and service workers.

Protection comparisons ignore letter case (a differently cased spelling can only be refused);
allow-root matching is exact.

## Cleanup rules

- `RemoveChildren` roots must be user-owned real directories; a whitelist rule that matches any
  descendant blocks the whole item before anything is deleted (point-in-time preflight).
- Temporary files: only user-owned entries of `/tmp` and `/var/tmp` older than three days that no
  process of the user has open (file descriptor or working directory), excluding session sockets,
  credential caches (`krb5cc*`), agent sockets, locks and PID files.
- Duplicate cleanup keeps at least one copy of every group; selected copies and a kept copy are
  re-hashed right before any move.
- User files (analyzer, duplicates, large files, downloads) move to the Trash only, behind an
  explicit opt-in.
- Smart Clean runs no external commands. System package caches are reported, not cleaned, until
  the package-manager module provides a reviewed, authorized route.

## Process safety

- Root-owned, other users', kernel, session/display/authentication processes and TuxMaid's own
  ancestors are refused.
- Identity is PID + start time (clock ticks). Signals are sent through a pidfd opened before the
  identity is re-checked, so a reused PID is never signalled.
- Graceful stop sends SIGTERM only and never escalates. Force stop is a separate review with an
  explicit opt-in.

## Privilege

The GUI never runs as root. Privileged operations (package removal, system service control, the
hosts file) are not implemented yet; when they are, they will use systemd's D-Bus API with Polkit
or a minimal helper with a typed, allowlisted request interface that re-derives and revalidates
the operation itself — never `sudo`/`pkexec` with arbitrary commands.

## Graphics

On hybrid laptops TuxMaid hides an offload NVIDIA GPU from its own renderer, so its window does not
use the discrete GPU, and it reads GPU metrics only while the device is already awake. That a
sleeping discrete GPU actually stays asleep has not been observed yet: on the test machine it was
already awake because of other programs ([PERFORMANCE](docs/PERFORMANCE.md)).

## Known limitations

- No third-party cleaner can prove the semantics of every application's private cache. Review
  targets, keep backups, and add whitelist rules for data you cannot regenerate.
- The temporary-file in-use check sees only the current user's processes.
- A name re-check before `unlinkat` narrows but does not eliminate a rename race inside a directory
  the attacker already owns.
