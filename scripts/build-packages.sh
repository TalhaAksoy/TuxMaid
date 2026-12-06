#!/bin/sh
# Build distribution packages of one commit in disposable containers and lint them. Nothing is
# installed on this machine and nothing is published; packages land in build/packages/.
#
#   scripts/build-packages.sh              # arch deb rpm, HEAD
#   COMMIT=abc123 scripts/build-packages.sh deb
#
#   arch  makepkg (with check()) + namcap      in archlinux:latest
#   deb   cargo build on Ubuntu 22.04 (oldest supported glibc) + dpkg-deb + lintian
#   rpm   rpmbuild (with %check) + rpmlint       in fedora:latest
#
# The build user is unprivileged in every container. Builds use the distribution's own Rust where
# it is new enough (Arch, Fedora) and rustup's stable toolchain on Ubuntu 22.04.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
commit=$(git rev-parse --short "${COMMIT:-HEAD}")
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
kinds=${*:-arch deb rpm}
out="$root/build/packages"
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
chmod 755 "$work"
tarball="tuxmaid-$version.tar.gz"
git archive --prefix="tuxmaid-$version/" -o "$work/$tarball" "$commit"
sum=$(sha256sum "$work/$tarball" | cut -d' ' -f1)
echo "commit $commit, version $version, source $tarball ($sum)"

