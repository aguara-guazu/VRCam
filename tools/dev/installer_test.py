"""Installer test without administrator rights and without changing the machine.

Uses the test variant of the installer (`companion\\installer\\build.ps1
-DevTest`), which does the same steps as the real one but installs into a
work folder, writes to its own key in the user's registry
(`HKCU\\Software\\VRCamCompanionInstallerTest`, which the test deletes when done)
and, instead of `netsh` and `regsvr32`, runs a program that only logs the
arguments it receives. Everything runs in silent mode: no window is opened.

Checks the installation, the language it records for the app, the update
with the app open, the uninstallation with the app open, the start with
Windows entry and what happens if the firewall rules cannot be added.

Also the library of the virtual camera, when another program has it open too.

What this test does not cover, because it needs administrator: that `netsh`
accepts the rules, that `regsvr32` adds the camera, the copy to "Program Files" and the Windows list of installed
programs. Nor the language dialog, which a silent installation does not show.
That is tested by running the real installer.

Usage: python installer_test.py TEST_INSTALLER EXECUTABLE WORK_FOLDER

  TEST_INSTALLER  companion\\installer\\dist\\VRCamCompanion-Setup-<version>-devtest.exe
  EXECUTABLE      companion\\target\\release\\vrcam-companion.exe, the one it carries inside,
                  with vrcam_camera.dll next to it

Close Nitro Cam Companion before running it: the installer closes any copy that is
open, also one that is not of the test.

Uses loopback ports 19000 and 19001. Exits with code 0 if all the checks
passed.
"""

import ctypes
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
import winreg
from ctypes import wintypes

TEST_KEY = r"Software\VRCamCompanionInstallerTest"
RULE = "Nitro Cam Companion (mDNS)"
PHONE_RULE = "Nitro Cam Companion (phone)"
# The ones of when it was called VRCam Companion.
OLD_RULES = ["VRCam Companion (mDNS)", "VRCam Companion (phone)"]
WINDOW_CLASS = "VRCamCompanionWindow"

FAKE_NETSH = '''import json, os, sys
with open(os.environ["VRCAM_TEST_NETSH_LOG"], "a", encoding="utf-8") as log:
    log.write(json.dumps(sys.argv[1:]) + "\\n")
sys.exit(int(os.environ.get("VRCAM_TEST_NETSH_EXIT", "0")))
'''

user32 = ctypes.WinDLL("user32", use_last_error=True)
user32.FindWindowW.restype = wintypes.HWND
user32.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]

checks = []


def check(name, ok, detail=""):
    checks.append(bool(ok))
    print(("  ok     " if ok else "  FAIL   ") + name + (f"  ({detail})" if detail and not ok else ""))


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def reg_value(subkey, name):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, TEST_KEY + "\\" + subkey) as key:
            return winreg.QueryValueEx(key, name)[0]
    except OSError:
        return None


def reg_set(subkey, name, value):
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, TEST_KEY + "\\" + subkey) as key:
        winreg.SetValueEx(key, name, 0, winreg.REG_SZ, value)


def reg_delete_tree(path):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path, 0, winreg.KEY_ALL_ACCESS) as key:
            while True:
                try:
                    child = winreg.EnumKey(key, 0)
                except OSError:
                    break
                reg_delete_tree(path + "\\" + child)
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, path)
    except OSError:
        pass


