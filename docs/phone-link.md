# Phone link: a real phone as the camera

An Android phone takes the place of the prop: where the phone is in the room,
the camera is in the world; what the camera sees is on the screen of the phone;
and the phone changes the settings and shoots. Four parts work together:

| Part | Where | What it does |
| --- | --- | --- |
| Tracking engine | `slam/` | Knows where the phone is in the room, from its camera and its motion sensors |
| App | `android/` | Runs the engine, shows the image, sends what is touched |
| Companion | `companion/src/phone/` | Joins the spaces, moves the camera over OSC, sends the image, keeps the calibration |
| Prop | `Assets/VRCam/` | "Phone mode": six parameters place the camera; the output of the window carries the image and a strip of data |

Nothing leaves the local network, and nothing touches the process of the game:
OSC in, the picture of the window out.

## Spaces

Lengths in meters. `X_T_Y` takes a point of `Y` to `X`.

| | Space | Axes |
| --- | --- | --- |
| `W` | the world of VRChat | Unity: left-handed, Y up |
| `S` | the stage of the prop: an object fixed in the world while phone mode is on | Unity |
| `P` | the room, as SteamVR sees it (raw universe) | taken to Unity axes on reading: Z changes sign |
| `A` | the room, as the phone knows it | taken to Unity axes on the phone |
| `C` | the camera of the phone in landscape (top edge at the left): X right, Y up, Z out of the lens | Unity |

Every pose that travels is already in Unity axes. Rotations are quaternions
`(x, y, z, w)`.

`W_T_C = W_T_P · P_T_A · A_T_C`

- `A_T_C` comes from the phone, about 200 times a second: the place the engine
  finds in each image, carried to the present with the gyroscope and the
  accelerometer.
- `P_T_A` is the **calibration**: a turn around the vertical, a displacement and
  a scale that is almost 1. See below.
- `W_T_P` is found by the companion in every frame of the game: the strip says
  where the head is in the world and SteamVR says where it is in the room. It
  has a scale (the avatar may be larger or smaller than whoever wears it), and
  it jumps whenever the user walks, turns or teleports.
- `W_T_S` is found from the strip too: every frame says the six parameters it
  applied, where they left the camera and the scale of the prop. One frame is
  enough.

Each space `A` has a number, that the phone chooses. It is the same as long as
its places mean the same: a room that was learned keeps its number from one day
to the next. A change of number tells the companion to forget where it was.

The body of the prop goes where the phone is, middle with middle, and not lens with
lens: the prop is 21 cm long and does not shrink with the avatar as the movement does,
so it would turn around one of its ends. No phone says where its lens is; it is taken
to be 58 mm from the middle (`PHONE_LENS`). The view is therefore some centimeters
from the one of the real lens. While the phone only knows how it turns, it turns around
its middle too.

Without a headset, or without a calibration, `W_T_A` is set directly
(**free mode**): the camera starts a little below the eyes and 0.35 m in front
of them, and the movement of the phone is added to that. A stick on the screen
of the phone travels farther, along where the camera looks.

## Phone mode of the prop

Local parameters, none of them synced: the others keep seeing the camera in the
hand of the user.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `VRCam/Phone` | bool | phone mode |
| `VRCam/PhX`, `PhY`, `PhZ` | float, -1 to 1 | place from the stage: -100 to 100 units of the stage |
| `VRCam/PhYaw`, `PhPitch`, `PhRoll` | float, 0 to 1 | -180 to 180 degrees, applied in Unity's order (roll, pitch, yaw) |

`Stage` is a child of the prop. While phone mode is on its constraint is frozen
in the world, where the avatar was at that moment; it does not matter where,
because the companion measures it. Inside it, one object per parameter. The
last one is the second source of the constraint of `Mount`, which in phone mode
follows it instead of the hand.

Beyond 80 % of the reach of the parameters, the companion turns phone mode off
and on again, so that the stage is frozen closer.

## Strip

While phone mode is on, the camera that draws into the window of the game is on
and draws, on black:

