"""Checks what does not need SteamVR: the frames, the body, the OSC bytes, the OSC recorder, the monitor and the tool list.

    uv run python tests/selfcheck.py

Prints one line per check and exits with 1 if any failed.
"""

from __future__ import annotations

import asyncio
import math
import socket
import struct
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

from vrpuppet import monitor, oscwatch, photometa, vrchat
from vrpuppet.geometry import body_to_room, forward_of, quat_from_ypr, quat_mul, room_to_openvr
from vrpuppet.puppet import Puppet
from vrpuppet.server import mcp

failed = 0


def check(ok: bool, what: str) -> None:
    global failed
    print(("OK    " if ok else "FAIL  ") + what)
    if not ok:
        failed += 1


def near(a, b, tolerance=1e-6) -> bool:
    return all(abs(x - y) <= tolerance for x, y in zip(a, b))


# -- the frames ------------------------------------------------------------------
check(near(forward_of(quat_from_ypr(0, 0, 0)), (0, 0, 1)), "at rest a device points forward")
check(near(forward_of(quat_from_ypr(90, 0, 0)), (1, 0, 0)), "yaw 90 points to the right")
check(near(forward_of(quat_from_ypr(-90, 0, 0)), (-1, 0, 0)), "yaw -90 points to the left")
check(near(forward_of(quat_from_ypr(0, 90, 0)), (0, 1, 0)), "pitch 90 points up")
check(near(forward_of(quat_from_ypr(90, 45, 0)), (math.sqrt(0.5), math.sqrt(0.5), 0)), "yaw then pitch: to the right and up")
check(near(forward_of(quat_from_ypr(0, 0, 70)), (0, 0, 1)), "roll does not change where it points")

# Roll clockwise seen from behind: the top of the device (+Y) leans to the right (+X).
from vrpuppet.geometry import quat_rotate  # noqa: E402

top = quat_rotate(quat_from_ypr(0, 0, 90), (0, 1, 0))
check(near(top, (1, 0, 0)), "roll 90 lays the top of the device to the right")

check(near(room_to_openvr((1, 2, 3)), (1, 2, -3)), "OpenVR has Z backward")
check(near(body_to_room(0, 0, 0, 1.6, (0.2, -0.4, 0.3)), (0.2, 1.2, 0.3)), "a body at the origin: its frame is the room's, raised to the eyes")
check(near(body_to_room(1, 2, 90, 1.6, (0, 0, 0.5)), (1.5, 1.6, 2)), "facing right, what is in front is to the right in the room")
check(near(body_to_room(0, 0, 90, 1.6, (0.5, 0, 0)), (0, 1.6, -0.5)), "and what is at its right is behind in the room")

# -- the body --------------------------------------------------------------------
puppet = Puppet()
lines = puppet.commands(0.5)
check(lines[0] == "pose hmd 0.00000 1.60000 -0.00000 1.000000 0.000000 0.000000 0.000000 500", "the rest pose of the head is the driver's own")
check(lines[1].startswith("pose left -0.20000 1.15000 -0.30000 1.000000"), "and so is the left hand")
check(lines[2].startswith("pose right 0.20000 1.15000 -0.30000 1.000000"), "and the right hand")

puppet.apply("body", {"yaw": 180})
turned = puppet.commands(0)[2].split()
check(near([float(v) for v in turned[2:5]], (-0.2, 1.15, 0.3), 1e-4), "turning the body half a turn takes the right hand to the other side")

puppet = Puppet()
puppet.apply("head", {"pitch": -30})
check(puppet.commands(0)[2] == Puppet().commands(0)[2], "looking down does not move the hands")

puppet.apply("right", {"x": 0.1})
check(puppet.right.x == 0.1 and puppet.right.y == -0.45, "a field that is not given keeps its value")
for part, changes, what in [
    ("right", {"y": 5}, "a hand 5 m up is refused"),
    ("right", {"speed": 1}, "a field a hand does not have is refused"),
    ("body", {"height": 0}, "a body with its eyes on the floor is refused"),
]:
    try:
        puppet.apply(part, changes)
        check(False, what)
    except ValueError:
        check(True, what)

