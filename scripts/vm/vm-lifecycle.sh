#!/bin/sh
# Runs as root inside a disposable desktop VM, started through pkexec at the end of
# scripts/vm/vm-check.sh: upgrades the installed TuxMaid package to a version-bumped repack of
# itself, checks the result, and uninstalls it. Only TuxMaid's own package is touched.
set -u
say() { echo "TUXMAID-VM $*" > /dev/ttyS0; }
result() { say "RESULT $*"; }
[ -f /etc/tuxmaid-disposable-test-vm ] || { result "lifecycle FAILED (not a disposable test VM)"; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

owner_mode() { stat -c '%U:%G %a' "$1" 2>/dev/null; }
check_files() { # label
    if [ "$(owner_mode /usr/lib/tuxmaid/tuxmaid-helper)" = "root:root 755" ] \
        && [ "$(owner_mode /usr/lib/tuxmaid)" = "root:root 755" ] \
        && [ "$(owner_mode /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy)" = "root:root 644" ] \
        && [ -x /usr/bin/tuxmaid ]; then
        result "$1 ok (helper root:root 755 in a root-owned directory, policy root:root 644)"
    else
        result "$1 FAILED (helper $(owner_mode /usr/lib/tuxmaid/tuxmaid-helper), dir $(owner_mode /usr/lib/tuxmaid), policy $(owner_mode /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy))"
    fi
}

if command -v pacman >/dev/null && pacman -Q tuxmaid >/dev/null 2>&1; then
    before=$(pacman -Q tuxmaid | cut -d' ' -f2)
    check_files installed-files
    # A repack of the installed package with pkgrel + 1: what an update looks like to pacman.
    pkg=$(ls /var/cache/pacman/pkg/tuxmaid-*.pkg.tar.zst /run/tuxmaid-seed/tuxmaid-*.pkg.tar.zst 2>/dev/null | head -n 1)
    mkdir -p "$work/re"
    bsdtar -xf "$pkg" -C "$work/re"
    rel=${before##*-}
    sed -i "s/^pkgver = \(.*\)-$rel$/pkgver = \1-$((rel + 1))/" "$work/re/.PKGINFO"
    (cd "$work/re" && bsdtar -cf - .PKGINFO .BUILDINFO .MTREE usr | zstd -q > "$work/next.pkg.tar.zst")
    pacman -U --noconfirm "$work/next.pkg.tar.zst" > "$work/upgrade.log" 2>&1
    after=$(pacman -Q tuxmaid | cut -d' ' -f2)
    if [ "$after" != "$before" ] && [ "${after##*-}" = "$((rel + 1))" ]; then
        result "upgrade ok ($before -> $after)"
    else
        result "upgrade FAILED ($before -> $after: $(tail -n 3 "$work/upgrade.log" | tr '\n' ' '))"
    fi
    check_files upgraded-files
    pacman -R --noconfirm tuxmaid > "$work/remove.log" 2>&1
    # The AppImage check that follows needs FUSE 3 (fusermount3), which a Plasma install may lack.
    pacman -S --noconfirm --needed fuse3 >/dev/null 2>&1 || true
    if ! pacman -Q tuxmaid >/dev/null 2>&1 && [ ! -e /usr/lib/tuxmaid/tuxmaid-helper ] \
        && [ ! -e /usr/bin/tuxmaid ] && [ ! -e /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy ]; then
        result "uninstall ok (binary, helper and polkit policy removed)"
    else
        result "uninstall FAILED ($(tail -n 3 "$work/remove.log" | tr '\n' ' '))"
    fi
else
    result "lifecycle NOT-APPLICABLE (package lifecycles of deb and rpm run in scripts/test-packages.sh)"
fi
