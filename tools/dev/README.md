# Development tools

They are not part of the package that is distributed. They live outside `Assets` so that Unity does not import them. What builds that package is in [`tools/release`](../release/README.md).

| File | What it is for |
| --- | --- |
| `unity-test.sh` | Tests the prop in Unity without a window, on a temporary copy of the project |
| `VRCamDevTest.cs` | The test itself. The script copies it to `Assets/VRCam/Editor/Dev` of the temporary copy |
| `VRCamPhoneTest.cs` | The one of phone mode, which can be run on its own |
| `VRCamScreenTest.cs` | The ones of the screen: its drawing, and what it answers to the pen. Each can be run on its own |
| `sync_meta.py` | Takes the Unity identifiers (`.meta`) of the real project to the copy. `unity-test.sh` uses it |
| `apply-generated.py` | Takes the prefab and the files the test generated in the copy to the real project |
| `make-android-icons.py` | Turns the icons of Lucide that the app for Android uses into its format |
| `phone-vectors.py` | Writes the messages and keys that both ends of the link with the phone are tested against. Needs `cryptography` |
| `make-labels.py` | Draws the texts of the screen, from the `strings.xml` of the app for Android and the Roboto font. Needs `uharfbuzz` and the font, which is not in the project: the script says where it is |
| `make-icons.py` | Draws the icons of the screen and of the expression menu, from the files of Lucide in `icons/lucide` and its own table |
| `check_dng.py` | Lists the tags of a DNG and checks that LibRaw opens it. Needs `numpy`, `tifffile` and `rawpy` |
| `vrchat_sim.py` | Simulated VRChat, to test the OSCQuery connection without opening the game. Needs `dnspython` |
| `oscquery_fallback_test.py` | Tests the fallback to the fixed port when OSCQuery does not answer |
| `installer_test.py` | Tests the installer with its test variant, without administrator rights |
| `openvr-mock/` | Simulated SteamVR, to test the haptics, the dashboard tab, the automatic sensor and the calibration of a phone without a headset |

Besides, `companion\target\release\vrcam-companion-cli.exe` is the console tool of the companion app: it is not distributed either.

## Languages

What the buyer sees is in English, Spanish and Japanese; code comments, these guides and the messages of the tests are in English only.

- **The console tool always writes in English**, and so does the app's log when the console tool prints it. Tests that read its output need nothing special.
- **`vrcam-companion.exe` follows the configuration** and, without one, the language of Windows. A test that reads its log has to put `[ui] language = "en"` in its configuration file; otherwise the phrases it looks for depend on the machine.
- The Japanese texts were not reviewed by a native speaker.

## Testing the prop

From Git Bash, at the root of the repository:

```
tools/dev/unity-test.sh
```

It needs Unity 2022.3.22f1 and Python. The first time it creates the copy of the project and imports the packages, which takes several minutes; the following runs take much less. The copy does not carry the MCP for Unity package.

The test builds the prefab, simulates frames with a clock of its own, saves images of the screen and of the readout pages, changes the sensor size, checks the animator (also on an avatar processed by VRCFury) and measures the impact on performance. For each of the three menu languages it also installs the prop on a test avatar the way the `Tools → Nitro Cam → Install…` window does, installs it again with another language, processes the avatar and checks that its menu has a single Nitro Cam entry with the texts of that language and the same parameters. The report and the images are left in the `testout` folder of the copy. The lines that start with `VRCAM:` are the result; a line with `WRONG` or `FAILED` is a failure.

`nographics` cannot be used if the images are wanted: without a graphics device Unity does not draw.

`unity-test.sh phone` runs only the test of phone mode (see [`docs/phone-link.md`](../../docs/phone-link.md)): the six parameters leave the camera where they say, for both hands and with a selfie, the stage stays in the world while the avatar walks away, and the strip of data tells the truth. Its report and images are in `testout-phone`. The images can then go through the reader of the companion app:

```
set VRCAM_UNITY_STRIP=FOLDER_OF_THE_COPY\testout-phone
cargo test --test phone_strip
```

Without that variable, `phone_strip` still runs the shader of the strip, with the software renderer of Windows, and reads what it draws. It does not need Unity.

`unity-test.sh screen` draws the screen by itself, with every dial, the settings, the messages and the stick, in the four ways of holding the phone, and leaves the images (`ui_*.png`) in `testout-screen`, at three pixels per dp: the size of a screenshot of a phone 1,080 pixels wide, to put them side by side. `unity-test.sh touch` moves a pen of its own over the animator: every control, every row of the settings, the dials from one end to the other, in every way of holding it, and what must not answer.

The parts can run at the same time, each on a copy of the project of its own: `VRCAM_TEST_PROJECT` says where it is.

What the test does not cover: the window itself (it would take the focus from whoever is using the computer) and how VRChat shows each language in its menu.

### Inside the game, without uploading anything

*Build & Test* of the VRChat SDK panel leaves a local avatar that only its owner sees, in the list *SDK Test Avatars* of the game ([documentation](https://creators.vrchat.com/avatars/)). It is the way to try a change of the prop where it counts.

A script that builds it with `VRC_SdkBuilder.RunExportAndTestAvatarBlueprint` has to do by itself what the panel does after VRCFury (`RegenerateAnimatorStateHashes`, in `VRCSdkControlPanelAvatarBuilder.cs`): the FX and Gesture layers of the descriptor take the mask of the first layer of their final controllers. Without that, an avatar whose FX layer had a mask of its own loads as if nothing were wrong: the parameters arrive and the materials change, but no object of the prop moves.

## Taking what was generated to the real project

The test generates `Assets/VRCam/Generated` and `Assets/VRCam/Prefabs` inside the copy. There are two ways to leave the real project the same:

- In Unity, **Tools → Nitro Cam → Rebuild prefab**.
- Without opening Unity:

  ```
  python tools/dev/apply-generated.py --dry-run
  python tools/dev/apply-generated.py
  ```

  It copies what is new and what changed, and deletes what the copy no longer has. First it checks that the identifiers of the shaders and of the scripts match on both sides; if they do not match it touches nothing, because the references would end up broken. That is why `unity-test.sh` starts by taking the identifiers of the real project to the copy (`sync_meta.py`). With `--dry-run` it only says what it would do.

A new hand-written file needs its `.meta` in the real project before the test runs, so that both sides have the same identifier: open the real project in Unity once, or write the `.meta` by hand.

## Testing the companion app

The basics:

```
cd companion
cargo test
cargo run --bin vrcam-companion-cli -- selftest
```

`selftest` opens a window that behaves like the prop and checks that the photo that was read is identical, bit for bit, to the original, and that the state the interface shows matches what was saved. After the first photo it changes the RAW folder, the way the user does it from the window, and reads the held photo again: it checks that each file ended up in the folder that was in force at that moment, that the developed photos stayed in `pictures` and that the choice was saved in a configuration file. Everything in a temporary folder. It ends with `SELF-TEST PASSED`.

Cautions the tests already respect and that are worth keeping:

- **Nothing leaves `127.0.0.1`.** With the default configuration the app uses mDNS on port 5353 of the network, and the first time Windows shows the firewall prompt ([Windows Firewall rules](https://learn.microsoft.com/en-us/windows/security/operating-system-security/network-security/windows-firewall/rules)). The tests use `mode = "fixed"` or the `VRCAM_MDNS_LOOPBACK` variable.
- **The start with Windows is tested in keys of its own** (`HKCU\Software\VRCamCompanionTest-…`, which the test deletes at the end), never in the real `Run` key.
- **The user's configuration is not touched.** The tests always pass `--config` with a file of their own: without that option the app would read and write the one in `%APPDATA%\VRCam Companion`.
- **The real installer is not run in the tests.** That is what its test variant is for (see "The installer").
- **One app at a time.** `vrcam-companion.exe` keeps a single copy open: a second one hands over to the first and exits. Two tests that open it cannot run at the same time.

### The look of the interface

```
cargo run --bin vrcam-companion-cli -- ui-test FOLDER
```

It saves the interface as PNG in five states (`sample`, with data; `idle`, with the sensor line and the start with Windows checkbox; `starting`, just opened, with another folder for the RAW files and the pointer over *Change…*; `busy`, with the fixed port in use by another program; and `error`), in the three languages, at the scale of the window and at that of the SteamVR tab, and says how long each drawing takes. The files are called `vrcam-ui-<language>-<state>-x<scale>.png`. It is the way to see whether a text fits: the layout is fixed and a text that is too long is cut with "…".

The dialog to choose the RAW folder has no automatic test: it is a Windows window that would take the focus from whoever is using the computer. It is tested by hand with *Change…*. The same goes for the language submenu of the tray icon.

### The window against a simulated prop

With a configuration that points to the simulated prop (the `prop-sim` command prints the keys that are needed, among them `mode = "fixed"`):

```
vrcam-companion.exe --config sim.toml --no-activate --exit-after 15
vrcam-companion-cli.exe prop-sim 10
```

The simulated prop "presses the trigger" at 0.7 seconds and then serves the held photo, so it also answers the *Read held photo* button.

Two options of `vrcam-companion.exe` exist only for these tests: `--no-activate` shows the window without taking the focus from the one in use, and `--exit-after N` closes the app after `N` seconds.

With `[output] dir` pointing to a work folder, the DNG and the depth have to appear in `raws\YYYY-MM` and the developed photo, with the same name, in `pictures\YYYY-MM`.

### The phone as the camera

Everything about the phone can be tried without VRChat, without a headset and without a phone:

```
cargo run --bin vrcam-companion-cli -- --config sim.toml phone-sim 60
cargo run --bin vrcam-companion-cli -- --config sim.toml phone-code code.png 127.0.0.1
```

`phone-sim` opens a window with a small world where the prop is in phone mode: the camera goes where the parameters say, the window carries the strip and the image as the real shader draws them, and a shot gives the pages of a photo of that world. The app runs in the same process. `phone-code` saves the code to connect as an image, for whoever takes the place of the phone: the test of the app for Android (`VRCAM_CODE`) or the emulator (see [`android/README.md`](../../android/README.md)). It has the key: it is for a configuration of the tests, never for the one of the installed app.

`sim.toml` has `mode = "fixed"` and ports of its own, and `[phone] listen` with a port that the installed app does not use.

`cargo test` does the same at a smaller scale, with a phone written in the test: the link, the encryption, the calibration, the encoder and how many images are let go. Two tests are only run when asked for:

```
cargo test --lib a_phone_is_the_camera -- --ignored          # everything together, in a window, for half a minute
set VRCAM_OPENVR_DLL=OUTPUT_FOLDER\openvr_api.dll
cargo test --lib simulated_steamvr -- --ignored              # reads the poses of the simulated SteamVR
```

With the simulated SteamVR, the headset is where `phone-sim` says at every moment, and the right controller goes where the file of `VRCAM_MOCK_PATH` says: with the path of the phone in it, as if they were held together, the whole calibration can be done.

The messages and the keys of the link are checked against `android/app/src/test/resources/`, which `phone-vectors.py` writes: a third implementation, so that both ends cannot be wrong in the same way.

### Timing the decoder

How long the decoder of a phone takes, with images encoded as the companion does. It runs
from `adb`, without the app and with the screen off:

```
set VRCAM_STREAM=stream.bin
cargo test --lib a_stream -- --ignored
javac --release 11 -cp ANDROID_JAR -d OUT tools/dev/DecoderTimes.java
java -cp D8_JAR com.android.tools.r8.D8 --min-api 30 --lib ANDROID_JAR --output OUT OUT/*.class
adb push OUT/classes.dex /data/local/tmp/times.dex
adb push stream.bin /data/local/tmp/stream.bin
adb shell CLASSPATH=/data/local/tmp/times.dex app_process / DecoderTimes /data/local/tmp/stream.bin
```

### The installer

The real installer asks for administrator rights, copies to "Program Files" and changes the Windows firewall, so it cannot be run in an automatic test. To test its logic there is a variant that does the same steps without asking for rights or changing the machine:

```
powershell -File companion\installer\build.ps1 -DevTest
python tools/dev/installer_test.py companion\installer\dist\VRCamCompanion-Setup-<version>-devtest.exe companion\target\release\vrcam-companion.exe WORK_FOLDER
```

The variant (the `!ifdef DEV_TEST` block of `vrcam-companion.nsi`) installs in the folder given with `/D=`, records in `HKCU\Software\VRCamCompanionInstallerTest` (the test deletes that key at the end), leaves the shortcut in the installation folder and, instead of `netsh` and `regsvr32`, runs the commands of the `VRCAM_TEST_NETSH` and `VRCAM_TEST_REGSVR32` environment variables: a program that writes down the arguments it receives. Everything runs with `/S`, without opening windows ([options of an NSIS installer](https://nsis.sourceforge.io/Docs/Chapter3.html)).

The test makes 35 checks:

- **New installation, in Japanese** (`/LANG=ja`): the files, the data it records, the language it leaves for the app and the commands for `netsh`, with their exact arguments (it removes the previous rules and adds the new ones) and for `regsvr32`, which adds the virtual camera.
- **Update with the app open**, and with the library of the virtual camera open in another program, which goes on with the one it had: the installer asks it to close with the `VRCamCompanion.Quit` window message, replaces it, does not duplicate the rules and keeps the language of the previous installation.
- **Uninstallation with the app open**: nothing is left in the folder, the virtual camera, the rules, the language record and the start with Windows entry of that installation are removed, and the configuration stays as it was.
- **A start entry of another copy** of the app: it stays as it was.
- **A `netsh` that fails**: the installation finishes anyway.
- **Language**: without `/LANG` it records one of the three, and `/LANG=es` changes the one of an installation.

The class of the window, the closing message and the name of the start entry are repeated in `vrcam-companion.nsi` and in the code (`gui.rs`, `autostart.rs`); the registry key and value of the language, in `vrcam-companion.nsi` and `i18n.rs`. If they change on one side, this test fails.

What it does not cover: that the real `netsh` accepts the rules and the real `regsvr32` adds the camera, the copy to "Program Files", the list of installed apps, the warnings of Windows about an unsigned installer, and the pages of the installer in each language, starting with the language dialog, which a silent installation does not show. For that the real installer has to be run.

### The OSCQuery connection against a simulated VRChat

`vrchat_sim.py` does what VRChat does towards an OSCQuery application: it announces itself over mDNS as `VRChat-Client-XXXXXX`, applies to each answer the discovery rule of the [reference library](https://github.com/vrchat-community/vrc-oscquery-lib) (`Zeroconf/MeaModDiscovery.cs`), asks for `HOST_INFO` and the tree over HTTP, sends OSC to the announced port and serves its own tree with the values of the prop's parameters. It builds and reads the messages with dnspython, which shares no code with the app.

Everything happens on `127.0.0.1` and on a test mDNS port. The development builds of the app (`cargo build`, without `--release`) use that port when the `VRCAM_MDNS_LOOPBACK` variable exists; the release build does not look at the variable.

```
python tools/dev/vrchat_sim.py --mdns-port 25412 --seconds 22 --expect-sensor 3 --expect-goodbye
set VRCAM_MDNS_LOOPBACK=25412
companion\target\debug\vrcam-companion.exe --config auto.toml --hidden --exit-after 16
```

`auto.toml` carries `mode = "auto"`, a `listen` and a `send` where nobody listens (that way, what reaches the simulator has to have gone out to the port it announced) and a `window_title` that does not exist. `--expect-sensor 3` also demands that the app proposes sensor 3, which is what corresponds to the 2016 × 2240 pixels per eye of the simulated SteamVR. The simulator ends with a list of `OK` or `FAIL` checks and with code 0 if all of them passed.

It is worth running it in both orders: the simulator first and the app afterwards, and the other way round.

What the simulator cannot tell is whether the real VRChat behaves like the reference library.

### The fallback to the fixed port

```
python tools/dev/oscquery_fallback_test.py companion\target\debug WORK_FOLDER
```

It starts the app with no VRChat answering over OSCQuery, with the window of the simulated prop standing in for the window of the game. It checks that the fixed port stays free during the timeout, that the app opens it when the timeout is over, that it receives through it and that it releases it when a message arrives on its own port. It takes about two minutes, because the timeout is 90 seconds. It reads the app's log, so its configuration asks for English.

### The tab against a simulated SteamVR

`openvr-mock/openvr_mock.c` is a library that takes the place of `openvr_api.dll`. It is compiled against the official header [`openvr_capi.h`](https://github.com/ValveSoftware/openvr/blob/v1.23.7/headers/openvr_capi.h) of OpenVR 1.23.7, which is not in the repository: it has to be downloaded to a separate folder. It builds the function tables by name, while the app uses them by position; if a position or a signature did not match the header, the test would fail visibly.

It needs the C++ tools of Visual Studio:

```
tools\dev\openvr-mock\build.cmd HEADER_FOLDER OUTPUT_FOLDER
```

The development builds of the app use that library when the `VRCAM_OPENVR_DLL` environment variable points to it. The release build does not look at the variable.

| Variable | Effect |
| --- | --- |
| `VRCAM_OPENVR_DLL` | Path of the simulated library |
| `VRCAM_MOCK_DIR` | Folder where `mock.log` and the images the tab received are left (headerless RGBA) |
| `VRCAM_MOCK_EYE` | Pixels per eye the simulated SteamVR reports, as `WIDTHxHEIGHT` (`2016x2240` by default) |
| `VRCAM_MOCK_PATH` | File that says where the right controller is: a line for each moment, with the seconds, the place and the rotation as a quaternion (`t x y z qx qy qz qw`), in OpenVR's axes. It starts when the file appears, and again when another one takes its place. Without it, the controller sways |
| `VRCAM_MOCK_CLICK_AT` | Second at which the pointer presses *Read held photo* and then *Test haptics* (2 by default; `-1` skips it) |
| `VRCAM_MOCK_FAIL_AT` | Second at which SteamVR reports that it could not load the image (5 by default; `-1` skips it) |
| `VRCAM_MOCK_QUIT_AT` | Second at which SteamVR reports that it is closing (8 by default; `-1` skips it) |

The constants `UI_WIDTH`, `UI_HEIGHT` and `BUTTON_*` of `openvr_mock.c` repeat the size of the interface and the center of the buttons of `companion/src/ui.rs`. If the interface changes size or the buttons move, they have to be updated and the library built again: otherwise the simulated pointer presses outside the buttons and the app's log does not show "Haptics test sent" ("Prueba de vibración enviada" if the app runs in Spanish).

The script checks the connection as a background application, the creation of the tab, the icon, the image, the resolution per eye, the click with the pointer on two buttons, the haptics only on the connected controller, the retry with a smaller image, and that the app releases the connection and stays open when SteamVR closes. The lines with `ERROR` in `mock.log` mark what did not go as expected.

With `[haptics] enabled = false` and `[steamvr] panel = false`, the app connects anyway if `[sensor] auto` is on: `mock.log` has to show `GetRecommendedRenderTargetSize` and not `CreateDashboardOverlay`.

What the simulator cannot tell is how the real SteamVR behaves: whether it shows the tab of a background application, what image size it accepts, whether it closes the process on exit or what resolution it reports when VRChat has a multiplier of its own. That is left for the test with the headset (see "Unverified" in [`companion/README.md`](../../companion/README.md)).