# The head and a hand given the same turn end with the same rotation as the
# body turned that much: the composition is body * local.
a = quat_mul(quat_from_ypr(40, 0, 0), quat_from_ypr(0, 20, 0))
check(near(a, quat_from_ypr(40, 20, 0)), "the turn of the body composes with the pitch of a part")

# -- OSC ---------------------------------------------------------------------------
check(vrchat.osc_message("/input/Jump", 1) == b"/input/Jump\0,i\0\0\0\0\0\1", "an int in OSC")
check(vrchat.osc_message("/a", True) == b"/a\0\0,T\0\0", "true is the tag T, not the int 1")
check(vrchat.osc_message("/a", 0.5) == b"/a\0\0,f\0\0\x3f\x00\x00\x00", "a float in OSC, big endian")
check(vrchat.osc_message("/chatbox/input", "hola") == b"/chatbox/input\0\0,s\0\0hola\0\0\0\0", "a string in OSC, padded to four")
try:
    vrchat.osc_message("input", 1)
    check(False, "an address without / is refused")
except vrchat.VRChatError:
    check(True, "an address without / is refused")

# What VRChat sends is read back with the same rules.
check(oscwatch.decode(vrchat.osc_message("/avatar/parameters/VRCam/Full", True)) == [("/avatar/parameters/VRCam/Full", True)], "a bool read from OSC")
check(oscwatch.decode(vrchat.osc_message("/avatar/parameters/GestureLeft", 3)) == [("/avatar/parameters/GestureLeft", 3)], "an int read from OSC")
check(oscwatch.decode(vrchat.osc_message("/avatar/change", "avtr_x")) == [("/avatar/change", "avtr_x")], "a string read from OSC")
one = vrchat.osc_message("/a", 0.5)
two = vrchat.osc_message("/b", False)
bundle = b"#bundle\0" + bytes(8) + struct.pack(">i", len(one)) + one + struct.pack(">i", len(two)) + two
check(oscwatch.decode(bundle) == [("/a", 0.5), ("/b", False)], "a bundle gives its messages in order")

recorder = oscwatch.Recorder(port=39572)
recorder.start()
sender = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
for address, value in (("/avatar/parameters/VRCam/Half", True), ("/avatar/parameters/W", 0.1), ("/avatar/parameters/W", 0.4), ("/avatar/parameters/Voice", 0.3), ("/avatar/parameters/VRCam/Half", False)):
    sender.sendto(vrchat.osc_message(address, value), ("127.0.0.1", 39572))
    time.sleep(0.02)
time.sleep(0.4)
seen = recorder.events()
check([e["address"].rsplit("/", 1)[1] for e in seen] == ["Half", "W", "Half"], "the recorder keeps the order and leaves the voice out")
check(seen[1]["value"] == 0.4 and seen[1]["updates"] == 2, "a float on its way is one event with its last value")
check(seen[0]["value"] is True and seen[2]["value"] is False and seen[2]["time"] > seen[0]["time"], "a short pulse is two events with their times")
check([e["address"] for e in recorder.events(contains="voice", clear=True)] == ["/avatar/parameters/Voice"], "what is asked for by name is given")
check(recorder.events() == [], "clear forgets")
second = oscwatch.Recorder(port=39572)
try:
    second.start()
    check(False, "a port that is taken is said to be taken")
except oscwatch.OscWatchError:
    check(True, "a port that is taken is said to be taken")
recorder.stop()
check(not recorder.running, "the recorder stops")

# -- the monitor -------------------------------------------------------------------
with tempfile.TemporaryDirectory() as folder:
    raw = Path(folder) / "photo.dng"
    raw.write_bytes(
        b"II*\x00junk<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:Description vrcam:ExposureTime=\"0.5\" vrcam:Frames=\"45\" "
        b"vrcam:Position=\"1 2.5 -3\" vrcam:ExposureMode=\"S\" vrcam:FocusLocked=\"True\" vrc:WorldID=\"wrld_x\"/></x:xmpmeta>more"
    )
    meta = photometa.read_xmp(raw)