- the strip: rows 16 to 19, pixels 80 to 143 (the header of a page takes pixels
  16 to 79 of the same rows, so both fit at once and the tracking goes on while
  a photo is read);
- the image, not turned: 3:2, at most 1080×720, below row 24. While a page is
  being shown, the page takes its place.

The strip is 192 bytes, three per pixel, the same row four times. 48 words of
32 bits, little-endian:

| Word | Content |
| --- | --- |
| 0 | `0x50435256` ("VRCP") |
| 1 | version (1) \| flags << 8 \| exposure mode << 24 \| AF mode << 28 |
| 2 | `_VRChatTimeUTCUnixSeconds` |
| 3 | milliseconds \| capture number (low 16 bits) << 16 |
| 4–6 | head: position in the world |
| 7–10 | head: rotation |
| 11–13 | camera: its right |
| 14–16 | camera: its up |
| 17–19 | camera: position |
| 20 | scale of the prop, which is the one of the stage |
| 21–26 | `PhX`, `PhY`, `PhZ`, `PhYaw`, `PhPitch`, `PhRoll` as this frame applied them |
| 27 | image: x \| y << 16 |
| 28 | image: width \| height << 16 |
| 29 | focal length (mm, on a sensor 36 mm wide) |
| 30 | focus distance (m) |
| 31 | time index \| aperture index << 8 \| ISO index << 16 \| page << 24 |
| 32 | light meter (EV) |
| 33 | compensation (EV) |
| 34 | place of what the focus follows: x \| y << 16, each from 0 to 65535 |
| 35–46 | zero |
| 47 | sum of bytes 0 to 187 |

Flags: 1 focus locked, 2 left-handed, 4 automatic ISO, 8 selfie, 16 exposing,
32 holding a photo, 64 something is followed, 128 it is in sight, 256
half-press, 512 the app is connected (`Link`), 1024 a finished photo is on the
screen.

Words 21 to 26 say which command a frame was drawn with: from there come the delay
and, for each image, how the phone was turned when it was asked for. All six are of
the same command, also inside VRChat (762 frames of 762, on 2026-12-29), but the
three of the place do not come back as they were sent: the animator mixes two clips
for each of them, and that rounds them by up to 3e-8. The companion takes the
nearest command, no farther than 1e-6, which is a tenth of a millimeter.

`Assets/VRCam/Shaders/VRCamPhone.cginc` and `companion/src/phone/strip.rs`
describe the same thing: a change in one requires the same change in the other
and a new version number.

The camera of the strip is the one that looks out of the lens, also during a
selfie. For a left-handed user the cameras are turned half a turn inside the
prop, and the companion turns the prop back.

## Link

The companion listens on one port, UDP and TCP (29570 unless the configuration
says otherwise), only while the phone link is on. It is off until somebody
presses "Connect phone…". If the port is busy, it tries again every three
seconds.

### Finding each other

The window of the companion shows a QR code:

    vrcam://pair?v=1&i=<id>&k=<key>&p=<port>&a=<address>,<address>

`id` is 8 random bytes, `key` 32, both in base64url. The key never travels
again: on the computer it is encrypted by Windows for that user (DPAPI) in
`vrcam-phone.json`, next to the configuration; on the phone, by the keystore of
Android. "Forget" makes another key.

A phone that was paired finds the computer by itself: it asks at the addresses
it knew and by broadcast, `"VRCQ" | version | id | nonce(16)`, and the companion
answers `"VRCA" | version | port(2) | HMAC(key, "answer" | nonce | port)`.

### Handshake and encryption

Over TCP:

    phone → pc   "VRCP" | version(1) | id(8) | nonceP(16)
    pc → phone   "VRCP" | version(1) | session(4) | nonceC(16) | HMAC(key, "pc" | T)
    phone → pc   HMAC(key, "phone" | T)

`T` is everything sent before the first HMAC, in order. Keys: HKDF-SHA256 with
`key`, salt `nonceP | nonceC`, info `"vrcam phone 1"`, 128 bytes: phone → pc
over TCP, pc → phone over TCP, and the same two over UDP. From there on
everything is AES-256-GCM; the nonce is four zero bytes and a counter of 64 bits
(big-endian).

