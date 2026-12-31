"""A record of everything around the camera while a person uses it.

The camera is tried by a person with a headset on. This runs next to that
and writes down what happened and when, so that a photo that came out wrong
can be explained afterwards:

- every avatar parameter VRChat sends over OSC, with its time;
- what VRChat reports over OSCQuery, to see what OSC did not say;
- the logs of VRChat and of SteamVR;
- each shot: what asked for it, how the camera was set, how long the
  companion app took to read it;
- each photo: the data the camera wrote into it and what its pixels measure
  (``photometa``), next to how the hand that held the camera moved;
- the headset, the controllers and the frame rate (``vrprobe``);
- pictures of the game window from just before each shot, when asked for.

It only listens and reads. It sends nothing to VRChat and changes nothing.

A session is a folder in ``state/monitor``:

    events.jsonl   one line per thing that happened, in order
    live.log       the same story in words, one line per thing worth reading
    summary.md     a table of the photos, rewritten after each one
    photos/        the measurements of each photo and a small copy of it
    screens/       the game window before each shot (only with screens on)
    vrchat.log     what VRChat logged meanwhile, whole
    poses.jsonl    headset and controllers, 30 times a second
    vr.jsonl       frames per second, once a second
"""

from __future__ import annotations

import collections
import io
import json
import math
import os
import queue
import re
import socket
import struct
import subprocess
import sys
import threading
import time
import tomllib
from datetime import datetime
from pathlib import Path

import psutil

from . import capture, oscwatch, photometa, steamvr, vrchat

STATE = Path(__file__).resolve().parents[2] / "state" / "monitor"
CURRENT = STATE / "current.json"
STOP = STATE / "STOP"

PARAMETERS = "/avatar/parameters/"
CAMERA = PARAMETERS + "VRCam/"
# Mouth shapes and voice level: many times a second, nothing to do with the camera.
SKIPPED = ("/Viseme", "/Voice")
WATCHED = ("VRChat.exe", "vrserver.exe", "vrcam-companion.exe")

# The names of the shutter speeds, one third of a stop apart (companion/src/nominal.rs).
SHUTTER = ["30 s", "25 s", "20 s", "15 s", "13 s", "10 s", "8 s", "6 s", "5 s", "4 s", "3.2 s", "2.5 s", "2 s", "1.6 s", "1.3 s", "1 s", "0.8 s", "0.6 s", "0.5 s", "0.4 s", "0.3 s"]
SHUTTER += [f"1/{d}" for d in (4, 5, 6, 8, 10, 13, 15, 20, 25, 30, 40, 50, 60, 80, 100, 125, 160, 200, 250, 320, 400, 500, 640)]
SHUTTER += [f"1/{d}" for d in (800, 1000, 1250, 1600, 2000, 2500, 3200, 4000, 5000, 6400, 8000)]

VRCHAT_LINE = re.compile(
    r"Error|Exception|\[Behaviour\] (Joining|Entering Room|Switching|OnLeftRoom|Finished entering)|VRCam|OSC|Device role changed|Immobile status|Avatar is Ready",
    re.IGNORECASE,
)
VRCHAT_NOISE = re.compile(r"Restoring controller visibility|StyleEngine|AVProVideo|Model failed validation|Abandoning request")
VRCHAT_FPS = re.compile(r"FPS: ([0-9.]+)")
STEAMVR_LINE = re.compile(r"standby|\[Error\]|vrcam|lost tracking|VRChat|438100|Quit", re.IGNORECASE)
PHOTO_NAME = re.compile(r"^((?:NitroCam|VRCam)_.+?_\d+x\d+)(_depth)?\.(dng|png)$", re.IGNORECASE)


class MonitorError(RuntimeError):
    pass


def _clock(moment: float) -> str:
    return datetime.fromtimestamp(moment).strftime("%H:%M:%S.%f")[:-3]


def _same(a, b) -> bool:
    if isinstance(a, float) or isinstance(b, float):
        try:
            return abs(float(a) - float(b)) < 1e-4
        except (TypeError, ValueError):
            return False
    return a == b


def read_settings(camera: dict) -> dict:
    """The sliders of the camera in the units of a camera.

    The same arithmetic as ``VRCamCommon.cginc``: everything goes in thirds
    of a stop. These are the sliders; in P, A and S the camera sets some of
    the values itself, and what a shot really used is in its photo.
    """
    out: dict = {}
    mode = camera.get("Mode")
    if isinstance(mode, int) and 0 <= mode <= 3:
        out["mode"] = "PASM"[mode]
    shutter = camera.get("Shutter")
    if isinstance(shutter, (int, float)):
        index = max(0, min(len(SHUTTER) - 1, round(float(shutter) * (len(SHUTTER) - 1))))
        out["shutter"] = SHUTTER[index]
        out["shutter_s"] = round(2.0 ** ((15 - index) / 3.0), 6)  # VRCamShutterTime
    aperture = camera.get("Aperture")
    if isinstance(aperture, (int, float)):
        out["f_number"] = round(2.0 ** ((3 + round(float(aperture) * 24)) / 6.0), 2)  # VRCamFNumber, f/1.4 to f/22
    iso = camera.get("ISO")
    if isinstance(iso, (int, float)):
        out["iso"] = round(100.0 * 2.0 ** ((round(float(iso) * 33) - 3) / 3.0))  # VRCamISO, 50 to 102400
    zoom = camera.get("Zoom")
    if isinstance(zoom, (int, float)):
        out["focal_mm"] = round(16.0 * 12.5 ** max(0.0, min(1.0, float(zoom))), 1)  # VRCamFocalMM
    scene = camera.get("SceneEV")
    if isinstance(scene, (int, float)):
        out["scene_ev"] = round(4.0 + 12.0 * max(0.0, min(1.0, float(scene))), 2)  # VRCamSceneEV
    compensation = camera.get("EVComp")
    if isinstance(compensation, (int, float)):
        out["ev_compensation"] = round(round((max(0.0, min(1.0, float(compensation))) - 0.5) * 18.0) / 3.0, 2)  # VRCamEVComp
    focus_mode = camera.get("AFMode")
    if isinstance(focus_mode, int) and 0 <= focus_mode <= 2:
        out["focus_mode"] = ("AF-S", "AF-C", "MF")[focus_mode]
    if isinstance(camera.get("AutoISO"), bool):
        out["auto_iso"] = camera["AutoISO"]
    return out


