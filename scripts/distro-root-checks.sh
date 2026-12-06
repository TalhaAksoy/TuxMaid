#!/bin/sh
# Run as root inside a disposable distribution container by scripts/test-distros.sh, after the
# build. Calls the freshly built tuxmaid-helper the way pkexec does (root, PKEXEC_UID of an
# ordinary user; polkit itself is verified in scripts/test-system-services.sh) and checks that
# package removal never cascades on this distribution's own package manager:
#   1. removing a library that nano needs is refused, and the library stays installed;
#   2. removing nano alone removes exactly nano.
# and that repository changes go through the native tool only:
#   3. DNF 5 and Zypper: a disabled fixture repository is enabled and disabled again (the file is
#      backed up), an unsigned one is never enabled, stale, unknown and glob IDs are refused;
#   4. APT and pacman: repository changes are refused as read-only.
set -eu
helper=$1

if command -v apt-get >/dev/null; then
    manager=dpkg
    apt-get install -y -qq nano >/dev/null 2>&1
    lib=$(dpkg-query -W -f '${Depends}\n' nano | tr ',' '\n' | sed -n 's/^ *\(libncursesw[0-9]*\).*/\1/p' | head -n 1)
    version() { dpkg-query -W -f '${Version}' "$1"; }
    present() { dpkg-query -W -f '${db:Status-Abbrev}' "$1" 2>/dev/null | grep -q '^ii'; }
elif command -v dnf >/dev/null; then
    manager=rpm
    dnf install -y -q nano >/dev/null 2>&1
    lib=ncurses-libs
    version() { rpm -q --queryformat '%{VERSION}-%{RELEASE}' "$1"; }
    present() { rpm -q "$1" >/dev/null 2>&1; }
elif command -v zypper >/dev/null; then
    manager=rpm
    zypper -n --gpg-auto-import-keys install nano >/dev/null 2>&1
    lib=$(rpm -q --requires nano | sed -n 's/^\(libncurses[a-z]*[0-9]*\)\.so.*/\1/p' | head -n 1)
    lib=$(rpm -q --whatprovides "$lib.so.6()(64bit)" --queryformat '%{NAME}\n' 2>/dev/null | head -n 1)
    version() { rpm -q --queryformat '%{VERSION}-%{RELEASE}' "$1"; }
    present() { rpm -q "$1" >/dev/null 2>&1; }
elif command -v pacman >/dev/null; then
    manager=pacman
    pacman -S --noconfirm --needed nano >/dev/null 2>&1
    lib=ncurses
    version() { pacman -Q "$1" | cut -d' ' -f2; }
    present() { pacman -Q "$1" >/dev/null 2>&1; }
else
    echo "no supported package manager"; exit 1
fi

request() {
    printf '{"verb":"package-remove","manager":"%s","targets":[{"name":"%s","version":"%s","bytes":null}]}' \
        "$manager" "$1" "$(version "$1")" \
        | env -i PATH=/usr/bin:/bin PKEXEC_UID=1000 "$helper" package-remove
}

echo "-- removal of $lib (needed by nano) must be refused"
out=$(request "$lib") || true
echo "$out"
echo "$out" | grep -q '"ok":false'
present "$lib"
if [ "$manager" = dpkg ]; then
    dpkg-query -W -f '${db:Status-Abbrev}' "$lib" | grep -q '^ii' # selection still "install"
fi

