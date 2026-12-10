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
elif command -v pacman >/dev/null; then
    pacman -U --noconfirm "$seed"/tuxmaid-*.pkg.tar.zst > /var/log/tuxmaid-package.log 2>&1
else
    dnf install -y "$seed"/tuxmaid-*.rpm > /var/log/tuxmaid-package.log 2>&1
fi
# Which build this is: the commit and version the packages were built from (scripts/build-packages.sh
# writes BUILD-INFO) and the checksum of the package file installed here.
package_file=$(ls "$seed"/tuxmaid_*.deb "$seed"/tuxmaid-*.pkg.tar.zst "$seed"/tuxmaid-*.rpm 2>/dev/null | head -n 1)
printf '%s package=%s sha256=%s\n' "$(cat "$seed/BUILD-INFO" 2>/dev/null || echo 'commit=unknown')" \
    "$(basename "$package_file")" "$(sha256sum "$package_file" | cut -d' ' -f1)" > /etc/tuxmaid-build
say "BUILD $(cat /etc/tuxmaid-build)"
if [ -x /usr/lib/tuxmaid/tuxmaid-helper ] && [ -x /usr/bin/tuxmaid ]; then
    say "PACKAGE installed $(stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper) policy=$(stat -c '%U:%G %a' /usr/share/polkit-1/actions/io.devopen.tuxmaid.policy)"
else
    say "RESULT package FAILED: $(tail -n 3 /var/log/tuxmaid-package.log | tr '\n' ' ')"
fi

# Acceptance mode (scripts/acceptance-vm.sh): the session prepares test data for a person instead
# of running the automated check, and there is no denial rule to surprise them.
mode=check
dmidecode -t 11 2>/dev/null | grep -q "tuxmaid.mode=acceptance" && mode=acceptance
dmidecode -t 11 2>/dev/null | grep -q "tuxmaid.mode=layout" && mode=layout
dmidecode -t 11 2>/dev/null | grep -Eq "tuxmaid.mode=perf$" && mode=perf
dmidecode -t 11 2>/dev/null | grep -q "tuxmaid.mode=perfgen" && mode=perfgen
dmidecode -t 11 2>/dev/null | grep -Eq "tuxmaid.mode=smoke$" && mode=smoke
# GNOME offers fractional scales (125 %, 150 %, 175 %) only with these Mutter features, which is
# how users enable them: the first on Wayland, the second (Ubuntu's own) on X11. The acceptance
# and layout runs need them.
if [ "$mode" != check ] && [ -d /etc/dconf/db/local.d ]; then
    # GNOME's welcome dialog and Fedora's tour would take the keyboard from the window under test.
    printf "[org/gnome/shell]\nwelcome-dialog-last-shown-version='999'\n" \
        > /etc/dconf/db/local.d/03-tuxmaid-no-welcome
    rm -f /etc/xdg/autostart/org.gnome.Tour.desktop /etc/xdg/autostart/gnome-initial-setup-first-login.desktop
    printf "[org/gnome/mutter]\nexperimental-features=['scale-monitor-framebuffer', 'x11-randr-fractional-scaling']\n" \
        > /etc/dconf/db/local.d/02-tuxmaid-fractional
    dconf update 2>/dev/null || true
fi
if [ "$mode" = layout ]; then
    # Small-screen and scaling check (scripts/vm/vm-layout.sh) at the resolution this VM's
    # screen was started with.
    install -m 755 "$seed/vm-layout.sh" /usr/local/bin/tuxmaid-vm-check
    install -d -m 755 /usr/local/lib/tuxmaid-vm
    install -m 755 "$seed/vm-display.py" "$seed/accept-fixtures.sh" /usr/local/lib/tuxmaid-vm/
    dmidecode -t 11 2>/dev/null | sed -n 's/.*tuxmaid.resolution=\([0-9x]*\).*/\1/p' \
        > /etc/tuxmaid-layout-resolution
    # Ubuntu's update and release-upgrade prompts would cover the window in the screenshots.
    rm -f /etc/xdg/autostart/update-notifier.desktop
    # Mutter's D-Bus interface from Python, and the X11 window tools.
    if command -v apt-get >/dev/null; then
        apt-get install -y python3-gi x11-utils > /var/log/tuxmaid-layout-tools.log 2>&1
    elif command -v dnf >/dev/null; then
        dnf install -y python3-gobject > /var/log/tuxmaid-layout-tools.log 2>&1
    fi
