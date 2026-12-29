"""The body the tools move: where it stands, where it looks, where its hands are.

The driver only knows three poses in the room. This keeps the body they come
from, so that turning the body takes the head and the hands along, and looking
down does not drag the hands.

Frames
- The body stands on the floor at (x, z) of the room, facing `yaw`, with its
  eyes `height` above the floor.
- The head and the hands are given from the neutral eye point of the body:
  X to its right, Y up, Z in front of it. A hand hanging in front of the chest
  is about (0.2, -0.45, 0.3).
"""

from __future__ import annotations

import json
from dataclasses import asdict, dataclass, field

from . import STATE_DIR
from .geometry import body_to_room, quat_from_ypr, quat_mul, room_to_openvr

STATE_FILE = STATE_DIR / "puppet.json"


@dataclass
class Body:
    x: float = 0.0
    z: float = 0.0
    yaw: float = 0.0
    height: float = 1.6


@dataclass
class Head:
    yaw: float = 0.0
    pitch: float = 0.0
    roll: float = 0.0
    # Leaning: the eyes away from their neutral point.
    x: float = 0.0
    y: float = 0.0
    z: float = 0.0


@dataclass
class Hand:
    x: float = 0.2
    y: float = -0.45
    z: float = 0.3
    yaw: float = 0.0
    pitch: float = 0.0
    roll: float = 0.0


LIMITS = {
    # Enough for any pose of a person; a value outside is a slip of the caller.
    "body": {"x": (-3, 3), "z": (-3, 3), "yaw": (-3600, 3600), "height": (0.3, 2.3)},
    "head": {"yaw": (-180, 180), "pitch": (-90, 90), "roll": (-90, 90), "x": (-0.6, 0.6), "y": (-1.2, 0.4), "z": (-0.6, 0.6)},
    "hand": {"x": (-1.2, 1.2), "y": (-1.7, 0.9), "z": (-0.8, 1.2), "yaw": (-360, 360), "pitch": (-360, 360), "roll": (-360, 360)},
}


@dataclass
class Puppet:
    body: Body = field(default_factory=Body)
    head: Head = field(default_factory=Head)
    left: Hand = field(default_factory=lambda: Hand(x=-0.2))
    right: Hand = field(default_factory=Hand)

    # -- persistence ---------------------------------------------------------

    @classmethod
    def load(cls) -> "Puppet":
        try:
            raw = json.loads(STATE_FILE.read_text(encoding="utf-8"))
            return cls(Body(**raw["body"]), Head(**raw["head"]), Hand(**raw["left"]), Hand(**raw["right"]))
        except (OSError, ValueError, KeyError, TypeError):
            return cls()

    def save(self) -> None:
        STATE_DIR.mkdir(parents=True, exist_ok=True)
        STATE_FILE.write_text(json.dumps(self.as_dict(), indent=2), encoding="utf-8")

    def as_dict(self) -> dict:
        return {"body": asdict(self.body), "head": asdict(self.head), "left": asdict(self.left), "right": asdict(self.right)}

    # -- changes -------------------------------------------------------------

    def apply(self, part: str, changes: dict | None) -> None:
        """Sets the given fields of one part; the others keep their value."""
        if not changes:
            return
        target = getattr(self, part)
        limits = LIMITS["hand" if part in ("left", "right") else part]
        for key, value in changes.items():
            if key not in limits:
                raise ValueError(f"{part} has no '{key}'; it has: {', '.join(limits)}")
            if value is None:
                continue
            value = float(value)
            low, high = limits[key]
            if not (low <= value <= high):
                raise ValueError(f"{part}.{key} = {value} is outside {low}..{high}")
            setattr(target, key, value)

    # -- what the driver gets --------------------------------------------------

    def commands(self, seconds: float) -> list[str]:
        """The three `pose` lines that take the devices to this body."""
        b = self.body
        ms = max(0.0, seconds) * 1000.0
        body_turn = quat_from_ypr(b.yaw, 0, 0)

        def line(device: str, local: tuple[float, float, float], yaw: float, pitch: float, roll: float) -> str:
            x, y, z = room_to_openvr(body_to_room(b.x, b.z, b.yaw, b.height, local))
            w, qx, qy, qz = quat_mul(body_turn, quat_from_ypr(yaw, pitch, roll))
            return f"pose {device} {x:.5f} {y:.5f} {z:.5f} {w:.6f} {qx:.6f} {qy:.6f} {qz:.6f} {ms:.0f}"

        h = self.head
        return [
            line("hmd", (h.x, h.y, h.z), h.yaw, h.pitch, h.roll),
            line("left", (self.left.x, self.left.y, self.left.z), self.left.yaw, self.left.pitch, self.left.roll),
            line("right", (self.right.x, self.right.y, self.right.z), self.right.yaw, self.right.pitch, self.right.roll),
        ]
