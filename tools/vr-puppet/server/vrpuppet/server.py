"""The MCP server: the tools of tools.py, described for whoever calls them."""

from __future__ import annotations

import json
from typing import Annotated, Literal

import anyio
from mcp.server.mcpserver import Image, MCPServer
from mcp.server.mcpserver.exceptions import ToolError as AnticipatedError
from pydantic import Field

from . import tools
from .driver import DriverRefused, DriverUnavailable

INSTRUCTIONS = """\
vrpuppet moves a virtual VR headset and two virtual Meta Touch controllers inside SteamVR, so that a \
VR application on this computer (VRChat) can be used without wearing a headset. It also shows what \
the application draws and reads what VRChat reports about the avatar.

Start: status() says what is missing and what the next step is. The usual order is emulation(enable=true) \
with SteamVR closed, steamvr('start'), vrchat('start'). When done: vrchat('stop'), steamvr('stop'), \
emulation(enable=false) — while the emulation is on, SteamVR does not use the real headset.

The body. pose() takes four parts, each optional, and only the fields given change:
- body: where it stands in the room (x to the right, z forward, meters), its yaw and the height of its eyes.
- head: yaw, pitch, roll from the body, and x, y, z to lean.
- left, right: each hand from the neutral eye point of the body: x to its right, y up, z in front. \
(0.2, -0.45, 0.3) is a right hand in front of the chest; (0.15, -0.1, 0.35) is in front of the face.
Angles are degrees: yaw turns right, pitch tilts up, roll tilts clockwise seen from behind. A controller \
with all three at 0 points forward with its buttons up. Turning the body takes head and hands along.

Going places in the world is walk(): the sticks, as a player would. pose(body=...) only moves the body \
inside its 2 m play area, as stepping around the room does.

Look before and after: screenshot() is the only way to know what happened. avatar_parameters() gives the \
values VRChat reports for the avatar now; osc_events() gives what they did meanwhile, with its time, and \
catches what lasts a tenth of a second. Call it once before acting: its first call starts the recording.

Inside VRChat. SteamVR starts with its dashboard open and the game waits behind it: one press of 'system' \
(controller_input) closes it. The window of the game shows the middle of one eye, larger; the window of \
the headset shows all that is seen. A hand gesture comes from what the fingers touch (gesture()), and the \
grip of an avatar's prop is the grip of the controller. Walking is fast: half a second is a few steps.

Everything stays on 127.0.0.1. The sticks center by themselves two seconds after the last call.
"""

mcp = MCPServer("vrpuppet", instructions=INSTRUCTIONS)


async def _run(function, *args, **kwargs):
    """Runs a blocking tool in a thread. A failure the tool saw coming reaches the
    caller with its text; anything else is a crash and only its name does."""
    try:
        return await anyio.to_thread.run_sync(lambda: function(*args, **kwargs))
    except (tools.ToolError, DriverUnavailable, DriverRefused) as error:
        raise AnticipatedError(str(error)) from error


def _text(value) -> str:
    return json.dumps(value, indent=1, ensure_ascii=False)


@mcp.tool()
async def status() -> str:
    """What is up and what is missing: the driver, the switch of the emulation, SteamVR, the three \
virtual devices, VRChat and its OSCQuery door, and the pose of the body. `hints` says the next step."""
    return _text(await _run(tools.status))


@mcp.tool()
async def emulation(enable: Annotated[bool, Field(description="true: SteamVR uses the virtual headset. false: back to the real one.")]) -> str:
    """Turns the virtual headset on or off in the settings of SteamVR. SteamVR has to be closed.

    On: registers the driver, sets driver_vrpuppet.enable, steamvr.forcedDriver and \
steamvr.activateMultipleDrivers, after saving a copy of steamvr.vrsettings and the previous values. \
Off: puts those three keys back as they were. While it is on, the real headset does not work in SteamVR."""
    return _text(await _run(tools.emulation, enable))


@mcp.tool()
async def steamvr(action: Literal["start", "stop"]) -> str:
    """Starts SteamVR (only with the emulation on) and waits for the virtual devices, or asks it to close."""
    return _text(await _run(tools.steamvr_control, action))