elif [ "$mode" = perfgen ]; then
    # Treemap performance, first boot (scripts/test-vm-desktop.sh, TUXMAID_VM_MODE=perf): the
    # tester's synthetic dataset is generated, then the VM powers off, so the measuring boots
    # start with a cold page cache. No session starts.
    install -m 755 "$seed/scanbench" /usr/local/bin/tuxmaid-scanbench
    entries=$(dmidecode -t 11 2>/dev/null | sed -n 's/.*tuxmaid.perf-entries=\([0-9]*\).*/\1/p')
    rm -rf /home/tester/perf
    install -d -o tester -g tester /home/tester/perf
    started=$(date +%s)
    runuser -u tester -- /usr/local/bin/tuxmaid-scanbench gen --out /home/tester/perf/data \
        --seed 42 --entries "${entries:-500000}" > /var/log/tuxmaid-perfgen.log 2>&1
    sync
    say "RESULT perfgen entries=${entries:-500000} seconds=$(( $(date +%s) - started )) $(du -sh /home/tester/perf/data | cut -f1) $(tail -n 1 /var/log/tuxmaid-perfgen.log)"
    say "DONE"
    systemctl poweroff
    exit 0
elif [ "$mode" = smoke ]; then
    # The seven engine modules in the real window (scripts/vm/vm-smoke.sh in the session).
    install -m 755 "$seed/vm-smoke.sh" /usr/local/bin/tuxmaid-vm-check
    install -m 755 "$seed/module_smoke" /usr/local/bin/tuxmaid-module-smoke
    install -m 755 "$seed/scanbench" /usr/local/bin/tuxmaid-scanbench
    install -d -m 755 /usr/local/lib/tuxmaid-vm
    install -m 755 "$seed/accept-fixtures.sh" /usr/local/lib/tuxmaid-vm/accept-fixtures.sh
    rm -f /etc/xdg/autostart/update-notifier.desktop
    if [ -d /etc/dconf/db/local.d ]; then
        printf "[org/gnome/shell]\nwelcome-dialog-last-shown-version='999'\n" \
            > /etc/dconf/db/local.d/03-tuxmaid-no-welcome
        rm -f /etc/xdg/autostart/org.gnome.Tour.desktop /etc/xdg/autostart/gnome-initial-setup-first-login.desktop
        dconf update 2>/dev/null || true
    fi
elif [ "$mode" = perf ]; then
    # Treemap performance, measuring boot (scripts/vm/vm-perf.sh in the session).
    install -m 755 "$seed/vm-perf.sh" /usr/local/bin/tuxmaid-vm-check
    install -m 755 "$seed/treemap_perf" /usr/local/bin/tuxmaid-treemap-perf
    # The configurations to measure and how many runs (scripts/test-vm-desktop.sh puts them on
    # the seed disk).
    tr '\n' ' ' < "$seed/perf-configs.txt" > /etc/tuxmaid-perf-configs 2>/dev/null || true
    cat "$seed/perf-runs.txt" > /etc/tuxmaid-perf-runs 2>/dev/null || true
    rm -f /etc/xdg/autostart/update-notifier.desktop
    if [ -d /etc/dconf/db/local.d ]; then
        printf "[org/gnome/shell]\nwelcome-dialog-last-shown-version='999'\n" \
            > /etc/dconf/db/local.d/03-tuxmaid-no-welcome
        rm -f /etc/xdg/autostart/org.gnome.Tour.desktop /etc/xdg/autostart/gnome-initial-setup-first-login.desktop
        dconf update 2>/dev/null || true
    fi
