#!/bin/sh
# Runs as root in the disposable desktop VM before the display manager starts, from the run's own
# seed disk (scripts/test-vm-desktop.sh). Installs this run's TuxMaid package, the in-session
# check, a disposable fixture service and the polkit rule of the denial scenario, then chooses
# Wayland or X11 for the autologin session from the SMBIOS OEM string.
set -u
seed=/run/tuxmaid-seed
say() { echo "TUXMAID-VM $*" > /dev/ttyS0; }

# This run's package (its dependencies come from the distribution's repositories).
if command -v apt-get >/dev/null; then
    apt-get install -y "$seed"/tuxmaid_*.deb > /var/log/tuxmaid-package.log 2>&1
else
    dnf install -y "$seed"/tuxmaid-*.rpm > /var/log/tuxmaid-package.log 2>&1
fi
if [ -x /usr/lib/tuxmaid/tuxmaid-helper ] && [ -x /usr/bin/tuxmaid ]; then
    say "PACKAGE installed $(stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper) policy=$(stat -c '%U:%G %a' /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy)"
else
    say "RESULT package FAILED: $(tail -n 3 /var/log/tuxmaid-package.log | tr '\n' ' ')"
fi

install -m 755 "$seed/vm-check.sh" /usr/local/bin/tuxmaid-vm-check
install -d -m 755 /usr/local/lib/tuxmaid-vm
install -m 755 "$seed"/system_service_tests /usr/local/lib/tuxmaid-vm/ 2>/dev/null || true
# Marks this machine as a disposable test VM for the service test's guard.
echo "disposable TuxMaid desktop test VM" > /etc/tuxmaid-disposable-test-vm

# A service that exists only in this VM; the service scenario changes nothing else.
cat > /etc/systemd/system/tuxmaid-fixture.service <<EOF
[Unit]
Description=TuxMaid disposable fixture service
[Service]
ExecStart=/usr/bin/sleep infinity
[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
systemctl enable --now tuxmaid-fixture.service

# Denial scenario: the administrator's rule refuses journal vacuuming to this user outright.
mkdir -p /etc/polkit-1/rules.d
cat > /etc/polkit-1/rules.d/50-tuxmaid-vm-deny.rules <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id == "io.devopen.tuxmaid.journal-vacuum") {
        return polkit.Result.NO;
    }
    return polkit.Result.NOT_HANDLED;
});
EOF

# Repository scenario (DNF only): two disabled local repositories that exist only in this VM and
# point at an empty directory, one with package signature checks on and one with them off.
if [ -d /etc/yum.repos.d ]; then
    install -d -m 755 /var/lib/tuxmaid-vm-repo
    for kind in signed unsigned; do
        check=1
        [ "$kind" = unsigned ] && check=0
        cat > /etc/yum.repos.d/tuxmaid-vm-$kind.repo <<REPO
[tuxmaid-vm-$kind]
name=TuxMaid disposable VM repository ($kind)
baseurl=file:///var/lib/tuxmaid-vm-repo
enabled=0
gpgcheck=$check
repo_gpgcheck=0
REPO
    done
fi

# Package scenarios. Ubuntu: two throwaway packages built here, one depending on the other, both
# installed, and their .deb files left in APT's cache for the cache-cleaning scenario.
# Fedora: a small leaf package from the distribution's repositories.
if command -v dpkg-deb >/dev/null; then
    build=/var/tmp/tuxmaid-vm-debs
    rm -rf "$build"
    for pkg in leaf dependent; do
        install -d "$build/$pkg/DEBIAN" "$build/$pkg/usr/share/doc/tuxmaid-vm-$pkg"
        echo "TuxMaid disposable VM package" > "$build/$pkg/usr/share/doc/tuxmaid-vm-$pkg/README"
        depends=""
        [ "$pkg" = dependent ] && depends="Depends: tuxmaid-vm-leaf"
        cat > "$build/$pkg/DEBIAN/control" <<CONTROL
Package: tuxmaid-vm-$pkg
Version: 1.0
Architecture: all
Maintainer: TuxMaid test VM <nobody@localhost>
$depends
Description: TuxMaid disposable VM test package ($pkg)
CONTROL
        sed -i '/^$/d' "$build/$pkg/DEBIAN/control"
        dpkg-deb --root-owner-group --build "$build/$pkg" "$build/tuxmaid-vm-${pkg}_1.0_all.deb" >/dev/null
    done
    dpkg -i "$build/tuxmaid-vm-leaf_1.0_all.deb" "$build/tuxmaid-vm-dependent_1.0_all.deb" \
        > /var/log/tuxmaid-vm-debs.log 2>&1
    cp "$build"/*.deb /var/cache/apt/archives/
elif command -v dnf >/dev/null; then
    dnf install -y tree > /var/log/tuxmaid-vm-tree.log 2>&1
fi

session=wayland
dmidecode -t 11 2>/dev/null | grep -q "tuxmaid.session=x11" && session=x11
wayland=true
[ "$session" = x11 ] && wayland=false
# GDM's udev rule writes a runtime override that turns Wayland off on some virtual GPUs; for a
# Wayland run it is removed before GDM starts (the session type is recorded by the check).
if [ "$session" = wayland ]; then
    rm -f /run/gdm3/custom.conf /run/gdm/custom.conf
fi
for conf in /etc/gdm3/custom.conf /etc/gdm/custom.conf; do
    [ -d "$(dirname "$conf")" ] || continue
    cat > "$conf" <<CONF
[daemon]
AutomaticLoginEnable=true
AutomaticLogin=tester
WaylandEnable=$wayland
CONF
done
say "PREPARED session=$session"
