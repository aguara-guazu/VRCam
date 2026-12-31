# Developing VRCam

How the project is laid out, how to build it and how a version is published. How to install and use it is in the [README](../README.md).

## The parts

Each one has its own version and its own updates.

| Part | What it is | Folder |
| --- | --- | --- |
| **VRCam for Unity** | The camera that goes on the avatar | [`Assets/VRCam`](../Assets/VRCam) |
| **VRCam Companion** | The Windows app: saves the photos, makes the controller vibrate, connects the phone, gives OBS what the camera sees | [`companion`](../companion/README.md) |
| **VRCam for Android** | The app that turns the phone into the camera. Optional | [`android`](../android/README.md) |

| Folder | What is in it |
| --- | --- |
| `Assets/VRCam` | Shaders, generator, prefab and installation window. Notes: [prop-development.md](prop-development.md) |
| `companion` | The Windows app and its installer, in Rust: [companion/README.md](../companion/README.md) |
| `android` | The app for the phone, in Kotlin: [android/README.md](../android/README.md) |
| `slam` | The tracking engine, in Rust: [slam/README.md](../slam/README.md) |
| `docs/phone-link.md` | How the phone, the companion and the prop talk to each other: [phone-link.md](phone-link.md) |
| `tools/dev` | Tests that do not open VRChat: [tools/dev/README.md](../tools/dev/README.md) |
| `tools/vr-puppet` | A virtual headset for SteamVR, to test inside VRChat without wearing one: [tools/vr-puppet/README.md](../tools/vr-puppet/README.md) |
| `tools/release` | Publishing a version: [tools/release/README.md](../tools/release/README.md) |

The rest is the Unity project where the camera is made (Unity 2022.3.22f1), managed with the VRChat Creator Companion. The files need [Git LFS](https://git-lfs.com). Code comments and developer guides are in English only.

## Tests

    cd companion && cargo test                         # the Windows app
    cd slam && cargo test --release --features android # the tracking engine
    cd android && ./gradlew :app:testDebugUnitTest     # the app for the phone
    tools/dev/unity-test.sh                            # the camera, in headless Unity

## Updates

Each part looks for its new versions in the releases of this repository, checks what it downloads against the SHA-256 that GitHub publishes, and installs nothing without asking.

| Part | Release it looks for | When it looks | How it updates |
| --- | --- | --- | --- |
| Companion | `companion-v…` | On starting and every 6 hours | A notice in the tray, or the menu of its icon. It closes, updates itself and opens again |
| Android | `android-v…` | Once a day | *Settings → About*. Android asks before installing |
| Unity | `prop-v…` | Once a day, with the project open | A dialog, or *Tools → VRCam → Install…*. Then the avatar has to be uploaded again |

## Publishing a version

Raise the version of the part, commit, and push its tag. A workflow builds it, tests it and publishes it:

    git tag companion-v0.4.0 && git push origin companion-v0.4.0

Then a tag `v…` puts the three newest files together in one release, the one people download from: see [tools/release/README.md](../tools/release/README.md).

Only the owner of the repository can push to `main` or push a tag. Everybody else sends a pull request from their fork.

## Status

- The camera, the companion and the phone (a Galaxy S20 FE) have been used inside VRChat with a real headset. Other phones have only been tried in the emulator, and the tracking engine with recordings of real phones ([results](../slam/README.md#results)).
- The Japanese texts were not reviewed by a native speaker.
- The Windows installer is not signed.
