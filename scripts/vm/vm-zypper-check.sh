#!/bin/sh
# Runs as root inside the disposable openSUSE VM of scripts/test-vm-zypper.sh. Every repository it
# creates exists only in this VM and points at an empty local directory. The helper is always
# started through pkexec by an ordinary user; this script only prepares state and checks results.
set -u
say() { echo "TUXMAID-VM $*" > /dev/ttyS0; }
result() { say "RESULT $*"; }
[ -f /etc/tuxmaid-disposable-test-vm ] || { say "RESULT setup FAILED (not a disposable test VM)"; say DONE; exit 1; }

say "SYSTEM $(. /etc/os-release; echo "$PRETTY_NAME") kernel $(uname -r) $(zypper --version 2>&1 | head -n 1) $(rpm -q libzypp)"
zypper --non-interactive --no-gpg-checks install --allow-unsigned-rpm /run/tuxmaid-seed/tuxmaid-*.rpm \
    > /var/log/tuxmaid-install.log 2>&1
if [ -x /usr/lib/tuxmaid/tuxmaid-helper ]; then
    result "install ok ($(rpm -q tuxmaid), helper $(stat -c '%U:%G %a' /usr/lib/tuxmaid/tuxmaid-helper))"
else
    result "install FAILED ($(tail -n 5 /var/log/tuxmaid-install.log | tr '\n' ' '))"
    say DONE
    exit 1
fi

say "SECURITY selinux=$(getenforce 2>/dev/null || echo none) apparmor=$(cat /sys/module/apparmor/parameters/enabled 2>/dev/null || echo none) helper-label=$(ls -Z /usr/lib/tuxmaid/tuxmaid-helper 2>/dev/null | cut -d' ' -f1) pkexec-label=$(ls -Z /usr/bin/pkexec 2>/dev/null | cut -d' ' -f1)"
# polkit decides for each user: "tester" may change repositories without a dialog, "other" may not.
mkdir -p /etc/polkit-1/rules.d
cat > /etc/polkit-1/rules.d/50-tuxmaid-zypper-vm.rules <<'RULES'
polkit.addRule(function(action, subject) {
    if (action.id == "io.devopen.tuxmaid.repo-set-enabled") {
        if (subject.user == "tester") { return polkit.Result.YES; }
        if (subject.user == "other") { return polkit.Result.NO; }
    }
    return polkit.Result.NOT_HANDLED;
});
RULES
systemctl restart polkit 2>/dev/null || true
sleep 2

install -d -m 755 /var/lib/tuxmaid-vm-repo
make_repo() { # alias name gpgcheck [pkg_gpgcheck]
    {
        echo "[$1]"
        echo "name=$2"
        echo "enabled=0"
        echo "autorefresh=0"
        echo "baseurl=file:///var/lib/tuxmaid-vm-repo"
        echo "type=rpm-md"
        echo "gpgcheck=$3"
        [ -n "${4:-}" ] && echo "pkg_gpgcheck=$4"
    } > "/etc/zypp/repos.d/$1.repo"
}
make_repo tuxmaid-vm-signed "TuxMaid VM signed" 1
make_repo tuxmaid-vm-neighbour "TuxMaid VM neighbour" 1
make_repo tuxmaid-vm-unsigned "TuxMaid VM unsigned" 0
make_repo tuxmaid-vm-pkg-unsigned "TuxMaid VM package signatures off" 1 0
make_repo tuxmaid-vm-pkg-off "TuxMaid VM repository and package signatures off" 1 0
echo "repo_gpgcheck=0" >> /etc/zypp/repos.d/tuxmaid-vm-pkg-off.repo
# The repository listing TuxMaid parses, as Zypper prints it here.
zypper -x lr -d 2>/dev/null | grep -o '<repo [^>]*>' | grep tuxmaid-vm | while read -r line; do say "LISTING $line"; done

state() { zypper -x lr 2>/dev/null | grep -o '<repo [^>]*>' | sed -n 's/.*alias="\([^"]*\)".*enabled="\([01]\)".*/\1=\2/p' | sort | tr '\n' ' '; }
enabled() { zypper -x lr 2>/dev/null | grep -o "<repo [^>]*alias=\"$1\"[^>]*>" | grep -q 'enabled="1"'; }
backups() { ls /var/lib/tuxmaid/backups 2>/dev/null | grep -c repositories; }
# Requests are sent from a real login session of the user (ssh to this VM itself), not from
# cloud-init's own service context: SELinux does not let a service domain's pkexec move to the
# administrator's context, while a user's login session may, as on a desktop.
install -d -m 700 /root/.ssh
[ -f /root/.ssh/tuxmaid-vm ] || ssh-keygen -q -t ed25519 -N "" -f /root/.ssh/tuxmaid-vm
for u in tester other; do
    install -d -m 700 -o "$u" -g "$(id -gn "$u")" "/home/$u/.ssh"
    install -m 600 -o "$u" -g "$(id -gn "$u")" /root/.ssh/tuxmaid-vm.pub "/home/$u/.ssh/authorized_keys"
