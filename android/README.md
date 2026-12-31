# Nitro Cam for Android

Makes an Android phone the camera of Nitro Cam: where the phone is in the room, the
camera is in VRChat; the screen shows what the camera sees; and the settings and
the shutter are at hand. It needs [Nitro Cam Companion](../companion/README.md) on
the computer that runs VRChat, on the same local network, and an avatar with the
prop.

`docs/phone-link.md` explains how the phone, the companion and the prop talk to
each other. `slam/README.md`, how the phone knows where it is.

## What it does

- Reads the code of the companion with the camera, once. Then it finds the
  computer by itself.
- Learns the room the first time: a step to a side and a whole turn, some thirty
  seconds. Whoever cannot turn all the way can end before, with a map that is not
  as good. The map stays in the phone and is recognized the next day. Meanwhile
  what is already known is drawn over what the camera sees, each thing where it is
  in the room: the points it finds its place by and, between them, a net of
  triangles with the color of their distance. One thing is asked at a time.
- Places the phone in the game with a controller, held together with the phone
  for a few seconds. If the room had to be learned again, looking at the code on
  the monitor is enough.
- Shows the image of the camera with little delay, and turns it with the phone
  without waiting for the network.
- Is held as any phone, standing up or lying down, whatever the auto-rotate of
  Android says: the camera is laid out as the ones of phones, with the shutter at
  the foot, and what is read turns with the hand. The words, the pictures and
  the instructions are the same in every position: only their place changes.
- Changes everything that is on the screen of the prop: shutter, aperture, ISO,
  compensation, mode, focus, zoom, sensor, selfie, self-timer, peaking, grid.
  Touching the image focuses there; holding it, follows whoever is there.
- Steadies the camera, for whoever asks for it in the settings: what the hand shakes
  does not reach the game.
- Leaves the touch screen of the prop out of use meanwhile, so that the hand of the
  avatar does not press anything. The settings turn it on.
- Shoots with the button on the screen or with the ones of the volume, and
  receives the photos.
- Without a headset, or without a calibration, the camera starts in front of the
  avatar and a stick takes it farther.

It is in English, Spanish and Japanese, as the phone says.

## What it needs

Android 10 or newer, a gyroscope, an accelerometer and a rear camera. Tracking
the place needs a 64-bit processor: without one, the phone only turns the
camera.

