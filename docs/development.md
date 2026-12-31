# Developing Nitro Cam

How the project is laid out, how to build it and how a version is published. How to install and use it is in the [README](../README.md).

## The parts

Each one has its own version and its own updates.

| Part | What it is | Folder |
| --- | --- | --- |
| **Nitro Cam for Unity** | The camera that goes on the avatar | [`Assets/VRCam`](../Assets/VRCam) |
| **Nitro Cam Companion** | The Windows app: saves the photos, makes the controller vibrate, connects the phone, gives OBS what the camera sees | [`companion`](../companion/README.md) |
| **Nitro Cam for Android** | The app that turns the phone into the camera. Optional | [`android`](../android/README.md) |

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

## The old name

Until version 0.4.0 the project was called VRCam. What people see or read says Nitro Cam. These keep the old name, because something that is already installed or uploaded depends on them:

| What | What would break |
| --- | --- |
| `Assets/VRCam`, its files and its classes | Unity updates a package by the identifier of each file, where the file already is: a project would end up with two folders |
| The parameters `VRCam/…` | The avatars that are already uploaded and the companion would not understand each other |
| `app.vrcam.phone`, the identifier of the Android app | For Android it would be another app, which does not update the one before |
| `vrcam-companion.exe`, `vrcam_camera.dll`, `%APPDATA%\VRCam Companion` and the keys of the registry | The installer would leave two apps, and the new one without its settings or its phone |
| `vrcam://` and the texts of the protocol | The phone and the companion of different versions would not connect |
| The files of the releases of each part (`VRCam-1.2.3.apk`…) | The versions that are already installed look for them by name |

The photos go to `Pictures\Nitro Cam`, on the computer and on the phone, unless `Pictures\VRCam` is already there: then they stay in that one, so that they are not split in two.

The repository was called `VRCam` too, and GitHub sends the old address to the new one. **Never create another repository called `VRCam` in the same account**: [it would end that](https://docs.github.com/en/repositories/creating-and-managing-repositories/renaming-a-repository), and the versions before 0.4.1 look for their updates there.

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
| Unity | `prop-v…` | Once a day, with the project open | A dialog, or *Tools → Nitro Cam → Install…*. Then the avatar has to be uploaded again |

## Publishing a version

Raise the version of the part, commit, and push its tag. A workflow builds it, tests it and publishes it:

    git tag companion-v0.4.0 && git push origin companion-v0.4.0

Then a tag `v…` puts the three newest files together in one release, the one people download from: see [tools/release/README.md](../tools/release/README.md).

Only the owner of the repository can push to `main` or push a tag. Everybody else sends a pull request from their fork.

## Status

- The camera, the companion and the phone (a Galaxy S20 FE) have been used inside VRChat with a real headset. Other phones have only been tried in the emulator, and the tracking engine with recordings of real phones ([results](../slam/README.md#results)).
- The Japanese texts were not reviewed by a native speaker.
- The Windows installer is not signed.
