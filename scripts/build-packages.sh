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
#   appimage  cargo build on Ubuntu 22.04 + appimagetool (pinned release, checksum verified)
#   archive   cargo build on Ubuntu 22.04 + a tarball with install.sh / uninstall.sh
#
# The AppImage and the archive's unprivileged part run without installation. System changes
# need the helper at /usr/lib/tuxmaid and the polkit policy, which only a package or the
# archive's install.sh (run as root by the user) puts in place.
#
# The build user is unprivileged in every container. Builds use the distribution's own Rust where
# it is new enough (Arch, Fedora) and rustup's stable toolchain on Ubuntu 22.04.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
commit=$(git rev-parse --short "${COMMIT:-HEAD}")
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
kinds=${*:-arch deb rpm appimage archive}
out="$root/build/packages"
mkdir -p "$out"
work=$(mktemp -d)
# Only this run's directory and its one named container are removed, also when interrupted.
trap 'rm -rf "$work"; docker rm -f "tuxmaid-build-$$" >/dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM HUP
chmod 755 "$work"
tarball="tuxmaid-$version.tar.gz"
git archive --prefix="tuxmaid-$version/" -o "$work/$tarball" "$commit"
sum=$(sha256sum "$work/$tarball" | cut -d' ' -f1)
echo "commit $commit, version $version, source $tarball ($sum)"
# The test and acceptance VMs record which commit the packages they install were built from.
printf 'commit=%s version=%s\n' "$(git rev-parse "${COMMIT:-HEAD}")" "$version" > "$out/BUILD-INFO"

