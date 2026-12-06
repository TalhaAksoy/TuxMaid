#!/bin/sh
# Run as root inside a disposable distribution container by scripts/test-distros.sh, after the
# build. Calls the freshly built tuxmaid-helper the way pkexec does (root, PKEXEC_UID of an
# ordinary user; polkit itself is verified in scripts/test-system-services.sh) and checks that
# package removal never cascades on this distribution's own package manager:
#   1. removing a library that nano needs is refused, and the library stays installed;
#   2. removing nano alone removes exactly nano.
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
echo "root checks passed ($manager)"
