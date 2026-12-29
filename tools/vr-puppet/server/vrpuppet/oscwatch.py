"""What VRChat says over OSC while something is being done to the avatar.

VRChat sends every change of an avatar parameter to 127.0.0.1:9001. Asking
for the values over OSCQuery shows where they are now; this shows what they
did in between, with its time: a parameter that is true for a tenth of a
second is here and is not there.
"""

from __future__ import annotations

import socket
import struct
import threading
import time
from collections import deque

LISTEN_PORT = 9001
MAX_EVENTS = 4000

# Parameters VRChat sends many times a second whatever the avatar does. They
# are left out unless they are asked for by name.
NOISY = ("/Voice", "/Viseme", "/Velocity", "/Angular", "/Upright", "/Grounded", "/tracking/", "/EyeHeight", "/ScaleFactor")

# Two values of one float closer in time than this are one movement.
MERGE_SECONDS = 0.3


class OscWatchError(RuntimeError):
    pass


def _padded(length: int) -> int:
    return (length + 4) & ~3


def decode(data: bytes) -> list[tuple[str, object]]:
    """The messages of one datagram, bundles opened: (address, value) each.

    A message with several arguments gives a list; one without, None.
    """
    if data.startswith(b"#bundle\0"):
        messages = []
        index = 16
        while index + 4 <= len(data):
            (size,) = struct.unpack(">i", data[index : index + 4])
            messages += decode(data[index + 4 : index + 4 + size])
            index += 4 + size
        return messages
    end = data.index(b"\0")
    address = data[:end].decode("utf-8", "replace")
    index = _padded(end)
    end = data.index(b"\0", index)
    tags = data[index + 1 : end].decode("ascii", "replace")
    index = _padded(end)
    values: list[object] = []
    for tag in tags:
        if tag == "f":
            values.append(struct.unpack(">f", data[index : index + 4])[0])
            index += 4
        elif tag == "i":
            values.append(struct.unpack(">i", data[index : index + 4])[0])
            index += 4
        elif tag == "T":
            values.append(True)
        elif tag == "F":
            values.append(False)
        elif tag == "s":
            end = data.index(b"\0", index)
            values.append(data[index:end].decode("utf-8", "replace"))
            index = _padded(end)
        else:
            break  # a type this does not read: what came before it is kept
    return [(address, values[0] if len(values) == 1 else (values or None))]


class Recorder:
    """Keeps the last messages VRChat sent, each with the time it arrived."""

    def __init__(self, port: int = LISTEN_PORT):
        self.port = port
        self._socket: socket.socket | None = None
        self._thread: threading.Thread | None = None
        self._lock = threading.Lock()
        self._events: deque[dict] = deque(maxlen=MAX_EVENTS)
        self._last_of: dict[str, dict] = {}
        self._started = 0.0
        self.dropped = 0

    @property
    def running(self) -> bool:
        return self._socket is not None

    def now(self) -> float:
        return time.monotonic() - self._started if self._started else 0.0

    def start(self) -> None:
        if self.running:
            return
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            sock.bind(("127.0.0.1", self.port))
        except OSError as error:
            sock.close()
            raise OscWatchError(
                f"127.0.0.1:{self.port} is taken by another program ({error.__class__.__name__}): "
                "VRChat sends its OSC there, and only one program can listen"
            ) from error
        sock.settimeout(0.2)
        self._socket = sock
        self._started = time.monotonic()
        self._thread = threading.Thread(target=self._listen, name="vrpuppet-osc", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        sock, self._socket = self._socket, None
        if sock is None:
            return
        if self._thread is not None:
            self._thread.join(timeout=1.0)
        sock.close()

    def _listen(self) -> None:
        while (sock := self._socket) is not None:
            try:
                data = sock.recv(65536)
            except socket.timeout:
                continue
            except OSError:
                return
            try:
                messages = decode(data)
            except (ValueError, struct.error):
                continue
            moment = self.now()
            with self._lock:
                for address, value in messages:
                    self._add(moment, address, value)

    def _add(self, moment: float, address: str, value: object) -> None:
        previous = self._last_of.get(address)
        if (
            previous is not None
            and isinstance(value, float)
            and isinstance(previous["value"], float)
            and moment - previous["until"] < MERGE_SECONDS
        ):
            # A float on its way somewhere: one event from where it started to
            # where it is, instead of one a frame.
            previous["value"] = value
            previous["until"] = moment
            previous["updates"] += 1
            return
        if len(self._events) == self._events.maxlen:
            self.dropped += 1
        event = {"time": moment, "until": moment, "address": address, "value": value, "updates": 1}
        self._events.append(event)
        self._last_of[address] = event

    def events(self, contains: str | None = None, clear: bool = False) -> list[dict]:
        with self._lock:
            chosen = []
            for event in self._events:
                address = event["address"]
                if contains is not None:
                    if contains.lower() not in address.lower():
                        continue
                elif any(noise in address for noise in NOISY):
                    continue
                item = {"time": round(event["time"], 3), "address": address, "value": event["value"]}
                if isinstance(item["value"], float):
                    item["value"] = round(item["value"], 4)
                if event["updates"] > 1:
                    item["until"] = round(event["until"], 3)
                    item["updates"] = event["updates"]
                chosen.append(item)
            if clear:
                self._events.clear()
                self._last_of.clear()
                self.dropped = 0
            return chosen
