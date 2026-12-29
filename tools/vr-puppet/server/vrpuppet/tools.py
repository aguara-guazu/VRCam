"""What the MCP server and the command line both call.

Plain functions that block while they wait (a move, a walk): the MCP server
runs them in a worker thread.
"""

from __future__ import annotations

import io
import time

from PIL import Image

from . import capture, oscwatch, steamvr, vrchat
from .driver import Driver, DriverUnavailable
from .puppet import Puppet

driver = Driver()

# Longest a single call holds a stick or waits for a move.
MAX_HOLD_SECONDS = 20.0

CLICK_NAMES = {
    "a": "primary_click",
    "x": "primary_click",
    "b": "secondary_click",
    "y": "secondary_click",
    "stick": "joystick_click",
    "system": "system_click",
}
TOUCH_NAMES = {
    "a": "primary_touch",
    "x": "primary_touch",
    "b": "secondary_touch",
    "y": "secondary_touch",
    "stick": "joystick_touch",
    "trigger": "trigger_touch",
    "grip": "grip_touch",
    "thumbrest": "thumbrest_touch",
    "system": "system_touch",
}

# The hand pose chart of VRChat for Touch controllers
# (https://docs.vrchat.com/docs/touch): middle finger on the grip, index on
# the trigger, thumb on a button. "rest" is the index touching the trigger
# without pulling it; "neutral" is not in the chart, it is a hand resting on
# the controller.
#
# Measured inside VRChat (2026-12-24, its default bindings for Touch): the
# index counts as down from the touch of the trigger, so a fist needs no pull;
# only rocknroll, with the grip open, needs the trigger pulled. The pull given
# here stays under the 0.7 where VRChat takes the trigger for a click on the
# world.
ROCKNROLL_PULL = 0.5
# The weight of a fist follows how far the grip is squeezed, not the trigger:
# 0 up to a grip of 0.1, then straight up to 1.
FIST_GRIP_DEAD_ZONE = 0.1
GESTURES = {
    "neutral": {"grip": False, "index": "rest", "thumb": True},
    "fist": {"grip": True, "index": "rest", "thumb": True},
    "open": {"grip": False, "index": "off", "thumb": False},
    "point": {"grip": True, "index": "off", "thumb": True},
    "victory": {"grip": False, "index": "off", "thumb": True},
    "rocknroll": {"grip": False, "index": "pull", "thumb": True},
    "handgun": {"grip": True, "index": "off", "thumb": False},
    "thumbsup": {"grip": True, "index": "rest", "thumb": False},
}


class ToolError(RuntimeError):
    """Something the caller can fix; its text is the answer of the tool."""


def _hand(name: str) -> str:
    if name not in ("left", "right"):
        raise ToolError(f"hand is 'left' or 'right', not {name!r}")
    return name


def _sleep_alive(seconds: float) -> None:
    """Waits while telling the driver the client is still there.

    The driver centers the sticks after two seconds without a datagram.
    """
    deadline = time.monotonic() + seconds
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return
        time.sleep(min(0.4, remaining))
        if remaining > 0.4:
            driver.ask("ping")


def _hand_state(hand: str) -> dict:
    return driver.state()["devices"][hand]["input"]


# -- the whole picture ----------------------------------------------------------


def status() -> dict:
    report: dict = {
        "driver_built": steamvr.driver_built(),
        "driver_registered": False,
        "emulation_enabled": False,
        "steamvr_running": steamvr.running_processes(),
        "driver_alive": False,
        "vrchat_running": False,
    }
    hints: list[str] = []
    try:
        report["driver_registered"] = steamvr.driver_registered()
        report["emulation_enabled"] = steamvr.emulation_enabled()
    except steamvr.SteamVRError as error:
        hints.append(str(error))

    try:
        state = driver.state()
        report["driver_alive"] = True
        report["devices"] = {
            name: {"index": d["index"], "tracking": d["tracking"], "position": d["position"]} for name, d in state["devices"].items()
        }
        report["watchdog_trips"] = state["watchdog_trips"]
    except DriverUnavailable:
        pass

    game = vrchat.process()
    if game is not None:
        report["vrchat_running"] = True
        report["vrchat_pid"] = game.pid
        report["vrchat_oscquery"] = vrchat.oscquery()

    report["puppet"] = Puppet.load().as_dict()

    if not report["driver_built"]:
        hints.append("Build the driver: cmake -S tools/vr-puppet/driver -B tools/vr-puppet/driver/build && cmake --build ... --config Release")
    elif not report["emulation_enabled"]:
        hints.append("The emulation is off: SteamVR starts with the real headset. Turn it on with emulation(enable=true) while SteamVR is closed.")
    elif not report["steamvr_running"]:
        hints.append("The emulation is on and SteamVR is closed: steamvr(action='start').")
    elif not report["driver_alive"]:
        hints.append("SteamVR runs but the driver does not answer: read logs(source='steamvr').")
    elif not report["vrchat_running"]:
        hints.append("The virtual headset is up. VRChat is not running: vrchat(action='start').")
    report["hints"] = hints
    return report