- TCP: `length(4) | ciphertext | tag(16)`. The length counts what follows and is
  the additional data. The counter is not sent.
- UDP: `"VP" | session(4) | counter(8) | ciphertext | tag(16)`, with the first
  14 bytes as additional data. An old counter is dropped, and so is what comes
  from another address than the one of the TCP connection.

If UDP does not get through (`adb reverse`, a strict access point), the same
messages go over TCP.

There is one phone at a time: the last one that proves it has the key takes the
place of the one before. After 8 seconds without hearing anything over TCP the
companion lets go of a phone. One that comes back within 3 seconds goes on where
it was.

### Messages

One byte of type and the body. Numbers little-endian.

| Type | Direction | Body |
| --- | --- | --- |
| `0x01` pose | → pc | time u64 ns, state u8 (0 lost, 1 turning only, 2 tracking), position 3×f32, rotation 4×f32, velocity 3×f32, turning velocity 3×f32 (rad/s, axes of the phone) |
| `0x02` ping | → pc | number u32, time u64 ns |
| `0x03` text | → pc | JSON, a command |
| `0x04` code seen | → pc | time u64 ns, `A_T_C` 7×f32, fx fy cx cy 4×f32, four points 8×f32 |
| `0x05` images seen | → pc | the number of the last image that arrived and of the last one that was shown or given up, 2×u32 |
| `0x82` pong | → phone | number u32, time of the ping u64, arrival u64, answer u64 |
| `0x83` text | → phone | JSON, an event |
| `0x90` video | → phone | flags u8, number u32, rotation of the image in `A` 4×f32, focal length f32, width u16, height u16, H.264 |
| `0x91` file | → phone | number u32, offset u32, total u32, bytes |

- **Pose.** The state 1 is a phone that knows how it is turned and not where it
  is. Only poses of state 2 are used to calibrate.
- **Code seen.** The points are the centers of the three finder patterns (top
  left, top right, bottom left) and the one of the alignment pattern, which may
  be missing (not a number). The pose is the one of the real camera, along the
  rows and columns of its image. The engine gives the points as a lens without
  distortion would see them.
- **Clock.** The phone finds how far its clock is from the one of the computer
  with the pings and says it with a command. Until then, the companion takes the
  quickest pose as one that took nothing.
- **Video flags.** 1 key frame, 2 the configuration (size) changed, 4 it was
  taken with the selfie camera, and is shown as in a mirror, 8 the phone did not
  place the camera for it: its rotation says nothing, and it is shown straight
  ahead.
- **Files.** The small picture of photo `n` is the file `2n`, a PNG; the whole
  photo is `2n + 1`, and is only sent when it is asked for.

`android/app/src/main/java/app/vrcam/phone/link/{Wire,Secure}.kt` and
`companion/src/phone/{wire,secure}.rs` are both checked against
`android/app/src/test/resources/wire-vectors.txt`, which a third program writes
(`tools/dev/phone-vectors.py`).

Commands, `{"do": …}`:

| `do` | With | |
| --- | --- | --- |
| `hello` | `model` | the first one |
| `clock` | `offset` | nanoseconds from the clock of the phone to the one of the computer |
| `delay` | `ms` | from when an image leaves the computer until it is seen, twice a second |
| `camera`, `video` | `on`; and `touch` and `spanish`, with `camera` | take or give back the camera; send the image or not. `touch`: whether the screen of the prop answers to being touched meanwhile. Without it, it does not. `spanish`: the language of the app is Spanish, and so are the texts of that screen meanwhile |
| `key` | | a key frame is needed |
| `space` | `id` | the number of the space of the poses that follow |
| `set` | `name`, `value` | a parameter of the prop, of a list of allowed ones |
| `shoot` | | |
| `focus` | `x`, `y`, `follow` | from the top left, 0 to 1 |
| `move` | `x`, `y`, `z` | the stick, -1 to 1. It has to be repeated: it stops by itself after half a second |
| `recenter` | | without a calibration, puts the camera in front of the user again; with one, takes back what the stick traveled |
| `calibrate` | `how` | `device`; `code`, to place the phone with it; `learn`, to learn where the code is, with the phone in its place; or `forget`. Anything else cancels |
| `fetch` | `photo` | the whole photo |
| `bye` | | leaves at once, without the three seconds |

