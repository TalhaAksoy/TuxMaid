#!/bin/sh
# Build the native Linux release and stage an FHS tree plus a binary archive with checksums.
#
#   scripts/build-linux.sh            -> build/linux/tuxmaid-<version>-<arch>/ and .tar.gz + .sha256
#
# Nothing is installed and nothing is published.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
arch=$(uname -m)
name="tuxmaid-$version-$arch"
stage="build/linux/$name"

cargo build --release --locked -p tuxmaid-gui -p tuxmaid-helper

rm -rf "$stage"
install -Dm755 target/release/tuxmaid "$stage/usr/bin/tuxmaid"
install -Dm755 target/release/tuxmaid-helper "$stage/usr/lib/tuxmaid/tuxmaid-helper"
install -Dm644 packaging/linux/io.devopen.tuxmaid.policy \
    "$stage/usr/share/polkit-1/actions/io.devopen.tuxmaid.policy"
install -Dm644 packaging/linux/io.devopen.tuxmaid.desktop \
    "$stage/usr/share/applications/io.devopen.tuxmaid.desktop"
install -Dm644 packaging/linux/io.devopen.tuxmaid.metainfo.xml \
    "$stage/usr/share/metainfo/io.devopen.tuxmaid.metainfo.xml"
install -Dm644 packaging/icons/io.devopen.tuxmaid.svg \
    "$stage/usr/share/icons/hicolor/scalable/apps/io.devopen.tuxmaid.svg"
for size in 32 48 64 128 256 512; do
    install -Dm644 "packaging/icons/io.devopen.tuxmaid-$size.png" \
        "$stage/usr/share/icons/hicolor/${size}x${size}/apps/io.devopen.tuxmaid.png"
done
install -Dm644 LICENSE "$stage/usr/share/licenses/tuxmaid/LICENSE"
install -Dm644 THIRD_PARTY_NOTICES.md "$stage/usr/share/doc/tuxmaid/THIRD_PARTY_NOTICES.md"

tar -C build/linux -czf "build/linux/$name.tar.gz" "$name"
(cd build/linux && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "Staged $stage"
echo "Archive build/linux/$name.tar.gz"