def emulation(enable: bool) -> dict:
    try:
        return steamvr.enable_emulation() if enable else steamvr.disable_emulation()
    except steamvr.SteamVRError as error:
        raise ToolError(str(error)) from error


def steamvr_control(action: str) -> dict:
    if action == "start":
        if not steamvr.emulation_enabled():
            raise ToolError("the emulation is off: SteamVR would start looking for the real headset. Turn it on first with emulation(enable=true).")
        steamvr.start()
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline:
            if driver.alive():
                # The poses of a new session are the driver's own: send the body.
                puppet = Puppet.load()
                driver.do(*puppet.commands(0))
                return {"started": True, "driver_alive": True, "devices": driver.state()["devices"]}
            time.sleep(1.0)
        return {"started": steamvr.is_running(), "driver_alive": False, "log": steamvr.log_tail(25)}
    if action == "stop":
        closed = steamvr.stop()
        return {"stopped": closed, "still_running": steamvr.running_processes()}
    raise ToolError("action is 'start' or 'stop'")


def vrchat_control(action: str, url: str | None = None) -> dict:
    if action == "start":
        if vrchat.process() is not None:
            return {"started": False, "reason": "VRChat is already running"}
        if not driver.alive():
            raise ToolError("the virtual headset is not up: VRChat would start on the desktop. Start SteamVR with the emulation first.")
        return {"started": True, "opened": vrchat.launch(url)}
    if action == "stop":
        windows = capture.windows_of({vrchat.PROCESS_NAME})
        if not windows:
            return {"stopped": vrchat.process() is None}
        for window in windows:
            capture.close_window(window["hwnd"])
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline and vrchat.process() is not None:
            time.sleep(0.5)
        return {"stopped": vrchat.process() is None}
    raise ToolError("action is 'start' or 'stop'")


# -- the body ----------------------------------------------------------------------


def pose(
    head: dict | None = None,
    left: dict | None = None,
    right: dict | None = None,
    body: dict | None = None,
    seconds: float = 0.6,
    reset: bool = False,
) -> dict:
    if not (0 <= seconds <= MAX_HOLD_SECONDS):
        raise ToolError(f"seconds is between 0 and {MAX_HOLD_SECONDS:g}")
    puppet = Puppet() if reset else Puppet.load()
    try:
        puppet.apply("body", body)
        puppet.apply("head", head)
        puppet.apply("left", left)
        puppet.apply("right", right)
    except (ValueError, TypeError) as error:
        raise ToolError(str(error)) from error
    driver.do(*puppet.commands(seconds))
    puppet.save()
    _sleep_alive(seconds)
    return puppet.as_dict()


# -- the controllers -----------------------------------------------------------------