Events, `{"is": …}`:

| `is` | With |
| --- | --- |
| `welcome` | `app`, `name` of the computer |
| `status` | `game` (`unknown`, `closed`, `minimized`, `hidden`: there is a window without a strip, `ok`), `camera` (whether the prop is out), `mode` (`off`, `starting`, `on`), `silent` (phone mode was asked for some seconds ago and the prop does not answer: an avatar without it, or with an older one), `headset`, `place` (`none`, `free`, `near`, `exact`), `again` (the place is the one of another day), `code` (the code was learned), `video`, `problem` |
| `values` | `values`: the parameters of the prop that changed |
| `live` | ten times a second, what the strip says: `shutter`, `aperture`, `iso`, `focal`, `focus`, `meter`, `bias`, `mode`, `af`, `auto_iso`, `locked`, `selfie`, `exposing`, `holding`, `review`, `following`, `in_sight`, `fx`, `fy`, `page`, `capture`, `latency`, `fps` |
| `buzz` | `kind`: `shot`, `focus` |
| `calibration` | `how`, `state` (`moving`, `done`, `failed`), `progress`, `hint` (`no_device`, `tilt`, `turn`, `roll`, `hold_together`), `error_mm`, `error_deg`, `device`, `code` (with a controller: where the code is came along, and there is no need to teach it), `same` (the code gives the place that was already known), `why` (`unknown_code`, `not_seen`, `moved_code`, `closed` or a hint) |
| `released` | the camera was taken back from the menu of the prop |
| `photo` | `number`, `name`, `caption`, `width`, `height`, `whole` |
| `reading` | `progress` of the photo that is being read from the window, or `null` if it was lost. Until it ends there are no images of the game, and the phone keeps the last one |

### The two screens

The screen of the prop is the one of the app: the same parts, in the same places, with
the same texts and the same letters. The app is the model. The measures are in dp in
both, 360 across; the ones of the prop are in `Editor/VRCamSpec.cs` and reach its shader
and its contacts from there, and its texts are drawn from the `strings.xml` of the app
(`tools/dev/make-labels.py`). A change of a screen of the app has its other half there.

What is done on one is seen at once on the other: the settings of the camera, the focus,
and also what only has to do with the screen.

| On the phone | On the prop |
| --- | --- |
| what is open | `UiOpen`: 0 nothing, 1 to 6 a dial, 7 the modes, 8 the settings, 9 the photo (`Phone.open`, `Spec.Dials`) |
| how far the settings were scrolled | `UiScroll`, in thousands of dp. The first three parts of the settings are in the same order in both; the app has more under them |
| which way it is held | `UiTurn`: the quarters its signs are turned, and one more. 0: nobody says it, and the prop reads it by itself |
| what it has to say | `UiSay`: the number of the message (`Attention.say`, `MESSAGES` in `make-labels.py`) |
| the stick, without a headset | `UiMove`: 0 there is no need of it, 1 the buttons are there, 2 it is open. The prop writes 3 to ask for the camera in front of the avatar, and the app answers with 1 or 2 |
| how much of the photo was read | `UiRead`, which the companion writes |
| self-timer | `Timer`. The prop counts and shoots, whoever starts it; the phone shows `TimerLeft`, and `Count` stops it |
| what is hidden for being near | `Near`: 0 nothing, 1 to 3 what is closer than 5, 10 or 20 cm |
| grid, level, button that shoots at the left | `UiGrid`, `UiLevel`, `UiLeft` |
| steady camera, volume buttons, vibration, photos kept | `UiSteady`, `UiButtons`, `UiVibrate`, `UiKeep` |
| the credits, over the image when there is nothing else to say | `Credits`, which the other players receive too: they read them on the screen on standby. The license asks to keep the switch and the message ([`LICENSE.md`](../Assets/VRCam/LICENSE.md), part 4) |

