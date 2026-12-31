# Nitro Cam prop · notes for developers

For whoever modifies the prop. It is in English only. The guide for whoever uses the camera is in [English](../Assets/VRCam/README.md), [Spanish](../Assets/VRCam/README.es.md) and [Japanese](../Assets/VRCam/README.ja.md).

A path without a folder in front of it (`Editor/`, `Shaders/`, `Generated/`…) is inside `Assets/VRCam`.

None of this reaches the buyer: the package that is delivered carries neither this file nor the generator in `Editor/`, only the installation window in `Editor/Installer/` (see [`tools/release/README.md`](../tools/release/README.md)).

## Rebuilding the prefab

Everything in `Generated/` and `Prefabs/` comes from the scripts in `Editor/`:

- **Tools → Nitro Cam → Rebuild prefab**: creates again the animator, the menus, the materials, the meshes, the sounds and the prefab. It keeps the identifiers, so the avatars that already use it do not lose the reference.

The sensor sizes are in `Editor/VRCamSpec.cs` (`Sensors`). The list has to match `companion/src/sensor.rs`; a test of the app checks it.

Rebuilding discards the changes made by hand on the prefab (for example, the position of the anchors). The grip is adjusted on the instance that is inside the avatar, not on the prefab.

### The menu languages

VRChat keeps the text of an avatar's menu when the avatar is uploaded, so the language cannot be changed in the game: it is chosen in Unity.

- `Editor/VRCamExpressions.cs` writes the menu once per language, with the three texts of each entry side by side, into `Generated/Expressions/en`, `es` and `ja`. The parameters are shared, except one: each language folder has a parameter asset of its own (`VRCam Parameters <code>.asset`), the one its menu component brings, which also carries `VRCam/Lang`, the language of the screen, with the default that goes with that menu.
- The prefab carries one child per language (`Menu-EN`, `Menu-ES`, `Menu-JA`), each with a VRCFury component that adds its menu. The chosen one is untagged and active; the others are tagged `EditorOnly` and turned off. VRCFury removes the `EditorOnly` objects before it reads the components, so only one menu reaches the avatar. The prefab comes out in English.
- `Editor/Installer/` is the installation window and its logic (`VRCamInstaller.Install`, `SetLanguage`). It is an assembly of its own that does not depend on VRCFury, so that the window can open and say what is missing in a project that does not have it.
- To add a language: a value in `VRCamLanguage` and its entries in `VRCamLanguages` (`Editor/Installer/VRCamLanguage.cs`), one more text in each `w.T(...)` of `VRCamExpressions.cs` and in each `T(...)` of the window, and its line in `ExpectedMain` of the development test.

### The body

The body is `Models/GEO-VRCam-Phone.fbx` with its three textures, a model generated with Meshy. `VRCamBuilder.ImportModel` writes its import settings once, into the `.meta` files, and `VRCamMeshes.Body` bakes it into `Generated/Meshes`, checking it against the measurements in `Editor/VRCamSpec.cs` (size, and at most 1,000 triangles). Another model has to respect that reference: +Z towards where the lens faces, the screen on −Z, the camera island at the −X end and the hand at the +X end.

### The touch screen

