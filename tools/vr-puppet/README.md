# vr-puppet

A virtual VR headset and two virtual Meta Touch controllers for SteamVR, moved through an MCP server. It exists so that the camera can be tried inside VRChat, in VR, without a person wearing a headset: an agent stands, looks, moves its hands, presses the controls and sees what the game draws.

It is a development tool. It is not part of the package that is distributed.

| Part | Folder | What it is |
| --- | --- | --- |
| Driver | `driver/` | A SteamVR driver (C++) with a headset that draws into a window and two controllers. It listens for commands on `127.0.0.1:39570` (UDP) |
| Server | `server/` | The MCP server (Python). It turns "raise the right hand" into commands for the driver, starts and stops SteamVR, takes pictures of the game window and reads what VRChat reports over OSCQuery |

Nothing here touches VRChat itself. The driver is loaded by `vrserver.exe`, as the driver of any headset is; the server uses the game's window, its log, OSC and OSCQuery.

## Before using it with VRChat

- **While the emulation is on, SteamVR does not use the real headset.** It is a switch: `emulation(enable=true)` to use the virtual headset, `emulation(enable=false)` to go back. Both need SteamVR closed.
- **It drives a real account, and VRChat has rules about that.** Nothing here modifies the game, which is the line VRChat draws for its anti-cheat: programs that "load in via SteamVR" and "do not modify VRChat in any way" are not mods ([security update, FAQ](https://hello.vrchat.com/blog/vrchat-security-update)), and OSC is offered for external programs ([OSC overview](https://docs.vrchat.com/docs/osc-overview)). But section 13.2 of the [Terms of Service](https://hello.vrchat.com/legal) also forbids using the platform "in a manner inconsistent with individual human usage" (i) and through "any engine, software tool, agent, device, or mechanism" that VRChat did not provide, "other automated means or interface" included (j), and the [Community Guidelines](https://hello.vrchat.com/community-guidelines) forbid bots that "abuse the VRChat platform or services". None of those pages mentions virtual SteamVR devices or an agent that plays as one user through the normal inputs, so whether this use is allowed is not settled by them: the owner of the account decides, and VRChat is who can answer. Keep it to short sessions in a private instance, on one's own avatar, with a person watching.

## Building

Needs the C++ tools of Visual Studio 2022, CMake and [uv](https://docs.astral.sh/uv/).

```
cmake -S tools/vr-puppet/driver -B tools/vr-puppet/driver/build -G "Visual Studio 17 2022" -A x64
cmake --build tools/vr-puppet/driver/build --config Release
tools\vr-puppet\driver\build\Release\vrpuppet_selftest.exe

cd tools/vr-puppet/server
uv sync
uv run python tests/selfcheck.py
```

The build leaves the folder SteamVR loads in `tools/vr-puppet/dist/vrpuppet`. SteamVR keeps the library open while it runs: close SteamVR before building again.

`vrpuppet_selftest.exe` checks the command parser, the motion and the socket; `selfcheck.py` checks the frames, the body, the OSC bytes and the list of tools. Neither needs SteamVR.

## Registering the server

In Claude Code, for every project of the user:

```
claude mcp add --scope user vrpuppet -- "<repository>\tools\vr-puppet\server\.venv\Scripts\vrpuppet-mcp.exe"
```

## The switch

`emulation(enable=true)`:

1. Adds `dist/vrpuppet` to the drivers of SteamVR (`vrpathreg adddriver`), once.
2. Saves a copy of `steamvr.vrsettings` in `state/` and writes down, in `state/switch.json`, what three keys were.
3. Sets `driver_vrpuppet.enable = true`, `steamvr.forcedDriver = "vrpuppet"` and `steamvr.activateMultipleDrivers = false`.

`emulation(enable=false)` puts the three keys back as they were. The driver stays in the list of SteamVR, turned off (`enable` is `false` in its own defaults), where it does nothing.

After a session SteamVR itself leaves `LastKnown` (the last headset it saw) saying `vrpuppet`. It writes it again with the next headset.

## The tools

| Tool | What it does |
| --- | --- |
| `status` | What is up, what is missing and the next step |
| `emulation` | The switch |
| `steamvr` | Starts SteamVR and waits for the devices, or closes it |
| `vrchat` | Starts VRChat through Steam, or closes its window |
| `pose` | Moves the body, the head and the hands, eased, all at once |
| `controller_input` | Trigger, grip, stick, buttons and touches of one controller, as raw as the hardware |
| `gesture` | The fingers where VRChat reads a hand gesture on Touch controllers |
| `walk` | The sticks for a while: walk, strafe, turn, jump |
| `screenshot` | The window of the game, or the window of the virtual headset |
| `haptics` | The vibrations applications asked of the controllers |
| `osc_events` | What VRChat sent over OSC since the last call: each change of an avatar parameter, with its time |
| `avatar_parameters` | What VRChat reports over OSCQuery |
| `osc_send` | One OSC message to VRChat |
| `logs` | The end of the log of VRChat or of SteamVR |

The same tools from a terminal, to try them without an MCP client:

```
cd tools/vr-puppet/server
uv run vrpuppet status
uv run vrpuppet pose "{\"right\": {\"x\": 0.1, \"y\": -0.1, \"z\": 0.4}, \"seconds\": 1}"
uv run vrpuppet screenshot "{\"source\": \"headset\"}" --out shot.jpg
uv run vrpuppet events "{\"contains\": \"Nitro Cam\", \"wait\": 5}"
uv run vrpuppet raw ping state
```

### The frames

- **Room**: meters, X to the right, Y up, Z forward, the origin on the floor at the middle of a 2 m × 2 m play area. The driver declares that room itself, so SteamVR never asks for a room setup.
- **Body**: it stands at `x`, `z` of the room, facing `yaw`, with its eyes `height` above the floor. The head and the hands are given from that eye point: X to the right of the body, Y up, Z in front of it.
- **Angles**: degrees. Yaw turns right, pitch tilts up, roll tilts clockwise as seen from behind. A controller with the three at 0 points forward with its buttons up.

`pose` moves the body inside its play area, as stepping around a room does. Going places in the world is `walk`: the sticks, as a player would.

### Gestures

`gesture` puts the fingers where VRChat reads each hand gesture. The middle finger is the grip, the index the trigger, and the thumb a touch on a button, as in the hand pose chart of VRChat for Touch controllers ([Touch](https://docs.vrchat.com/docs/touch)). What follows was measured inside VRChat on 2026-12-24, with its default bindings, reading `GestureRight` and `GestureRightWeight`:

| Grip | Thumb | Index | Gesture | Weight |
| --- | --- | --- | --- | --- |
| open | up | off the trigger | 2, open hand | 1 |
| open | up or down | on the trigger, not pulled | 0, neutral | 0 |
| open | down | off the trigger | 4, victory | 1 |
| open | down | trigger pulled (0.5 and 1 give the same) | 5, rock n roll | 1 |
| open | up | trigger pulled | 0, neutral | 0 |
| closed | up | off the trigger | 6, hand gun | 1 |
| closed | up | on the trigger | 7, thumbs up | 1 |
| closed | down | off the trigger | 3, point | 1 |
| closed | down | on the trigger | 1, fist | follows the grip |

- **The grip is closed from its touch.** A finger resting on the grip, without squeezing, already gives the gestures of the closed grip.
- **The index is down from the touch of the trigger.** A fist needs no pull, and pulling changes nothing: the gesture is the same at 0, 0.5 and 1.
- **The weight of a fist is how far the grip is squeezed, not the trigger**: 0 with the grip only touched, 0.22 at a grip of 0.3, 0.56 at 0.6, 1 at 1 (that is, 0 up to 0.1 and then straight up). The page on [animator parameters](https://creators.vrchat.com/avatars/animator-parameters/) says the weights "go from 0.0 to 1.0 in various gestures depending on the trigger pull"; with these bindings the trigger did not move them. So going from *point* to *fist* with the grip squeezed is, for an avatar, a weight of 1 at once.
- The weight of the other gestures stayed at 1, and at 0 in neutral.

`gesture(name="fist", weight=...)` squeezes the grip to give that weight. `neutral` is a hand resting on the controller with the grip open. This was measured with the virtual controllers; VRChat reads them through the same bindings as the real ones, but a real grip and a real finger on the trigger were not part of it.

## Inside VRChat

What the first session inside VRChat taught (2026-12-24):

- **SteamVR starts with its dashboard open** and the game waits behind it, black on the monitor. One press of `system` closes it: `controller_input(hand="left", press=["system"], seconds=0.25)`.
- VRChat starts in VR by itself (`steam://rungameid/438100` with SteamVR up) and went to the home world, which was a private instance (the log says so in its `Joining` line).
- **Changing avatar** needs no menu: `osc_send("/avatar/change", "<avatar id>")`. It worked with the account's own avatars. The ids of the avatars that were worn are in the files of `%USERPROFILE%\AppData\LocalLow\VRChat\VRChat\OSC\<user>\Avatars`.
- **Two views.** `screenshot("vrchat")` is the window of the game: the middle of one eye, large, good for reading a screen held in the hand. `screenshot("headset")` is everything the headset sees, both eyes, smaller.
- **Walking is fast**: two seconds forward at 0.8 cross a room. The right stick turns in steps; a flick of 0.3 s is one step. To aim, `pose(body={"yaw": ...})` is exact.
- `avatar_parameters` shows where the parameters are; `osc_events` shows what they did, and catches a parameter that is true for a tenth of a second. Its first call starts the recording.
- The companion app creates a photo's PNG empty and fills it some seconds later (5 to 9 s for 3240 × 2160): an empty file right after the shot is not a failure.

### The camera, on the avatar of the tests

The numbers are for one avatar, with the phone in the left hand (left-handed mode), and are a place to start from on another one. Hands are given from the eye point of the body, in meters and degrees.

| What | How |
| --- | --- |
| Turn the camera on | `osc_send("/avatar/parameters/VRCam/On", true)` |
| Phone level in front of the face, lens forward | `pose(left={"x": -0.08, "y": 0.02, "z": 0.5, "pitch": 52, "roll": -8}, head={"pitch": -6})` |
| Hold it | `gesture("left", "point")`: the grip closed, the index off the trigger |
| Shoot | `gesture("left", "fist")`: the index comes down on the trigger. Back to `point` afterwards |
| Let it go, take it again | `gesture("left", "open")`, and a gesture with the grip closed |
| The pen | `gesture("right", "point")`, the hand turned 15° left (`yaw: -15`) |
| Touch MENU | the right hand at `x 0.119, y 0.021`, from `z 0.33` to `z 0.41` and back |
| Touch the top of the slider | the same from `x 0.10, y 0.03` |
| Touch the tile of the third row, fourth column | the same from `x 0.045, y -0.012` |

The pen crosses the glass at about `z 0.40` with the phone at `z 0.5`. In a picture of the game 1280 wide, one centimeter of hand is about 25 pixels at that distance, which is enough to aim at a control from a picture.

## The monitor

For when a person tries the camera with a real headset: it runs next to the game and writes down what happened and when, so that a photo that came out wrong can be explained afterwards. It only listens and reads; it sends nothing to VRChat and needs neither the driver nor the switch.

```
vrpuppet monitor                      # records until Ctrl+C or monitor-stop
vrpuppet monitor '{"name": "night"}'  # the name of the session folder
vrpuppet monitor '{"screens": true}'  # also keep pictures of the game window from before each shot
vrpuppet monitor-status               # whether one is recording, and its last lines
vrpuppet monitor-stop
```

A session is a folder in `state/monitor/`:

| File | What |
| --- | --- |
| `live.log` | The story in words: programs opening and closing, world, avatar, each shot, each photo with what is worth a second look |
| `summary.md` | A table of the photos and, for each, its blur by distance next to the lens model. Rewritten after each photo |
| `events.jsonl` | Everything, one line per event with its time: `src` is `osc`, `query`, `shot`, `file`, `photo`, `vrchat`, `steamvr` or `monitor` |
| `photos/<name>.json` | The data the camera wrote into the photo, the measurements, the timings of its shot, the hand and the frames. Next to it, a small copy of the photo |
| `vrchat.log` | What VRChat logged during the session, whole |
| `poses.jsonl` | Headset and both controllers, 30 times a second: position, rotation, speeds |
| `vr.jsonl` | Once a second: frames the game gave SteamVR, dropped and reprojected frames, milliseconds per frame |

What it follows:

- **OSC**, on port 9001: every avatar parameter VRChat sends, with the time it arrived. Mouth shapes and voice are left out. If another program has the port, the camera's parameters are read over OSCQuery four times a second instead, and the times are that much worse.
- **OSCQuery**, every three seconds: what OSC did not say, and a full list of the camera's parameters at the start and at each change of avatar.
- **Each shot**: what asked for it (the trigger, the menu, the timer), the sliders at that moment in the units of a camera (the arithmetic of `VRCamCommon.cginc`), the time from half press to full press, when the companion app started asking for pages and how many it asked for, and when the files appeared.
- **Each photo**, once the companion app has written it (`photometa.py`): exposure (level, burnt and black shares), the shutter (asked, real, frames, and whether `Gain` is what `VRCamGain` gives for those settings), and the depth of field: the frame is cut into bands of distance with the depth map, the blur of the edges of each band is measured, and next to it goes the radius the lens model of the camera gives for that distance.
- **The hand**: how much the controller that held the camera turned and moved while the shutter was open, and the streak that gives at a distance. The moment the shutter opens is not known from outside, so the press is taken as the start: a guide.
- **The logs** of VRChat (errors, world, avatar, OSC, the lines that mention the camera) and of SteamVR (standby, errors).

### How the blur is measured

Each edge of the picture is blurred twice and its gradient compared between the two: the sigma of the edge comes out of the ratio. The picture is measured whole and shrunk by 4 and by 16, and the first size that reads a blur within its range is taken; the noise of the picture is estimated from its flat areas and taken out. Against discs of known radius, with noise up to 5 levels of 255, a radius from 1 to 40 px is read within a third (the self-check holds 3 and 8 px to that). What it cannot do:

- It needs edges. A band with few of them has no measurement, and a blurred sky has none.
- Edges between two distances are left out, so the blur at the outline of a near object is not seen.
- With very strong noise (10 levels) and a very wide blur (28 px and more) it reads sharp.
- A reading marked `at_least` (`>=` in the table) is a floor, not a value.
- Motion blur and defocus look the same to it.

### What it does not see

- The companion app's own log: it is shown in its window and written nowhere.
- The moment the shutter opens and closes inside the avatar. The photo says how long it was open (`ExposureActual`) and in how many frames, not when.
- Whether `screens` costs the game a frame: it is off unless asked for.

## The driver

- The controllers say they are `oculus_touch` and use the input profile SteamVR ships for the real ones (`{oculus}/input/touch_profile.json`), so an application uses for them the bindings it has for Touch controllers. Their serial numbers and model names say `VRPUPPET`.
- The headset is a window on the desktop, "Headset Window", with both eyes side by side. Its size, the size of the image per eye, the field of view and the refresh rate are in `driver/vrpuppet/resources/settings/default.vrsettings`; a value can be overridden in the `driver_vrpuppet` section of `steamvr.vrsettings`. SteamVR centers the window on the screen whatever position it is given. Each eye takes half the window, and the field of view has that shape (640 × 720 for 90° × 96.7°); a window of 1544 × 720 came out with a black band and the eyes displaced, so change the size with care.
- The headset reports that it is always worn (`/proximity`): one that never moves and has no sensor is taken for a headset left on a table.
- The fingers of the skeleton follow the inputs: the index the trigger, the other three the grip, the thumb whatever it touches.
- **The sticks center by themselves** two seconds after the last datagram (`joystick_timeout_ms`), so the avatar stops if the server dies. The other inputs stay: a grip that holds something is not let go by the silence.

### Commands

One datagram with one command per line; one datagram back with one answer per line (`ok`, `err <why>` or a line of JSON).

```
ping
pose <hmd|left|right> x y z qw qx qy qz [milliseconds]
track <hmd|left|right> 0|1
axis <left|right> <trigger|grip|joyx|joyy> <value>
btn <left|right> <name> 0|1
release [left|right|all]
state
haptics [clear]
```

Positions are OpenVR's: X to the right, Y up, Z backward. Button names are `trigger_touch`, `grip_touch`, `joystick_click`, `joystick_touch`, `primary_click`, `primary_touch`, `secondary_click`, `secondary_touch`, `system_click`, `system_touch` and `thumbrest_touch`; `a_`/`x_` stand for `primary_` and `b_`/`y_` for `secondary_`.

The driver's lines in `Steam\logs\vrserver.txt` start with `vrpuppet:`.

## Verified

With SteamVR 2.19.7 and no headset connected:

- SteamVR takes the virtual headset as the active one, activates both controllers with their hands, finds the room of the driver and draws the dashboard into the window. A controller held straight ahead of the head shows at the middle of each eye.
- A client application reads the poses that were sent, in the standing space, and loses one when its tracking is turned off.
- Through the action system of SteamVR, with bindings for `oculus_touch`: the trigger, the grip, the stick, the buttons and the touches of each hand, on the right hand only when only the right one is pressed; the finger curls of the skeleton, open and closed; and a vibration asked through an action, which reaches the driver with its duration, frequency and amplitude.
- A walk of five seconds holds the stick the whole time. After 2.7 seconds of silence both sticks are centered and a held grip is still held.
- A whole session through the MCP server over stdio: the switch on, SteamVR up, poses, a gesture, a button, a walk, a picture of the headset window, the vibrations, the log, SteamVR closed and the switch off.
- Turning the emulation off leaves `steamvr.vrsettings` with the three keys of the switch removed.

### Inside VRChat

On 2026-12-24, in the home world, in a private instance, with the camera on the avatar:

- VRChat starts in VR on the virtual headset and finds both controllers; the avatar stands at its height and its hands follow the controllers.
- Walking and turning with the sticks.
- The hand gestures of the table above, and their weights.
- The camera: turned on, held, aimed, shot with the gesture of the hand that holds it (the photo, its RAW and its depth map were saved by the companion app), let go and taken again with the grip, and its touch screen used with the pen: the slider, the MENU button and a tile of the quick menu.
- The pictures of both windows, the parameters over OSCQuery (its port is found among the ports VRChat listens on) and the OSC messages VRChat sends.
- A vibration reached the controller of the hand that holds the camera at the moment of a shot.

In a second session the same day:

- `gesture` with the table as it is now: `gesture("left", "fist")` gave `Half` and `Full` 15 ms apart and the companion app saved the photo. `osc_events` with `wait` recorded them. From the command line each call is a new process, so `events` only records with `wait`, run in the background while the action happens.
- The quick menu of VRChat opens with a short press of `b` (or `y`). It is attached to the hand that pressed, low and lying like a tablet: raise that hand and tilt it about 55° to read it. The other hand has the laser.

### The monitor

- The self-check covers the reading of a photo's data, the lens model, the sliders and the blur measurement.
- A whole run without VRChat: OSC messages of a shot sent to its port and the three files of a real photo copied into a folder gave the shot, its timings, the photo's measurements and the summary.

## Unverified

- **The menus of VRChat with the virtual controllers.** The laser reaches a button of the quick menu and nothing happens: no highlight, no click, with either hand and with the window in front or not. SteamVR does turn the trigger into a click at VRChat's thresholds (0.7 down, 0.55 up), measured with a test application. The cause was not found.
- **Standby.** SteamVR puts a controller that does not move into standby after a while (`entering standby` in `vrserver.txt`), VRChat sees its role change, and while it lasts it logs `Restoring controller visibility` every frame. A hand held still for minutes needs to be moved now and then.
- The monitor in a session with a real headset: the timings of a real reading, the poses of real controllers and the frame numbers of a real compositor.
- A real grip and a real finger on the trigger: whether a real Touch controller gives VRChat the same gestures and weights as the virtual one.
- The expression menu of the avatar and anything with other people in the instance.
- The frame rate of the compositor with the window covered or on another monitor.

## Third-party code

`driver/third_party/openvr` holds the driver header of the OpenVR SDK and two files of its samples, unmodified, under their BSD 3-Clause license ([ValveSoftware/openvr](https://github.com/ValveSoftware/openvr)).
