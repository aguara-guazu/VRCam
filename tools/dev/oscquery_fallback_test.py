"""Test of the fixed port fallback with the real executable.

With no VRChat answering over OSCQuery (mDNS on a loopback test port where
nobody is there), the app has to leave the fixed port free, wait out its
timeout, open it, receive through it and release it when something arrives
on the own port. The simulated prop's window stands in for the VRChat window.

Usage: python oscquery_fallback_test.py EXECUTABLES_FOLDER WORK_FOLDER

Needs the debug build (`cargo build`), which is the one that looks at
VRCAM_MDNS_LOOPBACK. Takes about two minutes: the timeout is 90 seconds.
Uses loopback ports 19000 and 19001 and 25414 for mDNS.
The app's log is read in English: the configuration of the test asks for it.
Exits with code 0 if all the checks passed.
"""

import os
import re
import socket
import subprocess
import sys
import time

PREFIX = "/avatar/parameters/VRCam/"
FIXED_PORT = 19001
MDNS_PORT = "25414"


def osc_string(text):
    data = text.encode() + b"\0"
    return data + b"\0" * (-len(data) % 4)


def send(port, name, value):
    wire = osc_string(PREFIX + name) + osc_string(",T" if value else ",F")
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.sendto(wire, ("127.0.0.1", port))


def port_is_free(port):
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        try:
            s.bind(("127.0.0.1", port))
            return True
        except OSError:
            return False


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    exe_dir, work = sys.argv[1], sys.argv[2]
    os.makedirs(work, exist_ok=True)
    app_log = os.path.join(work, "app_fallback.log")
    config = os.path.join(work, "fallback.toml")
    out_dir = os.path.join(work, "out").replace("\\", "/")
    with open(config, "w", encoding="utf-8") as f:
        f.write(
            '[ui]\nlanguage = "en"\n'
            f'[osc]\nmode = "auto"\nlisten = "127.0.0.1:{FIXED_PORT}"\nsend = "127.0.0.1:19000"\n'
            f'[output]\ndir = "{out_dir}"\n'
            "[haptics]\nenabled = false\n[steamvr]\npanel = false\n[sensor]\nauto = false\n"
            '[capture]\nroute = "window"\nwindow_title = "VRCam Self Test"\nwindow_class = "VRCamSelfTest"\n'
        )

    def log_text():
        try:
            with open(app_log, encoding="utf-8", errors="replace") as f:
                return f.read()
        except OSError:
            return ""

    def wait_for(pattern, seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            found = re.search(pattern, log_text())
            if found:
                return found
            time.sleep(0.5)
        return None

    env = dict(os.environ, VRCAM_MDNS_LOOPBACK=MDNS_PORT)
    prop = subprocess.Popen([os.path.join(exe_dir, "vrcam-companion-cli.exe"), "prop-sim", "125"], stdout=subprocess.DEVNULL)
    app = None
    checks = []
    try:
        time.sleep(1.5)
        with open(app_log, "w") as out:
            app = subprocess.Popen(
                [os.path.join(exe_dir, "vrcam-companion.exe"), "--config", config, "--hidden", "--exit-after", "118"],
                stdout=out,
                stderr=subprocess.STDOUT,
                env=env,
            )
        own = wait_for(r"app's own port (\d+)", 10)
        checks.append(("the app opened its own port", bool(own)))
        # Before the timeout the fixed port stays free for other applications.
        time.sleep(20)
        checks.append(("at 20 s the fixed port is still free", port_is_free(FIXED_PORT)))
        opened = wait_for(rf"also listening on the fixed port 127\.0\.0\.1:{FIXED_PORT}", 90)
        checks.append(("after the timeout, the app opened the fixed port", bool(opened)))
        checks.append(("the fixed port is taken", not port_is_free(FIXED_PORT)))
        send(FIXED_PORT, "On", True)
        checks.append(("a notice from the prop arrived through the fixed port", bool(wait_for(r"Camera detected on the avatar", 5))))
        if own:
            send(int(own.group(1)), "Left", False)
        checks.append(("when something arrived on the own port, it recognized it", bool(wait_for(r"VRChat sends through OSCQuery to the app's own port", 5))))
        checks.append(("and stopped listening on the fixed port", bool(wait_for(r"no longer listening on the fixed port", 5))))
        time.sleep(0.5)
        checks.append(("the fixed port became free again", port_is_free(FIXED_PORT)))
        app.wait(timeout=60)
    finally:
        prop.terminate()
        if app is not None and app.poll() is None:
            app.terminate()
    print(log_text())
    failed = 0
    for text, passed in checks:
        failed += not passed
        print(("OK     " if passed else "FAIL   ") + text)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
