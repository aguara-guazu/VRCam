# Nitro Cam · camera prop for VRChat avatars

**English** · [Español](README.es.md) · [日本語](README.ja.md)

A working photo camera, shaped like a large phone, to carry in the hand: shutter speed, aperture, ISO, 16 to 200 mm zoom, autofocus with a half press of the trigger or a touch on the image, depth of field, and a touch screen with live view, exposure data and photo review, used with a pen on the index finger of the other hand. It can be let go, to stay in the air like a camera on a tripod, and it has a self-timer. PC only.

Nitro Cam has two parts, and a third one for whoever wants it:

- **The camera**, which goes on the avatar. It is this Unity package.
- **Nitro Cam Companion**, a Windows app that saves the photos as RAW files, makes the controller vibrate and chooses the sensor size from the headset. It has its own installer. The camera also works without it, with fewer features (see "Saving the photos").
- **Nitro Cam for Android**, an app that turns a real phone into the camera (see "Using a real phone as the camera").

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

The installer copies the app to `C:\Program Files\Nitro Cam Companion`, creates its shortcut in the Start menu and adds two Windows firewall rules, to the app only and from the local network only: `Nitro Cam Companion (mDNS)`, inbound UDP traffic to port 5353, so that VRChat can find the app on this computer; and `Nitro Cam Companion (phone)`, inbound traffic to port 29570, for a phone. That port stays closed until you connect one. It also adds the virtual camera "Nitro Cam" to the computer, for OBS and other programs, which shows nothing until you turn it on.

The installer is not signed, so Windows shows the request for administrator rights with a yellow background and may show a SmartScreen warning. That is expected for now.

To change the language of the app later: right click on its icon in the system tray → **Language**. The change applies at once.

## 2. Put the camera on your avatar

1. Open the scene of your avatar in Unity.
2. Open **Tools → Nitro Cam → Install…**
3. Choose the **Menu language** (English, Español or 日本語) and the **Avatar**. The window lists the avatars of the open scenes.
4. Press **Install**. The camera is added to the avatar: the phone in each hand (`Anchor-R` and `Anchor-L`) and a pen at the tip of each index finger (`Stylus-L` and `Stylus-R`). They are placed from the bones of the avatar, as a starting point.
5. Adjust the grip: select `Anchor-R` and move or rotate it until the sample phone (`Preview`) sits well in the right hand. Repeat with `Anchor-L` for the left-handed mode, and with `Stylus-L` and `Stylus-R` if a pen does not start at the tip of its finger. The samples exist only in the editor; they are not uploaded. **Place it in the hands again**, in the window, puts the four parts back where the installer would.
6. Upload the avatar as usual.

Nothing has to be moved to the bones: when the avatar is uploaded, `Anchor-R` and `Anchor-L` link themselves to the hands, and each pen to the last bone of its index finger (to the hand, on an avatar without finger bones).

The window shows a message if something is missing: the VRChat SDK, VRCFury, or an avatar in the open scenes.

**To change the language of the menu later**, open the window again, choose another language and press **Change the menu language**. VRChat keeps the text of the menu when the avatar is uploaded, so upload the avatar again to see the change.

The camera carries its menu in the three languages, in the `Menu-EN`, `Menu-ES` and `Menu-JA` objects. Only the chosen one reaches the uploaded avatar; leave them as the window sets them.

It can also be installed by hand, dragging `Prefabs/VRCam.prefab` onto the root of the avatar. The menu is then in English, and the anchors and the two places of the pen start at the feet of the avatar.

The prop adds 10 bits of synced parameters. Its parameters start with `VRCam/` and its menu sits in a "Nitro Cam" entry of the expression menu. Every entry has its icon: white for what is a thing and amber for camera notation (P, ISO, AF-S, the seconds of the self-timer, the megapixels).

## 3. Use it in VRChat

Open **Nitro Cam Companion** from the Start menu (before or after VRChat, it does not matter), turn the camera on from the expression menu and shoot. The photos appear in `Pictures\Nitro Cam`.

### Expression menu