@mcp.tool()
async def vrchat(
    action: Literal["start", "stop"],
    url: Annotated[str | None, Field(description="Optional vrchat://launch?... link to open a given world or instance instead of the home world.")] = None,
) -> str:
    """Starts VRChat through Steam (it goes to VR because the virtual headset is up), or closes its window.

    Starting logs the user's account in and puts it in a world: ask the user before the first start of a session."""
    return _text(await _run(tools.vrchat_control, action, url))


@mcp.tool()
async def pose(
    head: Annotated[dict | None, Field(description="Any of yaw, pitch, roll (degrees, from the body) and x, y, z (meters, leaning away from the neutral eye point).")] = None,
    left: Annotated[dict | None, Field(description="Left hand: any of x, y, z (meters from the neutral eye point: right, up, forward) and yaw, pitch, roll (degrees).")] = None,
    right: Annotated[dict | None, Field(description="Right hand: same fields as left.")] = None,
    body: Annotated[dict | None, Field(description="Any of x, z (meters in the room), yaw (degrees) and height (eyes above the floor, meters; 1.6 standing, about 1.0 crouching).")] = None,
    seconds: Annotated[float, Field(description="How long the move takes; it eases in and out. 0 jumps.", ge=0, le=20)] = 0.6,
    reset: Annotated[bool, Field(description="Start from the rest pose instead of the current one.")] = False,
) -> str:
    """Moves the head, the hands and the body, all at once, and waits until they arrive. Returns the whole pose.

    Fields that are not given keep their value. Example, raise the right hand in front of the face and look \
at it: pose(right={"x": 0.1, "y": -0.1, "z": 0.4}, head={"pitch": -5})."""
    return _text(await _run(tools.pose, head, left, right, body, seconds, reset))


@mcp.tool()
async def controller_input(
    hand: Literal["left", "right"],
    trigger: Annotated[float | None, Field(description="Index finger, 0 to 1. VRChat takes 0.7 and above as a click.", ge=0, le=1)] = None,
    grip: Annotated[float | None, Field(description="Middle finger, 0 to 1. VRChat grabs at 0.7 and above.", ge=0, le=1)] = None,
    stick_x: Annotated[float | None, Field(description="Thumbstick, -1 (left) to 1 (right).", ge=-1, le=1)] = None,
    stick_y: Annotated[float | None, Field(description="Thumbstick, -1 (back) to 1 (forward).", ge=-1, le=1)] = None,
    press: Annotated[list[str] | None, Field(description="Buttons to hold down: a, b (right hand), x, y (left hand), stick, system.")] = None,
    touch: Annotated[list[str] | None, Field(description="Places a finger rests on without pressing: a, b, x, y, stick, trigger, grip, thumbrest, system.")] = None,
    release: Annotated[list[str] | None, Field(description="Buttons and touches to let go, or ['all'] for the whole hand.")] = None,
    seconds: Annotated[float | None, Field(description="Hold for this long, then put back what this call changed. Without it the change stays.", gt=0, le=20)] = None,
) -> str:
    """Sets what one controller reports, as raw as the hardware: trigger, grip, stick, buttons, touches.

    In VRChat with Touch controllers: right A jumps, left X mutes, B and Y open the quick menu, a stick click \
opens the action menu of that hand, the trigger selects, the grip grabs (https://docs.vrchat.com/docs/touch). \
A tap is one call with seconds, e.g. controller_input('right', press=['b'], seconds=0.15)."""
    return _text(await _run(tools.controller_input, hand, trigger, grip, stick_x, stick_y, press, touch, release, seconds))


@mcp.tool()
async def gesture(
    hand: Literal["left", "right"],
    name: Literal["neutral", "fist", "open", "point", "victory", "rocknroll", "handgun", "thumbsup"],
    weight: Annotated[float, Field(description="The gesture weight the avatar gets with a fist, which is how far the grip is squeezed. The other gestures have a fixed weight and ignore it.", ge=0, le=1)] = 1.0,
) -> str:
    """Puts the fingers of one hand where VRChat reads that hand gesture on Touch controllers.

    As measured inside VRChat: fist = grip + index on the trigger + thumb down; open = nothing touched; \
point = grip + thumb down; victory = thumb down only; rocknroll = trigger pulled + thumb down, no grip; \
handgun = grip only; thumbsup = grip + index on the trigger, thumb up. neutral is a hand resting on the \
controller with the grip open. Going from point to fist is the index coming down on the trigger. It \
replaces the trigger, the grip and the thumb of that hand, and leaves the stick alone."""
    return _text(await _run(tools.gesture, hand, name, weight))