When the phone takes the camera, what was chosen on the phone counts. The exception is
what belongs to the camera and not to the phone, as `Near`, `Credits` or the zoom: that stays as it is.

The app does not listen to a parameter for half a second after changing it (`Phone.QUIET`):
what arrives meanwhile is the echo of its own changes. The prop puts away what the app was
showing a second after phone mode ends, and not at once, because the companion turns it off
for a moment to freeze the stage closer.

Not on the prop: the parts of the settings that are only of the phone (its place, the
computer, the version), the notices, and the photos before the last one.

The screen of the prop does not answer to being touched meanwhile (`UiTouch`): the
hand of the avatar is where the phone is held, and its fingers would press things.
Whoever wants it turns it on, in the app or in the menu of the prop, and that is
remembered. When the camera goes back to the hand, `UiTouch` is again as it was, and so is
the language of the screen (`Lang`), also if the companion was closed in between: what
they were is kept in `vrcam-phone.json`.

### Steady camera

An option of the app, off by default. The place that goes to the computer, and with
which the image is turned, is not the one of the hand but one that follows it with a
spring (`space/Steady.kt`): soft with what the hand shakes, firmer the farther it
stays behind, and without going past. With recordings of hands of the
ZJU-SenseTime data set it leaves between a third and a sixth of the shaking, and
arrives a third of a second after the hand. It is only between the engine and the
link: the engine never sees it, and neither do the calibration and the survey of the
room.

### Pace

An image that left and was not shown yet waits somewhere: in Windows, in the
Wi-Fi, in the decoder of the phone. Without a limit, whatever is the slowest of
them fills up and every image arrives late.

So the phone says which images it has and which ones it showed (`0x05`), and
the companion only lets a few be on their way: as many as fit in the shortest
time that the trip takes, and no less than two. The ones that do not fit **are
not even encoded**, so the next one that goes is always a fresh one. What is in
the way decides the rest: if it is the network, the images are made smaller
(down to 3 Mb/s, and up again little by little); if it is the phone, there are
simply fewer of them. Some decoders only give an image after getting some more:
when the phone has them all and shows none, one more goes.

Files go in pieces of 32 KB, two for each image that the phone says it has: a
photo does not hold up the image. `companion/src/phone/flow.rs` has the details.

## Calibration

The first time in a room the phone has to learn it (that is only of the phone:
see `slam/README.md`). Then it has to know where that is for the headset.

**With a controller.** The phone is held together with a controller, a tracker
or the headset, and both are moved for five seconds or more, turning around two
axes at least. Two rigid paths of the same movement: the turns of each give how
one sits in the other, and then a linear system gives the displacements
(`P_T_ctrl · X = P_T_A · A_T_C`), with both spaces upright and a scale from 0.85
to 1.18. The device is chosen by itself: the one whose path fits. The time
between the two clocks is the one with the least error, up to 0.35 s: a wireless
headset may say late where its controllers are. What does not match the rest is left
out, up to a third of it: the phone covers the controller and it jumps. Up to 15 mm and
1.5 degrees of error it is taken at once; after nine seconds, up to 30 mm and 4.6
degrees, because a hand gives a little and that is enough to use it. What counts is the last twelve seconds
or, if they do not match, the last five and a half: a hand that slipped only
costs the time to do it again.

**When it does not work**, the last eight attempts are next to the configuration of the
companion, `vrcam-calibration-1.txt` the newest: what each device gave, and both paths.

**The next day** nothing has to be done: the phone recognizes the room, its
space has the number it had, and the companion kept where that is
(`vrcam-phone.json`). The app says that it was placed as the last time, in case
the headset was set up again in between: SteamVR's own space may have moved. Then
the phone has to be placed again with a controller.