done
systemctl start sshd 2>/dev/null || systemctl start ssh 2>/dev/null
as_user() { # user command
    ssh -q -i /root/.ssh/tuxmaid-vm -o BatchMode=yes -o StrictHostKeyChecking=no \
        -o UserKnownHostsFile=/dev/null "$1@localhost" "$2"
}
say "CONTEXT login session of tester: $(as_user tester 'id -Z' 2>&1)"
request() { # user id enabled
    echo "{\"verb\":\"repo-set-enabled\",\"manager\":\"zypper\",\"id\":\"$2\",\"enabled\":$3}" > /tmp/repo.json
    chmod 644 /tmp/repo.json
    as_user "$1" 'pkexec /usr/lib/tuxmaid/tuxmaid-helper repo-set-enabled < /tmp/repo.json' \
        > /tmp/repo-out.json 2>/tmp/repo-err.txt
}
message() { grep -o '"message":"[^"]*' /tmp/repo-out.json | cut -c12-150; }

# 1. Enable exactly one repository; nothing else changes; the file is backed up first.
before_state=$(state)
cp /etc/zypp/repos.d/tuxmaid-vm-signed.repo /tmp/signed-before.repo
backups_before=$(backups)
request tester tuxmaid-vm-signed true; rc=$?
after_state=$(state)
expected=$(echo "$before_state" | sed 's/tuxmaid-vm-signed=0/tuxmaid-vm-signed=1/')
latest=$(ls -t /var/lib/tuxmaid/backups/*repositories* 2>/dev/null | head -n 1)
if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/repo-out.json && enabled tuxmaid-vm-signed \
    && [ "$after_state" = "$expected" ]; then
    result "enable ok (only tuxmaid-vm-signed changed: $(message))"
else
    result "enable FAILED (status $rc, $(cat /tmp/repo-out.json /tmp/repo-err.txt | tr '\n' ' ') before [$before_state] after [$after_state])"
fi
if [ "$(backups)" -gt "$backups_before" ] && [ -n "$latest" ] && [ "$(sha256sum < "$latest")" = "$(sha256sum < /tmp/signed-before.repo)" ]; then
    result "backup ok (the repository file as it was before the change, byte for byte: $(basename "$latest"))"
else
    result "backup FAILED (backups $backups_before -> $(backups), latest $latest: before=[$(tr '\n' '|' < /tmp/signed-before.repo)] backup=[$(tr '\n' '|' < "$latest")])"
fi

journalctl -b --no-pager 2>/dev/null | grep -iE "avc:|apparmor=\"DENIED\"" | grep -i tuxmaid | tail -n 3 | while read -r line; do say "DENIAL $line"; done
# 2. Disable it again.
request tester tuxmaid-vm-signed false; rc=$?
if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/repo-out.json && ! enabled tuxmaid-vm-signed \
    && [ "$(state)" = "$before_state" ]; then
    result "disable ok (back to the original state)"
else
    result "disable FAILED (status $rc, $(cat /tmp/repo-out.json /tmp/repo-err.txt | tr '\n' ' '))"
fi

# 3. Signature checking off: never enabled. What counts is what Zypper itself will do, its
#    effective gpgcheck and pkg_gpgcheck; a repository whose file says pkg_gpgcheck=0 but where
#    Zypper still verifies packages (effective 1) may be enabled, and is disabled again here.
effective() { # alias attribute
    zypper -x lr -d 2>/dev/null | grep -o "<repo [^>]*alias=\"$1\"[^>]*>" | sed -n "s/.* $2=\"\([01]\)\".*/\1/p"
}
for repo in tuxmaid-vm-unsigned tuxmaid-vm-pkg-unsigned tuxmaid-vm-pkg-off; do
    gpg=$(effective "$repo" gpgcheck)
    pkg=$(effective "$repo" pkg_gpgcheck)
    request tester "$repo" true; rc=$?
    if [ "$gpg" = 0 ] || [ "$pkg" = 0 ]; then
        if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/repo-out.json && ! enabled "$repo"; then
            result "unsigned-refused ok ($repo, effective gpgcheck=$gpg pkg_gpgcheck=$pkg: $(message))"
        else
            result "unsigned-refused FAILED ($repo, effective gpgcheck=$gpg pkg_gpgcheck=$pkg: status $rc, enabled now: $(enabled "$repo" && echo yes || echo no), $(cat /tmp/repo-out.json | tr '\n' ' '))"
        fi
    else
        if [ "$rc" = 0 ] && grep -q '"ok":true' /tmp/repo-out.json && enabled "$repo"; then
            result "verified-by-zypper ok ($repo: the file says pkg_gpgcheck=0 but Zypper still verifies packages, effective gpgcheck=$gpg pkg_gpgcheck=$pkg; enabled as Zypper reports it)"
        else
            result "verified-by-zypper FAILED ($repo: status $rc, $(cat /tmp/repo-out.json | tr '\n' ' '))"
        fi
    fi
    # Never leave either enabled.
    zypper --non-interactive mr -d "$repo" >/dev/null 2>&1