status=0
for kind in $kinds; do
    echo "== $kind"
    case "$kind" in
    arch)
        sed "s/^sha256sums=('SKIP')/sha256sums=('$sum')/" packaging/arch/PKGBUILD > "$work/PKGBUILD"
        docker run --rm -v "$work:/work" archlinux:latest sh -eu -c '
            pacman -Syu --noconfirm --needed base-devel rust namcap gcc-libs glibc \
                hicolor-icon-theme libglvnd libx11 libxcursor libxi libxkbcommon libxrandr \
                vulkan-icd-loader wayland >/dev/null 2>&1
            useradd -m builder
            mkdir /home/builder/pkg
            cp /work/PKGBUILD /work/tuxmaid-*.tar.gz /home/builder/pkg/
            chown -R builder: /home/builder/pkg
            setpriv --reuid=builder --regid=builder --init-groups env -i PATH=/usr/bin:/bin \
                HOME=/home/builder sh -eu -c "cd ~/pkg && makepkg --noconfirm 2>&1 | grep -E \"^==>|test result|error\" | tail -n 25"
            echo "-- namcap PKGBUILD"; namcap /home/builder/pkg/PKGBUILD || true
            echo "-- namcap package"; namcap /home/builder/pkg/tuxmaid-*.pkg.tar.zst || true
            cp /home/builder/pkg/tuxmaid-*.pkg.tar.zst /work/
        ' && cp "$work"/tuxmaid-*.pkg.tar.zst "$out/" || status=1
        ;;
    deb)
        docker run --rm -v "$work:/work" -v "$root/packaging:/packaging:ro" ubuntu:22.04 sh -eu -c '
            export DEBIAN_FRONTEND=noninteractive
            apt-get update -qq >/dev/null
            apt-get install -y -qq --no-install-recommends build-essential curl ca-certificates \
                dpkg-dev lintian util-linux >/dev/null 2>&1
            useradd -m builder
            setpriv --reuid=builder --regid=builder --init-groups env -i PATH=/usr/bin:/bin \
                HOME=/home/builder sh -eu -c "
                cd \$HOME
                curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal >/dev/null 2>&1
                . \$HOME/.cargo/env
                tar -xzf /work/tuxmaid-*.tar.gz
                cd tuxmaid-*/
                cargo build --release --locked -q -p tuxmaid-gui -p tuxmaid-helper
            "
            src=$(ls -d /home/builder/tuxmaid-*/)
            version=$(sed -n "s/^version = \"\(.*\)\"/\1/p" "$src/Cargo.toml" | head -n 1)
            pkg=/tmp/tuxmaid_${version}_amd64
            install -Dm755 "$src/target/release/tuxmaid" "$pkg/usr/bin/tuxmaid"
            install -Dm755 "$src/target/release/tuxmaid-helper" "$pkg/usr/lib/tuxmaid/tuxmaid-helper"
            install -Dm644 "$src/packaging/linux/io.devopen.tuxmaid.policy" "$pkg/usr/share/polkit-1/actions/io.devopen.tuxmaid.policy"
            install -Dm644 "$src/packaging/linux/io.devopen.tuxmaid.desktop" "$pkg/usr/share/applications/io.devopen.tuxmaid.desktop"
            install -Dm644 "$src/packaging/linux/io.devopen.tuxmaid.metainfo.xml" "$pkg/usr/share/metainfo/io.devopen.tuxmaid.metainfo.xml"
            install -Dm644 "$src/packaging/icons/io.devopen.tuxmaid.svg" "$pkg/usr/share/icons/hicolor/scalable/apps/io.devopen.tuxmaid.svg"
            for size in 32 48 64 128 256 512; do
                install -Dm644 "$src/packaging/icons/io.devopen.tuxmaid-$size.png" "$pkg/usr/share/icons/hicolor/${size}x${size}/apps/io.devopen.tuxmaid.png"
            done
            install -Dm644 /packaging/deb/copyright "$pkg/usr/share/doc/tuxmaid/copyright"
            gzip -9n -c /packaging/deb/changelog > /tmp/changelog.gz
            install -Dm644 /tmp/changelog.gz "$pkg/usr/share/doc/tuxmaid/changelog.Debian.gz"
            strip --strip-unneeded "$pkg/usr/bin/tuxmaid" "$pkg/usr/lib/tuxmaid/tuxmaid-helper"
            mkdir -p "$pkg/DEBIAN"
            size=$(du -sk --exclude=DEBIAN "$pkg" | cut -f1)
            sed -e "s/@VERSION@/$version-1/" -e "s/@SIZE@/$size/" /packaging/deb/control > "$pkg/DEBIAN/control"
            dpkg-deb --build --root-owner-group "$pkg" >/dev/null
            echo "-- lintian"; lintian --no-tag-display-limit "$pkg.deb" || true
            dpkg-deb --info "$pkg.deb" | sed -n "/Package:/,\$p"
            cp "$pkg.deb" /work/
        ' && cp "$work"/tuxmaid_*.deb "$out/" || status=1
        ;;
    rpm)
        docker run --rm -v "$work:/work" -v "$root/packaging:/packaging:ro" fedora:latest sh -eu -c '
            dnf install -y -q rpm-build rpmlint rust cargo gcc util-linux >/dev/null 2>&1
            echo "rustc: $(rustc --version)"
            useradd -m builder
            setpriv --reuid=builder --regid=builder --init-groups env -i PATH=/usr/bin:/bin \
                HOME=/home/builder sh -eu -c "
                mkdir -p \$HOME/rpmbuild/SOURCES \$HOME/rpmbuild/SPECS
                cp /work/tuxmaid-*.tar.gz \$HOME/rpmbuild/SOURCES/
                cp /packaging/rpm/tuxmaid.spec \$HOME/rpmbuild/SPECS/
                rpmbuild -ba \$HOME/rpmbuild/SPECS/tuxmaid.spec 2>&1 | grep -E \"^(Wrote|error|RPM build)|test result\" | tail -n 25
            "
            echo "-- rpmlint"; rpmlint /home/builder/rpmbuild/RPMS/x86_64/tuxmaid-*.rpm /packaging/rpm/tuxmaid.spec || true
            cp /home/builder/rpmbuild/RPMS/x86_64/tuxmaid-*.rpm /work/
        ' && cp "$work"/tuxmaid-*.rpm "$out/" || status=1
        ;;
    *)
        echo "unknown package kind $kind" >&2
        status=2
        ;;
    esac
done
ls -l "$out"
exit $status