def _shutter_text(seconds: float | None) -> str:
    """The name of a shutter speed: 0.0197 s is 1/50."""
    if not seconds or seconds <= 0:
        return "?"
    index = round(15 - 3 * math.log2(seconds))
    return SHUTTER[index] if 0 <= index < len(SHUTTER) else f"{seconds:g} s"


def photo_roots() -> dict[str, Path]:
    """Where the companion app leaves its files: its configuration, or its defaults."""
    pictures = Path(os.environ["USERPROFILE"]) / "Pictures"
    # The one of when it was called VRCam goes on if it is there (companion/src/output.rs).
    base = pictures / ("VRCam" if (pictures / "VRCam").is_dir() else "Nitro Cam")
    raws = None
    config = Path(os.environ.get("APPDATA", "")) / "VRCam Companion" / "vrcam-companion.toml"
    if config.is_file():
        try:
            output = tomllib.loads(config.read_text(encoding="utf-8")).get("output", {})
            if output.get("dir"):
                base = Path(output["dir"])
            if output.get("raw_dir"):
                raws = Path(output["raw_dir"])
        except (OSError, ValueError):
            pass
    return {"pictures": base / "pictures", "raws": raws or base / "raws", "diagnostics": base / "diagnostics"}


class Monitor:
    def __init__(self, folder: Path, roots: dict[str, Path], osc_port: int, screens: bool, vr: bool):
        self.folder = folder
        self.roots = roots
        self.osc_port = osc_port
        self.screens_wanted = screens
        self.vr_wanted = vr
        self.started = time.time()
        self.stop = threading.Event()

        self._write = threading.Lock()
        self._summary_lock = threading.Lock()
        self._events = (folder / "events.jsonl").open("a", encoding="utf-8", buffering=1)
        self._live = (folder / "live.log").open("a", encoding="utf-8", buffering=1)

        self.values: dict[str, object] = {}
        self._heard_at: dict[str, float] = {}
        self._logged: dict[str, tuple[float, float]] = {}
        self.osc_bound = False
        self.running: set[str] = set()

        self._shots_lock = threading.Lock()
        self.shots: list[dict] = []
        self.photos: list[dict] = []
        self.failed_readings: list[str] = []
        self._half_at = 0.0
        self._last_capture = None
        self._busy_until = 0.0
        self._recent_screens: collections.deque = collections.deque(maxlen=2)
        self._analysis: queue.Queue = queue.Queue()
        self.world = None
        self.avatar = None

    # -- writing ------------------------------------------------------------------

    def event(self, source: str, kind: str, at: float | None = None, **fields) -> None:
        moment = at if at is not None else time.time()
        record = {"ts": round(moment, 3), "at": _clock(moment), "src": source, "kind": kind, **fields}
        line = json.dumps(record, ensure_ascii=False, default=str)
        with self._write:
            self._events.write(line + "\n")

    def say(self, text: str, at: float | None = None) -> None:
        line = f"{_clock(at if at is not None else time.time())} {text}"
        with self._write:
            self._live.write(line + "\n")
        print(line, flush=True)

    def camera(self) -> dict:
        return {k[len(CAMERA) :]: v for k, v in list(self.values.items()) if k.startswith(CAMERA)}

    def camera_on(self) -> bool:
        return self.values.get(CAMERA + "On") is True

    # -- OSC ----------------------------------------------------------------------

    def _osc(self) -> None:
        sock = None
        warned = False
        while not self.stop.is_set():
            if sock is None:
                try:
                    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
                    sock.bind(("127.0.0.1", self.osc_port))
                    sock.settimeout(0.5)
                    self.osc_bound = True
                    self.event("monitor", "osc_listening", port=self.osc_port)
                    if warned:
                        self.say(f"OSC: port {self.osc_port} is free now, listening")
                except OSError as error:
                    sock = None
                    self.osc_bound = False
                    if not warned:
                        warned = True
                        self.event("monitor", "osc_port_busy", port=self.osc_port, error=str(error))
                        self.say(f"OSC: port {self.osc_port} is taken by another program; following the camera over OSCQuery, four times a second, until it is free")
                    self.stop.wait(5.0)
                    continue
            try:
                data, _ = sock.recvfrom(65536)
            except socket.timeout:
                continue
            except OSError:
                continue
            now = time.time()
            try:
                messages = oscwatch.decode(data)
            except (ValueError, struct.error, IndexError):
                continue
            for address, value in messages:
                self._heard_at[address] = now
                self._value(address, value, "osc", now)
        if sock is not None:
            sock.close()

    def _value(self, address: str, value, source: str, now: float) -> None:
        previous = self.values.get(address)
        self.values[address] = value
        if any(noise in address for noise in SKIPPED):
            return
        of_camera = address.startswith(CAMERA)
        if not of_camera and isinstance(value, float):
            # The body sends its speed many times a second: a sample is enough.
            when, last = self._logged.get(address, (0.0, math.inf))
            if now - when < 0.25 and abs(value - last) < 0.05:
                return
            self._logged[address] = (now, value)
        shown = round(value, 5) if isinstance(value, float) else value
        name = address[len(PARAMETERS) :] if address.startswith(PARAMETERS) else address
        self.event(source, "value", at=now, name=name, value=shown)

        if address == "/avatar/change" and value != previous:
            self.avatar = value
            self.say(f"avatar: {value}", at=now)
        # Over OSCQuery a value arrives late and without its moment: it updates
        # what is known, and counts as a press only when OSC is not there.
        if of_camera and (source == "osc" or not self.osc_bound):
            self._camera_changed(address[len(CAMERA) :], value, previous, now)

    def _camera_changed(self, key: str, value, previous, now: float) -> None:
        if key == "On" and value != previous:
            self.say("camera on" if value else "camera off", at=now)
        elif key == "Half" and value is True:
            self._half_at = now
        elif key == "Full" and value is True and previous is not True:
            self._trigger("trigger", now)
        elif key == "Shoot" and value is True and previous is not True:
            self._trigger("menu", now)
        elif key == "Count" and value is True and previous is not True:
            self._trigger("timer", now)
        elif key == "Count" and value is False and previous is True:
            # The countdown is over: this is when the camera fires.
            waiting = self._pending(now)
            if waiting and waiting[-1]["trigger"] == "timer" and "fired_at" not in waiting[-1]:
                waiting[-1]["fired_at"] = now
                self.event("shot", "countdown_over", at=now, id=waiting[-1]["id"], after_s=round(now - waiting[-1]["ts"], 3))
        elif key == "Page" and isinstance(value, (int, float)):
            self._page(int(round(float(value) * 100)), now)

    # -- shots --------------------------------------------------------------------

    def _pending(self, now: float) -> list[dict]:
        """The shots still waiting for their photo, oldest first.

        The camera takes one photo at a time and the app reads them in order,
        so a photo belongs to the oldest of these. A shot that has waited far
        longer than its shutter and a reading take is left without one.
        """
        return [s for s in self.shots if "photo" not in s and now - s["ts"] < float(s["settings"].get("shutter_s") or 0.0) + 180.0]

    def _trigger(self, kind: str, now: float) -> dict:
        with self._shots_lock:
            pending = self._pending(now)
            waiting = pending[-1] if pending else None
            if waiting is not None:
                age = now - waiting.get("fired_at", waiting["ts"])
                still_open = age < float(waiting["settings"].get("shutter_s") or 0.0) + 1.5
                counting = waiting["trigger"] == "timer" and "fired_at" not in waiting and now - waiting["ts"] < 45.0
                # The trigger pressed again while the shutter is open, or the timer reaching its end, is the same shot.
                if age < 1.0 or still_open or counting:
                    waiting.setdefault("again", []).append({"what": kind, "after_s": round(now - waiting["ts"], 3)})
                    self.event("shot", "asked_again", at=now, id=waiting["id"], trigger=kind, after_s=round(now - waiting["ts"], 3))
                    return waiting
            camera = self.camera()
            settings = read_settings(camera)
            shot = {
                "id": len(self.shots) + 1,
                "ts": now,
                "at": _clock(now),
                "trigger": kind,
                "settings": settings,
                "camera": {k: (round(v, 5) if isinstance(v, float) else v) for k, v in sorted(camera.items()) if not k.startswith("T/")},
            }
            if 0 < now - self._half_at < 10.0 and kind == "trigger":
                shot["half_to_full_s"] = round(now - self._half_at, 3)
            self.shots.append(shot)
        # No pictures of the window while the shutter is open or the photo is being read.
        self._busy_until = now + 30.0 + float(settings.get("shutter_s") or 0.0)
        shot["screens"] = self._save_screens(shot)
        self.event("shot", "asked", at=now, id=shot["id"], trigger=kind, settings=settings, camera=shot["camera"], half_to_full_s=shot.get("half_to_full_s"))
        described = f"{settings.get('mode', '?')} {settings.get('shutter', '?')} f/{settings.get('f_number', '?')} ISO {settings.get('iso', '?')} {settings.get('focal_mm', '?')} mm {settings.get('focus_mode', '')}"
        note = "" if settings.get("mode") == "M" else " (the sliders; in P, A and S the camera sets some itself)"
        self.say(f"shot {shot['id']} ({kind}): {described}{note}", at=now)
        return shot

    def _page(self, page: int, now: float) -> None:
        if page <= 0:
            return
        pending = self._pending(now)
        # A reading nobody was seen asking a photo for: the button of the screen, or a held photo read again.
        shot = pending[0] if pending else self._trigger("screen button or a reading asked from the app", now)
        pages = shot.setdefault("pages", {"asked": 0, "highest": 0})
        if pages["asked"] == 0:
            pages["first_after_s"] = round(now - shot.get("fired_at", shot["ts"]), 3)
        if page >= 2 and "reading_from" not in shot:
            shot["reading_from"] = now
        pages["asked"] += 1
        pages["highest"] = max(pages["highest"], page)
        shot["last_page_at"] = now

    def _save_screens(self, shot: dict) -> list[str]:
        names = []
        for moment, data, how in list(self._recent_screens):
            if shot["ts"] - moment > 30.0:
                continue
            name = f"shot{shot['id']:03d}_{shot['ts'] - moment:04.1f}s_before_{how}.jpg"
            (self.folder / "screens" / name).write_bytes(data)
            names.append(name)
        return names

    # -- OSCQuery -----------------------------------------------------------------

    def _query(self) -> None:
        endpoint = None
        snapshot_due = True
        while not self.stop.wait(3.0 if self.osc_bound else 0.25):
            if "VRChat.exe" not in self.running:
                endpoint, snapshot_due = None, True
                continue
            try:
                if endpoint is None:
                    endpoint = vrchat.oscquery()
                    if endpoint is None:
                        continue
                    self.event("query", "found", **endpoint)
                tree = vrchat._get_json(f"http://127.0.0.1:{endpoint['http_port']}/", timeout=2.0)
            except (OSError, ValueError):
                endpoint = None
                continue
            values: dict = {}
            vrchat._flatten(tree, values)
            now = time.time()
            avatar = values.get("/avatar/change")
            if avatar != self.values.get("/avatar/change"):
                snapshot_due = True
            if snapshot_due:
                snapshot_due = False
                camera = {k[len(CAMERA) :]: v for k, v in values.items() if k.startswith(CAMERA)}
                self.event("query", "snapshot", at=now, avatar=avatar, avatar_name=values.get("/avatar/name"), camera=camera, settings=read_settings(camera))
                if camera:
                    self.say(f"avatar {values.get('/avatar/name')!r} carries the camera: {len(camera)} parameters, camera {'on' if camera.get('On') else 'off'}", at=now)
                else:
                    self.say(f"avatar {values.get('/avatar/name')!r} does not carry the camera", at=now)
            for address, value in values.items():
                if not (address.startswith(CAMERA) or address in ("/avatar/change", "/avatar/name") or "/Gesture" in address):
                    continue
                if now - self._heard_at.get(address, 0.0) < 1.5:
                    continue  # OSC just said it, and said when
                if address not in self.values or not _same(self.values[address], value):
                    self._value(address, value, "query", now)

    # -- the logs -----------------------------------------------------------------

    def _follow(self, find, sink, on_line) -> None:
        """Feeds ``on_line`` with what is added to the newest file ``find`` returns."""
        path, offset, rest = None, 0, b""
        while not self.stop.wait(0.5):
            try:
                newest = find()
                if newest is None:
                    continue
                size = newest.stat().st_size
                if newest != path:
                    # A file from before the monitor belongs to a program already open: from its end.
                    old = path is None and newest.stat().st_ctime < self.started - 2.0
                    path, offset, rest = newest, (size if old else 0), b""
                    self.event("monitor", "following", file=str(path), from_byte=offset)
                if size < offset:
                    offset, rest = 0, b""  # written anew
                if size == offset:
                    continue
                with path.open("rb") as handle:
                    handle.seek(offset)
                    chunk = handle.read(size - offset)
                offset += len(chunk)
                if sink is not None:
                    sink.write(chunk)
                    sink.flush()
                lines = (rest + chunk).split(b"\n")
                rest = lines.pop()
                for raw in lines:
                    text = raw.decode("utf-8", "replace").strip()
                    if text:
                        on_line(text)
            except OSError:
                continue

    def _vrchat_log(self) -> None:
        budget = {"second": 0, "count": 0}
        with (self.folder / "vrchat.log").open("ab") as sink:

            def on_line(text: str) -> None:
                fps = VRCHAT_FPS.search(text)
                if fps and "Selfie Expression" in text:
                    self.event("vrchat", "fps", fps=float(fps.group(1)))
                    return
                if VRCHAT_NOISE.search(text) or not VRCHAT_LINE.search(text):
                    return
                second = int(time.time())
                if budget["second"] != second:
                    budget["second"], budget["count"] = second, 0
                budget["count"] += 1
                if budget["count"] > 15:
                    return  # the whole log is in vrchat.log
                self.event("vrchat", "log", line=text[:500])
                if "Joining or Creating Room:" in text:
                    self.world = text.split("Joining or Creating Room:", 1)[1].strip()
                    self.say(f"world: {self.world}")
                elif "[Behaviour] Joining " in text and "wrld_" in text:
                    kind = "private" if "~private" in text else "friends" if "~friends" in text or "~hidden" in text else "group" if "~group" in text else "public"
                    self.say(f"instance: {kind}")
                elif "Error" in text and ("VRCam" in text or "OSC" in text):
                    self.say(f"VRChat: {text[:200]}")

            self._follow(vrchat.log_file, sink, on_line)

    def _steamvr_log(self) -> None:
        budget = {"second": 0, "count": 0}

        def find() -> Path | None:
            try:
                path = steamvr.log_dir() / "vrserver.txt"
            except (steamvr.SteamVRError, OSError, KeyError, ValueError):
                return None
            return path if path.is_file() else None

        def on_line(text: str) -> None:
            if not STEAMVR_LINE.search(text):
                return
            second = int(time.time())
            if budget["second"] != second:
                budget["second"], budget["count"] = second, 0
            budget["count"] += 1
            if budget["count"] <= 10:
                self.event("steamvr", "log", line=text[:400])

        self._follow(find, None, on_line)

    def _processes(self) -> None:
        first = True
        while first or not self.stop.wait(3.0):
            names = {(p.info["name"] or "") for p in psutil.process_iter(["name"])}
            lowered = {n.lower() for n in names}
            now_running = {w for w in WATCHED if w.lower() in lowered}
            for name in sorted(now_running - self.running):
                self.event("monitor", "process_up", name=name)
                if not first:
                    self.say(f"{name} opened")
            for name in sorted(self.running - now_running):
                self.event("monitor", "process_down", name=name)
                self.say(f"{name} closed")
            self.running = now_running
            if first:
                first = False
                self.say("running: " + (", ".join(sorted(now_running)) or "neither VRChat nor SteamVR nor the companion app"))
                if "vrcam-companion.exe" not in now_running:
                    self.say("the companion app is not open: without it no photo is saved")

    # -- the files of the photos -----------------------------------------------------

    def _folders(self):
        month = datetime.now().strftime("%Y-%m")
        yield self.roots["pictures"] / month, "pictures"
        yield self.roots["raws"] / month, "raws"
        yield self.roots["diagnostics"], "diagnostics"

    def _files(self) -> None:
        known: dict[str, dict] = {}
        pending: dict[str, dict] = {}
        while not self.stop.wait(0.5):
            now = time.time()
            for folder, role in self._folders():
                try:
                    entries = [e for e in os.scandir(folder) if e.is_file()]
                except OSError:
                    continue
                for entry in entries:
                    try:
                        stat = entry.stat()
                    except OSError:
                        continue
                    info = known.get(entry.path)
                    if info is None:
                        if stat.st_mtime < self.started - 2.0:
                            known[entry.path] = {"done": True}
                            continue
                        info = known[entry.path] = {"done": False, "size": -1, "first": now, "since": now}
                        self.event("file", "appeared", folder=role, name=entry.name, size=stat.st_size)
                    if info["done"]:
                        continue
                    if stat.st_size != info["size"]:
                        info["size"], info["since"] = stat.st_size, now
                        continue
                    if stat.st_size > 0 and now - info["since"] >= 1.5:
                        info["done"] = True
                        self.event("file", "written", folder=role, name=entry.name, size=stat.st_size, seconds=round(info["since"] - info["first"], 2))
                        if role == "diagnostics":
                            self.failed_readings.append(entry.name)
                            self.say(f"the companion app left a failed reading: diagnostics\\{entry.name}")
                            self._summary()
                            continue
                        match = PHOTO_NAME.match(entry.name)
                        if not match:
                            continue
                        kind = "depth" if match.group(2) else "dng" if match.group(3).lower() == "dng" else "picture"
                        slot = pending.setdefault(match.group(1), {"since": now})
                        slot[kind] = Path(entry.path)
            # The developed picture is the last file of a shot; without it, wait a little and go on.
            for stem, slot in list(pending.items()):
                if "dng" in slot and ("picture" in slot or now - slot["since"] > 15.0):
                    del pending[stem]
                    self._analysis.put((stem, slot, now))

    def _analyze(self) -> None:
        while not self.stop.is_set():
            try:
                stem, files, seen = self._analysis.get(timeout=0.5)
            except queue.Empty:
                continue
            for attempt in range(3):
                try:
                    self._photo(stem, files, seen)
                    break
                except Exception as error:  # noqa: BLE001 - one photo that cannot be read does not stop the record
                    # A file still being written reads as a broken one: give it time.
                    if attempt < 2 and not self.stop.wait(3.0):
                        continue
                    self.event("photo", "error", name=stem, error=f"{type(error).__name__}: {error}")
                    self.say(f"photo {stem}: could not be measured ({type(error).__name__}: {error})")
                    break

    def _photo(self, stem: str, files: dict, seen: float) -> None:
        meta = photometa.read_xmp(files["dng"])
        picture, depth = files.get("picture"), files.get("depth")
        report = photometa.analyze(picture, depth, meta) if picture is not None else {}
        marks = photometa.flags(report, meta)

        with self._shots_lock:
            pending = self._pending(time.time())
            shot = pending[0] if pending else None
            if shot is not None:
                shot["photo"] = stem
        # The camera numbers its photos: a number skipped is a photo that was never saved.
        capture = (meta.get("Instance"), meta.get("CaptureId"))
        if None not in capture:
            before = self._last_capture
            if before and before[0] == capture[0] and capture[1] - before[1] > 1:
                marks.append(f"the camera numbered this photo {capture[1]:.0f} and the one before {before[1]:.0f}: {capture[1] - before[1] - 1:.0f} in between were never saved")
            self._last_capture = capture
        if shot is not None and shot["camera"].get("Follow") is True:
            # The focus was following what was touched, not the middle of the frame.
            marks = [mark for mark in marks if not mark.startswith("the middle of the frame")]
        record: dict = {"name": stem, "files": {k: str(v) for k, v in files.items() if isinstance(v, Path)}, "meta": meta, "measured": report, "flags": marks}
        if shot is not None:
            fired = shot.get("fired_at", shot["ts"])
            timing = {"asked_at": shot["at"], "trigger": shot["trigger"], "files_after_s": round(seen - fired, 2)}
            if "fired_at" in shot:
                timing["countdown_s"] = round(fired - shot["ts"], 2)
            if "again" in shot:
                timing["asked_again"] = shot["again"]
            if "half_to_full_s" in shot:
                timing["half_to_full_s"] = shot["half_to_full_s"]
            if "reading_from" in shot:
                timing["reading_started_after_s"] = round(shot["reading_from"] - fired, 2)
                timing["reading_s"] = round(shot.get("last_page_at", shot["reading_from"]) - shot["reading_from"], 2)
            if "pages" in shot:
                timing["pages"] = shot["pages"]
            record["shot"] = {"id": shot["id"], **timing, "sliders": shot["settings"], "screens": shot.get("screens", [])}
            motion = self._motion(shot, meta, report)
            if motion:
                record["motion"] = motion
                streak = motion.get("streak_px_far")
                asked = meta.get("ExposureTime") or 0
                if streak is not None and streak > 8 and asked < 1 / 15:
                    marks.append(f"the hand turned {motion['turned_deg']:.1f}° while the shutter was open: about {streak:.0f} px of streak at a distance")
            frames = self._frames(fired, fired + float(meta.get("ExposureActual") or 0) + 0.5)
            if frames:
                record["frames"] = frames
        if picture is not None:
            from PIL import Image

            with Image.open(picture) as opened:
                small = opened.convert("RGB")
                small.thumbnail((1280, 1280))
                small.save(self.folder / "photos" / f"{stem}.jpg", "JPEG", quality=85)
        (self.folder / "photos" / f"{stem}.json").write_text(json.dumps(record, indent=1, ensure_ascii=False, default=str), encoding="utf-8")
        self.photos.append(record)
        self._busy_until = time.time() + 0.5
        self.event("photo", "measured", name=stem, shot=shot["id"] if shot else None, flags=marks, meta=meta, measured={k: v for k, v in report.items() if k != "bands"})
        self.say(self._photo_line(record))
        self._summary()

    def _photo_line(self, record: dict) -> str:
        meta, report = record["meta"], record["measured"]
        parts = [f"photo {record['name']}"]
        if meta:
            parts.append(
                f"{meta.get('ExposureMode', '?')} {_shutter_text(meta.get('ExposureTime'))} f/{meta.get('FNumber', 0):.1f} ISO {meta.get('ISO', 0):.0f} "
                f"{meta.get('FocalLength', 0):.0f} mm, focus {meta.get('FocusDistance', 0):.2f} m ({meta.get('FocusMode', '?')})"
            )
        shutter = report.get("shutter", {})
        if "actual_s" in shutter:
            parts.append(f"open {shutter['actual_s']:.3f} s in {shutter.get('frames', '?')} frames")
        exposure = report.get("exposure")
        if exposure:
            parts.append(f"level {exposure['mean']:.0f}/255, burnt {exposure['clipped_high']:.0%}")
        depth = report.get("depth", {})
        if depth.get("sharpest_band_m"):
            nearest, farthest = depth["sharpest_band_m"]
            parts.append(f"sharpest {nearest:g} to {'infinity' if farthest is None else f'{farthest:g}'} m")
        line = " | ".join(parts)
        return line + (" | CHECK: " + "; ".join(record["flags"]) if record["flags"] else " | nothing odd")

    # -- what SteamVR saw -----------------------------------------------------------

    def _tail(self, name: str, since: float, rate_bytes: float) -> list[dict]:
        path = self.folder / name
        if not path.is_file():
            return []
        size = path.stat().st_size
        with path.open("rb") as handle:
            handle.seek(max(0, size - int((time.time() - since + 5.0) * rate_bytes)))
            lines = handle.read().split(b"\n")[1:]
        out = []
        for raw in lines:
            try:
                entry = json.loads(raw)
            except ValueError:
                continue
            if entry.get("ts", 0) >= since:
                out.append(entry)
        return out

    def _motion(self, shot: dict, meta: dict, report: dict) -> dict | None:
        """How the hand with the camera moved while the shutter was open.

        The shutter opens some time after the press (the focus comes first),
        and that time is not known from outside: this takes the press as the
        start, so it is a guide and not a measurement.
        """
        open_for = float(meta.get("ExposureActual") or meta.get("ExposureTime") or 0.0)
        camera = shot.get("camera", {})
        if camera.get("Loose") is True or camera.get("Tripod") is True:
            return {"held": False, "note": "the camera was left in the air: the hand did not move it"}
        hand = "left" if camera.get("Left") is True else "right"
        fired = shot.get("fired_at", shot["ts"])
        samples = [s for s in self._tail("poses.jsonl", fired - 0.2, 30 * 420) if hand in s and s["ts"] <= fired + open_for + 0.2]
        if len(samples) < 2:
            return None
        first = samples[0][hand]
        turned = 0.0
        path = 0.0
        last = first
        for sample in samples[1:]:
            pose = sample[hand]
            dot = abs(sum(a * b for a, b in zip(first["q"], pose["q"])))
            turned = max(turned, math.degrees(2.0 * math.acos(min(1.0, dot))))
            path += math.dist(last["p"], pose["p"])
            last = pose
        out = {"held": True, "hand": hand, "samples": len(samples), "seconds": round(samples[-1]["ts"] - samples[0]["ts"], 3), "turned_deg": round(turned, 2), "path_m": round(path, 4)}
        focal = meta.get("FocalLength")
        long_side = max(report.get("width", 0), report.get("height", 0))
        if focal and long_side:
            out["streak_px_far"] = round(math.radians(turned) * focal / photometa.SENSOR_WIDTH_MM * long_side, 1)
        return out

    def _frames(self, start: float, end: float) -> dict | None:
        rows = [r for r in self._tail("vr.jsonl", start - 1.0, 400) if r.get("kind") == "frames" and r["ts"] <= end + 1.0]
        if not rows:
            return None
        rates = [r["submitted_per_s"] for r in rows]
        return {
            "seconds_seen": len(rows),
            "game_frames_per_s_mean": round(sum(rates) / len(rates), 1),
            "game_frames_per_s_min": min(rates),
            "dropped": sum(r["dropped"] for r in rows),
            "reprojected": sum(r["reprojected"] for r in rows),
        }

    def _probe(self) -> None:
        """Keeps ``vrprobe`` running next to the monitor."""
        stop_file = self.folder / "STOP_PROBE"
        stop_file.unlink(missing_ok=True)
        said = {"connected": False}
        seen = 0
        child = None
        while not self.stop.is_set():
            if child is None or child.poll() is not None:
                if child is not None:
                    self.event("monitor", "probe_ended", code=child.returncode)
                    if child.returncode == 2:
                        self.say("SteamVR: the openvr module is missing; no poses and no frame rate")
                        return
                    if self.stop.wait(10.0):
                        break
                child = subprocess.Popen(  # noqa: S603 - this interpreter, this package
                    [sys.executable, "-m", "vrpuppet.vrprobe", str(self.folder), str(os.getpid())],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                )
            self.stop.wait(2.0)
            # Its news go to the story as well.
            path = self.folder / "vr.jsonl"
            if path.is_file():
                with path.open("rb") as handle:
                    handle.seek(seen)
                    chunk = handle.read()
                complete = chunk.rfind(b"\n") + 1
                seen += complete
                for raw in chunk[:complete].split(b"\n"):
                    try:
                        entry = json.loads(raw)
                    except ValueError:
                        continue
                    if entry.get("kind") == "connected" and not said["connected"]:
                        said["connected"] = True
                        self.say(f"SteamVR: connected; it draws {entry.get('render_width')} x {entry.get('render_height')} for each eye")
                    elif entry.get("kind") == "disconnected":
                        said["connected"] = False
                        self.say(f"SteamVR: disconnected ({entry.get('reason')})")
        stop_file.write_text("stop", encoding="utf-8")
        if child is not None:
            try:
                child.wait(timeout=4.0)
            except subprocess.TimeoutExpired:
                child.kill()
        stop_file.unlink(missing_ok=True)

    # -- the window -----------------------------------------------------------------

    def _screens(self) -> None:
        while not self.stop.wait(4.0):
            now = time.time()
            if not self.camera_on() or now < self._busy_until:
                continue
            try:
                windows = [w for w in capture.windows_of({"VRChat.exe"}) if not w["minimized"]]
                if not windows:
                    continue
                image, how = capture.capture_window(windows[0]["hwnd"])
            except (capture.CaptureError, OSError):
                continue
            image.thumbnail((1280, 1280))
            buffer = io.BytesIO()
            image.save(buffer, "JPEG", quality=80)
            self._recent_screens.append((now, buffer.getvalue(), how))

    # -- the summary ----------------------------------------------------------------

    def _summary(self) -> None:
        lines = [
            f"# Nitro Cam monitor: session {self.folder.name}",
            "",
            f"- Started: {datetime.fromtimestamp(self.started):%Y-%m-%d %H:%M:%S}. Written: {datetime.now():%H:%M:%S}.",
            f"- World: {self.world or 'not seen yet'}.",
            f"- Shots asked for: {len(self.shots)}. Photos saved: {len(self.photos)}. Failed readings: {len(self.failed_readings)}.",
            "",
            "## Photos",
            "",
            "| Shot | Asked at | Mode | Shutter asked | Open (s) | Frames | Game fps | f/ | ISO | Focal (mm) | Focus (m) | Middle (m) | Sharpest (m) | Level | Burnt | Check |",
            "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
        ]
        for record in self.photos:
            meta, report = record["meta"], record["measured"]
            shot, shutter, depth, exposure = record.get("shot", {}), report.get("shutter", {}), report.get("depth", {}), report.get("exposure", {})
            band = depth.get("sharpest_band_m")
            cells = [
                str(shot.get("id", "?")),
                shot.get("asked_at", "?"),
                str(meta.get("ExposureMode", "?")),
                _shutter_text(meta.get("ExposureTime")),
                f"{shutter['actual_s']:.3f}" if "actual_s" in shutter else "?",
                str(shutter.get("frames", "?")),
                str(record.get("frames", {}).get("game_frames_per_s_mean", "?")),
                f"{meta.get('FNumber', 0):.1f}",
                f"{meta.get('ISO', 0):.0f}",
                f"{meta.get('FocalLength', 0):.0f}",
                f"{meta.get('FocusDistance', 0):.2f}",
                f"{depth['middle_m']:.2f}" if depth.get("middle_m") else "?",
                f"{band[0]:g} to {'inf' if band[1] is None else f'{band[1]:g}'}" if band else "?",
                f"{exposure.get('mean', 0):.0f}",
                f"{exposure.get('clipped_high', 0):.0%}",
                "; ".join(record["flags"]) or "",
            ]
            lines.append("| " + " | ".join(cells) + " |")
        lines.append("")
        for record in self.photos:
            bands = record["measured"].get("bands")
            if not bands:
                continue
            lines += [f"### {record['name']}: blur by distance", "", "| Distance (m) | Share of the frame | Edges | Edge sigma (px) | Blur radius measured (px) | Blur radius of the lens model (px) |", "| --- | --- | --- | --- | --- | --- |"]
            for band in bands:
                far = "inf" if band["to_m"] is None else f"{band['to_m']:g}"
                more = ">= " if band.get("at_least") else ""
                radius = f"{more}{band['blur_radius_px']}" if "blur_radius_px" in band else ""
                lines.append(f"| {band['from_m']:g} to {far} | {band['share']:.1%} | {band.get('edge_pixels', 0)} | {band.get('sigma_px', '')} | {radius} | {band.get('coc_px', '')} |")
            lines.append("")
        without = [s for s in self.shots if "photo" not in s]
        if without:
            lines += ["## Shots without a photo", ""]
            lines += [f"- Shot {s['id']} at {s['at']} ({s['trigger']}): {json.dumps(s['settings'])}" for s in without]
            lines.append("")
        if self.failed_readings:
            lines += ["## Failed readings", ""] + [f"- `diagnostics\\{name}`" for name in self.failed_readings] + [""]
        with self._summary_lock:
            (self.folder / "summary.md").write_text("\n".join(lines), encoding="utf-8")

    # -- running --------------------------------------------------------------------

    def run(self) -> None:
        jobs = [self._processes, self._osc, self._query, self._vrchat_log, self._steamvr_log, self._files, self._analyze]
        if self.screens_wanted:
            jobs.append(self._screens)
        if self.vr_wanted:
            jobs.append(self._probe)
        threads = [threading.Thread(target=self._guarded(job), name=job.__name__, daemon=True) for job in jobs]
        self.event("monitor", "started", folder=str(self.folder), roots={k: str(v) for k, v in self.roots.items()}, osc_port=self.osc_port, screens=self.screens_wanted, vr=self.vr_wanted)
        self.say(f"monitor started: {self.folder}")
        self._summary()
        for thread in threads:
            thread.start()
        try:
            while not STOP.exists():
                time.sleep(0.5)
        except KeyboardInterrupt:
            pass
        self.stop.set()
        for thread in threads:
            thread.join(timeout=6.0)
        self._summary()
        self.event("monitor", "stopped", shots=len(self.shots), photos=len(self.photos))
        self.say(f"monitor stopped: {len(self.shots)} shots, {len(self.photos)} photos")

    def _guarded(self, job):
        def run() -> None:
            try:
                job()
            except Exception as error:  # noqa: BLE001 - one part that breaks is said, the others go on
                self.event("monitor", "part_failed", part=job.__name__, error=f"{type(error).__name__}: {error}")
                self.say(f"monitor: {job.__name__} stopped ({type(error).__name__}: {error})")

        return run