def controller_input(
    hand: str,
    trigger: float | None = None,
    grip: float | None = None,
    stick_x: float | None = None,
    stick_y: float | None = None,
    press: list[str] | None = None,
    touch: list[str] | None = None,
    release: list[str] | None = None,
    seconds: float | None = None,
) -> dict:
    hand = _hand(hand)
    if seconds is not None and not (0 < seconds <= MAX_HOLD_SECONDS):
        raise ToolError(f"seconds is above 0 and up to {MAX_HOLD_SECONDS:g}")
    before = _hand_state(hand)
    lines: list[str] = []

    def axis(name: str, value: float) -> None:
        lines.append(f"axis {hand} {name} {float(value):.4f}")

    def button(name: str, on: bool) -> None:
        lines.append(f"btn {hand} {name} {1 if on else 0}")

    for name in release or []:
        if name == "all":
            lines.append(f"release {hand}")
            continue
        if name not in CLICK_NAMES and name not in TOUCH_NAMES:
            raise ToolError(f"cannot release {name!r}: use 'all' or one of {sorted(set(CLICK_NAMES) | set(TOUCH_NAMES))}")
        if name in CLICK_NAMES:
            button(CLICK_NAMES[name], False)
        if name in TOUCH_NAMES:
            button(TOUCH_NAMES[name], False)

    if trigger is not None:
        axis("trigger", trigger)
        if trigger > 0:
            button("trigger_touch", True)  # a finger that pulls is touching
    if grip is not None:
        axis("grip", grip)
        # Touch controllers have no sensor on the grip: touching is squeezing.
        button("grip_touch", grip > 0)
    if stick_x is not None:
        axis("joyx", stick_x)
    if stick_y is not None:
        axis("joyy", stick_y)

    for name in touch or []:
        if name not in TOUCH_NAMES:
            raise ToolError(f"cannot touch {name!r}: one of {sorted(TOUCH_NAMES)}")
        button(TOUCH_NAMES[name], True)
    for name in press or []:
        if name not in CLICK_NAMES:
            raise ToolError(f"cannot press {name!r}: one of {sorted(CLICK_NAMES)}")
        button(CLICK_NAMES[name], True)
        if name in TOUCH_NAMES:
            button(TOUCH_NAMES[name], True)  # a button that is down is touched

    if not lines:
        return before
    driver.do(*lines)

    if seconds is None:
        return _hand_state(hand)

    held = _hand_state(hand)
    _sleep_alive(seconds)
    # Back to what the hand was doing before this call.
    undo = []
    for name, value in before.items():
        if held[name] != value:
            if isinstance(value, bool):
                undo.append(f"btn {hand} {name} {1 if value else 0}")
            else:
                undo.append(f"axis {hand} {name} {value:.4f}")
    if undo:
        driver.do(*undo)
    return {"held": held, "now": _hand_state(hand)}


def gesture(hand: str, name: str, weight: float = 1.0) -> dict:
    hand = _hand(hand)
    if name not in GESTURES:
        raise ToolError(f"gesture is one of {sorted(GESTURES)}")
    if not (0 <= weight <= 1):
        raise ToolError("weight is between 0 and 1")
    shape = GESTURES[name]
    pull = ROCKNROLL_PULL if shape["index"] == "pull" else 0.0
    squeeze = 1.0 if shape["grip"] else 0.0
    if name == "fist":
        squeeze = FIST_GRIP_DEAD_ZONE + (1 - FIST_GRIP_DEAD_ZONE) * weight
    driver.do(
        f"axis {hand} grip {squeeze:.4f}",
        f"btn {hand} grip_touch {1 if shape['grip'] else 0}",
        f"axis {hand} trigger {pull:.4f}",
        f"btn {hand} trigger_touch {0 if shape['index'] == 'off' else 1}",
        f"btn {hand} primary_touch {1 if shape['thumb'] else 0}",
        f"btn {hand} secondary_touch 0",
        f"btn {hand} thumbrest_touch 0",
    )
    return _hand_state(hand)


def walk(forward: float = 0.0, strafe: float = 0.0, turn: float = 0.0, seconds: float = 1.0, jump: bool = False) -> dict:
    for label, value in (("forward", forward), ("strafe", strafe), ("turn", turn)):
        if not (-1 <= value <= 1):
            raise ToolError(f"{label} is between -1 and 1")
    if not (0 < seconds <= MAX_HOLD_SECONDS):
        raise ToolError(f"seconds is above 0 and up to {MAX_HOLD_SECONDS:g}")

    start = [
        f"axis left joyx {strafe:.4f}",
        f"axis left joyy {forward:.4f}",
        f"btn left joystick_touch {1 if (forward or strafe) else 0}",
        f"axis right joyx {turn:.4f}",
        f"btn right joystick_touch {1 if turn else 0}",
    ]
    if jump:
        start += ["btn right primary_click 1", "btn right primary_touch 1"]
    driver.do(*start)
    try:
        if jump:
            _sleep_alive(min(0.15, seconds))
            driver.do("btn right primary_click 0", "btn right primary_touch 0")
            _sleep_alive(max(0.0, seconds - 0.15))
        else:
            _sleep_alive(seconds)
    finally:
        driver.do(
            "axis left joyx 0",
            "axis left joyy 0",
            "btn left joystick_touch 0",
            "axis right joyx 0",
            "btn right joystick_touch 0",
            "btn right primary_click 0",
        )
    return {"walked_seconds": seconds, "forward": forward, "strafe": strafe, "turn": turn, "jump": jump}


