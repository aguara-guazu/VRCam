# Changelog

What's new in each release of Nitro Cam. The one with everything in it is tagged `v…`.

## 0.4.1

VRCam is now called **Nitro Cam**. That's the only thing that changes, everything works like before.

This one has the camera for Unity 0.4.1, the PC app 0.4.1 and the Android app 0.2.1.

If you already had it:

- The apps update like always. You keep your settings, your connected phone and your photos.
- If you use the virtual camera in OBS, open your video source and pick **Nitro Cam**, because the device has a new name.
- To see the new name in the menu and on the screen, import the new package and upload the avatar again. If you don't, the old one keeps working.
- Some folders still say VRCam, like `Assets/VRCam`. That's on purpose, so updating doesn't break what you already have.

## 0.4.0

This one has the camera for Unity 0.4.0, the PC app 0.4.0 and the Android app 0.2.0.

**Phone**

- The phone now asks you to do one full turn to learn your room, and shows a mesh over everything it already knows.
- It works upright or on its side, with the same buttons and texts.
- It loses its place less often, and finds it again faster.
- New steady camera option, so the picture doesn't shake with your hand. It's off by default.
- The touch screen in VR turns off while your phone is the camera, so you don't press things by accident. You can turn it back on from the app or the menu.

**Camera**

- The screen in VR is now the same as the one in the phone app, and they stay in sync.
- It can hide whatever is closer than 5, 10 or 20 cm to the lens, so your fingers and nails stay out of the photos. It starts at 5 cm.
- The screen and its buttons follow the size of your avatar.
- New Credits switch. It's off by default.
- It uses 10 bits of synced parameters now.

**PC app**

- New virtual camera, so OBS can record or stream what the camera sees.

**License**

- VRCam finally has one. In short: the apps are free and not for commercial use, and you can sell what you build on top of the avatar camera. Read [LICENSE.md](https://github.com/aguara-guazu/NitroCam/blob/main/LICENSE.md) for the details.

If you already had the camera on your avatar, import the new package and upload the avatar again.