elif [ "$mode" = acceptance ]; then
    install -m 755 "$seed/vm-accept.sh" /usr/local/bin/tuxmaid-vm-check
    install -m 755 "$seed/vm-accept-verify.sh" /usr/local/bin/tuxmaid-accept-verify
    install -d -m 755 /usr/local/lib/tuxmaid-vm
    install -m 755 "$seed/accept-fixtures.sh" /usr/local/lib/tuxmaid-vm/accept-fixtures.sh
    # Large synthetic data for the scanning-engine steps, created only when the tester asks.
    [ -f "$seed/accept-bulk.sh" ] && install -m 755 "$seed/accept-bulk.sh" /usr/local/bin/tuxmaid-accept-bulk
    rm -f /etc/tuxmaid-acceptance-selfcheck
    dmidecode -t 11 2>/dev/null | grep -q "tuxmaid.mode=acceptance-selfcheck" \
        && echo "headless self-check" > /etc/tuxmaid-acceptance-selfcheck
    # A US keyboard first, as the reference machine's own first layout, and Turkish second.
    # (Fractional scaling is offered by the Mutter features set above.)
    if [ -d /etc/dconf/db/local.d ]; then
        printf "[org/gnome/desktop/input-sources]\nsources=[('xkb', 'us'), ('xkb', 'tr')]\n" \
            > /etc/dconf/db/local.d/01-tuxmaid-acceptance
        dconf update 2>/dev/null || true
    fi
    printf '[Layout]\nLayoutList=us,tr\nUse=true\n' > /etc/xdg/kxkbrc
else
    install -m 755 "$seed/vm-check.sh" /usr/local/bin/tuxmaid-vm-check
fi
# Arch's pam_faillock locked the throwaway account for ten minutes after the wrong-password
# scenario (one wrong password was typed; Arch's default threshold is three failures, and why
# the lock came after one was not determined). This disposable VM keeps no lockout so the
# authorized scenario that follows can run; the acceptance VM inherits this.
if [ -f /etc/security/faillock.conf ]; then
    sed -i '/^deny *=/d' /etc/security/faillock.conf
    echo "deny = 0" >> /etc/security/faillock.conf
fi
# The in-session scripts report on the serial console: the throwaway user joins the group that owns
# it (dialout on Debian and Fedora, uucp on Arch).
serial_group=$(stat -c %G /dev/ttyS0 2>/dev/null)
[ -n "$serial_group" ] && [ "$serial_group" != root ] && usermod -aG "$serial_group" tester
# Upgrade and uninstall of the installed package, run as root through pkexec at the end of the
# check (root-owned here, so the session user cannot change what pkexec runs).
install -m 755 "$seed/vm-lifecycle.sh" /usr/local/sbin/tuxmaid-vm-lifecycle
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
if [ "$mode" = check ]; then
cat > /etc/polkit-1/rules.d/50-tuxmaid-vm-deny.rules <<'EOF'
polkit.addRule(function(action, subject) {
    if (subject.user == "tester" && action.id == "io.devopen.tuxmaid.journal-vacuum") {
        return polkit.Result.NO;
    }
    return polkit.Result.NOT_HANDLED;
});
EOF
else
    rm -f /etc/polkit-1/rules.d/50-tuxmaid-vm-deny.rules
fi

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
    if ! dpkg-query -W tuxmaid-vm-leaf >/dev/null 2>&1; then
        dpkg -i "$build/tuxmaid-vm-leaf_1.0_all.deb" "$build/tuxmaid-vm-dependent_1.0_all.deb" \
            > /var/log/tuxmaid-vm-debs.log 2>&1
        cp "$build"/*.deb /var/cache/apt/archives/
    fi
elif command -v dnf >/dev/null; then
    dnf install -y tree > /var/log/tuxmaid-vm-tree.log 2>&1
fi

session=wayland
dmidecode -t 11 2>/dev/null | grep -q "tuxmaid.session=x11" && session=x11
wayland=true
[ "$session" = x11 ] && wayland=false
# SDDM (KDE Plasma): autologin into the Plasma Wayland or X11 session.
if command -v sddm >/dev/null; then
    plasma=plasma
    [ "$session" = x11 ] && plasma=plasmax11
    mkdir -p /etc/sddm.conf.d
    printf '[Autologin]\nUser=tester\nSession=%s\nRelogin=false\n' "$plasma" > /etc/sddm.conf.d/50-tuxmaid-vm.conf
fi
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