That place is measured from where SteamVR measures, so it takes a headset. With
the game on the desktop the camera starts in front of the avatar (free mode), and
the place that was kept waits for the next time with one.

**With the code on the monitor.** For when the room was learned again. Once
calibrated, looking at the code of the monitor from several places (35 cm apart)
teaches the companion where the monitor is in the room. From then on looking at it
is enough to place a phone that does not know where it is.

When the phone does know, there are two other answers. If the code gives the place
that was known (within 4 cm and 2 degrees) the phone says so: when the camera is off
anyway, what changed is where the headset measures from, and the place of the code
went with it. Then only a controller helps, and that is why it is what the app
proposes first for a place of another day. If it does not, in a room where the phone
saw the code before, what moved is the monitor: its place is forgotten.

The companion keeps where the code is in both spaces, the one of the headset and the
one of the phone. The second does not change when the headset is set up again: once a
controller says where the phone is, where the code is comes along with it.

This code is another one, without the key:

    vrcam://mark?i=<id>

Its size comes from what is seen, so it does not matter what the monitor says of
its own.

**When the headset is centered** while the phone is in use, everything SteamVR
says jumps at once: if the headset and at least one other device jump alike, the
phone goes along. A jump of less than some 12 cm and 10 degrees cannot be told from a
movement: then the phone has to be placed again.

A new calibration does not move the camera at once: it slides to the new place
in a quarter of a second.

## Image

The companion captures the window of the game with Windows.Graphics.Capture and
encodes it without leaving the graphics card: H.264 Constrained Baseline,
1152×768, up to 120 images a second, no image that depends on a later one, and
key frames only when the phone asks for one.

Phone → OSC → frame of the game → capture of the window → encoder → network →
decoder → screen. The companion predicts the pose to the moment the image will be seen,
up to 120 ms ahead: it measures how long a command takes to be drawn, and the phone
says the rest (`delay`). Until it does, the pose is the one of the frame that will use it.
The image carries the rotation it was drawn with, and the phone turns it by what
it has turned since: turning does not wait for the network. That is only what the
prediction missed; what is then beyond the edge of the image is filled with what is near
it, mirrored and blurred.

The window of the game may be covered by others, but not minimized: then
Windows gives no image of it.

## Other programs

With `share_to` in the configuration the companion also sends where the phone is
in the room, over OSC, once it is calibrated: as one more tracker of SteamVR
through [Virtual Motion Tracker](https://gpsnmeajp.github.io/VirtualMotionTrackerDocument/api/)
(`share_as = "vmt"`, `/VMT/Room/Unity`), or as seven numbers (`"pose"`,
`/vrcam/phone/pose`: position and rotation).

## Inside VRChat

Measured on 2026-12-29 in the game itself, with SteamVR and a virtual headset
(`tools/vr-puppet`), on an avatar processed by VRCFury. The phone was a program that
speaks this protocol and says what the engine had found in a recording, while the
headset and the controller moved as in it, so where the lens really was is known. The
game went at 30 to 40 frames a second.

| What | Result |
| --- | --- |
| Calibration with the controller | 2.2 mm and 0.1° |
| Camera drawn against the real lens, 0.5 to 0.9 m from the head | 6 to 10 mm |
| The same, 1.4 to 4 m away | 12 to 13 mm |
| Of that, what the link adds to what the engine says | 2 to 3 mm near, 6 mm far |
| Turn, against the one the phone says | 0.3 to 0.8° |
| From a command to the frame drawn with it | 41 ms |

It stayed that way after turning and walking with the sticks, with the camera let go
and taken again somewhere else, with the selfie, with the left hand and with another
zoom. The stick of the phone carried it 1.6 m away and centering brought it back. A
photo asked for from the phone was taken, developed and sent to it whole.

## Trying it without a headset, a phone or the game

`vrcam-companion-cli phone-sim SECONDS` is a small world with the prop in phone
mode, in a window. `phone-code FILE` saves the code to connect as an image, for
the camera of an emulator, and `phone-mark FILE` the one of the monitor. See
`tools/dev/README.md` and `android/README.md`.