def wait_until(condition, seconds):
    end = time.time() + seconds
    while time.time() < end:
        if condition():
            return True
        time.sleep(0.1)
    return condition()


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    setup, source_exe, work = (os.path.abspath(p) for p in sys.argv[1:])
    if user32.FindWindowW(WINDOW_CLASS, None):
        sys.exit("A Nitro Cam Companion is open. Close it before testing: the installer would close it.")
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    reg_delete_tree(TEST_KEY)

    install_dir = os.path.join(work, "VRCam Companion installed")
    app = os.path.join(install_dir, "vrcam-companion.exe")
    source_camera = os.path.join(os.path.dirname(source_exe), "vrcam_camera.dll")
    camera = os.path.join(install_dir, "vrcam_camera.dll")
    uninstaller = os.path.join(install_dir, "uninstall.exe")
    shortcut = os.path.join(install_dir, "Nitro Cam Companion.lnk")
    old_shortcut = os.path.join(install_dir, "VRCam Companion.lnk")
    netsh_log = os.path.join(work, "netsh.log")
    fake = os.path.join(work, "fake_netsh.py")
    with open(fake, "w", encoding="utf-8") as f:
        f.write(FAKE_NETSH)
    config = os.path.join(work, "app.toml")
    with open(config, "w", encoding="utf-8") as f:
        f.write(
            '[osc]\nmode = "fixed"\nlisten = "127.0.0.1:19001"\nsend = "127.0.0.1:19000"\n'
            f"[output]\ndir = '{os.path.join(work, 'photos')}'\n"
            "[haptics]\nenabled = false\n[steamvr]\npanel = false\n[sensor]\nauto = false\n"
        )
    log_it = f'"{sys.executable}" -I "{fake}"'
    env = dict(os.environ, VRCAM_TEST_NETSH=log_it, VRCAM_TEST_REGSVR32=log_it + " regsvr32", VRCAM_TEST_NETSH_LOG=netsh_log)

    def all_calls():
        if not os.path.exists(netsh_log):
            return []
        with open(netsh_log, encoding="utf-8") as f:
            return [json.loads(line) for line in f]

    def netsh_calls():
        return [call for call in all_calls() if call[0] != "regsvr32"]

    def camera_calls():
        return [call[1:] for call in all_calls() if call[0] == "regsvr32"]

    def install(extra_env=None, options=""):
        # /D= goes last and without quotes: that is how NSIS requires it.
        return subprocess.run(f'"{setup}" /S {options} /D={install_dir}', env=dict(env, **(extra_env or {})), timeout=120).returncode

    def uninstall():
        # The uninstaller copies itself to the temp folder and continues from there:
        # the process that is launched ends right away, and the other one must be waited for.
        code = subprocess.run(f'"{uninstaller}" /S', env=env, timeout=120).returncode
        gone = wait_until(lambda: not os.path.exists(install_dir), 30)
        return code, gone

    def start_app():
        process = subprocess.Popen([app, "--config", config, "--hidden", "--no-activate", "--exit-after", "120"])
        if not wait_until(lambda: user32.FindWindowW(WINDOW_CLASS, None), 10):
            process.kill()
            raise RuntimeError("the installed app did not open its window")
        return process

    def add_rule(name, text, protocol, port):
        return [
            "advfirewall",
            "firewall",
            "add",
            "rule",
            f"name={name}",
            f"description={text}",
            "dir=in",
            "action=allow",
            f"program={app}",
            f"protocol={protocol}",
            f"localport={port}",
            "remoteip=LocalSubnet",
            "profile=any",
            "enable=yes",
        ]

    phone_text = "Lets a phone on the local network connect to Nitro Cam Companion to use it as the camera (TCP and UDP 29570)."
    delete_rules = [["advfirewall", "firewall", "delete", "rule", f"name={name}"] for name in (RULE, PHONE_RULE)]
    delete_old_rules = [["advfirewall", "firewall", "delete", "rule", f"name={name}"] for name in OLD_RULES]
    add_rules = [
        add_rule(RULE, "Lets VRChat find Nitro Cam Companion on this computer (mDNS, UDP 5353, local network only).", "UDP", 5353),
        add_rule(PHONE_RULE, phone_text, "TCP", 29570),
        add_rule(PHONE_RULE, phone_text, "UDP", 29570),
    ]
    running = []
    try:
        print("New installation, in Japanese")
        check("the installer finishes successfully", install(options="/LANG=ja") == 0)
        check("recorded the language for the app", reg_value("App", "Language") == "ja", str(reg_value("App", "Language")))
        check("copied the executable, identical to the built one", os.path.isfile(app) and sha256(app) == sha256(source_exe))
        check("the licenses go with it", all(os.path.isfile(os.path.join(install_dir, name)) for name in ("LICENSE.txt", "THIRD-PARTY-NOTICES.txt")))
        check("left the uninstaller", os.path.isfile(uninstaller))
        check("created the shortcut", os.path.isfile(shortcut))
        check("recorded name and version", reg_value("Uninstall", "DisplayName") == "Nitro Cam Companion" and bool(reg_value("Uninstall", "DisplayVersion")))
        check("recorded where it was installed", reg_value("Uninstall", "InstallLocation") == install_dir, str(reg_value("Uninstall", "InstallLocation")))
        check("recorded how to uninstall", reg_value("Uninstall", "UninstallString") == f'"{uninstaller}"', str(reg_value("Uninstall", "UninstallString")))
        check("recorded the size", isinstance(reg_value("Uninstall", "EstimatedSize"), int) and reg_value("Uninstall", "EstimatedSize") > 500)
        calls = netsh_calls()
        check("removed the previous rules and added the new ones, in that order", calls == delete_rules + delete_old_rules + add_rules, json.dumps(calls, ensure_ascii=False))

        check("copied the library of the camera, identical to the built one", os.path.isfile(camera) and sha256(camera) == sha256(source_camera))
        check("added the camera", camera_calls() == [["/s", camera]], json.dumps(camera_calls()))

        print("Update with the app open, and with the camera open in another program")
        process = start_app()
        running.append(process)
        user = subprocess.Popen([sys.executable, "-I", "-c", "import ctypes, sys, time; ctypes.WinDLL(sys.argv[1]); print(1, flush=True); time.sleep(120)", camera], stdout=subprocess.PIPE)
        running.append(user)
        user.stdout.readline()
        # As a version called VRCam Companion leaves it.
        os.replace(shortcut, old_shortcut)
        reg_set("Uninstall", "DisplayName", "VRCam Companion")
        started = time.time()
        code = install()
        check("the installer finishes successfully", code == 0, f"code {code}")
        check("closed the app before replacing it", process.poll() == 0, f"code {process.poll()}, {time.time() - started:.1f} s")
        check("the shortcut and the name of the old version are replaced", os.path.isfile(shortcut) and not os.path.exists(old_shortcut) and reg_value("Uninstall", "DisplayName") == "Nitro Cam Companion")
        check("the executable ended up in place", os.path.isfile(app) and sha256(app) == sha256(source_exe))
        check("the library of the camera ended up in place", os.path.isfile(camera) and sha256(camera) == sha256(source_camera))
        check("the other program goes on with the one it had", user.poll() is None and len([name for name in os.listdir(install_dir) if name.endswith(".old")]) == 1)
        check("added the camera again", camera_calls() == [["/s", camera]] * 2, json.dumps(camera_calls()))
        user.kill()
        user.wait()
        check("put the rules back, without duplicating them", netsh_calls() == (delete_rules + delete_old_rules + add_rules) * 2)
        check("installed it in the same folder", reg_value("Uninstall", "InstallLocation") == install_dir)
        check("kept the language of the previous installation", reg_value("App", "Language") == "ja", str(reg_value("App", "Language")))

        print("Uninstallation with the app open and start with Windows enabled")
        process = start_app()
        running.append(process)
        reg_set("Run", "VRCam Companion", f'"{app}" --hidden')
        reg_set("StartupApproved", "VRCam Companion", "marker")
        code, gone = uninstall()
        check("the uninstaller finishes successfully", code == 0, f"code {code}")
        check("closed the app", wait_until(lambda: process.poll() is not None, 5) and process.poll() == 0, f"code {process.poll()}")
        check("nothing was left in the installation folder", gone, ", ".join(os.listdir(install_dir)) if os.path.isdir(install_dir) else "")
        check("removed the firewall rules", netsh_calls()[-2:] == delete_rules and len(netsh_calls()) == 16)
        check("removed the camera", camera_calls()[-1] == ["/s", "/u", camera], json.dumps(camera_calls()))
        check("was removed from the list of programs", reg_value("Uninstall", "DisplayName") is None)
        check("removed the language record", reg_value("App", "Language") is None and reg_value("App", "InstallerLanguage") is None)
        check("removed this installation's start with Windows", reg_value("Run", "VRCam Companion") is None and reg_value("StartupApproved", "VRCam Companion") is None)
        check("did not touch the photos or the configuration", os.path.isfile(config))

        print("Start with Windows of another copy, and a netsh that fails")
        other = r'"D:\Another folder\vrcam-companion.exe" --hidden'
        reg_set("Run", "VRCam Companion", other)
        code = install({"VRCAM_TEST_NETSH_EXIT": "1"})
        check("if the rules cannot be added, the installation finishes anyway", code == 0 and os.path.isfile(app), f"code {code}")
        language = reg_value("App", "Language")
        check("without /LANG it records one of the three languages", language in ("en", "es", "ja"), str(language))
        code = install(options="/LANG=es")
        check("/LANG changes the language of an installation", code == 0 and reg_value("App", "Language") == "es", str(reg_value("App", "Language")))
        code, gone = uninstall()
        check("the uninstaller finishes successfully", code == 0 and gone, f"code {code}")
        check("the startup entry of another copy stays as it was", reg_value("Run", "VRCam Companion") == other)
    finally:
        for process in running:
            if process.poll() is None:
                process.kill()
        reg_delete_tree(TEST_KEY)
        shutil.rmtree(work, ignore_errors=True)
    print(f"{sum(checks)}/{len(checks)} checks passed")
    return 0 if all(checks) else 1


if __name__ == "__main__":
    sys.exit(main())
