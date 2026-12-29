"""VRChat seen from outside: its process, its log and its OSC and OSCQuery doors.

Everything here uses what VRChat offers to other programs. Nothing reads or
changes the memory of the game.
"""

from __future__ import annotations

import json
import os
import socket
import struct
import urllib.error
import urllib.request
from pathlib import Path

import psutil

PROCESS_NAME = "VRChat.exe"
STEAM_APP_ID = 438100
DEFAULT_OSC_PORT = 9000


class VRChatError(RuntimeError):
    pass


def process() -> psutil.Process | None:
    for candidate in psutil.process_iter(["name"]):
        if (candidate.info["name"] or "").lower() == PROCESS_NAME.lower():
            return candidate
    return None


def launch(url: str | None = None) -> str:
    """Starts VRChat through Steam, or opens a vrchat:// link to a world.

    VRChat chooses VR by itself when SteamVR offers a headset.
    """
    if url is not None and not url.startswith("vrchat://"):
        raise VRChatError("only vrchat:// links are opened")
    target = url or f"steam://rungameid/{STEAM_APP_ID}"
    os.startfile(target)  # noqa: S606 - a fixed Steam link or a checked vrchat:// link
    return target


# -- the log ---------------------------------------------------------------------


def log_file() -> Path | None:
    folder = Path(os.environ["USERPROFILE"]) / "AppData" / "LocalLow" / "VRChat" / "VRChat"
    logs = sorted(folder.glob("output_log_*.txt"), key=lambda p: p.stat().st_mtime)
    return logs[-1] if logs else None


def log_tail(lines: int = 80, contains: str | None = None, max_bytes: int = 4_000_000) -> dict:
    path = log_file()
    if path is None:
        return {"file": None, "lines": []}
    size = path.stat().st_size
    with path.open("rb") as handle:
        handle.seek(max(0, size - max_bytes))
        text = handle.read().decode("utf-8", errors="replace")
    selected = [line for line in text.splitlines() if line.strip() and (not contains or contains.lower() in line.lower())]
    return {"file": str(path), "lines": [line[:600] for line in selected[-lines:]]}


# -- OSCQuery: reading the avatar's parameters -------------------------------------


def _get_json(url: str, timeout: float = 0.6):
    with urllib.request.urlopen(url, timeout=timeout) as response:  # noqa: S310 - 127.0.0.1 only
        return json.loads(response.read().decode("utf-8", errors="replace"))


def oscquery() -> dict | None:
    """Where VRChat serves OSCQuery, found among the ports its process listens on.

    VRChat announces the port over mDNS; asking the system which ports the
    process has open gives the same answer without touching the network.
    """
    game = process()
    if game is None:
        return None
    try:
        connections = psutil.net_connections(kind="tcp")
    except psutil.Error:
        return None
    ports = sorted({c.laddr.port for c in connections if c.pid == game.pid and c.status == psutil.CONN_LISTEN})
    for port in ports:
        try:
            info = _get_json(f"http://127.0.0.1:{port}/?HOST_INFO")
        except (urllib.error.URLError, OSError, ValueError):
            continue
        if isinstance(info, dict) and "OSC_PORT" in info:
            return {"http_port": port, "osc_port": int(info["OSC_PORT"]), "name": info.get("NAME")}
    return None


def _flatten(node: dict, out: dict) -> None:
    if "TYPE" in node and "FULL_PATH" in node:
        value = node.get("VALUE")
        if isinstance(value, list) and len(value) == 1:
            value = value[0]
        out[node["FULL_PATH"]] = value
    for child in (node.get("CONTENTS") or {}).values():
        if isinstance(child, dict):
            _flatten(child, out)


def parameters(contains: str | None = None) -> dict:
    """The values VRChat reports now, by OSC address."""
    endpoint = oscquery()
    if endpoint is None:
        raise VRChatError("VRChat is not serving OSCQuery: is it running with OSC enabled (Action Menu > Options > OSC)?")
    tree = _get_json(f"http://127.0.0.1:{endpoint['http_port']}/", timeout=2.0)
    values: dict = {}
    _flatten(tree, values)
    if contains:
        needle = contains.lower()
        values = {k: v for k, v in values.items() if needle in k.lower()}
    return dict(sorted(values.items()))


# -- OSC: writing ------------------------------------------------------------------


def _osc_string(text: str) -> bytes:
    raw = text.encode("utf-8") + b"\0"
    return raw + b"\0" * (-len(raw) % 4)


def osc_message(address: str, value) -> bytes:
    if not address.startswith("/"):
        raise VRChatError("an OSC address starts with /")
    if isinstance(value, bool):
        return _osc_string(address) + _osc_string(",T" if value else ",F")
    if isinstance(value, int):
        return _osc_string(address) + _osc_string(",i") + struct.pack(">i", value)
    if isinstance(value, float):
        return _osc_string(address) + _osc_string(",f") + struct.pack(">f", value)
    if isinstance(value, str):
        return _osc_string(address) + _osc_string(",s") + _osc_string(value)
    raise VRChatError(f"OSC value of type {type(value).__name__} is not supported: use a bool, an int, a float or a string")


def osc_send(address: str, value) -> int:
    """Sends one OSC message to VRChat. Returns the port it went to."""
    endpoint = oscquery()
    port = endpoint["osc_port"] if endpoint else DEFAULT_OSC_PORT
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.sendto(osc_message(address, value), ("127.0.0.1", port))
    return port
