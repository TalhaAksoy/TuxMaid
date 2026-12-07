#!/bin/sh
# Run as root inside a disposable container by scripts/test-packages.sh:
#   package-lifecycle.sh <kind> <package file>
# kind: deb | rpm | arch | appimage | archive
#
# install → files in place → launch as an ordinary user under Xvfb (window "TuxMaid" appears,
# the process stays up) → refuses to run as root → upgrade to a version-bumped repack of the same
# package → launch again → uninstall → files gone, the user's own data left alone.
set -eu
kind=$1
file=$2
pass() { echo "ok: $1"; }
fail() { echo "FAIL: $1"; exit 1; }

# Test tools only (a virtual X server, xwininfo, Mesa), as any desktop would have its own.
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq >/dev/null
    apt-get install -y -qq --no-install-recommends xvfb xauth x11-utils libgl1-mesa-dri \
        libegl-mesa0 ca-certificates file binutils zstd >/dev/null 2>&1
elif command -v dnf >/dev/null; then
    dnf install -y -q xorg-x11-server-Xvfb xauth xwininfo mesa-dri-drivers mesa-libEGL \
        util-linux file binutils >/dev/null 2>&1
elif command -v pacman >/dev/null; then
    pacman -Sy --noconfirm --needed xorg-server-xvfb xorg-xauth xorg-xwininfo mesa \
        util-linux file binutils libarchive zstd >/dev/null 2>&1
fi
# The AppImage and the archive cannot declare dependencies: they use the graphics and X11/Wayland
# client libraries every desktop already has. A minimal container has none, so install that
# desktop baseline for them (the distribution packages pull it in themselves).
case "$kind" in
appimage | archive)
    if command -v apt-get >/dev/null; then
        apt-get install -y -qq --no-install-recommends libx11-6 libxcursor1 libxi6 libxrandr2 \
            libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libwayland-egl1 libvulkan1 libegl1 \
            libgl1 >/dev/null 2>&1
    elif command -v dnf >/dev/null; then
        dnf install -y -q libX11 libXcursor libXi libXrandr libxkbcommon libxkbcommon-x11 \
            libwayland-client libwayland-egl vulkan-loader mesa-libEGL mesa-libGL >/dev/null 2>&1
    fi
    ;;
esac
useradd -m tester 2>/dev/null || true
work=/tmp/lifecycle
mkdir -p "$work"
cp "$file" "$work/"
file="$work/$(basename "$file")"
chmod 644 "$file"

case "$kind" in
appimage) gui=/home/tester/TuxMaid.AppImage ;;
archive) gui=/usr/local/bin/tuxmaid ;;
*) gui=/usr/bin/tuxmaid ;;
esac

as_tester() {
    setpriv --reuid=tester --regid=tester --init-groups \
        env -i PATH=/usr/bin:/bin HOME=/home/tester LANG=C.UTF-8 "$@"
}

launch() { # launch <label>
    log=/tmp/tuxmaid-launch.log
    cmd=$gui
    [ "$kind" = appimage ] && cmd="$gui --appimage-extract-and-run"
    as_tester xvfb-run -a -s "-screen 0 1280x800x24" sh -c "
        $cmd >$log 2>&1 &
        pid=\$!
        i=0
        while [ \$i -lt 30 ]; do
            if xwininfo -root -tree 2>/dev/null | grep -q '\"TuxMaid\"'; then
                sleep 2
                kill -0 \$pid 2>/dev/null || exit 3
                kill \$pid; wait \$pid 2>/dev/null; exit 0
            fi
            kill -0 \$pid 2>/dev/null || exit 2
            sleep 1; i=\$((i + 1))
        done
        kill \$pid 2>/dev/null; exit 4
    " && pass "$1: window TuxMaid shown, process stayed up" || {
        status=$?
        echo "--- launch log"; tail -n 30 $log 2>/dev/null || true
        fail "$1: launch failed (status $status)"
    }
}

files_present() {
    if [ "$kind" = appimage ]; then
        [ -x "$gui" ] || fail "AppImage not in place"
        return
    fi
    [ -x "$gui" ] || fail "$gui missing"
    [ -x /usr/lib/tuxmaid/tuxmaid-helper ] || fail "helper missing"
    [ -f /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy ] || fail "polkit policy missing"
    # pkexec runs the helper as root: only root may be able to replace it or its policy.
    [ "$(stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper)" = "root:root 755" ] \
        || fail "helper is $(stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper), not root:root 755"
    [ "$(stat -c '%U:%G %a' /usr/lib/tuxmaid)" = "root:root 755" ] \
        || fail "/usr/lib/tuxmaid is $(stat -c '%U:%G %a' /usr/lib/tuxmaid)"
    [ "$(stat -c '%U:%G %a' /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy)" = "root:root 644" ] \
        || fail "policy is $(stat -c '%U:%G %a' /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy)"
    ls /usr/share/applications/io.devopen.tuxmaid.desktop \
        /usr/local/share/applications/io.devopen.tuxmaid.desktop 2>/dev/null | grep -q . \
        || fail "desktop file missing"
}

