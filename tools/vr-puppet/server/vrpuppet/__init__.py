"""Drives a virtual SteamVR headset and two virtual Touch controllers."""

from pathlib import Path

# tools/vr-puppet: the driver, its build and the state of the switch live here.
ROOT = Path(__file__).resolve().parents[2]
DRIVER_DIST = ROOT / "dist" / "vrpuppet"
STATE_DIR = ROOT / "state"

DRIVER_NAME = "vrpuppet"
COMMAND_PORT = 39570