| Entry | Content |
| --- | --- |
| Power | Shows the camera and starts it |
| Shoot | Takes a photo from the menu, focusing first |
| Zoom | 16 to 200 mm |
| Mode | P, A, S or M |
| Exposure | Shutter speed, aperture, ISO, auto ISO, exposure compensation and scene light |
| Focus | AF-S, AF-C, MF, manual focus, center spot and focus peaking |
| Tripod | Leave it here, selfie, self-timer (off, 3, 5, 10, 20 or 30 s), grip to hold, free grip, real phone (on while a real phone is the camera; turning it off takes the camera back to the hand) and steady shot (of the real phone) |
| Settings | Left-handed, silent, lock rotation, desktop view, VRChat camera, hide what is near, sensor size and interface (touch panel, grid, level, shutter on the left, Spanish screen and credits) |

### Trigger

The trigger that shoots is the one of the hand that holds the camera. An avatar does not receive the buttons of the controller: it receives the gesture VRChat makes out of each hand, and a number, the gesture "weight", that goes with the trigger ([animator parameters](https://creators.vrchat.com/avatars/animator-parameters/)). So what counts is how the hand is when the trigger is pulled ([hand pose chart of the Touch controllers](https://docs.vrchat.com/docs/touch)):

| Hand of the camera | Gesture the avatar sees | What the trigger does |
| --- | --- | --- |
| Grip closed, thumb resting on the controller | *Fist* | Like the button of a real camera: halfway it focuses and, all the way, it shoots. A quick pull all the way shoots too, as soon as it has focused |
| The trigger alone: grip open, thumb resting | *Rock N Roll* | Focuses and shoots. It works while the phone is attached to the hand (see "Holding it and letting it go") |
| Grip closed, thumb up | *Hand Gun* with the index off the trigger, *Thumbs Up* with the index on it | Putting the index on the trigger focuses and shoots |
| The trigger alone, thumb up | None in that chart | It cannot be detected. Rest the thumb, close the grip, or use the round button of the screen |

Outside *Fist*, the documentation does not say whether the weight follows the travel of the trigger or stays fixed (the weights "go from 0.0 to 1.0 in various gestures depending on the trigger pull"), so the camera accepts both: if the weight follows the trigger, halfway focuses and all the way shoots; if it stays fixed, the gesture itself counts as a full pull. This was checked in the Unity editor, not inside VRChat.

### Holding it and letting it go

When the camera is turned on, the phone is in the hand. From there it works like an object that is picked up with the **grip of the controller**: while the grip is held the phone follows the hand, and when the grip is released the phone stays where it is, floating, like a camera on a tripod. To take it again, put the hand on the phone and close the grip.

- An avatar does not receive the buttons of the controller, only the gesture of each hand ([animator parameters](https://creators.vrchat.com/avatars/animator-parameters/)). The grip counts as held in the gestures that close the lower fingers: *Fist*, *FingerPoint*, *HandGun* and *ThumbsUp* ([Touch controls](https://docs.vrchat.com/docs/touch), [Valve Index controls](https://docs.vrchat.com/docs/valve-index)).
- Until the grip is closed for the first time, the phone stays attached to the hand: in desktop mode, or before the grip is touched, it is not left behind.
- The grip has to stay open for a fifth of a second before the phone is let go, so a gesture that changes for an instant does not drop it.
- A phone that was let go does not answer to the trigger. It is shot with the round button of its screen, with *Shoot* in the menu, or with the self-timer.
- *Tripod → Leave it here* leaves the phone fixed in the air whatever the grip does. Turning it off brings the phone back to the hand, from any distance, at the standard grip.
- *Tripod → Grip to hold*, turned off, leaves the phone always attached to the hand.
- *Tripod → Free grip*, on by default: a phone that was let go and is taken again stays in the hand as it was, at the place and angle it had, even crooked. It goes back to the standard grip when the tripod is turned off, when this option is turned off, or when the camera is turned off and on. With the option off, the phone jumps to the standard grip every time it is taken.

### Self-timer

*Tripod → Self-timer* makes the camera wait 3, 5, 10, 20 or 30 seconds before the shot; the clock on the screen does the same, going to the next time on each touch. While it is on, the seconds are shown in place of the clock.

Ask for the photo as usual, with the trigger, the round button of the screen or *Shoot* in the menu, and the camera counts: the screen shows the seconds that are left, a lamp on the back of the phone blinks and a tick sounds, once a second and three times a second during the last three seconds. Then it focuses and shoots.

To stop the count, touch the round button of the screen again, or turn the self-timer off. The chosen time is kept between sessions.

### Portrait photos

The camera notices how the phone is held. Stand it up, to either side, and the photo is saved standing up: 1440 × 2160 instead of 2160 × 1440, for example. Held upside down, the photo still comes out the right way up. What counts is how the phone is at the moment the shutter opens.

- The screen follows the phone: every sign turns in its place so that it reads upright, and the dials, the settings and the photo are laid out for the way the phone is held. The controls stay in their place on the body of the phone.
- The orientation changes when the phone is turned more than 55° away from the one it had, so a small tilt changes nothing. With the lens pointing at the floor or at the sky (less than 25° from the vertical) the last orientation stays.
- A photo being reviewed turns with the phone as well: it is shown whole and upright, with a band at each side when its shape is not the one of the view.
- The image in the desktop window and the one in the VRChat camera are shown upright too, with a band at each side.
- The orientation is measured against the world, not against the avatar: what counts is where the "up" of the scene is for the phone itself. On a seat that leans, lying down, or with the phone left in the air, the photo and the screen follow the phone and not the body.
- **Lock rotation**, in *Settings* or in the settings of the screen, keeps the orientation as it is: the photo and the screen stop following the phone until it is turned off. It is useful for a shot that is tilted on purpose. It is kept between sessions.
- The photo is turned by Nitro Cam Companion **0.2.0 or later**. An earlier version of the app saves it lying down, as before.

### Screen

The whole front of the phone is the screen, and it is the one of the Nitro Cam app for Android: whoever uses one already knows the other. It is used with the pen: a short stylus on the index finger of the hand that does not hold the camera (the left one or, in left-handed mode, the right one). Only the tip of the pen presses the controls, so the fingers that hold the phone, or the trigger, do not change anything.

From one end of the phone to the other:

| Part | What it does |
| --- | --- |
| Peaking, selfie, self-timer, mode and settings | The first three are turned on and off; the self-timer goes to the next time on each touch. The letter (P, A, S or M) opens the choice of the mode. The gear opens the settings |
| The image | Touching it focuses there; holding the pen on it follows what is there (see "Focus") |
| Shutter speed, aperture, ISO, compensation, zoom and focus | What the photo will be taken with. In gray, what the camera decides; in white, what you chose. Touching one opens its dial over the image, and touching it again closes it |
| Last photo | Opens it, to see it whole. The ring around it shows how much of it the app has read |
| Round button | Takes a photo, focusing first |

- **The dials** are dragged sideways with the pen, as on a phone. *Auto*, beside the shutter speed, the aperture and the ISO, leaves that value to the camera. Dragging a dial that was automatic takes it by hand.
- **The settings** take the whole screen with the phone standing up, and a part of it with the phone lying down. They are dragged up and down. The grid, the level, the center spot, what is hidden for being near, the size of the photos, the scene light and the options of the phone are there.
- A line in the middle of the image is the level: it turns green when the phone is straight.
- While the shutter is open the image is black.

The end with the round button is under the hand that holds the phone: with the trigger it is not needed. To have it at the free end, turn on *Lying down, shutter button on the left* in the settings of the screen (it works with the phone lying down in the right hand).

**Language of the screen.** *Spanish screen*, in the settings of the screen or in *Settings → Interface*, changes its texts between English and Spanish. It starts in the language of the menu chosen at installation; with the menu in Japanese it stays in English, because it has no Japanese texts.

**Credits.** *Credits*, in the settings of the screen or in *Settings → Interface*, shows over the image who made the camera and the address of its project, `github.com/aguara-guazu/NitroCam`. It is off until you turn it on, and it never appears in the photos. While it is on, the other players read it on the screen on standby.

Everything is in proportion to the phone: on a small avatar or on a large one, the drawing, the controls and the distance at which they answer grow or shrink with it.

#### Focus

By default the camera focuses by itself, all the time, on what takes up **the middle of the image**: of the distances it reads over the middle, it takes the one most of that area agrees on, and the nearer to the centre a reading is, the more it counts. A subject in the middle wins over the background around it and over something small that crosses in front. The frame in the middle of the image is white at rest, and turns green and a little smaller once focus is locked.

- **AF-S** (default): at rest the camera keeps focusing; half a pull of the trigger focuses once and holds that focus until the trigger is released. **AF-C:** it keeps following with the trigger half pulled as well. **MF:** the focus is set by hand, with its dial or the menu. The three are chosen on the dial of the focus.
- *Focus → Center spot* measures only at the very centre of the image, for a small subject among others. It is kept between sessions.
- **Touching the image** with the pen focuses there, once.
- **Follow focus: hold the pen** for half a second on a person or a thing and the camera follows it. The frame, with a dot in the middle, stays on it while it moves and while the camera moves, and the focus goes with it. It is amber while the camera sees it.
- **Touching the image again** ends the follow focus. Changing the focus mode or the focus area, turning the camera round for a selfie and turning the camera off end it too.
- Each touch focuses at once, and the beep sounds when the focus is there.
- Between one touch and the next the tip has to be lifted off the glass. A touch does not answer in manual focus (MF).
- The camera tells what it follows from its surroundings by its distance, so it works best on something that stands apart from what is behind it. Something that crosses the image very fast, or that passes behind something else, can be lost: hold the pen on it again.



#### Fingers go through the phone

Nothing stops a hand in VRChat, so the screen does not wait for a touch "on the glass":

- A touch counts only if the tip of the pen **comes from the front** of the glass. A finger that enters from behind the phone, from a side or from inside it presses nothing; neither does the index finger of the other hand if it holds the phone from behind, even if it comes a little through the glass.
- A quick or deep touch counts too, and it counts **once**.
- Between one touch and the next it is enough to take the tip out of the glass by its front, so several quick touches all count.
- If the pen goes through the phone and out of its back, or leaves a control sideways inside the phone, it does not press again until the tip is in front of the glass once more, by 1 cm or more on a phone of the usual size.
- With the tip resting on the glass it can be slid onto a control, as on a phone.
Known limit: a finger that goes through the phone from behind and comes out more than that at the front counts, on its way back, as a touch from the front.

*Settings → Interface → Touch panel* turns off the panel and its pen; it is turned on again from the same place.

In left-handed mode the phone is held turned half a turn and the screen turns with it.

Everything the expression menu changes can be changed from the screen too, and the other way round; the only thing the screen cannot do is turn the camera on.

### "Scene light"

VRChat worlds have no physical luminance: a pixel value does not say how many lux there are. This control tells the camera which real exposure the world is equivalent to (from a sunny day to an interior at night), so that shutter speed, aperture and ISO give believable values.

### Selfie

The bust on the screen (or *Tripod → Selfie* in the expression menu) turns the camera round: it looks out of the screen, at whoever holds the phone, like the front camera of a phone.

- The screen shows the image as a mirror would, so moving to one side is moving to that side of the screen. The photo is saved as the camera sees it, not mirrored.
- Everything else works the same: zoom, exposure, focus, follow focus, portrait photos and long exposures.
- It is not kept between sessions: the camera always starts looking out of the lens.

### Hiding what is near

The fingers or the nails of some avatars go through the phone and show up in front of the lens. *Settings → Hide what is near* takes out of the image everything closer than **5, 10 or 20 cm** to the lens; *Off* shows also what is right against it. It comes at 5 cm. It can be chosen as well in the settings of the screen and in the ones of the app for the phone, and the three always show the same.

Those distances are of the world, not of the avatar: they do not change with its size. Everything closer is hidden, also what you wanted to photograph.

### What is kept between sessions

VRChat keeps the parameters of an avatar that are marked as saved ([Expressions Menu and Controls](https://creators.vrchat.com/avatars/expression-menu-and-controls/)), and the camera marks everything that is set: zoom, exposure mode and values, focus mode and area, self-timer, sensor size, what is hidden for being near and every option of the screen, of the phone and of the menu. What belongs to the moment is not kept: whether the camera is on, the phone left in the air, the selfie, the follow focus and what is open on the screen.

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

1. **With Nitro Cam Companion**: it saves each photo as a 16-bit DNG with depth and exposure data in `Pictures\Nitro Cam\raws` (or in the folder chosen from the app) and the developed photo in `Pictures\Nitro Cam\pictures`, adds the vibration of the controller and chooses the sensor size from the headset. It stays open in the Windows tray and is also seen as a tab in the SteamVR dashboard. It is the complete mode.
2. **Without the app**: turn on "Settings → VRChat camera". The VRChat camera shows the developed image of the prop and it is saved with its normal shutter, as an 8-bit PNG.
3. **Just looking**: the screen shows the last photo.

For levels 1 (photo route) and 2, the prop has to be less than about 60 cm from the frame of the VRChat camera; farther away, that camera stops drawing it.

### The app

- The window shows three indicators (VRChat, Camera, SteamVR), the last photo, and the buttons *Photo folder*, *Open last photo*, *Read held photo* and *Test haptics*.
- **RAW folder**: *Change…* moves the RAW files to another folder, for example on another disk. It applies from the next photo.
- Closing the window does not close the app: it stays in the system tray and keeps saving photos. *Quit* is in the menu of the tray icon.
- **Start with Windows**: checkbox in the window. It is off by default.
- **Phone as camera**: *Connect phone…* shows the code a phone reads to connect. *Forget* closes the way in for the phones that were connected.
- **Virtual camera**: *Turn on* shows what the camera sees in OBS and in other programs. The steps are below.
- With SteamVR open, the same interface appears as a **Nitro Cam** tab in the dashboard.

### What the camera sees, in OBS

1. In Nitro Cam Companion, press *Turn on* in the row *Virtual camera*. It stays on for the next time too.
2. In OBS, add a *Video Capture Device* source and choose the device **Nitro Cam**.
3. Turn the camera on in VRChat, with the menu or with the phone.

It works the same with the camera in your hand and with a real phone. While some program uses the virtual camera, the window of VRChat shows what the camera sees instead of the game (the option *Desktop view* turns on by itself, and off at the end); the headset does not change. **Do not minimize that window**: the image comes from there. It can be behind others.

The image is 1620 × 1080, at 60 a second. It works in other 64-bit programs that use cameras, but not in the Camera app of Windows.

### If something does not work

The log, at the bottom of the window, says why. The most common cases:

| Symptom | What to try |
| --- | --- |
| *VRChat* says "no OSC messages yet" | OSC is disabled in VRChat, or no parameter has changed yet: turn the camera on from the menu |
| *VRChat* says "OSC port 9001 busy" | Another program uses that port and VRChat did not find the app. Check that the `Nitro Cam Companion (mDNS)` rule exists in the Windows firewall, or close the other program. The app retries on its own |
| No vibration | *Test haptics* button, with SteamVR open |
| It does not save photos | *Read held photo* button after a shot. If it fails, the log says why |
| The sensor does not change with the headset | *Settings → Sensor* has to be on *Auto*, and SteamVR, open |
| There is no *Nitro Cam* camera in OBS | Open the list of devices again. If the row *Virtual camera* says that it is not on this PC, run the installer |
| OBS shows a card instead of the image | The card says what is missing: VRChat closed or minimized, the camera off, or the virtual camera turned off |
| I closed the window and the app is still open | That is intended: it stays in the tray. *Quit* is in the menu of the icon |
| The app is in another language | Right click on the tray icon → *Language* |
| The menu of the camera is in another language | Repeat step 2 with the language you want and upload the avatar again |

The configuration file of the app opens from the tray icon: right click → *Open configuration*. Every setting comes with a comment that explains it.

## Using a real phone as the camera

With the app Nitro Cam for Android your phone takes the place of the camera: where the phone is in your room, the camera is in the world. Its screen shows what the camera sees, and from it you change the settings, focus by touching the image, and shoot.

It needs Android 10 or later, Nitro Cam Companion on the computer, and the phone on the same network as the computer. The avatar has to be uploaded with this version of the camera or a later one.

1. **Connect it.** In Nitro Cam Companion, press *Connect phone…* and read the code with the app. Only once.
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
- The touch screen of the camera in VR does not answer while the phone controls it, so that your fingers do not press anything by accident. *Touch screen in VR*, in the settings of the app, turns it on, and so does *Settings → Interface → Touch panel* in the menu. When you leave the phone it is again as you had it.
- **Both screens are the same.** What you do on the phone is seen at once on the camera that is in the game: the dial you open, the settings as you scroll them, the notices, the turn. With the touch screen in VR turned on, the other way round too. Not there: the parts of the settings that are only of the phone (placing it, the computer, the version) and the photos before the last one.
- **Steady camera**, in the settings of the app, takes away the shaking of the hand: the camera follows the phone softly, a third of a second behind. It is off by default.
- The Wi-Fi decides how late the image arrives. The app shows the delay in its settings.

If the phone does not find the computer: both have to be on the same network, and that network has to let its devices talk to each other, which many guest networks do not. Check also that the rule `Nitro Cam Companion (phone)` is in the Windows firewall.

## What the others see

The other players see the phone, its screen on standby (with the credits, if you turned them on) and the pen, and hear the shutter (except in silent mode). When the phone is let go they see it stay in the air. When it is taken again as it was, each player's client works that grip out from what it sees at that moment, so it may not match exactly what the wearer sees (not checked inside VRChat). During the self-timer they see the lamp blink and hear the tick once a second. The cameras, the processing textures, the live screen and the touch controls exist only for whoever uses it. While a real phone is the camera, the others see it in your hand and not where the phone is.

## Impact on performance

Measured with the calculator of SDK 3.10.6 on a test avatar; these are the values the prop adds to those of the avatar:

| Category | Adds | "Excellent" limit on PC |
| --- | --- | --- |
| Polygons | 1,059 | 32,000 |
| Meshes | 3 | 4 |
| Material slots | 4 | 4 |
| Audio sources | 1 | 1 |
| Constraints | 6 | 100 |
| Contacts | 0: the 11 of the touch screen, of the grip and of the level are local only, and the calculator does not count them ([contacts](https://creators.vrchat.com/avatars/avatar-dynamics/contacts/)) | 8 |
| Texture memory | 5.8 MB (the processing textures are not counted) | 40 MB |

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

The texts of the screen are drawn with Roboto, the typeface of Android, published under the SIL Open Font License 1.1 ([Google Fonts](https://github.com/google/fonts/tree/main/ofl/roboto)). The package carries only the finished texture, not the font file.

The icons of the screen and of the expression menu are one family. Most of them come from [Lucide](https://lucide.dev) (ISC license; some of its icons derive from Feather, MIT license). Some, as the tripod, the rotation lock and the exposure compensation, are drawn in the same style, and the camera notation of the menu is set in Aileron, published under CC0 1.0 ([dotcolon.net/font/aileron](https://dotcolon.net/font/aileron)). The license of Lucide is in `Icons/LUCIDE-LICENSE.txt`.

## License and credits

Nitro Cam is made by `aguara-guazu` and the contributors of [its repository](https://github.com/aguara-guazu/NitroCam). The camera is under the **Nitro Cam Prefab License**, in the file `LICENSE.md` of this folder ([online](https://github.com/aguara-guazu/NitroCam/blob/main/Assets/VRCam/LICENSE.md)). In short, and without replacing its text:

| You can | You cannot |
| --- | --- |
| Use it for free, on as many avatars as you want | Sell the camera as it is, or with minimal changes |
| Change it and publish your version | Remove or hide *Credits*, in the menu or on the screen, or change its message or its address |
| Sell the avatars that include it, and versions with substantial changes of your own | Remove the license or the notices of the files, or present the camera as yours |

If you sell or share a project that includes the camera, its `LICENSE.md` goes with it. On an avatar already uploaded, the *Credits* switch does that job.

The Windows app and the one for Android have another license: they are free and not for commercial use, so they cannot be part of what you sell. Link to [their releases](https://github.com/aguara-guazu/NitroCam/releases) instead. The photos and videos you make are yours, also to earn money with them.