echo "-- removal of nano alone"
out=$(request nano)
echo "$out"
echo "$out" | grep -q '"ok":true'
! present nano
present "$lib"
repo() {
    printf '{"verb":"repo-set-enabled","manager":"%s","id":"%s","enabled":%s}' "$1" "$2" "$3" \
        | env -i PATH=/usr/bin:/bin PKEXEC_UID=1000 "$helper" repo-set-enabled || true
}
expect() { # expect ok|refused <output> <what>
    echo "$2"
    if [ "$1" = ok ]; then echo "$2" | grep -q '"ok":true'; else echo "$2" | grep -q '"ok":false'; fi \
        || { echo "FAIL: $3"; exit 1; }
    echo "ok: $3"
}
if command -v dnf5 >/dev/null; then
    for kind in signed unsigned; do
        check=$([ $kind = signed ] && echo 1 || echo 0)
        printf '[tuxmaid-%s]\nname=TuxMaid %s fixture\nbaseurl=file:///nonexistent\nenabled=0\ngpgcheck=%s\n' \
            $kind $kind $check > /etc/yum.repos.d/tuxmaid-$kind.repo
    done
    enabled() { dnf5 repo list --all --json -C 2>/dev/null | tr -d ' \n' | grep -q "\"id\":\"$1\",[^}]*\"is_enabled\":true"; }
    expect refused "$(repo dnf tuxmaid-unsigned true)" "unsigned repository is never enabled"
    ! enabled tuxmaid-unsigned
    expect ok "$(repo dnf tuxmaid-signed true)" "fixture repository enabled"
    enabled tuxmaid-signed
    expect refused "$(repo dnf tuxmaid-signed true)" "stale request (already enabled) refused"
    expect ok "$(repo dnf tuxmaid-signed false)" "fixture repository disabled again, with a backup"
    ! enabled tuxmaid-signed
    ls /var/lib/tuxmaid/backups/repositories-*.bak >/dev/null
    expect ok "$(repo dnf updates-testing true)" "distribution repository updates-testing enabled"
    enabled updates-testing
    expect ok "$(repo dnf updates-testing false)" "updates-testing disabled again"
    expect refused "$(repo dnf no-such-repo true)" "unknown repository refused"
    expect refused "$(repo dnf 'tuxmaid-*' true)" "glob ID refused"
    # Signature checks turned off outside the repository's own line (review finding).
    printf '[tuxmaid-no]\nname=no\nbaseurl=file:///nonexistent\nenabled=0\ngpgcheck=no\n' > /etc/yum.repos.d/tuxmaid-no.repo
    expect refused "$(repo dnf tuxmaid-no true)" "gpgcheck=no is never enabled"
    mkdir -p /etc/dnf/repos.override.d
    printf '[tuxmaid-signed]\ngpgcheck=0\n' > /etc/dnf/repos.override.d/50-local.repo
    out=$(repo dnf tuxmaid-signed true)
    expect refused "$out" "signature check turned off by an override is never enabled"
    echo "$out" | grep -q "pkg_gpgcheck" || { echo "FAIL: refused for another reason"; exit 1; }
    ! enabled tuxmaid-signed
    rm -f /etc/dnf/repos.override.d/50-local.repo
elif command -v zypper >/dev/null; then
    zypper -n ar -d --no-gpgcheck file:///nonexistent tuxmaid-unsigned >/dev/null
    zypper -n ar -d file:///nonexistent tuxmaid-signed >/dev/null
    enabled() { zypper -x lr | grep "alias=\"$1\"" | grep -q 'enabled="1"'; }
    expect refused "$(repo zypper tuxmaid-unsigned true)" "unsigned repository is never enabled"
    ! enabled tuxmaid-unsigned
    expect ok "$(repo zypper tuxmaid-signed true)" "fixture repository enabled"
    enabled tuxmaid-signed
    expect refused "$(repo zypper tuxmaid-signed true)" "stale request (already enabled) refused"
    expect ok "$(repo zypper tuxmaid-signed false)" "fixture repository disabled again, with a backup"
    ! enabled tuxmaid-signed
    ls /var/lib/tuxmaid/backups/repositories-*.bak >/dev/null
    expect refused "$(repo zypper no-such-repo true)" "unknown repository refused"
    expect refused "$(repo zypper 1 false)" "repository number refused"
    expect refused "$(repo zypper +1 true)" "+N position refused"
    # A repository whose display name is another repository's alias (review finding).
    zypper -n ar -d --no-gpgcheck -n tuxmaid-vendor file:///nonexistent tuxmaid-mirror >/dev/null
    zypper -n ar -d file:///nonexistent tuxmaid-vendor >/dev/null
    out=$(repo zypper tuxmaid-vendor true)
    expect refused "$out" "alias shared with another repository's name refused"
    echo "$out" | grep -q "also called" || { echo "FAIL: refused for another reason"; exit 1; }
    ! enabled tuxmaid-mirror
    ! enabled tuxmaid-vendor
elif command -v apt-get >/dev/null; then
    expect refused "$(repo apt ubuntu true)" "APT repositories are read-only"
else
    expect refused "$(repo pacman core false)" "pacman repositories are read-only"
    # A second CacheDir would be cleaned unseen (review finding): the clean is refused.
    mkdir -p /srv/extra-cache
    touch /srv/extra-cache/keepme-2-1-x86_64.pkg.tar.zst
    sed -i 's|^#\?CacheDir.*|CacheDir = /var/cache/pacman/pkg/\nCacheDir = /srv/extra-cache/|' /etc/pacman.conf
    out=$(printf '{"verb":"package-cache-clean","manager":"pacman","expected_sha256":"x"}' \
        | env -i PATH=/usr/bin:/bin PKEXEC_UID=1000 "$helper" package-cache-clean || true)
    expect refused "$out" "pacman with two cache directories is not cleaned"
    echo "$out" | grep -q "cache directories" || { echo "FAIL: refused for another reason"; exit 1; }
    [ -f /srv/extra-cache/keepme-2-1-x86_64.pkg.tar.zst ] || { echo "FAIL: extra cache touched"; exit 1; }
fi

echo "root checks passed ($manager)"
