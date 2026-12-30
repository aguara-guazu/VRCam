# VRCam · camera prop for VRChat avatars

**English** · [Español](README.es.md) · [日本語](README.ja.md)

A working photo camera, shaped like a large phone, to carry in the hand: shutter speed, aperture, ISO, 16 to 200 mm zoom, autofocus with a half press of the trigger or a touch on the image, depth of field, and a touch screen with live view, exposure data and photo review, used with a pen on the index finger of the other hand. It can be let go, to stay in the air like a camera on a tripod, and it has a self-timer. PC only.

VRCam has two parts, and a third one for whoever wants it:

- **The camera**, which goes on the avatar. It is this Unity package.
- **VRCam Companion**, a Windows app that saves the photos as RAW files, makes the controller vibrate and chooses the sensor size from the headset. It has its own installer. The camera also works without it, with fewer features (see "Saving the photos").
- **VRCam for Android**, an app that turns a real phone into the camera (see "Using a real phone as the camera").

All of them are in English, Spanish and Japanese.

## Requirements

Versions it was verified with; others may work, but were not tested:

- Unity 2022.3.22f1 ([current version for VRChat](https://creators.vrchat.com/sdk/current-unity-version)).
- VRChat SDK – Avatars 3.10.6.
- VRCFury 1.1533.0. It is required: it adds the animator, the menu and the parameters to the avatar without touching its files. It is added to the project with the VRChat Creator Companion ([instructions on vrcfury.com](https://vrcfury.com/download)).
- For the app: Windows 10 or 11, and VRChat with OSC enabled (action menu → Options → OSC → Enabled, [OSC Overview](https://docs.vrchat.com/docs/osc-overview)). SteamVR is needed only for the vibration, the tab in the dashboard and the automatic sensor size.

## 1. Install the app

Run `VRCamCompanion-Setup-<version>.exe`.

1. **Choose the language**: English, Español or 日本語. The installer continues in that language and the app opens in it.
2. Accept the request for administrator rights and follow the steps.

The installer copies the app to `C:\Program Files\VRCam Companion`, creates its shortcut in the Start menu and adds two Windows firewall rules, to the app only and from the local network only: `VRCam Companion (mDNS)`, inbound UDP traffic to port 5353, so that VRChat can find the app on this computer; and `VRCam Companion (phone)`, inbound traffic to port 29570, for a phone. That port stays closed until you connect one.

The installer is not signed, so Windows shows the request for administrator rights with a yellow background and may show a SmartScreen warning. That is expected for now.

To change the language of the app later: right click on its icon in the system tray → **Language**. The change applies at once.

## 2. Put the camera on your avatar

1. Open the scene of your avatar in Unity.
2. Open **Tools → VRCam → Install…**
3. Choose the **Menu language** (English, Español or 日本語) and the **Avatar**. The window lists the avatars of the open scenes.
4. Press **Install**. The camera is added to the avatar: the phone in each hand (`Anchor-R` and `Anchor-L`) and a pen at the tip of each index finger (`Stylus-L` and `Stylus-R`). They are placed from the bones of the avatar, as a starting point.
5. Adjust the grip: select `Anchor-R` and move or rotate it until the sample phone (`Preview`) sits well in the right hand. Repeat with `Anchor-L` for the left-handed mode, and with `Stylus-L` and `Stylus-R` if a pen does not start at the tip of its finger. The samples exist only in the editor; they are not uploaded. **Place it in the hands again**, in the window, puts the four parts back where the installer would.
6. Upload the avatar as usual.

Nothing has to be moved to the bones: when the avatar is uploaded, `Anchor-R` and `Anchor-L` link themselves to the hands, and each pen to the last bone of its index finger (to the hand, on an avatar without finger bones).

The window shows a message if something is missing: the VRChat SDK, VRCFury, or an avatar in the open scenes.

**To change the language of the menu later**, open the window again, choose another language and press **Change the menu language**. VRChat keeps the text of the menu when the avatar is uploaded, so upload the avatar again to see the change.

The camera carries its menu in the three languages, in the `Menu-EN`, `Menu-ES` and `Menu-JA` objects. Only the chosen one reaches the uploaded avatar; leave them as the window sets them.

It can also be installed by hand, dragging `Prefabs/VRCam.prefab` onto the root of the avatar. The menu is then in English, and the anchors and the two places of the pen start at the feet of the avatar.

The prop adds 9 bits of synced parameters. Its parameters start with `VRCam/` and its menu sits in a "VRCam" entry of the expression menu. Every entry has its icon: white for what is a thing and amber for camera notation (P, ISO, AF-S, the seconds of the self-timer, the megapixels).

## 3. Use it in VRChat

Open **VRCam Companion** from the Start menu (before or after VRChat, it does not matter), turn the camera on from the expression menu and shoot. The photos appear in `Pictures\VRCam`.

### Expression menu

| Entry | Content |
| --- | --- |
| Power | Shows the camera and starts it |
| Shoot | Takes a photo from the menu, focusing first |
| Zoom | 16 to 200 mm |
| Mode | P, A, S or M |
| Exposure | Shutter speed, aperture, ISO, auto ISO, exposure compensation and scene light |
| Focus | AF-S, AF-C, MF, manual focus, center spot and focus peaking |
| Tripod | Leave it here, selfie, self-timer (off, 3, 5, 10, 20 or 30 s), grip to hold, free grip and real phone (on while a real phone is the camera; turning it off takes the camera back to the hand) |
| Settings | Left-handed, silent, lock rotation, desktop view, VRChat camera, Spanish screen, sensor size and interface (what the screen shows) |

### Trigger

The trigger that shoots is the one of the hand that holds the camera. An avatar does not receive the buttons of the controller: it receives the gesture VRChat makes out of each hand, and a number, the gesture "weight", that goes with the trigger ([animator parameters](https://creators.vrchat.com/avatars/animator-parameters/)). So what counts is how the hand is when the trigger is pulled ([hand pose chart of the Touch controllers](https://docs.vrchat.com/docs/touch)):

| Hand of the camera | Gesture the avatar sees | What the trigger does |
| --- | --- | --- |
| Grip closed, thumb resting on the controller | *Fist* | Like the button of a real camera: halfway it focuses and, all the way, it shoots. A quick pull all the way shoots too, as soon as it has focused |
| The trigger alone: grip open, thumb resting | *Rock N Roll* | Focuses and shoots. It works while the phone is attached to the hand (see "Holding it and letting it go") |
| Grip closed, thumb up | *Hand Gun* with the index off the trigger, *Thumbs Up* with the index on it | Putting the index on the trigger focuses and shoots |
| The trigger alone, thumb up | None in that chart | It cannot be detected. Rest the thumb, close the grip, or use the round button of the screen |

Around the round button of the screen an arc appears while the camera reads the trigger of that hand: it fills as the trigger is pulled and turns green from the point where it shoots.

Outside *Fist*, the documentation does not say whether the weight follows the travel of the trigger or stays fixed (the weights "go from 0.0 to 1.0 in various gestures depending on the trigger pull"), so the camera accepts both: if the weight follows the trigger, halfway focuses and all the way shoots; if it stays fixed, the gesture itself counts as a full pull. This was checked in the Unity editor, not inside VRChat.

### Holding it and letting it go

When the camera is turned on, the phone is in the hand. From there it works like an object that is picked up with the **grip of the controller**: while the grip is held the phone follows the hand, and when the grip is released the phone stays where it is, floating, like a camera on a tripod. To take it again, put the hand on the phone and close the grip.

- An avatar does not receive the buttons of the controller, only the gesture of each hand ([animator parameters](https://creators.vrchat.com/avatars/animator-parameters/)). The grip counts as held in the gestures that close the lower fingers: *Fist*, *FingerPoint*, *HandGun* and *ThumbsUp* ([Touch controls](https://docs.vrchat.com/docs/touch), [Valve Index controls](https://docs.vrchat.com/docs/valve-index)).
- Until the grip is closed for the first time, the phone stays attached to the hand: in desktop mode, or before the grip is touched, it is not left behind.
- The grip has to stay open for a fifth of a second before the phone is let go, so a gesture that changes for an instant does not drop it.
- A phone that was let go does not answer to the trigger. It is shot with the round button of its screen, with *Shoot* in the menu, or with the self-timer.
- *Tripod → Leave it here* (or the "Tripod" tile of the quick menu) leaves the phone fixed in the air whatever the grip does. Turning it off brings the phone back to the hand, from any distance, at the standard grip.
- *Tripod → Grip to hold*, turned off, leaves the phone always attached to the hand.
- *Tripod → Free grip* (or the "Free grip" tile), on by default: a phone that was let go and is taken again stays in the hand as it was, at the place and angle it had, even crooked. It goes back to the standard grip when the tripod is turned off, when this option is turned off, or when the camera is turned off and on. With the option off, the phone jumps to the standard grip every time it is taken.

### Self-timer

*Tripod → Self-timer* makes the camera wait 3, 5, 10, 20 or 30 seconds before the shot; the "Self-timer" tile of the quick menu does the same, going to the next time on each press. While it is on, the top bar of the screen shows a clock and the seconds.

Ask for the photo as usual, with the trigger, the round button of the screen or *Shoot* in the menu, and the camera counts: the screen shows the seconds that are left, a lamp on the back of the phone blinks and a tick sounds, once a second and three times a second during the last three seconds. Then it focuses and shoots.

To stop the count, touch the round button of the screen again, or turn the self-timer off. The chosen time is kept between sessions.

### Portrait photos

The camera notices how the phone is held. Stand it up, to either side, and the photo is saved standing up: 1440 × 2160 instead of 2160 × 1440, for example. Held upside down, the photo still comes out the right way up. What counts is how the phone is at the moment the shutter opens.

- The screen follows the phone: every text turns so that it reads upright, the exposure data go to the top and to the bottom of the image as it is seen, and the name and the value of the slider go to its sides. The controls themselves do not move: they stay at the free end of the phone, so with the phone standing up they are above or below the image.
- The orientation changes when the phone is turned more than 55° away from the one it had, so a small tilt changes nothing. With the lens pointing at the floor or at the sky (less than 25° from the vertical) the last orientation stays.
- The slider follows the phone too: it always grows upwards, or to the right when it lies across, whichever hand holds the phone and whichever way it is turned. Like the screen, it keeps the last side it read while the phone is between two sides or the lens points at the floor or at the sky.
- A photo being reviewed turns with the phone as well: it is shown whole and upright, with a band at each side when its shape is not the one of the view.
- The image in the desktop window and the one in the VRChat camera are shown upright too, with a band at each side.
- The orientation is measured against the world, not against the avatar: what counts is where the "up" of the scene is for the phone itself. On a seat that leans, lying down, or with the phone left in the air, the photo, the screen and the slider follow the phone and not the body.
- The **Lock rotation** tile of the second page of the quick menu (or *Settings → Lock rotation*) keeps the orientation as it is: the photo, the screen and the slider stop following the phone until it is turned off, and a padlock in the top bar says so. It is useful for a shot that is tilted on purpose. It is kept between sessions.
- The photo is turned by VRCam Companion **0.2.0 or later**. An earlier version of the app saves it lying down, as before.

### Screen

The whole front of the phone is the screen. It is used with the pen: a short stylus on the index finger of the hand that does not hold the camera (the left one or, in left-handed mode, the right one). Only the tip of the pen presses the controls, so the fingers that hold the phone, or the trigger, do not change anything.

The controls are at the free end of the phone, away from the hand:

| Control | What it does |
| --- | --- |
| VIEW | Goes to the next view: detailed (the one the camera starts with), clean image, nothing and standard (see "What the screen shows"). The mark of the button says how much is shown. With nothing shown, a faint ring marks where to touch to come back |
| MENU | Opens and closes the quick menu: three pages of fifteen tiles over the image |
| MODE | Shows the letter of the exposure mode and goes to the next one: P, A, S, M |
| SELFIE | Turns the camera round, to look out of the screen at whoever holds the phone, and back (see "Selfie") |
| Round button | Takes a photo, focusing first |
| Slider | Moves one value while the pen is on it: the zoom, until another one is chosen. Above it is what it moves and below it, the value. Its knob lights up while it is touched |
| The image | Touching it makes the camera follow what is there; touching it again ends that (see "Focus") |

#### What the screen shows

- **Standard view:** in the top bar, the exposure mode, the focus mode (with a green dot once focus is locked), `FOLLOW` while the camera follows something, the self-timer if it is on, `RAW` while the companion app is connected, a padlock with the rotation locked, a bust in selfie mode, the focus distance and the focal length. In the bottom bar, the shutter speed, the aperture, the ISO and the exposure scale with the compensation. Over the image, the focus frame.
- **Detailed view,** the one the camera starts with: also the megapixels of the sensor, the scene light in EV, the grid of thirds, a level line that turns green when the phone is straight, and the histogram.
- **Clean image:** the image without data. The controls stay, and the focus frame shows only while it focuses or follows something.
- **Nothing:** the image alone. The controls do not answer until the ring brings them back.

During a long exposure the screen says "Exposing" and shows a bar with the progress. The view that was chosen is kept between sessions.

#### Focus

By default the camera focuses by itself, all the time, on what takes up **the middle of the image**: of the distances it reads over the middle, it takes the one most of that area agrees on, and the nearer to the centre a reading is, the more it counts. A subject in the middle wins over the background around it and over something small that crosses in front. The large frame over the image shows that area: white at rest, amber while it focuses and green once focus is locked.

- **AF-S** (default): at rest the camera keeps focusing; half a pull of the trigger focuses once and holds that focus until the trigger is released. **AF-C:** it keeps following with the trigger half pulled as well. **MF:** the focus is set by hand, with the slider or the menu.
- *Focus → Center spot* (or the "Focus area" tile of the quick menu, which then says *Point*) measures only at the very centre of the image, for a small subject among others. It is kept between sessions.
- **Follow focus: touch the image** with the pen on a person or a thing and the camera follows it. A small green frame with a dot stays on it while it moves and while the camera moves, the focus goes with it, and `FOLLOW` shows in the top bar. The frame turns amber if the camera loses sight of it.
- **Touching the image again,** anywhere, ends the follow focus: the camera goes back to focusing on the middle of the image. Changing the focus mode or the focus area, turning the camera round for a selfie and turning the camera off end it too.
- Each touch focuses at once, and the beep sounds when the focus is there.
- Between one touch and the next the tip has to be lifted off the glass. A touch does not answer with the quick menu open, in manual focus (MF), or with nothing shown.
- The camera tells what it follows from its surroundings by its distance, so it works best on something that stands apart from what is behind it. Something that crosses the image very fast, or that passes behind something else, can be lost: touch the image twice to choose it again.

#### Quick menu

The quick menu has three pages on the same tiles. The last tile of each goes to the next one ("More ›") or back to the first ("‹ Back"), with three dots that say which page it is, and MENU closes it from any of them. The tiles that are on show in amber. Each tile has its icon and, under it, its name; the ones that hold a value show it between the two.

- **Camera page:** focus mode (AF-S, AF-C, MF), focus area (center or point), peaking, auto ISO, self-timer, selfie, grid, and seven tiles that show a value and choose what the slider moves: zoom, shutter, aperture, ISO, exposure (the compensation), focus (manual focus) and scene light.
- **Phone page:** tripod, grip to hold, free grip, lock rotation, left hand, silent, sensor size (each touch goes to the next one; "Auto" means it is automatic), exposure mode (each touch goes to the next one: P, A, S, M), desktop view and VRChat camera.
- **Screen page:** exposure data, focus frame, slider, shutter button, mode button, quick menu, touch panel, language and "Turn off", which turns the camera off.

**Language of the screen.** The "Language" tile (or *Settings → Spanish screen*) changes the texts of the screen between English and Spanish. It starts in the language of the menu chosen at installation; with the menu in Japanese the screen stays in English, because it has no Japanese texts. It is kept between sessions.

What is chosen is kept between sessions. Two tiles of the third page, "Quick menu" and "Touch panel", turn off the very thing they are part of: after that, only the expression menu (*Settings → Interface*) turns them back on. The same goes for "Turn off": the camera is turned on again with *Power*.

#### Fingers go through the phone

Nothing stops a hand in VRChat, so the screen does not wait for a touch "on the glass":

- A touch counts only if the tip of the pen **comes from the front** of the glass. A finger that enters from behind the phone, from a side or from inside it presses nothing; neither does the index finger of the other hand if it holds the phone from behind, even if it comes a little through the glass.
- Each button and tile answers from 2 mm before the glass to 6 cm behind it, so a quick or deep touch counts too, and it counts **once**.
- Between one touch and the next it is enough to take the tip out of the glass by its front, so several quick touches all count.
- If the pen goes through the phone and out of its back, or leaves a control sideways inside the phone, it does not press again until the tip is at least 1 cm in front of the glass once more.
- With the tip resting on the glass it can be slid onto a control, as on a phone.
- On the slider, the value hardly changes with the depth of the tip (less than 0.5 mm of travel over the first 15 mm).

Known limit: a finger that goes through the phone from behind and comes out more than 1 cm at the front counts, on its way back, as a touch from the front.

*Settings → Interface* turns each part on or off: the touch panel with its pen, the slider, the shutter button, the mode button, the quick menu, the exposure data, the focus frame and the grid.

In left-handed mode the phone is held turned half a turn and the screen turns with it, so the controls stay at the free end.

Everything the expression menu changes can be changed from the screen too, and the other way round; the only thing the screen cannot do is turn the camera on.

### "Scene light"

VRChat worlds have no physical luminance: a pixel value does not say how many lux there are. This control tells the camera which real exposure the world is equivalent to (from a sunny day to an interior at night), so that shutter speed, aperture and ISO give believable values.

### Selfie

The **SELFIE** button of the screen (or the "Selfie" tile of the quick menu, or *Tripod → Selfie* in the expression menu) turns the camera round: it looks out of the screen, at whoever holds the phone, like the front camera of a phone.

- The screen shows the image as a mirror would, so moving to one side is moving to that side of the screen. The photo is saved as the camera sees it, not mirrored.
- Everything else works the same: zoom, exposure, focus, follow focus, portrait photos and long exposures.
- It is not kept between sessions: the camera always starts looking out of the lens.

### What is kept between sessions

VRChat keeps the parameters of an avatar that are marked as saved ([Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)), and the camera marks everything that is set: zoom, exposure mode and values, focus mode and area, self-timer, sensor size, the view of the screen and every option of the screen, of the phone and of the menu. What belongs to the moment is not kept: whether the camera is on, the phone left in the air, the selfie, the follow focus and the quick menu left open.

### Long exposures

With the shutter open for longer than one frame of the game, the camera adds up the frames the game draws in the meantime. The game does not draw what happens between one frame and the next, so added as they are, what moves would show as one sharp copy per frame. The camera spreads each frame along the way everything came since the frame before, so that the frames follow one another and what moves leaves one continuous trail, as with a real shutter:

- **The camera moves.** The camera knows where it was in the frame before and how far away each point of the image is, so the trail of everything that stays still in the world is exact.
- **Something moves by itself** (an avatar, a vehicle). The camera looks for it in the frame before, on a small copy of the image with its depth, and spreads it along the way it came. What is in front of it stays in front.

Limits:

- The way between two frames is taken as a straight line.
- What moves more than an eighth of the width of the image in one frame, or changes its look a lot from one frame to the next (something that spins, a light that flickers), is not found and is added as the game drew it. So is what moves less than about a three-hundredth of the width in one frame: its copies are then that close together.
- What a moving thing hid at the start of the frame, and the part of it that something in front hides, come from the small copy of the frame before, so they are less sharp.
- The camera knows a moving thing, and tells it from what is behind it, by the distance. What moves closer than about a tenth of that distance to a wall or to the floor is not followed, and where it is followed part of the wall or the floor can be dragged along with it. What changes without moving (a screen, a light that goes on or off) is not followed either.
- Where two things at different distances move over the same place, the nearer one leaves the trail.
- Transparent things, which have no depth, are not followed.
- In P and A the camera draws the scene at the size of the sensor for a little over a second from the shot. If it resolves a longer exposure, the photo is as bright, but what moves leaves only the trail of that first second. In S and M the whole time counts.

This was measured in the Unity editor, with a box that crosses the image and with a camera that turns; it has not been tried inside VRChat with avatars yet.

### Sensor size

*Settings → Sensor* chooses the resolution of the photos. Every size has a 3:2 ratio:

| Entry | Megapixels | Comment |
| --- | --- | --- |
| Auto | | Default. The size the companion app proposes from the headset applies; without the app, 1620 × 1080 |
| 1620 × 1080 | 1.7 | The lightest |
| 2160 × 1440 | 3.1 | |
| 2700 × 1800 | 4.9 | |
| 3240 × 2160 | 7.0 | |
| 3840 × 2560 | 9.8 | The heaviest |

On *Auto*, the companion app asks SteamVR how many pixels it renders each eye with and proposes the size with the closest number of pixels, so that the photo has the same level of detail as what is seen in the headset. In desktop mode, or without the app, it stays at 1620 × 1080.

The size is that of the photos. The screen, the desktop view and the VRChat camera show the live image at 1080 × 720 with every size; the camera draws the scene at the size of the sensor only while it takes a photo.

The choice is kept between sessions and is not synced: the other players do not see it.

Changing the size loses the photo the camera was holding: it is better to wait for the app to save it.

## Saving the photos

There are three levels:

1. **With VRCam Companion**: it saves each photo as a 16-bit DNG with depth and exposure data in `Pictures\VRCam\raws` (or in the folder chosen from the app) and the developed photo in `Pictures\VRCam\pictures`, adds the vibration of the controller and chooses the sensor size from the headset. It stays open in the Windows tray and is also seen as a tab in the SteamVR dashboard. It is the complete mode.
2. **Without the app**: turn on "Settings → VRChat camera". The VRChat camera shows the developed image of the prop and it is saved with its normal shutter, as an 8-bit PNG.
3. **Just looking**: the screen shows the last photo.

For levels 1 (photo route) and 2, the prop has to be less than about 60 cm from the frame of the VRChat camera; farther away, that camera stops drawing it.

### The app

- The window shows three indicators (VRChat, Camera, SteamVR), the last photo, and the buttons *Photo folder*, *Open last photo*, *Read held photo* and *Test haptics*.
- **RAW folder**: *Change…* moves the RAW files to another folder, for example on another disk. It applies from the next photo.
- Closing the window does not close the app: it stays in the system tray and keeps saving photos. *Quit* is in the menu of the tray icon.
- **Start with Windows**: checkbox in the window. It is off by default.
- **Phone as camera**: *Connect phone…* shows the code a phone reads to connect. *Forget* closes the way in for the phones that were connected.
- With SteamVR open, the same interface appears as a **VRCam** tab in the dashboard.

### If something does not work

The log, at the bottom of the window, says why. The most common cases:

| Symptom | What to try |
| --- | --- |
| *VRChat* says "no OSC messages yet" | OSC is disabled in VRChat, or no parameter has changed yet: turn the camera on from the menu |
| *VRChat* says "OSC port 9001 busy" | Another program uses that port and VRChat did not find the app. Check that the `VRCam Companion (mDNS)` rule exists in the Windows firewall, or close the other program. The app retries on its own |
| No vibration | *Test haptics* button, with SteamVR open |
| It does not save photos | *Read held photo* button after a shot. If it fails, the log says why |
| The sensor does not change with the headset | *Settings → Sensor* has to be on *Auto*, and SteamVR, open |
| I closed the window and the app is still open | That is intended: it stays in the tray. *Quit* is in the menu of the icon |
| The app is in another language | Right click on the tray icon → *Language* |
| The menu of the camera is in another language | Repeat step 2 with the language you want and upload the avatar again |

The configuration file of the app opens from the tray icon: right click → *Open configuration*. Every setting comes with a comment that explains it.

## Using a real phone as the camera

With the app VRCam for Android your phone takes the place of the camera: where the phone is in your room, the camera is in the world. Its screen shows what the camera sees, and from it you change the settings, focus by touching the image, and shoot.

It needs Android 10 or later, VRCam Companion on the computer, and the phone on the same network as the computer. The avatar has to be uploaded with this version of the camera or a later one.

1. **Connect it.** In VRCam Companion, press *Connect phone…* and read the code with the app. Only once.
2. **Let it learn the room.** Take a step to the side and turn all the way around, slowly, as if filming the room: some thirty seconds. If you cannot turn all the way, *Finish now* keeps what was seen, but the phone will know its place less well. What it already knows is covered by a net of triangles: point at what does not have it yet. Only the first time in each room. The images of its camera never leave the phone.
3. **Place it in the game.** Hold the phone and a controller firmly together and move them for five seconds, tilting and turning them, with the headset awake. The next day the phone recognizes the room and this step is not needed. If the camera is not where the phone is, for example after setting up the headset again, repeat it from the settings of the app.
4. Open VRChat with the avatar and turn the camera on, from the app or from the menu.

After placing it, the app offers to learn where the code of the monitor is. If you accept, when the phone has to learn the room again from the beginning, looking at that code from a few places is enough to place it, without a controller, as long as the monitor stays where it is. If what changed is the setup of the headset, it takes the controller.

Good to know:

- **Do not minimize the window of VRChat.** The image comes from there. It can be behind other windows. Meanwhile, that window shows what the camera sees; the headset shows the game as always.
- In the headset, the camera is where your phone is, so you can find it with your hand.
- Hold it upright or lying down, from reading the code on: everything follows how you hold it, even with the auto-rotate of Android turned off, and a photo taken upright is saved upright.
- **Without a headset**, or without placing it, the camera starts in front of the avatar and follows the movements of the phone from there. The stick on the screen takes it farther.
- The phone knows where it is by looking at the room. With little light, in front of a plain wall or with its camera covered it loses its place after two or three seconds, and finds it again as soon as it sees something it knows.
- *Tripod → Real phone*, in the menu, gives the camera back to your hand at any moment.
- The Wi-Fi decides how late the image arrives. The app shows the delay in its settings.

If the phone does not find the computer: both have to be on the same network, and that network has to let its devices talk to each other, which many guest networks do not. Check also that the rule `VRCam Companion (phone)` is in the Windows firewall.

## What the others see

The other players see the phone, its screen on standby and the pen, and hear the shutter (except in silent mode). When the phone is let go they see it stay in the air. When it is taken again as it was, each player's client works that grip out from what it sees at that moment, so it may not match exactly what the wearer sees (not checked inside VRChat). During the self-timer they see the lamp blink and hear the tick once a second. The cameras, the processing textures, the live screen and the touch controls exist only for whoever uses it. While a real phone is the camera, the others see it in your hand and not where the phone is.

## Impact on performance

Measured with the calculator of SDK 3.10.6 on a test avatar; these are the values the prop adds to those of the avatar:

| Category | Adds | "Excellent" limit on PC |
| --- | --- | --- |
| Polygons | 1,059 | 32,000 |
| Meshes | 3 | 4 |
| Material slots | 4 | 4 |
| Audio sources | 1 | 1 |
| Constraints | 6 | 100 |
| Contacts | 0: the 34 of the touch screen, of the grip and of the level are local only, and the calculator does not count them ([contacts](https://creators.vrchat.com/avatars/avatar-dynamics/contacts/)) | 8 |
| Texture memory | 4.8 MB (the processing textures are not counted) | 40 MB |

Each value is within the "Excellent" limit, but the rank is that of the avatar with the prop: the four material slots alone leave it, at best, at "Good" (limit 8), and for the meshes and the audio sources to stay at "Excellent" the avatar can have one mesh and no audio source of its own. The limits of each rank are in the [official table](https://creators.vrchat.com/avatars/avatar-performance-ranking-system/). The count of textures is that of the editor's calculator; the game might count them differently.

The real cost for whoever uses it is GPU. With the camera on, the scene is drawn two more times (color and depth) at 1080 × 720, for the screen, whatever the sensor size. At the size of the sensor it is drawn only while a photo is taken: from the full pull of the trigger until the exposure can have ended, which is a quarter of a second at least in S and M and a little over a second in P and A. The sensor size decides how heavy each shot is, the video memory and how many pages the app reads:

| Sensor | Video memory before the first photo | From the first photo on | Pages per photo with the app (1920 × 1080 window) |
| --- | --- | --- | --- |
| 1620 × 1080 | about 57 MB | about 132 MB | 6 |
| 2160 × 1440 | about 67 MB | about 200 MB | 12 |
| 2700 × 1800 | about 81 MB | about 288 MB | not measured |
| 3240 × 2160 | about 97 MB | about 395 MB | 18 |
| 3840 × 2560 | about 119 MB | about 537 MB | not measured |

The memory is what the Unity editor accounts for the processing textures of the active size (Direct3D 11); it was not measured in the game. The textures of the capture are made with the first photo and stay from then on, and how much stays in use after changing size during the session was not measured. The pages are the ones the Unity test of the prop counted. Whoever has a graphics card with little memory can fix a smaller size in the menu, or limit what the app chooses with `[sensor] max` in its configuration.

The texts of the screen are drawn with the Aileron typeface, published under CC0 1.0 ([dotcolon.net/font/aileron](https://dotcolon.net/font/aileron)). The package carries only the finished texture, not the font file.

The icons of the screen and of the expression menu are one family. Most of them come from [Lucide](https://lucide.dev) (ISC license; some of its icons derive from Feather, MIT license). The tripod, the rotation lock, the exposure compensation and the views of the screen are drawn in the same style, and the camera notation is set in Aileron. The license of Lucide is in `Icons/LUCIDE-LICENSE.txt`.
