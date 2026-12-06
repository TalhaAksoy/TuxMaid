# Packaging

`scripts/build-packages.sh` builds and lints these in disposable containers (nothing is
installed on the build machine and nothing is published):

| Directory | Format | Built in | Linted with |
|---|---|---|---|
| `arch/PKGBUILD` | Arch Linux package (`makepkg`, runs the test suite in `check()`) | `archlinux:latest` | namcap |
| `deb/` | Debian/Ubuntu `.deb` (binary built on Ubuntu 22.04 for the oldest supported glibc) | `ubuntu:22.04` | lintian |
| `rpm/tuxmaid.spec` | Fedora RPM (runs the test suite in `%check`) | `fedora:latest` | rpmlint |
| `linux/` | desktop entry and AppStream metadata shared by all formats | — | `desktop-file-validate`, `appstreamcli` |

Before anything is published:

- `deb/control` and `deb/changelog` carry the placeholder maintainer address
  `maintainer@devopen.invalid` (the reserved `.invalid` domain). Replace it with a real one.
- `source` in the PKGBUILD and `Source0` in the spec point at a local `git archive` tarball,
  because no release exists. Point them at the published release tarball and its checksum.
- AppImage and Flatpak are not built yet.
