# VRCam

A working photo camera for VRChat avatars (PC only). It is carried in the hand, or a real Android phone takes its place: where the phone is in the room, the camera is in the world.

- **A camera, not a filter**: shutter speed, aperture, ISO, 16 to 200 mm zoom, autofocus, depth of field, tripod, self-timer and a touch screen with live view.
- **Real RAW files**: a Windows app saves each photo as a 16-bit linear DNG, with its depth map, and as a developed PNG.
- **A real phone as the camera**: it is tracked by an engine of its own, shows what the camera sees, changes the settings and shoots.
- In **English, Spanish and Japanese**.

## The three parts

Each one has its own version, its own releases and its own updates.

| Part | What it is | Release | Folder |
| --- | --- | --- | --- |
| **VRCam for Unity** | The camera that goes on the avatar | [`prop-v…`](../../releases?q=prop-v), a `.unitypackage` and the guides | [`Assets/VRCam`](Assets/VRCam) |
| **VRCam Companion** | The Windows app: saves the photos, makes the controller vibrate, connects the phone | [`companion-v…`](../../releases?q=companion-v), an installer | [`companion`](companion/README.md) |
| **VRCam for Android** | The app that turns the phone into the camera. Optional | [`android-v…`](../../releases?q=android-v), an APK | [`android`](android/README.md) |

## Installing

What is needed: VRChat on a PC with OSC enabled, Windows 10 or 11, and an avatar project with the VRChat SDK and [VRCFury](https://vrcfury.com/download).

1. **The app**: run `VRCamCompanion-Setup-<version>.exe`. It is not signed, so Windows warns that it does not know who publishes it.
2. **The camera**: import `VRCam-<version>.unitypackage` in the project of the avatar, open **Tools → VRCam → Install…**, choose the avatar and upload it.
3. **The phone**, for whoever wants it: install `VRCam-<version>.apk` (Android 10 or newer) and read with it the code that **Connect phone…** shows in the app of the computer.

The guide explains every step and every control: [English](Assets/VRCam/README.md) · [Español](Assets/VRCam/README.es.md) · [日本語](Assets/VRCam/README.ja.md).

### Updates

Each part looks for its new versions in the releases of this repository, checks what it downloads against the SHA-256 that GitHub publishes, and installs nothing without asking.

| Part | When it looks | How it updates |
| --- | --- | --- |
| Companion | On starting and every 6 hours | A notice in the tray, or the menu of its icon. It closes, updates itself and opens again |
| Android | Once a day | *Settings → About*. Android asks before installing |
| Unity | Once a day, with the project open | A dialog, or *Tools → VRCam → Install…*. Then the avatar has to be uploaded again |

> **While this repository is private, the updates do not reach anybody**: GitHub hides the releases from whoever has no access. They start working by themselves when the repository is made public. See [tools/release/README.md](tools/release/README.md#while-the-repository-is-private).

## Developing

| Folder | What is in it |
| --- | --- |
| `Assets/VRCam` | Shaders, generator, prefab and installation window. Notes: [docs/prop-development.md](docs/prop-development.md) |
| `companion` | The Windows app and its installer, in Rust: [companion/README.md](companion/README.md) |
| `android` | The app for the phone, in Kotlin: [android/README.md](android/README.md) |
| `slam` | The tracking engine, in Rust: [slam/README.md](slam/README.md) |
| `docs/phone-link.md` | How the phone, the companion and the prop talk to each other: [docs/phone-link.md](docs/phone-link.md) |
| `tools/dev` | Tests that do not open VRChat: [tools/dev/README.md](tools/dev/README.md) |
| `tools/vr-puppet` | A virtual headset for SteamVR, to test inside VRChat without wearing one: [tools/vr-puppet/README.md](tools/vr-puppet/README.md) |
| `tools/release` | Publishing a version: [tools/release/README.md](tools/release/README.md) |

The rest is the Unity project where the camera is made (Unity 2022.3.22f1), managed with the VRChat Creator Companion. The files need [Git LFS](https://git-lfs.com). Code comments and developer guides are in English only.

    cd companion && cargo test                         # the Windows app
    cd slam && cargo test --release --features android # the tracking engine
    cd android && ./gradlew :app:testDebugUnitTest     # the app for the phone
    tools/dev/unity-test.sh                            # the camera, in headless Unity

### Publishing a version

Raise the version of the part, commit, and push its tag. A workflow builds it, tests it and publishes it:

    git tag companion-v0.3.1 && git push origin companion-v0.3.1

## Status

- The camera and the companion have been used inside VRChat.
- The phone has been tried in the emulator and with a virtual headset ([figures](docs/phone-link.md#inside-vrchat)), and its tracking engine with recordings of real phones ([results](slam/README.md#results)). **Not yet with a real phone nor with a real headset.**
- The Japanese texts were not reviewed by a native speaker.
- The Windows installer is not signed.

## License

Not chosen yet: until there is one, all rights are reserved. The body of the camera was generated with Meshy, on a paid plan. The icons are from [Lucide](https://lucide.dev) ([license](Assets/VRCam/Icons/LUCIDE-LICENSE.txt)).