[ARCore](https://developers.google.com/ar/devices) is not needed. It is there as
another way of tracking, hidden in the settings: touching the version seven times
shows them (Advanced), with the camera that looks at the room too, for a phone
where what is chosen alone does not work.

The room is learned with the back camera that sees the most, or with the one that
takes the photos if there is too little light for that one. A map is of one
camera: until the room is learned again, the one that knows it is used.

| Permission | For what |
| --- | --- |
| Camera | Knowing where the phone is, and reading the codes. No image leaves the phone |
| Network | The computer, on the local network, and GitHub once a day, to know whether there is a new version (it can be turned off). The app talks to nobody else |
| Installing apps | Updating itself, when the user asks for it. Android asks too |
| Vibration | The click of the shutter and of the dials |
| Keeping awake | The Wi-Fi, while the phone is the camera |

The key of the link is encrypted by the keystore of Android. Neither the key nor
the maps of the rooms go into the backups of the phone.

## Building it

- JDK 17 or newer, and the Android SDK with the platform 37.2 and the NDK
  30.0.16248370 (Android Studio downloads them by itself).
- [Rust](https://rustup.rs) 1.88 or newer, for the tracking engine, with the two
  kinds of processor:

      rustup target add aarch64-linux-android x86_64-linux-android

Then, in this folder:

    ./gradlew :app:assembleDebug        # app/build/outputs/apk/debug/app-debug.apk
    ./gradlew :app:installDebug         # on the phone that is connected
    ./gradlew :app:lintDebug
    ./gradlew :app:testDebugUnitTest

Gradle calls `cargo` for the engine. `CARGO_TARGET_DIR` says where it leaves its
files, that take some hundred megabytes; without it, in `app/build/slam`.

The library of the engine is aligned to memory pages of 16 KB, as
[Google Play asks for](https://developer.android.com/guide/practices/page-sizes).

### To give it to others

A tag `android-v1.2.3` publishes the signed APK (see
[`tools/release`](../tools/release/README.md)). Android only updates an app with
another one [signed with the same key](https://developer.android.com/studio/publish/app-signing),
which is not in the repository: the workflow takes it from its secrets. On a
computer without it, `./gradlew :app:assembleRelease` leaves an APK without a
signature; with `VRCAM_KEYSTORE`, `VRCAM_KEYSTORE_PASSWORD` and
`VRCAM_KEY_ALIAS` in the environment, it is signed.

The app updates itself from those releases (`Updates.kt`). A debug build can look
at another list, to try it: `am start … --es updates http://10.0.2.2:8000/releases.json`.
Google Play does not allow an app to update itself by other means: a version for
the store has to go without `Updates.kt` and its permission.

The app includes the library of ARCore, which brings two duties: the
[notice about its privacy](https://developers.google.com/ar/develop/privacy-requirements),
which is in the settings, and, on Google Play, what has to be declared in the
[data safety form](https://developers.google.com/ar/develop/play-safety-label).
The library itself is under
[terms of Google](https://github.com/google-ar/arcore-android-sdk/blob/main/LICENSE),
not under a free license. If that is a problem, `space/ArTracker.kt` is the only
file that uses it.

## How it is made

Kotlin and Compose, with one activity. `app/src/main/java/app/vrcam/phone/`:

| | |
| --- | --- |
| `Phone.kt` | Holds everything together: the link, the tracking, the image, what the screens show |
| `link/` | `Wire` the messages, `Secure` the encryption, `ClockSync` the two clocks, `Link` the connection |
| `space/` | Where the phone is. `Grip` says how it is held; `Lens` chooses a camera, `Feed` gets its images, `Exposure` its light, `Sensors` the motion sensors; `Slam` is the door to the engine, `Cloud` the points it holds on to, and `RoomTracker` uses it; `Survey` guides who learns a room; `ArTracker` is ARCore; `Tracker` chooses among all that, and `Fusion` carries the place to the present when it comes from ARCore or only from the sensors; `Steady` takes the shaking of the hand away; `Codes` reads the codes |
| `video/` | `H264` and `Decoder` decode with as little delay as the phone allows, `Portal` draws the image turned to where the phone is now, and `Stars` what is known of the room over what the camera of the phone sees, with the net that `Mesh` makes |
| `ui/` | The screens. The activity does not turn: `Upright` (`Style.kt`) turns what is read, and gives it a place taller or wider. `Steps` the ones of the beginning, `Camera` and `Knobs` the one of always, `Viewer` the photos, `Preferences` the settings |

The numbers of the camera (`Notation.kt`) are the ones of the prop:
`Assets/VRCam/Editor/VRCamSpec.cs`. A change there has to be made here.

The icons come from the ones of the prop: `tools/dev/make-android-icons.py`.

## Tests

`testDebugUnitTest` runs on the computer, without a phone. One of them, that
connects to the real companion, is skipped unless there is one waiting:

    # In companion/, with a configuration of its own, so that it does not
    # touch the one of the companion that is installed:
    cargo run --bin vrcam-companion-cli -- --config D:/somewhere/config.toml phone-sim 60
    cargo run --bin vrcam-companion-cli -- --config D:/somewhere/config.toml phone-code D:/somewhere/code.png 127.0.0.1

    # Here:
    VRCAM_CODE=D:/somewhere/code.png ./gradlew :app:testDebugUnitTest --tests '*CompanionTest*'

`phone-sim` opens a window with a small world that has the prop in phone mode.

### In the emulator

The whole app works in the emulator of Android with an x86_64 image and its
virtual room (`-camera-back virtualscene`): the motion sensors and the image
agree with each other. The code to connect goes on a wall of the room:

    vrcam-companion-cli … phone-code code.png 10.0.2.2
    emulator -avd NAME -camera-back virtualscene -virtualscene-poster wall=D:\path\code.png

`10.0.2.2` is the computer
[for the emulator](https://developer.android.com/studio/run/emulator-networking).
`adb emu automation play FILE` moves the phone as a recorded macro says, and
`adb emu physics record-gt NAME` keeps where it really was.

What it measures there is worse than with a phone: the images do not come at an
even pace and their times are off by some milliseconds, more with the computer
busy.

### Recording what a phone sees

In a debug build, the last setting keeps everything the engine is given in a
file, to go through it again on the computer. It can also be asked for on
opening:

    adb shell am start -n app.vrcam.phone/.MainActivity --ez record true
    adb pull /sdcard/Android/data/app.vrcam.phone/files/tapes

It has the images of the camera: who records decides whom to give it to. See
"Tapes" in `slam/README.md`.