# -- from the command line ---------------------------------------------------------------


def _alive(pid: int) -> bool:
    try:
        return psutil.pid_exists(pid) and "python" in psutil.Process(pid).name().lower()
    except psutil.Error:
        return False


def run(name: str | None = None, screens: bool = False, vr: bool = True, osc_port: int = oscwatch.LISTEN_PORT, pictures: str | None = None, raws: str | None = None) -> dict:
    """Records until it is stopped: Ctrl+C, or ``monitor-stop`` from another terminal.

    ``screens`` keeps pictures of the game window from before each shot. It is
    off unless asked for: copying the window of a game that is drawing for a
    headset may cost it a frame, and the frames are part of what is looked at.
    """
    try:
        # The game comes first: this only takes the processor when it is free.
        psutil.Process().nice(psutil.BELOW_NORMAL_PRIORITY_CLASS)
    except (psutil.Error, AttributeError):
        pass
    STATE.mkdir(parents=True, exist_ok=True)
    if CURRENT.is_file():
        try:
            other = json.loads(CURRENT.read_text(encoding="utf-8"))
        except ValueError:
            other = {}
        if _alive(int(other.get("pid", 0))):
            raise MonitorError(f"a monitor is already recording in {other.get('folder')}: stop it first with monitor-stop")
    STOP.unlink(missing_ok=True)
    folder = STATE / (name or datetime.now().strftime("%Y-%m-%d_%H-%M-%S"))
    for part in ("photos", "screens"):
        (folder / part).mkdir(parents=True, exist_ok=True)
    roots = photo_roots()
    if pictures:
        roots["pictures"] = Path(pictures)
    if raws:
        roots["raws"] = Path(raws)
    CURRENT.write_text(json.dumps({"pid": os.getpid(), "folder": str(folder), "started": datetime.now().isoformat(timespec="seconds")}), encoding="utf-8")
    monitor = Monitor(folder, roots, osc_port, screens, vr)
    try:
        monitor.run()
    finally:
        CURRENT.unlink(missing_ok=True)
        STOP.unlink(missing_ok=True)
    return {"folder": str(folder), "shots": len(monitor.shots), "photos": len(monitor.photos), "failed_readings": len(monitor.failed_readings)}