The screen is the one of the app for Android, drawn by a shader (`Shaders/VRCamLCD.shader`): the app is the model, and [`phone-link.md`](phone-link.md#the-two-screens) says how both show the same. The layout is in `Editor/VRCamSpec.cs`, in dp as in the app, 360 across the glass; the builder gives it to the shader and the animator reads the touches with it, so the drawing and what answers cannot drift apart. Being measures of the glass and not of the world, they grow and shrink with the avatar.

- `Local/Touch` holds four contact receivers: `Depth`, how far the tip of the pen is from the glass; `TapX` and `TapY`, where it is along and across the phone; and `Level`, below. They are local, accept only the wearer and only the tag of the tip of the pen. No control has a contact of its own: every one is a rectangle of the two readings, and a new one only needs its place in `VRCamSpec.cs`.
- `VRCam Touch` decides what a touch means (`TouchLayer` in `Editor/VRCamAnimator.cs`, with `TouchBuilder`: `Press`, `Toggle`, `Drag`). It waits for the tip in front of the glass (`Armed`), and a press leads to a state whose driver writes the parameter. A layer before it, `VRCam Pen`, turns the readings into dp as the screen is read (`PenU`, `PenV`), into the row of the settings the pen is on (`RowAt`), and into how far it was dragged from `DragX`, `DragY`, the place where it was put down. A dial and the list move in steps of a parameter driver, one every `Spec.DragStep`, each of which moves the place where the pen was put down as well.
- Leaving *Auto* by turning a dial starts from the last value set by hand: the animator cannot read the one the shader is using. The app can, so it starts from that one.
- `TapX` and `TapY` are proximity capsules, each lying `TapReach` beyond one edge of the screen, so that what they read falls evenly across it. On a touch of the image a driver copies both into `VRCam/AFX` and `VRCam/AFY` (0 to 1 across and up the image; the other way round in left-handed mode), which reach the pipeline (`MeasureFocus`), and it starts the focus in `VRCam Trigger` (`Touch (focusing)`). Held for `Spec.TouchFollow`, it follows what is there.
- What moves on the screen (the dials, what opens and closes, the signs that turn) is eased by the `State` pass of the pipeline, which keeps it in the slots `ST_UI1` to `ST_UI3` of the state texture.
- The texts of the screen are one texture, `Shaders/TEX-VRCam-Labels.png`, with the place of each label in `Shaders/VRCamLabels.cginc`. Both are written by `tools/dev/make-labels.py` from the Roboto font, the one of Android, and from the `strings.xml` of the app, in English and in Spanish; `VRCam/Lang` reaches the screen as `_Lang` and chooses between them. After changing a text of the app that the prop shows, run it again.
- The credits are `Credits`, the tenth synced bit: the others read them on the screen on standby (`MAT-VRCam-LCD-Standby`), and whoever uses the camera, over the image, while the app has nothing to say. The license asks to keep the switch and the message in every derived version ([`LICENSE.md`](../Assets/VRCam/LICENSE.md), part 4), so the tests fail without them: `VRCamDevTest.cs` looks for the switch in the menu of each language and `VRCamScreenTest.cs`, for the message and for the row of the settings. The notice at the start of the source files stays too; `make-labels.py` and `make-icons.py` write it in theirs.
- The icons are drawn by `tools/dev/make-icons.py` from its own table: the ones of the screen go to one texture, `Shaders/TEX-VRCam-Icons.png`, kept like the texts (the distance to the edge of each line), with the place of each one in `Shaders/VRCamIcons.cginc`; the ones of the expression menu are an image each in `Icons/`, 256 pixels across, the most the VRChat SDK takes. The files of Lucide it reads are in `tools/dev/icons/lucide`. `Editor/VRCamExpressions.cs` gives each entry of the menu its icon by name, and the builder sets how every image is imported.
- A blend tree on `VRCam/Near` moves the near clip plane of the cameras that look at the world (`Spec.LookingPaths`) to one of `Spec.Near`: that is how *Hide what is near* works. The screen and the pipeline know it (`_SceneNear`), because the depth is measured from it. *Off* is 1 cm: a camera needs some distance.
- `Local/Touch/Level` tells the animator which side of the phone is up, so that what is laid out upright answers where it is drawn. Two aim constraints that keep the top of the world find it: `Horizon` looks where the lens does, and `Level` looks to the side of `Horizon`, so that the child of `Level`, `Up`, a local sender 50 mm from the centre, is always over the phone as the world sees it, also when the avatar leans. Four local capsule receivers that lie along the lens (`LvTop`, `LvFree`, `LvBottom`, `LvHand`) read it: a side counts within about 35° of the vertical, and none does with the lens less than about 25° from it, the same angles the image uses. `VRCam Level` keeps the last side read, as quarters, in parameters that only the animator has and in `_Quarter` of the screen; until a side is read, the hand decides. With a real phone, `UiTurn` decides. The sizes are in `Editor/VRCamSpec.cs` (`Level…`).
- The installer places the phone and the pen, on each index finger, from the bones (`VRCamInstaller.PlaceInHands`); the distances are in palms, at the top of that file.

### The live view and the capture

- The cameras that look at the world come in two sets. `Cameras/View` draws always, at 1080 × 720 (`ViewSize` in `Editor/VRCamSpec.cs`): the screen, the metering, the autofocus, the follow focus and the search of what moves read from it. `Cameras/S<n>/Shot`, one per sensor size, draws at that size and is off until a photo is taken. Each set has its own color, depth and defocus textures; `Cameras/S<n>/CAM-Raw`, which holds the developed photo for the screen and the app, stays on.
- The passes of the capture (`SHOT_TILE`, `SHOT_DOF`, `ACCUM_FIRST`, `ACCUM_ADD`, `DEVELOP`) are compiled with `VRCAM_SHOT`, which makes the common names (`_VRCamScene`, `_VRCamDepth`, `_VRCamDof`, `_VRCamBlurTile`, `_VRCamImage`) those of the capture (`Shaders/VRCamCommon.cginc`). The code the passes share is in `Shaders/VRCamPipeline.cginc`. Blur sizes are in pixels of the image at hand; `VRCAM_PIXEL` is how many pixels of the live view one pixel of the sensor is, so the live view shows the blur the photo will have.
- `VRCam Exposure` turns the `Shot` groups on in the frame of the full pull and keeps them on for as long as the exposure can last: in S and M, the time of the control and a margin (`Spec.Window`); in P and A, where only the shader knows the time, `Spec.WindowAuto`. It tells the shader with `_ShotOn`: the shutter opens only with it, and the development divides by the frames that were added (`ST_TURN.a`), so an exposure that outlasts the cameras is as bright.
- The scene of the live view has 2 samples and that of the capture 1 (`ViewSamples`, `ShotSamples`). The defocus blur of the capture is worked out at half its size and that of the live view at its whole size (`ShotBlurDivide`, `ViewBlurDivide`).
- The sounds share one audio source, `Rig/Sound`. `VRCam Sound` has one state per sound, each with an Animator Play Audio behaviour ([state behaviors](https://creators.vrchat.com/avatars/state-behaviors/)), and the other layers ask for a sound through `SndShutter`, `SndTick` and `SndBeep`, parameters that only the animator writes. A sound cuts the one before, and the silent mode stops the one that is sounding.
- The pen is one object, `Stylus-L/Pen`, with a constraint whose source is `Stylus-R`: the stylus layer sets its weight to 1 in left-handed mode. The phone is one mesh with two materials, the body and, in slot 1, the screen.

### Holding and the self-timer

- The phone (`Rig`) hangs from `Anchor-R/Mount`. `Mount` carries the constraint that takes it to the left hand in left-handed mode; `Rig` carries another one whose only source is `Mount`. With weight 0 the phone sits on its mount, at the standard grip. The animator (`VRCam Inputs`) turns *Freeze To World* on while `VRCam/Loose` is set, which leaves the phone fixed in the world, and sets the weight to 1 while `VRCam/Taken` is set. *Rebake Offsets When Unfrozen* is always on in the prefab: when a loose phone is taken with the free grip, `VRCam Grab` first sets `Taken` while the phone is still frozen (`Taking it as it is`) and only then clears `Loose`, so the offset is taken with the weight already at 1 and the phone stays as it was ([constraints](https://creators.vrchat.com/common-components/constraints/)). Going back to the standard grip clears `Taken`. No clip animates an offset: every state has Write Defaults on, and an animated offset would be reset.
- `VRCam Grab` decides, on the client of the wearer only, from the gesture of the hand of the camera and from a local contact (`Mount/Hand`, a sender at the hand; `Local/Grab`, a receiver on the phone, with a tag of their own). `Loose` and `Taken` are the values of it that are synced.
- `VRCam Grip` decides when the gesture weight of the hand of the camera is read as its trigger (`VRCam/Grip`). In *Fist* it always is. In *Rock N Roll* and *Thumbs Up* the weight may follow the trigger or stay at 1, which the documentation does not settle: coming from a gesture with the index off the trigger, the gesture itself is read as a pull; coming from *Fist*, the layer waits (`Gesture changed`, `Waiting for the trigger`) until the weight has been low once. A full pull that is let go before the focus is there is kept (`Half (focusing, shot asked)` in `VRCam Trigger`). The thresholds are in `Editor/VRCamSpec.cs` (`TrigFull`, `TrigFullRelease`, `TrigDwell`, `TriggerOffGestures`); `TRIG_FULL` in `Shaders/VRCamLCD.shader` has to match, and the development test checks it.
- The self-timer lives in `VRCam Trigger`: one state per second, with a driver that takes one from `TimerLeft` on entering. `TimerOn` and `Count` are synced, so that the others do not hear the shutter when the photo is asked for, and see the lamp and hear the ticks while it counts; the shot itself reaches them as a pulse of `Shoot`.
- The times are in `Editor/VRCamSpec.cs` (`TimerSeconds`) and, for the text of the screen, in `Shaders/VRCamLCD.shader` (`TIMER_SECONDS`); the development test checks that they match.

### Phone mode

A real phone takes the place of the prop. How the phone, the companion app and the prop work together is in [`phone-link.md`](phone-link.md); this is what the prop does.

- `VRCam Phone` is the layer that decides: only for the wearer, with the camera on, `VRCam/Phone` set and the companion app there (`VRCam/Link`). It freezes `Stage`, tells the pipeline (`_Phone`) and the other layers (`VRCam/PhoneOn`, a parameter that only the animator writes), which let go of whatever they were doing with the hand: the grip, the trigger, the phone left in the air.
- `Stage` is a child of the prop with one object for each of the six parameters, one inside the other: `X`, `Y`, `Z`, `Yaw`, `Pitch`, `Roll`. `Roll` is the second source of the constraint of `Mount`, so all the rest of the prop, body and screen included, goes where it is.
- The places are blend trees between the two ends of their reach (`PhoneRange`). The turns are layers of their own, each with one clip from −180° to 180° whose moment is the parameter: halfway between two rotations of a blend is not halfway for the parameter.
- The same clips write the parameters into the pipeline (`_PhX`…), which puts them in the strip of data (`Shaders/VRCamPhone.cginc`). That way every frame says with which of them it was drawn.
- None of the parameters is synced nor saved. For the others the camera stays in the hand.

### Orientation

- The `State` pass of `Shaders/VRCamPipeline.shader` reads which way is up from `unity_CameraToWorld` of its own camera and keeps, in the slot `ST_TURN` of the state texture, the quarter turns, clockwise, that leave the image upright: `r` those of now and `g` those of the shot, fixed when the shutter opens. The thresholds (`VRCAM_TURN_ANGLE`, `VRCAM_TURN_FLAT`) are in `Shaders/VRCamCommon.cginc`.
- Nothing of it reaches the animator, which cannot read a texture. The screen, whose dials and settings answer where they are drawn, does need the side that is up inside the animator: it gets it from contacts instead (`Local/Touch/Level`, above), for the drawing and for the touches. The two readings use the same angles but are separate: around a threshold the image and the screen may disagree for a moment.
- `VRCamFitUV`, in `Shaders/VRCamCommon.cginc`, fits an image of one shape, upright and whole, into a view of another, leaving bands. `FitView` uses it for the desktop window and the VRChat camera, and the screen uses it for the photo in review, with the turn of the shot.
- *Lock orientation* is `VRCam/TurnLock`, saved and not synced. It reaches the pipeline as `_TurnLock`, which stops the `State` pass from changing the turn, and it gates the transitions of `VRCam Level`, so the screen and the photo keep what they had. Changing hands while it is on keeps the side that was read for the screen; turning the lock off and on again reads it anew.
- The header of the pages carries the turn of the shot in float 27. The protocol version stays at 1: the field is new, zero means "as it is", an earlier app ignores it and an earlier prop sends zero.
- The app turns the pixels (`RawImage::turned` in `companion/src/protocol.rs`), color and depth alike, as soon as the photo is assembled, so every file comes out upright and with the same size. The DNG keeps its `Orientation` at 1, and its XMP says in `vrcam:Turn` how many quarter turns were applied; `vrcam:Forward` and `vrcam:Up` stay those of the sensor.

## Structure

| Folder | Content |
| --- | --- |
| `Shaders/` | The camera itself: exposure, metering, autofocus, depth of field, noise, screen and readout pages |
| `Editor/` | Generator of the prefab and of everything in `Generated/` |
| `Editor/Installer/` | The `Tools → Nitro Cam → Install…` window and the menu languages |
| `Models/` | The phone and its textures |
| `Generated/` | Animator, menus and parameters, materials, meshes, processing textures and sounds |
| `Prefabs/` | `VRCam.prefab` |

`Shaders/VRCamProtocol.cginc` and `companion/src/protocol.rs` describe the same format: a change in one requires the same change in the other.

## Unverified in VRChat

> This list was written before the camera was used inside VRChat. It has been used there since, but the list has not been gone through entry by entry: an entry may already be settled.

- Letting the phone go. The animator freezes the constraint of the phone and, with the free grip, has its offset taken again on unfreezing ([constraints](https://creators.vrchat.com/common-components/constraints/)). It was checked with the solver of the SDK in the editor, not inside the game. That page does not say how a frozen constraint looks to the other players, or to someone who joins while it is frozen: they may see the phone somewhere else until it is taken again. The same goes for a phone taken as it was: each client takes the offset with what it sees when `Loose` clears, and if `Taken` and `Loose` arrive there in another order, that player may see the phone at the standard grip or with another offset.
- The grip, read from the gestures: which gesture each controller model gives with only the grip held, and whether resting the hand on the controller counts as holding ([Touch](https://docs.vrchat.com/docs/touch), [Valve Index](https://docs.vrchat.com/docs/valve-index)).
- The contact that says the hand is on the phone, between two contacts of the same avatar ([contacts](https://creators.vrchat.com/avatars/avatar-dynamics/contacts/)). It answers in play mode in the editor (see the end of this list).
- The level of the controls (`Local/Touch/Level`). The constraints ask for the up of the scene ([constraints](https://creators.vrchat.com/common-components/constraints/)); inside the game it was not seen in a seat that leans. *Lock orientation* is the way out.
- The self-timer between players: for the others the shot starts when `Count` and `Shoot` arrive, which may be a moment apart.
- That the wearer appears whole, head included, in a photo taken with the phone let go ([VRChat layers](https://creators.vrchat.com/worlds/layers/)).
- The orientation of the phone. In the editor the test turns the prop around its lens and reads the state; inside the game it was not seen whether `unity_CameraToWorld` of the cameras of the prop gives the same, in particular with the phone let go, when a frozen constraint holds it.
- How the screen reads with the phone standing up inside the headset, and whether 55° is a comfortable angle for the change.
- The touch screen as a whole. In the development test the contacts are set by hand and the parameter drivers are emulated; in play mode in the editor it was tried with the contacts of the SDK (see the end of this list). Inside the game nothing of it has run yet: that the tip of the pen reaches the controls comfortably, that a press lasts long enough, and that nothing answers twice.
- The dials and the list of the settings. They are dragged with parameter drivers that add to a parameter, several states a second ([state behaviors](https://creators.vrchat.com/avatars/state-behaviors/), [contacts](https://creators.vrchat.com/avatars/avatar-dynamics/contacts/)). It was not tried inside the game whether they keep up with a fast hand.
- The length of the capsules of the touches and of the level: their `height` was taken as the whole length, ends included. That is how the SDK measures it in play mode in the editor; inside the game it was not seen.
- The left-handed mode with the phone: the animator turns the cameras half a turn inside the prop.
- Phone mode, whole. *Settled on 2026-12-29 with a virtual headset, on an avatar processed by VRCFury: all of what follows works; the figures are in [`phone-link.md`](phone-link.md#inside-vrchat). Not seen: what happens beyond 80 m, where the stage is frozen again, and what the other players see.* That a parent constraint frozen in the world stays where the avatar was, and that it takes the new place each time; there are reports of the opposite in some cases ([1](https://feedback.vrchat.com/bug-reports/p/bug-vrc-constraint-freeze-to-world-teleports-the-item-to-the-first-frozen-positi), [2](https://feedback.vrchat.com/open-beta/p/1471-freeze-to-world-doesnt-work-if-parent-constraint-has-0-sources)). The companion app does not depend on where the stage is, only on that it does not move. That the six parameters of one bundle of OSC reach the same frame: the strip says which ones each frame used, so if they did not, the app would see it. And that `_VRChatScreenCameraPos` and `_VRChatScreenCameraRot` ([shader globals](https://creators.vrchat.com/worlds/udon/vrc-graphics/vrchat-shader-globals)) are the ones of the headset also for the camera that draws the strip.
- Where the installer puts the phone and the pen on avatars other than the ones it was tried on (two test skeletons and one avatar with claws).
- That the output camera of the prop draws on the desktop window when playing in VR. *Settled on 2026-12-29: with the game running in VR on a virtual headset, the companion app read two photos of 3240 × 2160 from the window.*
- The behavior of the layers with the objects of the local avatar ([VRChat layers](https://creators.vrchat.com/worlds/layers/)).
- The depth camera in real worlds. There are [reports about depth in avatar cameras](https://feedback.vrchat.com/feature-requests/p/vrccamerasettings-depthtexturemode-doesnt-affect-avatar-cameras).
- The value of `_VRChatCameraMode` inside an avatar shader ([shader globals](https://creators.vrchat.com/worlds/udon/vrc-graphics/vrchat-shader-globals/)).
- The gesture weight depending on the controller model.
- The trigger outside *Fist*: which gesture each controller gives with the trigger alone or with the thumb up, and whether the gesture weight follows the trigger there ([Touch](https://docs.vrchat.com/docs/touch), [animator parameters](https://creators.vrchat.com/avatars/animator-parameters/)). In the editor, Gesture Manager gives a weight of 1 to every gesture other than the neutral one.
- Touching the image to focus: that the two capsules read the place of the pen as the development test computes it, and that the frame ends up under the tip.
- The redesigned screen inside the headset: the size and sharpness of its texts, and the Spanish ones.
- The change of sensor size inside the game: that the animator turns on the right set of cameras, how long the first frame takes after the change and how much video memory each size uses.
- The cameras of the capture inside the game: that they draw in the same frame the animator turns them on, so that no exposure loses its first frame, and whether making their textures with the first photo is felt as a pause.
- The sounds on one audio source: that the others hear the shutter and the tick, which the documentation of Animator Play Audio ([state behaviors](https://creators.vrchat.com/avatars/state-behaviors/)) does not say, and how the beep sounds when the shutter cuts it.
- The pen on the right index in left-handed mode, where its constraint now takes it.
- **How VRChat shows the menu in Japanese and in Spanish.** In Unity the three menus reach the avatar with the right texts; no official documentation was found about which characters the expression menu of the game can draw, or how much text fits in an entry.
- The installation window itself: its logic is covered by the development test, but the window was not opened in that test, and it has not been seen in Japanese.

What play mode in the editor did show, with a test skeleton processed by VRCFury and driven with [Gesture Manager](https://github.com/BlackStartx/VRC-Gesture-Manager), where the contacts and the constraints are the ones of the SDK and not a model of our own: the level reads the four sides of the phone, in either hand, and leaves the lock alone; the tip of the pen presses a control up to about 7 mm from its centre and not from 3 mm above the glass; closing the hand on the phone takes it and opening it leaves it fixed in the world, as the tripod does, and the screen shutter still answers there. It is the editor, not the game: none of the entries above is closed by it.
