# Nitro Cam

A camera for your VRChat avatar that works like a real one. You hold it, play with the settings, pull the trigger and get an actual photo, RAW file included.

And if you have an Android phone, your phone can be the camera. Walk around your room with it and the camera moves with you in VRChat.

It's free, and it's PC only.

- Shutter speed, aperture, ISO, 16 to 200 mm zoom, autofocus and depth of field. Or leave everything on auto and just shoot.
- Photos get saved as PNG and as 16-bit RAW (DNG), so you can edit them properly later.
- It has a touch screen you use in VR, a tripod, a self-timer and a selfie mode.
- If you stream, OBS can use it like a webcam.
- The menus are in English, Spanish and Japanese.

## Download

| What | File | Do you need it? |
| --- | --- | --- |
| The camera for your avatar | [NitroCam.unitypackage](../../releases/latest/download/NitroCam.unitypackage) | Yes |
| The PC app | [NitroCamCompanion-Setup.exe](../../releases/latest/download/NitroCamCompanion-Setup.exe) | Yes, it's what saves your photos |
| The phone app | [NitroCam.apk](../../releases/latest/download/NitroCam.apk) | Only if you want to use your phone as the camera |

Those links always give you the newest version. You can also see [all the releases](../../releases).

## 1. Put the camera on your avatar

You need the Unity project of your avatar, with the VRChat SDK and [VRCFury](https://vrcfury.com/download) in it. VRCFury is free and the camera won't work without it, so get that first.

1. Open your project in Unity and open the scene with your avatar.
2. Drag `NitroCam.unitypackage` into the Project window and click **Import**.
3. In the top menu go to **Tools → Nitro Cam → Install…**
4. Pick the language of the menu, pick your avatar and press **Install**.
5. Look at your avatar's hands. There's a sample phone in each one. If one looks off, select `Anchor-R` (right hand) or `Anchor-L` (left hand) and move it until it looks right. The samples don't get uploaded.
6. Upload your avatar like you always do.

It takes 10 bits of synced parameters, so it should fit on almost any avatar.

## 2. Install the PC app

1. Run `NitroCamCompanion-Setup.exe`. Windows will probably warn you that it doesn't know who made it. That's because the installer isn't signed. Click **More info** and then **Run anyway**.
2. Open **Nitro Cam Companion** from the Start menu and leave it running while you play. If you close the window it keeps working from the tray, next to the clock.
3. In VRChat, turn on OSC: open the action menu and go to **Options → OSC → Enabled**.

Now open your expression menu, go to **Nitro Cam → Power** and the camera shows up in your hand. Take a photo and it lands in `Pictures\Nitro Cam`.

## 3. Use your phone as the camera (optional)

You need Android 10 or newer, and the phone has to be on the same network as your PC. Do steps 1 and 2 first.

1. On your phone, download `NitroCam.apk` and open it. Android will ask if you want to allow installing apps from there. Say yes.
2. On your PC, open Nitro Cam Companion and press **Connect phone…** A code shows up. Scan it with the app.
3. Let the app learn your room. Take a step to the side and slowly turn all the way around, like you're filming the whole place. It takes around 30 seconds and you only do it once per room.
4. With your headset on, hold the phone and one controller together in your hand and move them around for five seconds. That's how the app figures out where your phone is in VR.
5. Turn the camera on from the app. Done, your phone is the camera now.

No headset? Skip number 4. The camera starts in front of your avatar and follows your phone from there.

Don't minimize the VRChat window while you use the phone, because that's where the picture comes from. Having other windows on top is fine.

The video from your phone's own camera is only used to know where the phone is. It never leaves the phone.

## Using it in OBS

1. In Nitro Cam Companion, find **Virtual camera** and press **Turn on**.
2. In OBS, add a **Video Capture Device** and pick **Nitro Cam**.
3. Turn the camera on in VRChat.

## Something's not working?

- **My photos don't get saved.** Check that Nitro Cam Companion is open and that OSC is on in VRChat.
- **The phone can't find my PC.** They both have to be on the same network. Guest Wi-Fi usually blocks this.
- **The picture on the phone is frozen or black.** VRChat is probably minimized.
- **The phone loses its place all the time.** Turn on more lights, and don't point it at a blank wall.
- **My fingers show up in the photos.** Go to **Settings → Hide what is near** and pick 10 or 20 cm.
- **I updated the camera and nothing changed.** You have to upload your avatar again.

The full guide explains every button: [English](Assets/VRCam/README.md) · [Español](Assets/VRCam/README.es.md) · [日本語](Assets/VRCam/README.ja.md)

Still stuck? [Open an issue](../../issues) and tell me what happened. If it's about the PC app, copy the log from the bottom of its window too.

## Updates

All three parts check for new versions on their own and ask you before installing anything.

## Can I change it? Can I sell it?

You can change anything you want. The rules are short:

- The camera for avatars: build on top of it and sell what you make, like an avatar that comes with it. You can't sell the camera as it is, and you can't remove the credits or the switch that shows them. Here's the [license](Assets/VRCam/LICENSE.md).
- The PC app, the phone app and the rest: free, but not for commercial use. If you publish your own version, share its code too. Here's the [license](LICENSE-NONCOMMERCIAL.md).
- Your photos, videos and streams are yours. Sell them if you want.

There's more detail in [LICENSE.md](LICENSE.md).

## Want to help or build it yourself?

Start with [docs/development.md](docs/development.md), and read [CONTRIBUTING.md](CONTRIBUTING.md) before you send a pull request.

Made by [aguara-guazu](https://github.com/aguara-guazu) and [contributors](../../graphs/contributors).