def request_stop(wait: float = 10.0) -> dict:
    """Asks the monitor that is recording to stop, and waits for it."""
    if not CURRENT.is_file():
        return {"stopped": False, "reason": "no monitor is recording"}
    current = json.loads(CURRENT.read_text(encoding="utf-8"))
    if not _alive(int(current.get("pid", 0))):
        CURRENT.unlink(missing_ok=True)
        return {"stopped": False, "reason": "the monitor was no longer there", "folder": current.get("folder")}
    STOP.write_text("stop", encoding="utf-8")
    deadline = time.time() + wait
    while time.time() < deadline and CURRENT.is_file():
        time.sleep(0.25)
    return {"stopped": not CURRENT.is_file(), "folder": current.get("folder")}


def status() -> dict:
    """Whether a monitor is recording, where, and the last sessions."""
    sessions = sorted((p for p in STATE.iterdir() if p.is_dir()), key=lambda p: p.name) if STATE.is_dir() else []
    report: dict = {"recording": False, "sessions": [str(p) for p in sessions[-5:]]}
    if CURRENT.is_file():
        current = json.loads(CURRENT.read_text(encoding="utf-8"))
        report["recording"] = _alive(int(current.get("pid", 0)))
        report["current"] = current
        live = Path(current.get("folder", "")) / "live.log"
        if live.is_file():
            report["last_lines"] = live.read_text(encoding="utf-8").splitlines()[-12:]
    return report