@mcp.tool()
async def walk(
    forward: Annotated[float, Field(description="Left stick: 1 forward, -1 backward.", ge=-1, le=1)] = 0.0,
    strafe: Annotated[float, Field(description="Left stick: 1 to the right, -1 to the left.", ge=-1, le=1)] = 0.0,
    turn: Annotated[float, Field(description="Right stick: 1 turns right, -1 left. With snap turning in VRChat each call is one step.", ge=-1, le=1)] = 0.0,
    seconds: Annotated[float, Field(description="How long the sticks are held.", gt=0, le=20)] = 1.0,
    jump: Annotated[bool, Field(description="Tap A at the start.")] = False,
) -> str:
    """Moves the avatar through the world with the sticks, then centers them. Blocks for `seconds`."""
    return _text(await _run(tools.walk, forward, strafe, turn, seconds, jump))


@mcp.tool()
async def screenshot(
    source: Annotated[Literal["vrchat", "headset"], Field(description="vrchat: the window of the game, which shows the view of the headset. headset: the window of the virtual headset, both eyes side by side.")] = "vrchat",
    max_size: Annotated[int, Field(description="Longest side of the picture, in pixels.", ge=128, le=4096)] = 1024,
) -> list:
    """A picture of what the application is drawing now."""
    data, info = await _run(tools.screenshot, source, max_size)
    return [Image(data=data, format="jpeg"), _text(info)]


@mcp.tool()
async def haptics(clear: Annotated[bool, Field(description="Forget the events after returning them.")] = False) -> str:
    """The vibrations applications asked of the virtual controllers: hand, time, duration, frequency, amplitude. \
`now` is on the same clock as the times."""
    return _text(await _run(tools.haptics, clear))


@mcp.tool()
async def osc_events(
    contains: Annotated[str | None, Field(description="Keep only the addresses that contain this text, e.g. 'VRCam' or 'Gesture'. Without it, the parameters VRChat sends all the time (voice, velocity) are left out.")] = None,
    wait: Annotated[float, Field(description="Seconds to keep listening before answering.", ge=0, le=20)] = 0.0,
    clear: Annotated[bool, Field(description="Forget the events after returning them, so the next call gives only what is new.")] = True,
    stop: Annotated[bool, Field(description="Stop listening and free the port.")] = False,
) -> str:
    """What VRChat sent over OSC since the last call: each change of an avatar parameter with the time it \
arrived, on the clock of `now`. A float that moves is one event, from `time` to `until`. The first call \
starts the recording (on 127.0.0.1:9001, where VRChat sends), so call it once before acting and again after."""
    return _text(await _run(tools.osc_events, contains, wait, clear, stop))


@mcp.tool()
async def avatar_parameters(
    contains: Annotated[str | None, Field(description="Keep only the addresses that contain this text, e.g. 'VRCam' or 'Gesture'.")] = None,
) -> str:
    """The values VRChat reports now over OSCQuery, by OSC address: the parameters of the avatar \
(/avatar/parameters/...), among them GestureLeft, GestureRight and their weights."""
    return _text(await _run(tools.avatar_parameters, contains))


@mcp.tool()
async def osc_send(
    address: Annotated[str, Field(description="OSC address, e.g. /avatar/parameters/VRCam/Power or /input/Jump.")],
    value: Annotated[bool | int | float | str, Field(description="A bool, an int, a float or a string, the type the parameter has.")],
) -> str:
    """Sends one OSC message to VRChat on this computer, e.g. to set a parameter of the avatar \
without going through its menu (https://docs.vrchat.com/docs/osc-overview)."""
    return _text(await _run(tools.osc_send, address, value))


@mcp.tool()
async def logs(
    source: Annotated[Literal["vrchat", "steamvr"], Field(description="vrchat: the output log of the game. steamvr: vrserver.txt, by default only the lines of this driver.")] = "vrchat",
    lines: Annotated[int, Field(ge=1, le=400)] = 60,
    contains: Annotated[str | None, Field(description="Keep only the lines that contain this text.")] = None,
) -> str:
    """The last lines of the log of VRChat or of SteamVR."""
    return _text(await _run(tools.logs, source, lines, contains))


def main() -> None:
    mcp.run()


if __name__ == "__main__":
    main()
