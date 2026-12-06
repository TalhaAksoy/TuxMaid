# Release readiness — 2026-12-06

**Overall verdict: NOT BETA READY.** TuxMaid 0.1.0-dev is a developer preview (alpha). It is safe to
try on disposable data and on the verified configuration below. It is not ready for general users.

## Verdict rules

- **BETA READY** needs every one of these to be verified on that distribution: the destructive
  workflows, the failure scenarios, and the privileged (polkit) workflows with a real interactive
  agent on a real desktop or VM. No open medium-severity finding may remain.
- **ALPHA** means the build and tests pass there and the safety model was exercised, but at least
  one BETA condition is unverified.
- **NOT READY** means the build or tests fail there, or it was never run there.

"Verified" in this document means it was run. Anything else is listed as unverified.

## Per-distribution verdicts

| Distribution | Build | Automated tests | Package inventory (real DB) | GUI on a real session | Privileged (polkit) | Verdict |
|---|---|---|---|---|---|---|
| CachyOS (Arch-based), KDE Plasma Wayland — reference machine | ✅ | ✅ host + bubblewrap | ✅ pacman | ✅ all tabs, both themes, both languages | ⚠️ container only (no-agent/deny/allow); no interactive agent | **ALPHA** |
| Arch Linux (container) | ✅ container + makepkg | ✅ container + `check()` | ✅ pacman | ❌ not run | ⚠️ systemd + polkit container (no agent / deny / allow) | **ALPHA** |
| Ubuntu 24.04 LTS | ✅ CI + container | ✅ CI + container | ✅ dpkg | ❌ not run | ❌ not run | **ALPHA (build/tests only)** |
| Ubuntu 22.04 LTS | ✅ CI + container | ✅ CI + container | ✅ dpkg | ❌ not run | ❌ not run | **ALPHA (build/tests only)** |
| Debian 12, Fedora, openSUSE Tumbleweed / Leap 15.6 | ✅ container (Fedora also rpmbuild) | ✅ container | ✅ dpkg / rpm | ❌ not run | ❌ not run | **ALPHA (build/tests only)** |
| Any distribution on X11, GNOME, Cinnamon, XFCE | — | — | — | ❌ not run | ❌ not run | **NOT TESTED** |
| ARM64 | ❌ not built | — | — | — | — | **NOT TESTED** |

## What blocks BETA READY

1. **Polkit with a real interactive agent.** On this KDE desktop the SMART self-test has gone
   through the real agent both ways. Unanswered: cancelled at the timeout, nothing started.
   Approved: the test ran to `success`. Still not run: a wrong password, and system-service changes
   with a real agent (containers covered no-agent, deny and allow for those).
2. **Graphical sessions beyond KDE Wayland on the reference machine.** At least GNOME Wayland, an
   X11 session, and one non-Arch distribution, each run by a person on disposable data.
3. **Package mutations.** Reviewed removal and cache cleaning are not implemented. Nothing should
   be advertised as a "package manager" until they exist and are verified.
4. **Open low-severity findings** in [SECURITY_AUDIT](SECURITY_AUDIT.md): F2b, F4, F5, F7b, A6, A7.
   None of them hides a destructive change; each needs a decision (fix or accept).
5. **Packaging.** A PKGBUILD, `.deb` and `.rpm` now build, pass their linters (no errors) and run
   the test suite during the build. None has been installed on a real system or published. AppImage
   and Flatpak are not built, and the Debian maintainer address is a placeholder.
6. **Accessibility.** AccessKit is compiled in, but no screen reader has been run against TuxMaid.

## What is in good shape

- Every medium-severity finding of the independent review was reproduced, fixed and
  regression-tested.
- Failure scenarios were run against real filesystems and processes: crash (SIGKILL at
  progress-driven points), ENOSPC, EACCES, concurrency, corrupt metadata, cross-filesystem, bind
  mounts, subvolumes, stale reviews.
- `cargo deny check` passes with no ignored advisory. CI is green on Ubuntu 24.04 and 22.04.
- No release, tag or package was published.
