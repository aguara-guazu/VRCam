"""SteamVR: where it is, whether it runs, and the switch of the emulation.

The switch changes three keys of steamvr.vrsettings and writes down what they
were, so that turning it off leaves the file as it was. SteamVR rewrites that
file when it closes, so the switch only moves while SteamVR is closed.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import time
import winreg
from pathlib import Path

import psutil

from . import DRIVER_DIST, DRIVER_NAME, STATE_DIR

SWITCH_FILE = STATE_DIR / "switch.json"

# What the emulation needs: the driver on, and its headset the one SteamVR takes.
SWITCH_KEYS: list[tuple[str, str, object]] = [
    (f"driver_{DRIVER_NAME}", "enable", True),
    ("steamvr", "forcedDriver", DRIVER_NAME),
    # Two drivers with a headset each would fight for the controllers' hands.
    ("steamvr", "activateMultipleDrivers", False),
]

SERVER_PROCESSES = ("vrserver.exe", "vrmonitor.exe", "vrcompositor.exe")


class SteamVRError(RuntimeError):
    pass


# -- paths ---------------------------------------------------------------------


def _openvr_paths() -> dict:
    path = Path(os.environ["LOCALAPPDATA"]) / "openvr" / "openvrpaths.vrpath"
    try:
        return json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError) as error:
        raise SteamVRError(f"cannot read {path}: is SteamVR installed and was it run once? ({error})") from error


def runtime_dir() -> Path:
    return Path(_openvr_paths()["runtime"][0])


def config_dir() -> Path:
    return Path(_openvr_paths()["config"][0])


def log_dir() -> Path:
    return Path(_openvr_paths()["log"][0])


def settings_file() -> Path:
    return config_dir() / "steamvr.vrsettings"


def steam_dir() -> Path:
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Valve\Steam") as key:
        return Path(winreg.QueryValueEx(key, "SteamPath")[0])


# -- processes -------------------------------------------------------------------


def running_processes() -> list[str]:
    names = set()
    for process in psutil.process_iter(["name"]):
        name = (process.info["name"] or "").lower()
        if name in SERVER_PROCESSES:
            names.add(name)
    return sorted(names)


def is_running() -> bool:
    return bool(running_processes())


def start() -> None:
    if is_running():
        return
    exe = runtime_dir() / "bin" / "win64" / "vrstartup.exe"
    if not exe.exists():
        raise SteamVRError(f"{exe} does not exist")
    subprocess.Popen([str(exe)], cwd=str(exe.parent), close_fds=True, creationflags=subprocess.DETACHED_PROCESS)


def stop(timeout: float = 30.0) -> bool:
    """Asks SteamVR to close, the way closing its window does. True when it did."""
    if not is_running():
        return True
    # Closing the status window is what its X button does: vrmonitor shuts the
    # rest down. Its other windows (VR View, pop-ups) close without that effect,
    # which is why `taskkill /IM vrmonitor.exe` is only the fallback.
    from . import capture

    status_windows = [w for w in capture.windows_of({"vrmonitor.exe"}) if w["title"] == "SteamVR Status"]
    if status_windows:
        capture.close_window(status_windows[0]["hwnd"])
    else:
        subprocess.run(["taskkill", "/IM", "vrmonitor.exe"], capture_output=True, text=True)
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not is_running():
            return True
        time.sleep(0.5)
    return False


# -- the driver in SteamVR's list ----------------------------------------------------


def _same_path(a: str | Path, b: str | Path) -> bool:
    return os.path.normcase(os.path.normpath(str(a))) == os.path.normcase(os.path.normpath(str(b)))


def driver_built() -> bool:
    return (DRIVER_DIST / "bin" / "win64" / f"driver_{DRIVER_NAME}.dll").exists()


def driver_registered() -> bool:
    return any(_same_path(p, DRIVER_DIST) for p in _openvr_paths().get("external_drivers") or [])


def _vrpathreg(*args: str) -> subprocess.CompletedProcess:
    exe = runtime_dir() / "bin" / "win64" / "vrpathreg.exe"
    return subprocess.run([str(exe), *args], capture_output=True, text=True, timeout=30)


def register_driver() -> None:
    if not driver_built():
        raise SteamVRError(f"the driver is not built: {DRIVER_DIST} has no library. Build tools/vr-puppet/driver first.")
    if driver_registered():
        return
    result = _vrpathreg("adddriver", str(DRIVER_DIST))
    if not driver_registered():
        raise SteamVRError(f"vrpathreg adddriver failed ({result.returncode}): {result.stdout} {result.stderr}")


def unregister_driver() -> None:
    if driver_registered():
        _vrpathreg("removedriver", str(DRIVER_DIST))


# -- the switch -----------------------------------------------------------------------


def _read_settings() -> dict:
    return json.loads(settings_file().read_text(encoding="utf-8-sig"))


def _write_settings(settings: dict) -> None:
    path = settings_file()
    temporary = path.with_suffix(".vrsettings.vrpuppet-tmp")
    # SteamVR writes this file with three spaces; it reads any valid JSON.
    temporary.write_text(json.dumps(settings, indent=3), encoding="utf-8")
    os.replace(temporary, path)


def emulation_enabled() -> bool:
    try:
        settings = _read_settings()
    except (OSError, ValueError):
        return False
    return all(settings.get(section, {}).get(key) == value for section, key, value in SWITCH_KEYS[:2])


def enable_emulation() -> dict:
    """Turns the virtual headset on for the next start of SteamVR."""
    if is_running():
        raise SteamVRError("SteamVR is running: close it first, it rewrites its settings when it closes.")
    register_driver()
    settings = _read_settings()

    if SWITCH_FILE.exists():
        # Already on (or left on by a session that died): keep the first record
        # of how the file was, that is the one to go back to.
        previous = json.loads(SWITCH_FILE.read_text(encoding="utf-8"))["previous"]
    else:
        STATE_DIR.mkdir(parents=True, exist_ok=True)
        backup = STATE_DIR / f"steamvr.vrsettings.{time.strftime('%Y%m%d-%H%M%S')}.bak"
        shutil.copy2(settings_file(), backup)
        previous = []
        for section, key, _ in SWITCH_KEYS:
            had = key in settings.get(section, {})
            previous.append({"section": section, "key": key, "had": had, "value": settings.get(section, {}).get(key)})
        SWITCH_FILE.write_text(json.dumps({"previous": previous, "backup": str(backup)}, indent=2), encoding="utf-8")

    for section, key, value in SWITCH_KEYS:
        settings.setdefault(section, {})[key] = value
    _write_settings(settings)
    return {"enabled": True, "changed": [f"{s}.{k} = {json.dumps(v)}" for s, k, v in SWITCH_KEYS], "previous": previous}


def disable_emulation() -> dict:
    """Puts the three keys back as they were before the emulation was turned on."""
    if is_running():
        raise SteamVRError("SteamVR is running: close it first, it rewrites its settings when it closes.")
    settings = _read_settings()
    if SWITCH_FILE.exists():
        previous = json.loads(SWITCH_FILE.read_text(encoding="utf-8"))["previous"]
    else:
        # No record: the keys did not exist before this tool, so they go.
        previous = [{"section": s, "key": k, "had": False, "value": None} for s, k, _ in SWITCH_KEYS]

    restored = []
    for item in previous:
        section = settings.get(item["section"], {})
        if item["had"]:
            settings.setdefault(item["section"], {})[item["key"]] = item["value"]
            restored.append(f"{item['section']}.{item['key']} = {json.dumps(item['value'])}")
        elif item["key"] in section:
            del section[item["key"]]
            if not section:
                settings.pop(item["section"], None)
            restored.append(f"{item['section']}.{item['key']} removed")
    _write_settings(settings)
    if SWITCH_FILE.exists():
        SWITCH_FILE.unlink()
    return {"enabled": False, "restored": restored}


# -- the log ---------------------------------------------------------------------------


def log_tail(lines: int = 60, contains: str | None = "vrpuppet") -> list[str]:
    path = log_dir() / "vrserver.txt"
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return []
    selected = [line for line in text.splitlines() if not contains or contains.lower() in line.lower()]
    return selected[-lines:]
