"""Where the headset and the controllers are, and how the game is drawing, for the monitor.

It runs as a process of its own: it talks to SteamVR, and SteamVR closes the
programs that do not leave when it does. If that happens to this one, the
monitor is still there and starts it again.

It connects as a background application, which neither starts SteamVR nor
keeps it open, and only when ``vrserver.exe`` is already running.

    python -m vrpuppet.vrprobe <folder> <pid of the monitor>

Writes ``poses.jsonl`` (30 times a second) and ``vr.jsonl`` (once a second).
"""

from __future__ import annotations

import ctypes
import json
import math
import sys
import time
from pathlib import Path

import psutil

RATE = 30.0
SERVER = "vrserver.exe"


def _server_running() -> bool:
    return any((p.info["name"] or "").lower() == SERVER for p in psutil.process_iter(["name"]))


def _quaternion(m) -> list[float]:
    """Rotation of a 3 x 4 pose matrix as w, x, y, z."""
    trace = m[0][0] + m[1][1] + m[2][2]
    if trace > 0:
        s = math.sqrt(trace + 1.0) * 2
        w, x, y, z = 0.25 * s, (m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s
    elif m[0][0] > m[1][1] and m[0][0] > m[2][2]:
        s = math.sqrt(1.0 + m[0][0] - m[1][1] - m[2][2]) * 2
        w, x, y, z = (m[2][1] - m[1][2]) / s, 0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s
    elif m[1][1] > m[2][2]:
        s = math.sqrt(1.0 + m[1][1] - m[0][0] - m[2][2]) * 2
        w, x, y, z = (m[0][2] - m[2][0]) / s, (m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s
    else:
        s = math.sqrt(1.0 + m[2][2] - m[0][0] - m[1][1]) * 2
        w, x, y, z = (m[1][0] - m[0][1]) / s, (m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s
    return [round(v, 5) for v in (w, x, y, z)]


def _device(pose) -> dict | None:
    if not pose.bPoseIsValid:
        return None
    m = pose.mDeviceToAbsoluteTracking
    return {
        "p": [round(m[0][3], 4), round(m[1][3], 4), round(m[2][3], 4)],
        "q": _quaternion(m),
        "v": [round(pose.vVelocity[i], 3) for i in range(3)],
        "w": [round(pose.vAngularVelocity[i], 3) for i in range(3)],
    }


def main(folder: Path, parent: int) -> int:
    try:
        import openvr
    except ImportError:
        print("vrprobe: the openvr module is not installed", flush=True)
        return 2

    try:
        psutil.Process().nice(psutil.BELOW_NORMAL_PRIORITY_CLASS)
    except (psutil.Error, AttributeError):
        pass
    poses_file = (folder / "poses.jsonl").open("a", encoding="utf-8", buffering=1)
    stats_file = (folder / "vr.jsonl").open("a", encoding="utf-8", buffering=1)
    stop_file = folder / "STOP_PROBE"

    def note(kind: str, **fields) -> None:
        stats_file.write(json.dumps({"ts": round(time.time(), 3), "kind": kind, **fields}) + "\n")

    system = None
    poses = (openvr.TrackedDevicePose_t * openvr.k_unMaxTrackedDeviceCount)()
    event = openvr.VREvent_t()
    left = right = None
    roles_at = checked_at = stats_at = 0.0
    before = None
    next_try = 0.0

    def leave(reason: str) -> None:
        nonlocal system, before
        try:
            openvr.shutdown()
        except Exception:  # noqa: BLE001 - leaving is all that is left to do
            pass
        system, before = None, None
        note("disconnected", reason=reason)

    while True:
        now = time.time()
        if now - checked_at >= 1.0:
            checked_at = now
            if stop_file.exists() or not psutil.pid_exists(parent):
                break
        if system is None:
            if now >= next_try and _server_running():
                try:
                    system = openvr.init(openvr.VRApplication_Background)
                    width, height = system.getRecommendedRenderTargetSize()
                    note("connected", render_width=int(width), render_height=int(height))
                except Exception as error:  # noqa: BLE001 - SteamVR may be starting or leaving
                    system = None
                    next_try = now + 5.0
                    note("connect_failed", error=str(error)[:200])
            if system is None:
                time.sleep(1.0)
                continue
        try:
            leaving = False
            while system.pollNextEvent(event):
                if event.eventType == openvr.VREvent_Quit:
                    leaving = True
            if leaving:
                leave("SteamVR is closing")
                next_try = time.time() + 10.0
                continue

            system.getDeviceToAbsoluteTrackingPose(openvr.TrackingUniverseStanding, 0.0, poses)
            if now - roles_at >= 2.0:
                roles_at = now
                left = system.getTrackedDeviceIndexForControllerRole(openvr.TrackedControllerRole_LeftHand)
                right = system.getTrackedDeviceIndexForControllerRole(openvr.TrackedControllerRole_RightHand)
            sample: dict = {"ts": round(now, 3)}
            for name, index in (("hmd", 0), ("left", left), ("right", right)):
                if index is None or index >= openvr.k_unMaxTrackedDeviceCount:
                    continue
                device = _device(poses[index])
                if device is not None:
                    sample[name] = device
            if len(sample) > 1:
                poses_file.write(json.dumps(sample, separators=(",", ":")) + "\n")

            if now - stats_at >= 1.0:
                compositor = openvr.VRCompositor()
                stats = compositor.getCumulativeStats(ctypes.sizeof(openvr.Compositor_CumulativeStats))
                timing = compositor.getFrameTiming(0)
                if isinstance(timing, tuple):
                    timing = timing[-1]
                current = (now, stats.m_nNumFrameSubmits, stats.m_nNumFramePresents, stats.m_nNumDroppedFrames, stats.m_nNumReprojectedFrames)
                if before is not None and now > before[0]:
                    span = now - before[0]
                    note(
                        "frames",
                        scene_pid=int(stats.m_nPid),
                        submitted_per_s=round((current[1] - before[1]) / span, 1),
                        presented_per_s=round((current[2] - before[2]) / span, 1),
                        dropped=int(current[3] - before[3]),
                        reprojected=int(current[4] - before[4]),
                        frame_interval_ms=round(float(timing.m_flClientFrameIntervalMs), 2),
                        render_gpu_ms=round(float(timing.m_flTotalRenderGpuMs), 2),
                    )
                before, stats_at = current, now
        except Exception as error:  # noqa: BLE001 - whatever SteamVR did, the probe starts over
            leave(str(error)[:200])
            next_try = time.time() + 5.0
            continue
        time.sleep(max(0.0, 1.0 / RATE - (time.time() - now)))

    if system is not None:
        leave("the monitor stopped")
    return 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]), int(sys.argv[2])))