status=0
for kind in $kinds; do
    echo "== $kind"
    case "$kind" in
    arch)
        sed "s/^sha256sums=('SKIP')/sha256sums=('$sum')/" packaging/arch/PKGBUILD > "$work/PKGBUILD"
        docker run --rm --init --name "tuxmaid-build-$$" -v "$work:/work" archlinux:latest sh -eu -c '
            pacman -Syu --noconfirm --needed base-devel rust namcap gcc-libs glibc \
                hicolor-icon-theme polkit libglvnd libx11 libxcursor libxi libxkbcommon libxkbcommon-x11 libxrandr \
                vulkan-icd-loader wayland >/dev/null 2>&1
            useradd -m builder
            mkdir /home/builder/pkg
            cp /work/PKGBUILD /work/tuxmaid-*.tar.gz /home/builder/pkg/
            chown -R builder: /home/builder/pkg
            setpriv --reuid=builder --regid=builder --init-groups env -i PATH=/usr/bin:/bin \
                HOME=/home/builder PACKAGER="DevOpen.io <contact@devopen.io>" sh -eu -c "cd ~/pkg && makepkg --noconfirm 2>&1 | grep -E \"^==>|test result|error\" | tail -n 25"
            echo "-- namcap PKGBUILD"; namcap /home/builder/pkg/PKGBUILD || true
            echo "-- namcap package"; namcap /home/builder/pkg/tuxmaid-*.pkg.tar.zst || true
            cp /home/builder/pkg/tuxmaid-*.pkg.tar.zst /work/
        ' && cp "$work"/tuxmaid-*.pkg.tar.zst "$out/" || status=1
        ;;
    deb)
        docker run --rm --init --name "tuxmaid-build-$$" -v "$work:/work" -v "$root/packaging:/packaging:ro" ubuntu:22.04 sh -eu -c '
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
            # Debian sorts "~" before everything, so 0.1.0~beta.1 comes before the stable 0.1.0.
            deb_version=$(echo "$version" | sed "s/-/~/")
            sed -e "s/@VERSION@/$deb_version-1/" -e "s/@SIZE@/$size/" /packaging/deb/control > "$pkg/DEBIAN/control"
            dpkg-deb --build --root-owner-group "$pkg" >/dev/null
            echo "-- lintian"; lintian --no-tag-display-limit "$pkg.deb" || true
            dpkg-deb --info "$pkg.deb" | sed -n "/Package:/,\$p"
            cp "$pkg.deb" /work/
        ' && cp "$work"/tuxmaid_*.deb "$out/" || status=1
        ;;
    rpm)
        docker run --rm --init --name "tuxmaid-build-$$" -v "$work:/work" -v "$root/packaging:/packaging:ro" fedora:latest sh -eu -c '
            dnf install -y -q rpm-build rpmlint rust cargo gcc util-linux >/dev/null 2>&1
            echo "rustc: $(rustc --version)"
            useradd -m builder
            setpriv --reuid=builder --regid=builder --init-groups env -i PATH=/usr/bin:/bin \
                HOME=/home/builder sh -eu -c "
                mkdir -p \$HOME/rpmbuild/SOURCES \$HOME/rpmbuild/SPECS
                cp /work/tuxmaid-*.tar.gz \$HOME/rpmbuild/SOURCES/
                cp /packaging/rpm/tuxmaid.spec \$HOME/rpmbuild/SPECS/
                rpmbuild -ba \$HOME/rpmbuild/SPECS/tuxmaid.spec 2>&1 | grep -E \"^(Wrote|error|RPM build)|test result|panicked|^thread|FAILED\" | tail -n 40
            "
            echo "-- rpmlint"; rpmlint /home/builder/rpmbuild/RPMS/x86_64/tuxmaid-*.rpm /packaging/rpm/tuxmaid.spec || true
            cp /home/builder/rpmbuild/RPMS/x86_64/tuxmaid-*.rpm /work/
        ' && cp "$work"/tuxmaid-*.rpm "$out/" || status=1
        ;;
    appimage|archive)
        docker run --rm --init --name "tuxmaid-build-$$" -e KIND="$kind" -v "$work:/work" ubuntu:22.04 sh -eu -c '
            export DEBIAN_FRONTEND=noninteractive
            apt-get update -qq >/dev/null
            apt-get install -y -qq --no-install-recommends build-essential curl ca-certificates \
                file desktop-file-utils util-linux >/dev/null 2>&1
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
            strip --strip-unneeded "$src/target/release/tuxmaid" "$src/target/release/tuxmaid-helper"
            echo "glibc floor: $(objdump -T "$src/target/release/tuxmaid" | grep -o "GLIBC_[0-9.]*" | sort -Vu | tail -n 1)"
            if [ "$KIND" = appimage ]; then
                tool=/tmp/appimagetool
                curl -fsSL -o $tool https://github.com/AppImage/appimagetool/releases/download/1.9.0/appimagetool-x86_64.AppImage
                echo "appimagetool sha256: $(sha256sum $tool | cut -d" " -f1)"
                # GitHub publishes no digest for this 2024 asset: the value is pinned from the first
                # download (trust on first use) so a changed file is refused.
                echo "46fdd785094c7f6e545b61afcfb0f3d98d8eab243f644b4b17698c01d06083d1  $tool" | sha256sum -c -
                chmod 755 $tool
                # The AppImage runtime, pinned to a release whose digest GitHub publishes, so
                # appimagetool never fetches the moving "continuous" runtime.
                runtime=/tmp/runtime-x86_64
                curl -fsSL -o $runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
                echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $runtime" | sha256sum -c -
                app=/tmp/TuxMaid.AppDir
                install -Dm755 "$src/target/release/tuxmaid" "$app/usr/bin/tuxmaid"
                install -Dm644 "$src/packaging/linux/io.devopen.tuxmaid.desktop" "$app/usr/share/applications/io.devopen.tuxmaid.desktop"
                install -Dm644 "$src/packaging/linux/io.devopen.tuxmaid.metainfo.xml" "$app/usr/share/metainfo/io.devopen.tuxmaid.appdata.xml"
                install -Dm644 "$src/packaging/icons/io.devopen.tuxmaid-256.png" "$app/usr/share/icons/hicolor/256x256/apps/io.devopen.tuxmaid.png"
                cp "$app/usr/share/applications/io.devopen.tuxmaid.desktop" "$app/"
                cp "$src/packaging/icons/io.devopen.tuxmaid-256.png" "$app/io.devopen.tuxmaid.png"
                ln -s usr/bin/tuxmaid "$app/AppRun"
                desktop-file-validate "$app/io.devopen.tuxmaid.desktop"
                cd /tmp && ARCH=x86_64 $tool --appimage-extract-and-run --no-appstream --runtime-file $runtime "$app" \
                    "/work/TuxMaid-$version-x86_64.AppImage" 2>&1 | grep -vE "^\s*$" | tail -n 4
                ls -l /work/TuxMaid-*.AppImage
            else
                dir=/tmp/tuxmaid-$version-x86_64
                install -Dm755 "$src/target/release/tuxmaid" "$dir/bin/tuxmaid"
                install -Dm755 "$src/target/release/tuxmaid-helper" "$dir/lib/tuxmaid-helper"
                install -Dm644 "$src/packaging/linux/io.devopen.tuxmaid.policy" "$dir/share/io.devopen.tuxmaid.policy"
                install -Dm644 "$src/packaging/linux/io.devopen.tuxmaid.desktop" "$dir/share/io.devopen.tuxmaid.desktop"
                install -Dm644 "$src/packaging/linux/io.devopen.tuxmaid.metainfo.xml" "$dir/share/io.devopen.tuxmaid.metainfo.xml"
                install -Dm644 "$src/packaging/icons/io.devopen.tuxmaid.svg" "$dir/share/io.devopen.tuxmaid.svg"
                install -Dm755 "$src/packaging/archive/install.sh" "$dir/install.sh"
                install -Dm755 "$src/packaging/archive/uninstall.sh" "$dir/uninstall.sh"
                install -Dm644 "$src/packaging/archive/README.txt" "$dir/README.txt"
                install -Dm644 "$src/LICENSE" "$dir/LICENSE"
                tar -C /tmp --owner=0 --group=0 -czf "/work/tuxmaid-$version-x86_64.tar.gz" "tuxmaid-$version-x86_64"
                tar -tzvf "/work/tuxmaid-$version-x86_64.tar.gz"
            fi
        ' && if [ "$kind" = appimage ]; then cp "$work"/TuxMaid-*.AppImage "$out/"; else cp "$work"/tuxmaid-*-x86_64.tar.gz "$out/"; fi || status=1
        ;;
    *)
        echo "unknown package kind $kind" >&2
        status=2
        ;;
    esac
done
ls -l "$out"
exit $status
