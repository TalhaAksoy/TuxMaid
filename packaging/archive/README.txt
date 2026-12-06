TuxMaid (archive)

Run without installing:  ./bin/tuxmaid
  Scans, monitoring and Trash moves work. System changes (hosts file, package removal and
  cache cleaning, journal, snapshots, repositories) need the privileged helper and its polkit
  policy, which only an installation provides.

Install (as root, after reading the script):    sudo ./install.sh
Uninstall (removes exactly what was installed): sudo ./uninstall.sh

TuxMaid never runs as root itself; the helper is started by pkexec for one reviewed change at
a time. Distribution packages (pacman, deb, rpm) are preferred where available.