done

# 4. The state changed between the review and the request: refused, nothing changed.
zypper --non-interactive mr -e tuxmaid-vm-neighbour >/dev/null 2>&1
snapshot=$(state)
request tester tuxmaid-vm-neighbour true; rc=$?
if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/repo-out.json && [ "$(state)" = "$snapshot" ]; then
    result "changed-since-review-refused ok ($(message))"
else
    result "changed-since-review-refused FAILED (status $rc, $(cat /tmp/repo-out.json | tr '\n' ' '))"
fi
zypper --non-interactive mr -d tuxmaid-vm-neighbour >/dev/null 2>&1

# 5. Another repository whose name is the requested ID: Zypper could pick that one; refused.
make_repo tuxmaid-vm-twin "tuxmaid-vm-signed" 1
snapshot=$(state)
request tester tuxmaid-vm-signed true; rc=$?
if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/repo-out.json && [ "$(state)" = "$snapshot" ]; then
    result "ambiguous-id-refused ok ($(message))"
else
    result "ambiguous-id-refused FAILED (status $rc, $(cat /tmp/repo-out.json | tr '\n' ' '))"
fi
rm -f /etc/zypp/repos.d/tuxmaid-vm-twin.repo

# 6. A repository that does not exist.
request tester tuxmaid-vm-missing true; rc=$?
if [ "$rc" != 0 ] && grep -q '"ok":false' /tmp/repo-out.json; then
    result "missing-refused ok ($(message))"
else
    result "missing-refused FAILED (status $rc, $(cat /tmp/repo-out.json | tr '\n' ' '))"
fi

# 7. Authorization refused by polkit: the helper never runs.
snapshot=$(state)
request other tuxmaid-vm-signed true; rc=$?
if [ "$rc" != 0 ] && [ ! -s /tmp/repo-out.json ] && [ "$(state)" = "$snapshot" ]; then
    result "not-authorized ok (pkexec status $rc, helper never ran: $(head -c 100 /tmp/repo-err.txt | tr '\n' ' '))"
else
    result "not-authorized FAILED (status $rc, $(cat /tmp/repo-out.json | tr '\n' ' '))"
fi

# 8. Two requests at once for the same repository: exactly one applies, the state is consistent.
cp /tmp/repo.json /tmp/repo-unused.json
echo '{"verb":"repo-set-enabled","manager":"zypper","id":"tuxmaid-vm-signed","enabled":true}' > /tmp/repo.json
chmod 644 /tmp/repo.json
as_user tester 'pkexec /usr/lib/tuxmaid/tuxmaid-helper repo-set-enabled < /tmp/repo.json' > /tmp/c1.json 2>&1 &
as_user tester 'pkexec /usr/lib/tuxmaid/tuxmaid-helper repo-set-enabled < /tmp/repo.json' > /tmp/c2.json 2>&1 &
wait
oks=$(cat /tmp/c1.json /tmp/c2.json | grep -c '"ok":true')
if [ "$oks" -le 1 ] && enabled tuxmaid-vm-signed && [ "$(state)" = "$(echo "$before_state" | sed 's/tuxmaid-vm-signed=0/tuxmaid-vm-signed=1/')" ]; then
    result "concurrent ok ($oks of 2 applied; the other: $(cat /tmp/c1.json /tmp/c2.json | grep -o '"message":"[^"]*' | grep -v removed | head -n 2 | cut -c12-110 | tr '\n' '|'))"
else
    result "concurrent FAILED ($oks applied, state [$(state)], $(cat /tmp/c1.json /tmp/c2.json | tr '\n' ' '))"
fi
zypper --non-interactive mr -d tuxmaid-vm-signed >/dev/null 2>&1

say DONE
