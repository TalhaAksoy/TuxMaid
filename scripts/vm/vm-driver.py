#!/usr/bin/env python3
"""Drive one disposable QEMU test VM for scripts/test-vm-desktop.sh.

Boots the VM headless (no display; the screen is read with the monitor's screendump), follows
its serial console, and answers the markers scripts/vm/vm-check.sh prints:

  TUXMAID-VM SCREENSHOT <name>          save the screen as <shots>/<name>.png
  TUXMAID-VM AGENT <label> <action>     wait for the polkit dialog, save it, then
                                        cancel (Escape) | wrong (wrong password, Escape) |
                                        password (the VM's throwaway password, Enter)
  TUXMAID-VM KEYS <key> [<key> ...]     press these keys (QEMU key names, e.g. tab, esc)
  TUXMAID-VM RESULT <text>              collected and printed at the end
  TUXMAID-VM DONE                       power the VM off

usage: vm-driver.py <shots dir> <serial log> <timeout seconds> <password> -- <qemu args...>
"""
import os
import socket
import subprocess
import sys
import time

shots, serial_log, timeout, password = sys.argv[1:5]
qemu_args = sys.argv[sys.argv.index("--") + 1:]
timeout = int(timeout)
os.makedirs(shots, exist_ok=True)
monitor_path = os.path.join(shots, "monitor.sock")
if os.path.exists(monitor_path):
    os.unlink(monitor_path)

import signal

qemu = None


def stop(signum, frame):
    # Only the QEMU this driver started is stopped.
    if qemu is not None and qemu.poll() is None:
        qemu.terminate()
        try:
            qemu.wait(30)
        except subprocess.TimeoutExpired:
            qemu.kill()
    sys.exit(128 + signum)


for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
    signal.signal(sig, stop)

qemu = subprocess.Popen(
    ["qemu-system-x86_64", *qemu_args,
     "-serial", f"file:{serial_log}",
     "-monitor", f"unix:{monitor_path},server,nowait"],
    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def monitor(command):
    for _ in range(50):
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
                s.connect(monitor_path)
                s.settimeout(5)
                s.recv(4096)  # banner
                s.sendall(command.encode() + b"\n")
                time.sleep(0.3)
                return s.recv(65536).decode(errors="replace")
        except OSError:
            time.sleep(0.2)
    return ""


def screenshot(name):
    monitor(f"screendump {os.path.join(shots, name)}.png -f png")


KEYS = {"\n": "ret", "-": "minus", " ": "spc"}


def type_text(text):
    for ch in text:
        monitor(f"sendkey {KEYS.get(ch, ch)}")
        time.sleep(0.08)


results = []
seen = 0
deadline = time.time() + timeout
done = False
while time.time() < deadline and qemu.poll() is None:
    time.sleep(1)
    try:
        with open(serial_log, errors="replace") as f:
            lines = f.read().splitlines()
    except FileNotFoundError:
        continue
    for line in lines[seen:]:
        if "TUXMAID-VM " not in line:
            continue
        message = line.split("TUXMAID-VM ", 1)[1].strip()
        print("vm:", message, flush=True)
        words = message.split()
        if not words:
            continue
        if words[0] == "SCREENSHOT" and len(words) > 1:
            screenshot(words[1])
        elif words[0] == "AGENT" and len(words) > 2:
            label, action = words[1], words[2]
            time.sleep(8)  # the agent dialog appears and takes focus
            screenshot(f"agent-{label}")
            if action == "cancel":
                monitor("sendkey esc")
            elif action == "wrong":
                type_text("wrongpassword\n")
                time.sleep(8)  # PAM's failure delay, then the dialog asks again
                screenshot(f"agent-{label}-after")
                monitor("sendkey esc")
            elif action == "password":
                type_text(password + "\n")
            elif action == "password-repeat":
                # Several actions in a row may each ask once (each keeps its own authorization).
                type_text(password + "\n")
                # Some distributions keep no authorization between systemd actions: stop, start,
                # disable (unit files, reload), enable may each ask once.
                for n in range(6):
                    time.sleep(9)
                    screenshot(f"agent-{label}-{n + 2}")
                    type_text(password + "\n")
        elif words[0] == "KEYS":
            for key in words[1:]:
                monitor(f"sendkey {key}")
                time.sleep(0.3)
        elif words[0] == "RESULT":
            results.append(message[len("RESULT "):])
        elif words[0] == "DONE":
            done = True
    seen = len(lines)
    if done:
        monitor("system_powerdown")
        break

end = time.time() + 120
while qemu.poll() is None and time.time() < end:
    time.sleep(1)
if qemu.poll() is None:
    monitor("quit")
    qemu.wait(30)

for r in results:
    print("RESULT", r)
if qemu.returncode not in (0, None):
    print("qemu exited with status", qemu.returncode)
failed = not done or any("FAILED" in r for r in results)
if not done and time.time() >= deadline:
    print("TIMEOUT")
sys.exit(1 if failed else 0)
