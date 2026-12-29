# VRCam

A working photo camera prop for VRChat avatars (PC only), with a Windows app that saves the photos: the RAW (DNG) in `Pictures\VRCam\raws`, or in the folder the user chooses, and the developed photo in `Pictures\VRCam\pictures`. The app stays open in the system tray, can start with Windows and also appears as a tab in the SteamVR dashboard. It connects to VRChat through OSCQuery, so it does not compete with other applications for the OSC port. With the app for Android, a real phone takes the place of the camera: it moves it, shows what it sees, changes its settings and shoots.

What the buyer sees is in **English, Spanish and Japanese**: the apps and the installer, the camera's menu inside VRChat and the user guide. The language of the app is chosen in its installer (and can be changed from the tray icon); the language of the camera's menu is chosen in Unity, in the `Tools → VRCam → Install…` window that puts the camera on an avatar. Code comments, developer guides and test messages are in English only.

| Part | Folder | Documentation |
| --- | --- | --- |
| Unity prop: shaders, generator, prefab, installation window | `Assets/VRCam` | User guide: [English](Assets/VRCam/README.md) · [Español](Assets/VRCam/README.es.md) · [日本語](Assets/VRCam/README.ja.md). Notes for developers: [docs/prop-development.md](docs/prop-development.md) |
| Companion app, in Rust, and its installer | `companion` | [companion/README.md](companion/README.md) |
| App for Android, in Kotlin, that makes a phone the camera | `android` | [android/README.md](android/README.md). How the phone, the companion app and the prop talk to each other: [docs/phone-link.md](docs/phone-link.md) |
| Tracking engine, in Rust: where the phone is in the room | `slam` | [slam/README.md](slam/README.md) |
| Development tests that do not open VRChat | `tools/dev` | [tools/dev/README.md](tools/dev/README.md) |
| What turns the repository into the zip a buyer downloads, and its check | `tools/release` | [tools/release/README.md](tools/release/README.md) |

The rest of the repository is the Unity project where the prop is developed (VRChat SDK – Avatars and VRCFury, managed with the VRChat Creator Companion).

## Status

- Prop: generated and verified in the Unity editor. The sensor size is chosen in the game among five options, or the app proposes it from the resolution of the headset. The menu exists in the three languages and the installation window leaves one of them on the avatar.
- Companion app: builds without warnings and passes its tests, including the window against a simulated prop, the OSCQuery connection against a simulated VRChat, the tab against a simulated SteamVR and the installer in its test variant. The buyer is given an installer, which carries only `vrcam-companion.exe` and adds the Windows firewall rules the app needs; the console executable is a development tool.
- The camera and the app have been used inside VRChat, with the app installed by its real installer. The lists of what was left to check ([prop](docs/prop-development.md#unverified-in-vrchat), [app](companion/README.md#unverified)) were written before that and have not been gone through entry by entry.
- App for Android and phone mode: tried in the emulator against a simulated game, inside VRChat with the real SteamVR and a virtual headset ([figures](docs/phone-link.md#inside-vrchat)), and the tracking engine measured with recordings of real phones ([results](slam/README.md#results)). Not tried yet with a real phone nor with a real headset. How the app reaches the users is not decided: an APK has to be signed with a key that does not exist yet, and `tools/release` does not carry it.
- What a buyer downloads is put together with `python tools/release/release.py` and checked with `tools/release/check-package.sh`, which imports the Unity package into a project that never had VRCam.
- **The Japanese texts were not reviewed by a native speaker.** They should be before selling.
- The installer is not signed and does not say yet who publishes the app: those are pending decisions (see [companion/README.md](companion/README.md)).
- The body of the camera is a model generated with Meshy on a paid plan. It is the definitive one.

## License

Not defined. The terms of use for the buyer are not written yet either (see [tools/release/README.md](tools/release/README.md)).