files_gone() {
    for f in "$gui" /usr/lib/tuxmaid/tuxmaid-helper /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy \
        /usr/share/applications/io.devopen.tuxmaid.desktop /usr/local/share/applications/io.devopen.tuxmaid.desktop; do
        [ ! -e "$f" ] || fail "$f left behind after uninstall"
    done
}

installed_version() {
    case "$kind" in
    deb) dpkg-query -W -f '${Version}' tuxmaid ;;
    rpm) rpm -q --queryformat '%{VERSION}-%{RELEASE}' tuxmaid ;;
    arch) pacman -Q tuxmaid | cut -d' ' -f2 ;;
    *) echo n/a ;;
    esac
}

# --- install
case "$kind" in
deb) apt-get install -y -qq "$file" >/dev/null 2>&1 || apt-get install -y "$file" ;;
rpm) dnf install -y -q "$file" >/dev/null 2>&1 || dnf install -y "$file" ;;
arch) pacman -U --noconfirm "$file" >/dev/null 2>&1 || pacman -U --noconfirm "$file" ;;
appimage) install -o tester -g tester -m 755 "$file" "$gui" ;;
archive)
    tar -xzf "$file" -C "$work"
    dir=$(ls -d "$work"/tuxmaid-*-x86_64)
    "$dir/install.sh" >/dev/null
    ;;
esac
files_present
pass "installed $(installed_version)"

launch "first launch"
# Something of the user's own that no package operation may touch.
as_tester sh -c 'mkdir -p ~/.config/tuxmaid && echo keep > ~/.config/tuxmaid/user-marker'

if env -i PATH=/usr/bin:/bin HOME=/root sh -c "$gui $([ "$kind" = appimage ] && echo --appimage-extract-and-run)" >/tmp/root.log 2>&1; then
    fail "the GUI ran as root"
fi
grep -qi "root" /tmp/root.log && pass "refuses to run as root: $(head -n 1 /tmp/root.log)" \
    || { cat /tmp/root.log; fail "no root refusal message"; }

# --- upgrade to a version-bumped repack of the same package
case "$kind" in
deb)
    dpkg-deb -R "$file" "$work/re"
    sed -i 's/^Version: \(.*\)-1$/Version: \1-2/' "$work/re/DEBIAN/control"
    dpkg-deb --build --root-owner-group "$work/re" "$work/next.deb" >/dev/null
    apt-get install -y -qq "$work/next.deb" >/dev/null 2>&1
    ;;
rpm)
    dnf install -y -q rpmrebuild >/dev/null 2>&1
    rpmrebuild --release=2 --directory="$work/rpms" -p -n "$file" >/dev/null 2>&1
    dnf upgrade -y -q "$work"/rpms/x86_64/tuxmaid-*.rpm >/dev/null 2>&1
    ;;
arch)
    mkdir "$work/re"
    bsdtar -xf "$file" -C "$work/re"
    sed -i 's/^pkgver = \(.*\)-1$/pkgver = \1-2/' "$work/re/.PKGINFO"
    (cd "$work/re" && bsdtar -cf - .PKGINFO .BUILDINFO .MTREE usr | zstd -q > "$work/next.pkg.tar.zst")
    pacman -U --noconfirm "$work/next.pkg.tar.zst" >/dev/null 2>&1
    ;;
appimage) install -o tester -g tester -m 755 "$file" "$gui" ;;
archive) "$dir/install.sh" >/dev/null ;;
esac
case "$kind" in
deb | rpm | arch)
    installed_version | grep -q -- '-2' || fail "upgrade did not take ($(installed_version))"
    pass "upgraded to $(installed_version)"
    ;;
*) pass "upgrade by replacing the $kind in place" ;;
esac
files_present
launch "launch after upgrade"

# --- uninstall
case "$kind" in
# purge removes the package and its configuration in one step (a second step fails once dpkg
# has forgotten a package without configuration files).
deb) apt-get purge -y -qq tuxmaid >/dev/null 2>&1 ;;
rpm) dnf remove -y -q tuxmaid >/dev/null 2>&1 ;;
arch) pacman -R --noconfirm tuxmaid >/dev/null 2>&1 ;;
appimage) rm -f "$gui" ;;
archive)
    "$dir/uninstall.sh" >/dev/null
    [ ! -e /usr/lib/tuxmaid/installed-files ] || fail "manifest left behind"
    ;;
esac
files_gone
[ "$(cat /home/tester/.config/tuxmaid/user-marker)" = keep ] || fail "user data touched"
pass "uninstalled; files gone, the user's own data kept"
echo "lifecycle passed ($kind)"