check(meta == {"ExposureTime": 0.5, "Frames": 45.0, "Position": [1.0, 2.5, -3.0], "ExposureMode": "S", "FocusLocked": True, "vrc:WorldID": "wrld_x"}, "the data of a photo are read from its DNG")
check(near([float(photometa.depth_to_meters(v)) for v in (0.0, 0.5, 0.9)], (0.25, 0.5, 2.5)), "the depth map is inverse distance from 0.25 m")
check(near([float(photometa.depth_to_meters(1.0, 0.25, 100.0))], (100.0,), 1e-6), "with a far plane the depth map ends at it")
check(photometa.coc_radius_px(3.0, 3.0, 50.0, 2.0, 3240) == 0.0, "what is at the focus distance has no blur")
check(photometa.coc_radius_px(0.3, 3.0, 120.0, 1.4, 3240) == photometa.MAX_COC_PX, "the blur stops at the largest radius of the camera")
range_near, range_far = photometa.sharp_range_m(3.0, 50.0, 2.0, 3240, radius_px=1.0)
check(
    near((photometa.coc_radius_px(range_near, 3.0, 50.0, 2.0, 3240), photometa.coc_radius_px(range_far, 3.0, 50.0, 2.0, 3240)), (1.0, 1.0), 1e-6),
    "the ends of the sharp range have the blur asked for",
)
sliders = monitor.read_settings({"Mode": 3, "Shutter": 0.5887177, "Aperture": 0.0, "ISO": 0.238, "Zoom": 0.7965561, "AFMode": 1, "SceneEV": 0.27033})
check(
    (sliders["mode"], sliders["shutter"], sliders["shutter_s"], sliders["f_number"], sliders["iso"], sliders["focal_mm"], sliders["scene_ev"], sliders["focus_mode"])
    == ("M", "1/50", 0.019686, 1.41, 317, 119.6, 7.24, "AF-C"),
    "the sliders read as the photo taken with them says",
)
check([monitor._shutter_text(v) for v in (30, 2.5, 1.0, 0.019686, 1 / 8000)] == ["30 s", "2.5 s", "1 s", "1/50", "1/8000"], "a shutter time has the name of its speed")

random = np.random.default_rng(7)
scene = np.full((720, 1080), 110.0)
for _ in range(90):
    x, y = random.integers(0, 1040), random.integers(0, 680)
    scene[y : y + random.integers(40, 300), x : x + random.integers(40, 360)] = random.uniform(30, 220)


def defocused(image, radius):
    """The image through a disc of ``radius`` pixels, with the noise of a sensor."""
    if radius > 0:
        reach = int(math.ceil(radius)) + 1
        yy, xx = np.mgrid[-reach : reach + 1, -reach : reach + 1]
        disc = (np.hypot(xx, yy) <= radius).astype(float)
        padded = np.pad(image, reach, mode="edge")
        kernel = np.zeros(padded.shape)
        kernel[: 2 * reach + 1, : 2 * reach + 1] = disc / disc.sum()
        image = np.fft.irfft2(np.fft.rfft2(padded) * np.fft.rfft2(np.roll(kernel, (-reach, -reach), (0, 1))), padded.shape)[reach:-reach, reach:-reach]
    return np.clip(np.round(image + random.normal(0, 2.0, image.shape)), 0, 255).astype(np.float32)


sharp = photometa.pick_blur(photometa.measure_levels(defocused(scene, 0)))
check(sharp is not None and sharp["shrunk_by"] == 1 and sharp["sigma_px"] < 0.7, "a sharp picture measures sharp")
for radius in (3, 8):
    found = photometa.pick_blur(photometa.measure_levels(defocused(scene, radius)))
    measured = photometa.RADIUS_PER_SIGMA * math.sqrt(max(found["sigma_px"] ** 2 - sharp["sigma_px"] ** 2, 0.0))
    check(abs(measured / radius - 1.0) < 0.33 and not found.get("at_least"), f"a blur of {radius} px is measured to a third ({measured:.1f} px)")

# -- the tools ---------------------------------------------------------------------
names = sorted(tool.name for tool in asyncio.run(mcp.list_tools()))
expected = sorted(
    ["status", "emulation", "steamvr", "vrchat", "pose", "controller_input", "gesture", "walk", "screenshot", "haptics", "osc_events", "avatar_parameters", "osc_send", "logs"]
)
check(names == expected, f"the server offers its {len(expected)} tools")

print(f"\n{failed} check(s) FAILED" if failed else "\nall checks passed")
sys.exit(1 if failed else 0)