def haptics(clear: bool = False) -> dict:
    return driver.haptics(clear)


osc_recorder = oscwatch.Recorder()


def osc_events(contains: str | None = None, wait: float = 0.0, clear: bool = True, stop: bool = False) -> dict:
    if not (0 <= wait <= MAX_HOLD_SECONDS):
        raise ToolError(f"wait is between 0 and {MAX_HOLD_SECONDS:g} seconds")
    if stop:
        osc_recorder.stop()
        return {"listening": False}
    just_started = not osc_recorder.running
    try:
        osc_recorder.start()
    except oscwatch.OscWatchError as error:
        raise ToolError(str(error)) from error
    if wait:
        deadline = time.monotonic() + wait
        while time.monotonic() < deadline:
            time.sleep(min(0.4, max(0.0, deadline - time.monotonic())))
            driver.alive()  # whatever is held on the sticks stays held meanwhile
    dropped = osc_recorder.dropped
    result = {"listening": True, "port": osc_recorder.port, "now": round(osc_recorder.now(), 3), "events": osc_recorder.events(contains, clear)}
    if just_started:
        result["note"] = "the recording starts with this call: what VRChat sent before it is not here"
    if dropped:
        result["dropped"] = dropped
    return result


# -- what VRChat shows and says ---------------------------------------------------------

SCREENSHOT_SOURCES = {
    # What the game draws on the monitor: the view of the headset.
    "vrchat": {vrchat.PROCESS_NAME},
    # The window that stands for the lenses of the virtual headset: both eyes.
    "headset": {"vrcompositor.exe"},
}


def screenshot(source: str = "vrchat", max_size: int = 1024) -> tuple[bytes, dict]:
    """JPEG bytes of a window and what it is."""
    if source not in SCREENSHOT_SOURCES:
        raise ToolError(f"source is one of {sorted(SCREENSHOT_SOURCES)}")
    if not (128 <= max_size <= 4096):
        raise ToolError("max_size is between 128 and 4096")
    windows = [w for w in capture.windows_of(SCREENSHOT_SOURCES[source]) if w["width"] > 64 and w["height"] > 64]
    if not windows:
        raise ToolError(f"no window of {sorted(SCREENSHOT_SOURCES[source])} is open")
    window = windows[0]
    try:
        image, method = capture.capture_window(window["hwnd"])
    except capture.CaptureError as error:
        raise ToolError(f"{window['title']!r}: {error}") from error

    full_size = image.size
    if max(image.size) > max_size:
        image.thumbnail((max_size, max_size), Image.LANCZOS)
    buffer = io.BytesIO()
    image.save(buffer, format="JPEG", quality=88)
    info = {
        "window": window["title"],
        "process": window["process"],
        "window_size": list(full_size),
        "image_size": list(image.size),
        "taken_from": method,
    }
    if method == "screen":
        info["note"] = "the program gave a black image to PrintWindow; this is the screen where the window is, with whatever covers it"
    return buffer.getvalue(), info


def avatar_parameters(contains: str | None = None) -> dict:
    try:
        return vrchat.parameters(contains)
    except vrchat.VRChatError as error:
        raise ToolError(str(error)) from error


def osc_send(address: str, value) -> dict:
    try:
        port = vrchat.osc_send(address, value)
    except vrchat.VRChatError as error:
        raise ToolError(str(error)) from error
    return {"sent": address, "value": value, "port": port}


def logs(source: str = "vrchat", lines: int = 60, contains: str | None = None) -> dict:
    if not (1 <= lines <= 400):
        raise ToolError("lines is between 1 and 400")
    if source == "vrchat":
        return vrchat.log_tail(lines, contains)
    if source == "steamvr":
        return {"file": str(steamvr.log_dir() / "vrserver.txt"), "lines": steamvr.log_tail(lines, contains if contains is not None else "vrpuppet")}
    raise ToolError("source is 'vrchat' or 'steamvr'")
