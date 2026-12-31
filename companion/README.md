# Nitro Cam Companion

Windows app that accompanies the **Nitro Cam** prop of VRChat. It does five things an avatar cannot do on its own:

- **It saves the photos** of the prop as 16-bit linear DNG, with a depth map, exposure data and the world where they were taken.
- **It makes the controller vibrate** when focusing and when shooting.
- **It chooses the sensor size** of the prop from the resolution SteamVR renders each eye with.
- **It lets an Android phone be the camera**: where the phone is in the room, the camera is in the world, and what the camera sees is on the screen of the phone. The app of the phone is in [`android/`](../android/README.md).
- **It shows what the camera sees as one more camera of the PC**, for OBS and any other program that uses cameras.

It stays open while playing and can be looked at in two ways:

- **On the desktop**: a window with the state, the last photo and the log, and an icon in the system tray.
- **Inside virtual reality**: the same interface as a tab of the SteamVR dashboard, used with the pointer of the controller.

It does not modify the game or read its memory. It uses five paths: OSC, OSCQuery (so that VRChat finds it without depending on a shared port), the window capture of Windows, the VRChat log file (read only) and OpenVR. With a phone there is one more, the local network, and it is closed until somebody connects one.

This file is the reference for whoever builds or maintains the app, in English. The guide for whoever uses it is in [English](../Assets/VRCam/README.md), [Spanish](../Assets/VRCam/README.es.md) and [Japanese](../Assets/VRCam/README.ja.md).

> Status: it builds without warnings and passes its tests on this computer: 169 automatic tests, an end-to-end self-test without VRChat, the window reading photos from a simulated prop, the virtual camera in OBS with a simulated game, the OSCQuery connection against a simulated VRChat, the tab against a simulated SteamVR, the link with the phone against a simulated game, and the installer in its test variant. The real installer has been run on the author's computer, and the app has been used with VRChat since. The "Unverified" section was written before that and has not been gone through entry by entry: an entry there may already be settled.

## Requirements

- Windows 10 or 11. Tested only on Windows 11. The capture uses `Windows.Graphics.Capture` ([Microsoft documentation](https://learn.microsoft.com/en-us/windows/uwp/audio-video-camera/screen-capture)).
- VRChat with OSC enabled: action menu → Options → OSC → Enabled ([OSC Overview](https://docs.vrchat.com/docs/osc-overview)).
- SteamVR, only for the haptics, the tab and the automatic choice of the sensor. Without SteamVR the app still saves photos.
- To build: Rust 1.88 or later. It is the minimum version the dependencies declare (`libloading`, according to `cargo metadata`); here it was built with 1.99.1.

## Building

```
cargo build --release
```

Two executables are left in `target\release`. **The buyer is given the installer, which carries only the first one.**

| Executable | What it is for |
| --- | --- |
| `vrcam-companion.exe` | The app: window, tray icon and SteamVR tab. It opens no console. It is all that is needed to use the prop |
| `vrcam-companion-cli.exe` | Development tool: console commands for diagnostics and tests. It is not distributed, and it always writes in English |

Both carry the app's icon and its version data embedded (`build.rs`). That needs the resource compiler of the Windows SDK (`rc.exe`), which comes with the C++ tools of Visual Studio; if it is missing, the build says so and the executables are left without an icon. The icon comes from the drawing in `ui.rs`: if it changes, it is regenerated with `vrcam-companion-cli icon assets\vrcam-companion.ico`.

### The installer

```
powershell -File installer\build.ps1 -Publisher "WHO PUBLISHES THE APP"
```

It builds the release version and assembles `installer\dist\VRCamCompanion-Setup-<version>.exe` with [NSIS](https://nsis.sourceforge.io/Main_Page) 3. At the end it prints the SHA-256 of the installer.

- `-Publisher` is who publishes the app: it appears in the list of installed apps and in the installer's data. **It is not decided yet**; without it, those fields are left empty.
- `-SkipBuild` uses the executable and the library of the virtual camera already in `target\release`.
- `-DevTest` builds the test variant, `…-devtest.exe` (see [`tools/dev/README.md`](../tools/dev/README.md)). It is not for delivery.
- If PowerShell does not allow running scripts because of its execution policy ([about_Execution_Policies](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_execution_policies)), one can be given for that single run: `powershell -ExecutionPolicy Bypass -File installer\build.ps1`.

The script looks for `makensis.exe` in the `MAKENSIS` environment variable, in the `PATH`, in the usual NSIS installation and in `installer\.tools`. NSIS is not in the repository: it is installed with `winget install -e --id NSIS.NSIS` or the [official zip](https://nsis.sourceforge.io/Download) is unpacked into `installer\.tools`. Version 3.13 was used here.

About the NSIS license: its [license page](https://nsis.sourceforge.io/License) says "Permission is granted to anyone to use this software for any purpose, including commercial applications". The installer is compressed with zlib, which is the default method ([`SetCompressor`](https://nsis.sourceforge.io/Docs/Chapter4.html)) and whose module has that same zlib/libpng license; the LZMA module compresses more, but it is under the Common Public License 1.0 with an exception, and with an executable of less than 2 MB it is not needed.

## Installing

Run `VRCamCompanion-Setup-<version>.exe`. It asks for administrator rights and does this:

- **It asks for the language first**: English, Español or 日本語. The installer continues in that language and leaves it as the language of the app (see "Language").
- It copies the app to `C:\Program Files\Nitro Cam Companion` (the folder can be changed) and creates its shortcut in the Start menu. Its license and the ones of the libraries it carries go with it (`LICENSE.txt` and `THIRD-PARTY-NOTICES.txt`, which [`tools/release/licenses.py`](../tools/release/licenses.py) writes).
- It records it in the Windows list of installed apps, with its uninstaller.
- **It adds the Windows firewall rules** the app needs so that VRChat and a phone can find it. The details are below.
- **It adds the virtual camera** to the ones of Windows: `vrcam_camera.dll`, next to the app, registered with `regsvr32` for every user. It shows nothing until it is turned on in the app. If it cannot be added, the installation finishes anyway and says so.
- If the app is open (an update), it asks it to close before replacing it. An update goes to the same folder as the previous installation, also if it is one from when the app was called VRCam Companion: its shortcut and its firewall rules are replaced. A program that has the virtual camera open, such as OBS, does not have to be closed: it goes on with the library it had until it is opened again.

When it finishes it offers to open the app. It opens it through Explorer, so that it starts with the user of the session and not with the administrator rights of the installer.

**The firewall rules** only allow inbound traffic to `vrcam-companion.exe` from the local network (`LocalSubnet`), in every profile: `Nitro Cam Companion (mDNS)`, over UDP to port 5353, so that VRChat finds the app; and `Nitro Cam Companion (phone)`, over TCP and UDP to port 29570, for the phone. The port of the phone is closed while no phone may connect, whatever the rule says. If another port is chosen in the configuration, its rule has to be added by hand. The installer creates them with [`netsh advfirewall firewall add rule`](https://learn.microsoft.com/en-us/troubleshoot/windows-server/networking/netsh-advfirewall-firewall-control-firewall-behavior). The scope is the one that, on this computer, the "mDNS (UDP-In)" rule that comes with Windows has for the private and public profiles (queried with `Get-NetFirewallRule`). The descriptions of the rules are in English whatever the language of the installation. If one cannot be added, the installation finishes anyway and says so: in that case Windows asks the first time the app is opened.

**The uninstaller** (Windows Settings → Installed apps, or `uninstall.exe` in the app's folder) closes the app if it is open and removes the program, the shortcut, the virtual camera, the firewall rules, the language record and the start with Windows entry that points to that installation. **It touches neither the configuration nor the photos.** The start entry it removes is that of the user who uninstalls: if another user of the computer had enabled it, it is left pointing to a program that no longer exists until that user disables it from Windows.

Command line options. `/S` and `/D` are those of NSIS ([documentation](https://nsis.sourceforge.io/Docs/Chapter3.html)); `/LANG` is this installer's own:

| Option | Effect |
| --- | --- |
| `/S` | Installs or uninstalls without showing windows |
| `/RELAUNCH` | With `/S`, opens the app at the end. It is how the app updates itself |
| `/LANG=en`, `/LANG=es`, `/LANG=ja` | Chooses the language without showing the dialog. It is what a silent installation needs to choose one |
| `/D=PATH` | Chooses the installation folder. It has to be the last option and takes no quotes |

A silent installation without `/LANG` keeps the language of the previous installation, if there was one; otherwise NSIS chooses among the three from the language of Windows. Which rule it follows was not found in its documentation, so `/LANG` is the way to be sure.

**The installer is not signed.** Windows will warn about it in two ways:

- The request for administrator rights comes with a yellow background and an unverified publisher. According to Microsoft, that background means "the application is unsigned or signed but isn't trusted" ([how User Account Control works](https://learn.microsoft.com/en-us/windows/security/application-security/application-control/user-account-control/how-it-works)).
- SmartScreen checks downloaded programs and their signature; if they have no reputation, "the item is marked as a higher risk and presents a warning to the user" ([Microsoft Defender SmartScreen](https://learn.microsoft.com/en-us/windows/security/operating-system-security/virus-and-threat-protection/microsoft-defender-smartscreen/)).

The way to avoid both warnings is to sign the installer and the executable with a code signing certificate, which has to be bought and renewed. It is a pending decision; meanwhile it is worth telling the buyer that the warning is to be expected and publishing the SHA-256 of the installer next to the download.

**Without the installer.** `vrcam-companion.exe` also works on its own, copied to any folder. In that case there is no virtual camera and nobody adds the firewall rules, and the first time Windows may ask whether the app is allowed to communicate over the network: it has to be allowed on private networks. Its language is the one of Windows, until another one is chosen from the tray icon.

## Use

1. Open **Nitro Cam Companion** from the Start menu. It does not matter whether it is opened before or after VRChat or SteamVR: it detects them when they appear.
2. Open VRChat with the avatar that carries the prop and turn the camera on from the expression menu.
3. Shoot. The app reads the image and saves it in `Pictures\Nitro Cam`.

### Language

The app is in English, Spanish and Japanese. Which one it uses is decided in this order:

1. `[ui] language` in the configuration, when it is `"en"`, `"es"` or `"ja"`. It is what the *Language* submenu of the tray icon writes; the change applies at once, without restarting.
2. With `"auto"` (the default), the language chosen in the installer. The installer leaves it in the registry, in the `Language` value of `HKLM\Software\VRCam Companion`.
3. Without an installation, the display language of Windows, if it is one of the three.
4. English.

So a language chosen from the tray icon wins over the installer's: installing again with another language does not change it. To go back to following the installer, put `language = "auto"` in the configuration.

The window and the SteamVR tab use Segoe UI for English and Spanish and Yu Gothic UI for Japanese. Microsoft lists Yu Gothic UI among the fonts of [Windows 10](https://learn.microsoft.com/en-us/typography/fonts/windows_10_font_list) and of [Windows 11](https://learn.microsoft.com/en-us/typography/fonts/windows_11_font_list), outside the optional "Japanese Supplemental Fonts" package; the Windows 10 page warns that not every desktop font is in the non-desktop editions.

The console tool and the log it prints are always in English.

### Where the photos go

Each shot leaves up to three files, spread over two folders. Inside each one there is a subfolder per month (`YYYY-MM`).

| File | Folder | Content |
| --- | --- | --- |
| `NitroCam_<date>_<width>x<height>.dng` | `Pictures\Nitro Cam\raws` | The RAW: 16-bit linear raw image, with Exif, XMP and the depth embedded |
| `NitroCam_<date>_<width>x<height>_depth.png` | `Pictures\Nitro Cam\raws` | Depth as a 16-bit PNG (optional, `depth_png`) |
| `NitroCam_<date>_<width>x<height>.png` | `Pictures\Nitro Cam\pictures` | The developed photo, as an 8-bit PNG (optional, `picture_png`) |

The developed photo and its RAW carry the same name, so one is found from the other.

**The RAW folder can be changed**, for example to another disk: the *Change…* button of the window, or *Choose RAW folder…* in the menu of the tray icon. The Windows folder dialog opens.

- It applies from the next photo, without restarting the app, and it is saved in the configuration (`[output] raw_dir`).
- The photos that were already saved are not moved.
- Before accepting it, the app checks that it can write in that folder. If it cannot, it says so and goes on with the previous one.
- Choosing `Pictures\Nitro Cam\raws` again goes back to the default.

The developed photos always go to `pictures`, inside the Nitro Cam folder. That folder is changed with `[output] dir` in the configuration.

### A phone as the camera

It takes the app for Android ([`android/`](../android/README.md)), the phone and the computer on the same local network, and an avatar with a Nitro Cam that has phone mode.

1. *Connect phone…*, in the window or in the menu of the tray icon, shows a code on the monitor. It is read once, with the app of the phone. From then on both find each other by themselves, also after restarting.
2. The first time in a room, the app of the phone learns it: some twenty seconds of looking around.
3. The phone and a controller are held together and moved for a few seconds. That tells the companion where the room of the phone is for the headset, and it is kept: the next day there is nothing to do. The companion can also learn where the code on the monitor is: if the phone has to learn the room again, looking at that code is enough.
4. The camera follows the phone. Everything the screen of the prop has is on the phone, which also shoots and receives the photos.

What is worth knowing:

- **The window of VRChat cannot be minimized** while a phone is the camera: the image comes from there. It can be behind other windows. While the phone has the camera, that window shows what the camera sees and not the game; the headset does not change.
- **The link is off until somebody connects a phone.** *Forget* turns it off again and changes the key: the phones that were paired cannot connect any more.
- The code of the first step has the key: whoever photographs it can move the camera and see what it sees, from the local network. The one on the monitor to place the phone has nothing secret.
- One phone at a time: the last one that connects stays.
- Without a headset, or without having placed the phone, the camera starts in front of the avatar and the movement of the phone is added from there.
- If the headset is centered again while the phone is in use, the phone goes along. If it was done with the phone off, it has to be placed again: the app of the phone says that it was placed as the last time, so that one knows where to look if something is off.
- The others see the prop where it was: in the hand. The parameters of phone mode are local.
- The companion can also tell another program where the phone is, such as [Virtual Motion Tracker](https://gpsnmeajp.github.io/VirtualMotionTrackerDocument/api/), which makes a tracker of SteamVR of it. See `[phone] share_to`.

How it works inside is in [`docs/phone-link.md`](../docs/phone-link.md).

### The virtual camera

What the camera sees, in OBS or in any other program that uses cameras: a stream, a recording, a call.

1. *Turn on*, in the row *Virtual camera* of the window, or *Virtual camera for OBS* in the menu of the tray icon. It is remembered.
2. In OBS: *Sources → + → Video Capture Device*, and *Nitro Cam* as the device.
3. The camera of the avatar has to be on. While some program uses the virtual camera, the app turns on the *Desktop view* of the prop by itself, and turns it off when nobody does. If it is turned off by hand meanwhile, that is respected.

What is worth knowing:

- **The window of VRChat cannot be minimized**: the picture comes from there. It can be behind other windows, OBS included. That window shows what the camera sees and not the game; the headset does not change.
- With a phone as the camera it works the same, and the picture has the detail of the one of the phone: at most 1080 × 720, enlarged. With the camera in the hand of the avatar it is as large as it fits in the window of VRChat.
- The picture is 1620 × 1080 at 60 a second, 3:2 as the photos. A camera held standing up is seen upright, in the middle. A selfie is not mirrored, as in the photos.
- While a photo is read from the window, the last picture stays.
- When there is nothing to show, the picture says why: VRChat is closed or minimized, or the camera is off.
- Nothing is captured while no program uses it.
- **Only programs of 64 bits have it**, as OBS is, and not the ones that only look for cameras through Media Foundation, such as the Camera app of Windows: it is a DirectShow camera. That is what OBS uses for its own ([source](https://github.com/obsproject/obs-studio/tree/master/plugins/win-dshow/virtualcam-module)), and what works on Windows 10 too: the newer way, [`MFCreateVirtualCamera`](https://learn.microsoft.com/en-us/windows/win32/api/mfvirtualcamera/nf-mfvirtualcamera-mfcreatevirtualcamera), needs Windows 11.

### The window

- **Status**: three indicators.
  - *VRChat*: whether the window of the game is open and which way the messages arrive: through OSCQuery or through port 9001. In yellow, "Open · no OSC messages yet"; in red, "OSC port 9001 busy" when the fixed port was needed and another program has it.
  - *Camera*: whether the prop was detected on the avatar and whether it is on.
  - *SteamVR*: connected, closed or disabled.
- **Last photo**: thumbnail, exposure data and file name. While there is no activity, the sensor in use is shown below: "Sensor: 2700 × 1800, from the headset", "…, set in the menu" or "…, default".
- **Buttons**: *Photo folder* (opens the one of the developed photos), *Open last photo*, *Read held photo* (reads again the photo the prop keeps, in case a readout failed) and *Test haptics*.
- **RAW folder**: the folder in use, with *Open* and *Change…*.
- **Phone as camera**: whether a phone is connected and what it is doing, with *Connect phone…* and *Forget*.
- **Virtual camera**: whether it is on, whether some program is using it and, if it shows nothing, why. With *Turn on* and *Turn off*.
- **Start with Windows**: checkbox at the top right. See below.
- **Log**: the last lines of activity.

The camera shows as detected when some `VRCam/...` parameter of the avatar arrives. VRChat sends the parameters when they change ([OSC Avatar Parameters](https://docs.vrchat.com/docs/osc-avatar-parameters)), so the indicator may take until the first use of the prop. Through OSCQuery the app also asks for the current values when it connects and after each change of avatar.

### Open in the background

- Closing the window with the X does **not** close the app: it stays in the system tray and keeps saving photos. The first time it says so with a notification.
- To bring it back: click the tray icon, or run `vrcam-companion.exe` again (a second copy is not opened; the one that was there appears).
- To close it completely: right click on the tray icon → *Quit*.
- With `close_to_tray = false` in the configuration, the X closes the app.

The menu of the tray icon also has *Open photo folder*, *Open RAW folder*, *Choose RAW folder…*, *Connect phone as camera…*, *Virtual camera for OBS*, *Start with Windows*, *Language* and *Open configuration*.

### Start with Windows

It is optional and comes disabled. It is enabled with the checkbox of the window or from the tray menu. With the option on, when the session starts the app starts directly in the tray, without showing the window.

- The option saves a command in the user's `Run` key (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), which Windows runs at each sign-in ([Run and RunOnce Registry Keys](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys)). It asks for no administrator rights and installs no services. Disabling it deletes that command.
- If the program's folder is moved, the app corrects the command the next time it is opened.
- According to that same page, the command cannot be longer than 260 characters. If the program's path is so long that it exceeds it, the app does not save it and says so in the log: the folder has to be moved to a shorter path.
- Windows does not guarantee when it runs those commands and can delay them (same page), so the app may take a while to appear after signing in.
- The entry can also be disabled from Task Manager or Windows Settings. The checkbox shows the real state, and checking it again from the app enables it again.

### Updates

The app looks for new versions of itself on starting and every six hours, in the releases of the repository on GitHub whose tag starts with `companion-v`. The installer is downloaded to `%LOCALAPPDATA%\VRCam Companion\updates` and checked against the SHA-256 GitHub publishes for it. Then the tray says so once; clicking the notice, or *Install version…* in the menu of the icon, asks and installs it. Windows asks for administrator rights, the installer runs without windows (`/S /RELAUNCH`) and opens the app again. The language, the configuration and the photos stay as they were.

*Check for updates*, in the same menu, looks at once. `[updates] check = false` turns off looking by itself. The app sends nothing but the request to GitHub.

GitHub is asked without identifying anybody, which is enough with a public repository. To try it with a private copy, start the app with `VRCAM_GITHUB_TOKEN` in its environment: a token that can read the repository. It is only sent to `api.github.com`.

### Inside virtual reality

With SteamVR open, the app adds a **Nitro Cam** tab to the dashboard. The dashboard is opened with the system button of the controller ([Valve's announcement](https://steamcommunity.com/games/358720/announcements/detail/88169874217427067); the exact button depends on the controller). The tab shows the same as the window and the buttons answer to the pointer.

*Photo folder*, *Open* and *Open last photo* open Explorer on the desktop, not inside the headset. *Change…* also shows its dialog on the desktop: the headset has to be taken off, or the desktop view of SteamVR used, to choose the folder.

### Options of `vrcam-companion.exe`

| Option | Effect |
| --- | --- |
| `--config PATH` | Uses another configuration file |
| `--hidden` | Starts without showing the window, only with the tray icon. It is what the start with Windows uses |

## Configuration

Optional: without a file, the app uses the defaults. The file is `vrcam-companion.toml` and it is read at startup. It is in the user's data folder, `%APPDATA%\VRCam Companion`, because an app installed in "Program Files" cannot write next to its executable. If there is a file with that name next to the executable, that one rules: it serves to carry the app in a loose folder, with its configuration.

To create or change it: right click on the tray icon → *Open configuration*. If the file does not exist, the app creates it with every key commented out, in the language in use, and opens it in Notepad. **Changes made by hand apply from the next start.** The RAW folder and the language are the exceptions: they are chosen from the app, which applies them at once and saves them in the file without touching the rest.

The file has to be UTF-8. If it exists and cannot be read, the app stops with a message instead of going on with the defaults.

Main keys:

- `[ui] language`: `"auto"` (default), `"en"`, `"es"` or `"ja"`. See "Language".
- `[osc] mode`: how it connects to VRChat. `"auto"` (default): through OSCQuery and, if VRChat does not answer, also through the fixed port. `"oscquery"`: only through OSCQuery. `"fixed"`: only through the fixed port, as before OSCQuery.
- `[osc] listen / send`: the fixed port. VRChat sends to 9001 and listens on 9000 by default ([OSC Overview](https://docs.vrchat.com/docs/osc-overview)). With OSCQuery, the messages for VRChat go to the port the game announces.
- `[sensor] auto`: chooses the sensor size from the headset (default, yes).
- `[sensor] max`: the largest size it can choose, from 1 to 5 (default, 5).
- `[output] dir`: Nitro Cam folder. Empty means `Pictures\Nitro Cam`, or `Pictures\VRCam` if it is already there from when the app had that name. The developed photos go to its `pictures` subfolder, and the diagnostic captures, to `diagnostics`.
- `[output] raw_dir`: RAW folder. Empty means the `raws` subfolder of the Nitro Cam folder. It is the one chosen from the app.
- `[output] depth_png / picture_png`: also save the depth and the developed photo (default, yes).
- `[haptics] enabled / strength / hand`: `hand = "auto"` follows the left-handed mode of the prop.
- `[capture] route`: `"window"`, `"photo"` or `"auto"` (window first; if the page does not appear, VRChat camera).
- `[capture] photo_trigger`: argument that goes with `/usercamera/Capture` (`"none"`, `"true"` or `"int"`).
- `[capture] photo_set_mode`: sends `/usercamera/Mode 1` before triggering the VRChat camera.
- `[window] close_to_tray`: when the window is closed, the app stays in the tray (default, yes).
- `[window] start_hidden`: starts without showing the window (default, no).
- `[steamvr] panel`: shows the tab in the SteamVR dashboard (default, yes).
- `[steamvr] panel_width_m`: width of the tab inside the headset, in meters (default, 2).
- `[updates] check`: looks for new versions by itself (default, yes).
- `[phone] enabled`: whether a phone may connect. *Connect phone…* turns it on and *Forget* off (default, no).
- `[phone] listen`: address and port the phone connects to, over TCP and UDP (default, `0.0.0.0:29570`).
- `[phone] bitrate_mbps`: quality of the image on the phone, from 3 to 80 megabits per second (default, 20). With a slow network it goes down by itself.
- `[phone] share_to`: `IP:port` of another program that wants to know where the phone is, over OSC. Empty means nobody (default).
- `[phone] share_as`: `"vmt"` for Virtual Motion Tracker (default) or `"pose"`: `/vrcam/phone/pose` with the place and the rotation, in Unity's axes.
- `[phone] share_index`: number of the tracker in Virtual Motion Tracker, from 0 to 57 (default, 0).
- `[virtual_camera] enabled`: whether the PC has the virtual camera. The button of the window turns it on and off (default, no).

The app connects to SteamVR as long as it is needed for the haptics, the tab, the automatic sensor or a phone. With `[haptics] enabled = false`, `[steamvr] panel = false`, `[sensor] auto = false` and no phone it does not connect.

Next to the configuration, `vrcam-phone.json` keeps the key of the phones, encrypted by Windows for that user ([DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)), and where the phone and the code of the monitor are in the room of SteamVR.

## How it works

The prop develops the photo inside the avatar and holds it. To get it out of the game it draws it in parts ("pages") and the app captures them:

1. The app announces that it is present (`VRCam/Link`) and listens to `VRCam/Half`, `VRCam/AFLock` and `VRCam/Full` for the haptics. Avatar parameters travel through `/avatar/parameters/<name>` ([OSC Avatar Parameters](https://docs.vrchat.com/docs/osc-avatar-parameters)).
2. After a shot it asks for a page with `VRCam/Page`, waits to see it and asks for the next one. Each page brings a header with a checksum and a calibration ramp that proves the bytes arrived unaltered. It depends neither on fixed timings nor on the frame rate.
3. A photo is 3 pages per tile: high 8 bits of the color, low 8 bits and depth. With a 1920 × 1080 window that is 12 pages with the 2160 × 1440 sensor and 18 with the 3240 × 2160 one (measured in the Unity test of the prop).

There are two routes to capture the pages:

- **Window** (`route = "window"`): the prop draws the page on the desktop window of VRChat and the app captures it with the Windows API. While the readout lasts, the desktop window shows data instead of the image of the game. The design expects the VR headset not to change, but that is left to check in the game.
- **Photo** (`route = "photo"`): the prop draws the page inside the VRChat camera; the app asks it for a photo over OSC and reads the PNG from `Pictures\VRChat`. The `/usercamera/...` addresses appear in the [release notes of version 2025.3.3](https://docs.vrchat.com/docs/vrchat-202533-openbeta). The VRChat camera has to be open: according to an [open request in the VRChat forum](https://feedback.vrchat.com/feature-requests/p/1707add-an-action-to-launch-the-camera-on-the-osc-endpoint), it cannot be opened over OSC.

The world and the instance come from the VRChat log (`AppData\LocalLow\VRChat\VRChat\output_log_*.txt`), which is only read.

### The connection to VRChat

VRChat sends its OSC messages to a single fixed port, 9001, and on Windows that port can be used by one program at a time. Whoever already uses another OSC application (face tracking, heart rate monitor, sleep control) has it taken. That is why the app uses **OSCQuery** ([VRChat documentation](https://docs.vrchat.com/docs/oscquery), [protocol wiki](https://github.com/vrchat-community/osc/wiki/OSCQuery)): it opens a port of its own, announces itself on the local network and VRChat sends it a copy of its messages there.

What it does, concretely:

- It opens an OSC port of its own on `127.0.0.1`, chosen by Windows.
- It announces itself over mDNS (UDP port 5353) with the `_oscjson._tcp` and `_osc._udp` services, under a `VRCam-XXXXXX` name that changes at each start, and announces the removal on exit.
- It serves on `127.0.0.1` a minimal HTTP server that delivers what the protocol asks for: `HOST_INFO`, with the OSC port, and a tree with `/avatar`, which is what makes VRChat send `/avatar/change` and the parameters of the avatar.
- It looks for the VRChat service (`VRChat-Client-…`). From there it gets which port to send to, and asks it over HTTP for the current values of `VRCam/On`, `VRCam/Left` and `VRCam/Sensor`.

The format was taken from two implementations that work with VRChat: the [reference library](https://github.com/vrchat-community/vrc-oscquery-lib) and [`oyasumivr_oscquery`](https://github.com/Raphiiko/oyasumivr_oscquery).

**The fixed port as a fallback** (`mode = "auto"`). Port 9001 is not touched while OSCQuery works, so it stays free for other applications. Only if the VRChat window is open and nothing arrives on the app's own port does the app also open the fixed port:

| Situation | Wait before opening the fixed port |
| --- | --- |
| mDNS could not be used (port 5353 not accessible) | None |
| The VRChat service was not found | 90 seconds |
| It was found, but VRChat did not read the app's service | 30 seconds from when it was found |
| VRChat read the service and has not sent anything yet | 120 seconds |

As soon as a message arrives on the app's own port, or when VRChat closes, the fixed port is released. If it is taken when it is needed, the app shows it in red and retries every 3 seconds, without stopping: it no longer needs to be restarted.

**The Windows firewall.** mDNS requires listening on UDP port 5353 of the network interfaces, not only on `127.0.0.1`. According to Microsoft, when an app without a rule tries to communicate over the network, Windows shows a prompt the first time; if the user is an administrator and allows it, allow rules are created, and if the answer is no, the prompt is cancelled or the user is not an administrator, **block** rules are created. The same page says that the usual thing is for the app or its installer to add the rule ([Windows Firewall rules](https://learn.microsoft.com/en-us/windows/security/operating-system-security/network-security/windows-firewall/rules)). That is what the installer does (see "Installing"), so with the app installed the prompt should not appear; it is left to check with a real installation. With the loose executable, the prompt appears and communication on private networks has to be allowed. It was not checked on this computer whether, with a block rule, OSCQuery stops working between two programs of the same PC. If it does, the app keeps working through the fixed port, with the wait of the table. Whoever prefers not to depend on this can set `mode = "fixed"`: the app does not use mDNS and only opens ports on `127.0.0.1`.

### The sensor size

The prop brings five sensor sizes, all with a 3:2 ratio: 1620 × 1080, 2160 × 1440, 2700 × 1800, 3240 × 2160 and 3840 × 2560.

- The app asks SteamVR how many pixels it renders each eye with (`GetRecommendedRenderTargetSize`, [`openvr.h`](https://github.com/ValveSoftware/openvr/blob/v1.23.7/headers/openvr.h)) and proposes the size with the closest number of pixels. For example, with 2016 × 2240 per eye it proposes 2700 × 1800. It checks it every 5 seconds and tells the prop with `VRCam/SensorAuto`.
- The menu of the prop (*Settings → Sensor*) rules: on *Auto*, what the app proposes applies; any other value fixes that size.
- Without SteamVR (desktop mode) or without the app, the prop uses 1620 × 1080.
- `[sensor] max` sets a ceiling. Large sensors ask for more video memory and more pages per photo, that is, longer readouts.

### The connection to SteamVR

The app has to be able to stay open with SteamVR or without it, without starting it and without keeping it from closing. For that:

- It connects as a background application (`VRApplication_Background`). According to [`openvr.h`](https://github.com/ValveSoftware/openvr/blob/v1.23.7/headers/openvr.h), that type "should not start SteamVR if it's not already running, and should not keep it running if everything else quits".
- It only tries to connect when the SteamVR server (`vrserver.exe`) is already open, and it checks that every 5 seconds.
- When SteamVR announces that it is closing (`VREvent_Quit`), it releases the connection at once and waits for a new SteamVR to appear. The same header suggests that SteamVR closes the processes that do not react to that notice: of `AcknowledgeQuit_Exiting` it says "This extends the timeout until the process is killed". The app does not call that function, because it announces that the process is ending and this one stays open.

It is the scheme used by [OyasumiVR](https://github.com/Raphiiko/OyasumiVR/blob/main/src-core/src/openvr/mod.rs), another desktop application with a tab in the dashboard.

The tab is an image the app draws and sends to SteamVR (`SetOverlayRaw`). `openvr.h` warns that there is a maximum size for those images without saying which: the app starts with 1080 × 828 pixels and, if SteamVR rejects it, retries with 720 × 552; if that one is not accepted either, it removes the tab and goes on working with the window. The image is sent only when the tab is in view and something changed.

The OpenVR functions are called by their position in the `IVRSystem_022` and `IVROverlay_026` tables of OpenVR 1.23.7. Those positions are checked against the official header with the simulated SteamVR of `tools/dev/openvr-mock`.

### The DNG

It follows the Digital Negative 1.7.1.0 specification ([Adobe's page](https://helpx.adobe.com/camera-raw/digital-negative.html)): 16-bit `LinearRaw` image, `NoiseProfile` with the same noise model the camera applies, and the depth in a SubIFD described by the `DepthFormat`, `DepthNear`, `DepthFar`, `DepthUnits` and `DepthMeasureType` tags.

Its own data (position, direction, world, exposure and focus mode) goes in XMP under the `urn:vrcam:ns:1.0#` namespace, which is **provisional**: it is worth fixing the final one before distributing, because after a change the earlier photos keep the old name and any tool would have to read both.

A shot taken with the phone standing up or upside down brings, in float 27 of its header, the quarter turns that leave it upright (`Header::turn`). The app turns the pixels as soon as the photo is assembled (`RawImage::turned`), so the DNG, the depth and the developed photo come out upright, with the sides swapped in a portrait one (1440 × 2160 instead of 2160 × 1440), and the `Orientation` of the DNG stays at 1. `vrcam:Turn` in the XMP records the quarter turns applied, clockwise; `vrcam:Forward` and `vrcam:Up` stay those of the sensor. A prop from before this field sends zero, and the photo is saved as it arrives.

## Troubleshooting

The first thing is the log of the window: it says which way the messages arrive, whether VRChat was found and which sensor was chosen. The texts below are the English ones; in Spanish and Japanese the app says the same in that language.

| Symptom | What to try |
| --- | --- |
| *VRChat* says "no OSC messages yet" | OSC disabled in VRChat, or no parameter has changed yet. If it lasts more than two minutes, look in the log for "OSCQuery: VRChat found" |
| *VRChat* says "OSC port 9001 busy" | OSCQuery did not answer and the fixed port is used by another program. Check in the Windows firewall that the `Nitro Cam Companion (mDNS)` rule exists and that there is no block rule for `vrcam-companion.exe`, or close the other program. The app retries on its own |
| The log never says "OSCQuery: VRChat found" | Firewall, or a program that prevents the use of mDNS. The app moves to the fixed port on its own after 90 seconds; with `mode = "fixed"` it uses it from the start |
| Parameters of the avatar were changed and stopped arriving | Action menu → Options → OSC → Reset Config. VRChat keeps the OSC configuration of each avatar in a file ([OSC Avatar Parameters](https://docs.vrchat.com/docs/osc-avatar-parameters)) and, since 2024.3.1, adds and removes parameters in it when the avatar is updated ([release notes](https://docs.vrchat.com/docs/vrchat-202431beta)): this is for when that did not happen, or when the file disagrees with the avatar about the type of a parameter. Seen here with `UiMenu`: the prop makes it a number, the file says that it is a switch, and VRChat writes `Trying to add existing endpoint` in its log; why the file has the other type was not found out |
| No vibration | *Test haptics* button, with SteamVR open. The log says which hand it was sent to |
| The tab does not appear in SteamVR | Look at the `SteamVR:` line of the log: it says whether it connected and whether it could create the tab. If SteamVR was opened after the app, wait a few seconds |
| It does not save photos | *Read held photo* button after a shot. If it fails, the log says why and leaves the capture in `Pictures\Nitro Cam\diagnostics` |
| It does not let the RAW folder be changed | The message gives the reason: the chosen folder cannot be written to, or the configuration file could not be saved |
| The photos are not where expected | The log shows the full path of the RAW and of the developed photo of each shot. *Photo folder* and *Open* lead to the folders in use |
| The sensor does not change with the headset | The *Settings → Sensor* menu of the prop has to be on *Auto*, and SteamVR, open. The log says "SteamVR renders … pixels per eye" when it knows |
| The VRChat camera does not shoot (`photo` route) | Change `photo_trigger` to `"true"` or `"int"` |
| The *Start with Windows* checkbox does not stay checked | Look at the log: the program's path is too long, or the entry is disabled from Windows |
| The phone does not find the computer | Both have to be on the same network, and the network has to let its devices talk to each other: many guest networks do not. Check that the `Nitro Cam Companion (phone)` rule is in the Windows firewall and that no rule blocks `vrcam-companion.exe`. The row *Phone as camera* says whether the port could be opened |
| The phone is connected and says that the avatar does not answer | The avatar has no Nitro Cam, or one from before phone mode; or the camera is off; or OSC is disabled in VRChat. With a prop that was just updated, *Reset Config* (see above) |
| The camera is not where the phone is | Place the phone again, with the controller. If it happens after centering the headset, that is what it is for |
| The image of the phone arrives late or looks coarse | The Wi-Fi: the 5 or 6 GHz band, near the access point, with the computer connected by cable. The app of the phone shows the delay |
| There is no *Nitro Cam* camera in OBS | OBS looks for cameras when its list is opened: open it again. If the row *Virtual camera* says that it is not on this PC, run the installer |
| OBS shows a gray card, or the camera without a picture | The card says what is missing. With OBS open since before an update, close it and open it again |
| I closed the window and the app is still open | That is intended: it stays in the tray. *Quit* is in the menu of the icon |
| The app is in another language | Right click on the tray icon → *Language*. A language chosen there wins over the installer's |
| Japanese shows as boxes | Yu Gothic UI is missing on that Windows. It was not seen here; see "Language" |

## Unverified

Everything that follows is implemented and tested outside the game, but depends on behaviors of VRChat, SteamVR or Windows that the documentation does not specify or that can only be checked with the game and the headset:

**VRChat**

- That VRChat discovers the app's OSCQuery service and sends it the messages. It was tested against a simulated VRChat that applies the discovery rule of the reference library; there is no guarantee that the game uses exactly that rule. If it does not work, the fixed port remains.
- The shape of the parameter tree VRChat delivers over HTTP. The app asks for `/avatar/parameters/VRCam` and, if there is no answer, `/avatar/parameters`. If neither works, the values arrive anyway when they change.
- That the bytes always arrive exact at the real window. They did with this version, in two photos of 3240 × 2160 (18 pages each, in 1.7 and 2.6 s). If some effect of the game alters the image, the ramp detects it and the readout is rejected instead of saving a damaged photo.
- The argument of `/usercamera/Capture` and the effect of `/usercamera/Mode`: the documentation does not detail them. That is why they are configurable. There is also a [report of failures in those addresses](https://feedback.vrchat.com/bug-reports/p/osc-camera-endpoints-issues-in-vrchat-202533-open-beta).
- Whether Camera Raw and Lightroom make use of the embedded depth. To test it without VRChat: `vrcam-companion-cli.exe sample sample.dng` and open the file.

**The phone**

- *Settled on 2026-12-29: the prop in phone mode inside VRChat, with a virtual headset. The figures are in [`docs/phone-link.md`](../docs/phone-link.md#inside-vrchat).* An avatar with a Nitro Cam from before phone mode was tried there too: it takes photos as always, also with a phone connected, and the phone says that the prop has to be updated.
- **Other phones.** With a Galaxy S20 FE it has been used inside VRChat. Before that, the app was used in the emulator of Android, connected to the app and to the simulated game; how exactly the engine follows a phone was measured with recordings of real ones (see [`slam/README.md`](../slam/README.md)).
- The calibration with a headset and a controller that somebody holds. With the real SteamVR and a virtual headset, whose driver says where everything is (`tools/vr-puppet`), it worked from beginning to end: learning the room, placing the phone with the controller, keeping its place when the headset was centered again (30 degrees and half a meter) and while the headset slept, and opening the app another time.
- That Virtual Motion Tracker takes what is sent to it: the messages follow its documentation.

**The virtual camera**

- With OBS 33.1 and the simulated game it is listed, opens at 1620 × 1080 and 60 pictures a second, and what it records is what the camera sees. With VRChat itself, not yet.
- Other programs than OBS.

**SteamVR**

With the real one and a virtual headset, the tab appears in the dashboard, the right way up; the pointer hits the buttons; the image of 1080 × 906 it had then is accepted, and now it is 1080 × 954 (if another version rejects it, the log says so and the 720 × 636 one is used), and the controller vibrates with a shot, also while VRChat has the focus, and with the haptics test. The app stays open when SteamVR closes, and connects again when it is opened anew. What is left:

- The same with a real headset and its controllers.
- That `GetRecommendedRenderTargetSize` reflects the resolution multiplier SteamVR allows to set per application. `openvr.h` only documents the general settings (`supersampleScale`, `supersampleManualOverride`); if that of VRChat is not reflected, the automatic sensor follows the general resolution and the menu of the prop is left to correct it.

**Windows**

- **The real installer.** Its logic was tested with the test variant (installing, updating and uninstalling with the app open, the exact commands `netsh` and `regsvr32` receive, the language it records), but the copy to "Program Files", the list of installed apps and the real firewall rule need administrator rights and were not run.
- **The installer in each language.** A silent installation shows no pages, so nobody has seen yet the language dialog or whether the texts of the welcome and finish pages fit in Spanish and Japanese.
- That the installer's rule is enough for Windows not to show the firewall prompt and for VRChat to find the app. The `LocalSubnet` scope is that of the mDNS rule of Windows, but it was not tested with the game. If it were not enough, the app moves to the fixed port.
- The firewall prompt with the loose executable and the effect of a block rule on mDNS inside the same PC. The automatic tests use only `127.0.0.1` so as not to trigger the prompt.
- The warnings of Windows about an unsigned installer (see "Installing"): it was not checked how they look with this installer downloaded from the Internet.
- The dialog to choose the RAW folder. What happens after choosing (checking the folder, saving the configuration, using it from the next photo) is covered by the self-test; the dialog itself can only be tested by hand.
- The mark Windows leaves when a start entry is disabled (`StartupApproved\Run` key). Microsoft does not document its format; the app only reads it to show the real state, on the criterion that an odd first byte means "disabled".
- The change of scale when the window is moved between monitors with different scaling. It is implemented; here it was only tested at 100 %.
- The interface in Japanese on a Windows other than this one. Here it was looked at in the images of `ui-test`; the texts were not reviewed by a native speaker.

## Development tool

`vrcam-companion-cli.exe` is not distributed. It serves to diagnose and test, and it always writes in English:

| Command | What it is for |
| --- | --- |
| `run` | Default. Accompanies the prop without a window: haptics, SteamVR tab and saving photos. Ctrl+C to exit |
| `read` | Reads now the capture the prop holds and ends |
| `sample [DNG]` | Generates a sample DNG to open in Camera Raw or Lightroom |
| `decode DNG PNG...` | Assembles a DNG from pages saved as PNG, and writes the developed photo next to it |
| `selftest` | End-to-end test with a window of its own, without VRChat. Its capture is a portrait one, to check that it is saved turned |
| `prop-sim [S]` | Simulates the prop for `S` seconds, to test the app with a window against it |
| `phone-sim [S]` | Simulates the game with the prop in phone mode for `S` seconds, in a window: a small world where the camera goes where it is told. To test the app and a phone without VRChat |
| `phone-code FILE [ADDRESS]` | Saves the code that connects a phone as an image, for the tests. Whoever reads it can move the camera |
| `phone-mark FILE` | Saves the code of the monitor that places the phone, as an image |
| `capture-test [N]` | Captures the VRChat window and says whether it sees a page of the prop. With `N`, it first asks the prop to draw page `N` |
| `haptic-test` | Makes both controllers vibrate through SteamVR |
| `osc-monitor` | Shows the OSC messages of the prop (`--all`: every message) and the values read through OSCQuery |
| `ui-test [FOLDER]` | Saves images of the interface in several states and in the three languages, and measures how long it takes to draw |
| `icon PATH` | Writes the app's icon as an `.ico` file: the one the executables and the installer carry |
| `camera on\|off` | Adds the virtual camera that was built next to the program to the ones of this user, without administrator rights, or takes it away. Alone, says which one there is |
| `config [PATH]` | Prints the default configuration, commented, or writes it to `PATH` if the file does not exist yet |

Common option: `--config PATH`.

`run` and `read` are not used with the window open: the two applications would ask for the pages of the same photo. `osc-monitor` can accompany it, because through OSCQuery each program receives on its own port.

## Code structure

A library (`src/lib.rs`), two minimal executables (`src/bin/gui.rs`, `src/bin/cli.rs`) and the library other programs load to have the virtual camera (`camera/`). Outside `src`: `build.rs` (embeds the icon and the version data), `assets\vrcam-companion.ico` (the icon, generated) and `installer\` (the NSIS script and the one that builds it).

| File | Content |
| --- | --- |
| `gui.rs` | Window, tray icon with its language submenu, single copy and dialog to choose the RAW folder. Launches the main loop in another thread |
| `cli.rs` | Console commands |
| `app.rs` | Main loop: OSC, haptics, closed-loop readout, automatic sensor, state and SteamVR tab |
| `i18n.rs` | The three languages: which one applies, and the `t!` and `ts!` macros that carry each text in the three |
| `channel.rs` | OSC channel with VRChat: own port through OSCQuery and fallback fixed port |
| `oscquery.rs`, `dns.rs` | OSCQuery service: announcement and search over mDNS, HTTP server and reading of VRChat's values. DNS messages |
| `autostart.rs` | Start with Windows: the entry in the user's `Run` key |
| `sensor.rs` | Sensor sizes and choice from the headset. A test compares them with `Assets/VRCam/Editor/VRCamSpec.cs` |
| `status.rs` | State shared between the main loop and the interface |
| `phone/` | The phone as the camera: `net` and `secure`, the link; `wire`, its messages; `engine`, what happens with each thing that arrives; `align` and `calibrate`, how the spaces are joined; `strip`, what the game says of each frame (**it has to match `Assets/VRCam/Shaders/VRCamPhone.cginc`**); `stream`, `encoder` and `flow`, the image; `qr`, the codes on the monitor; `store`, what is kept; `sim`, the simulated game |
| `feed.rs` | What the virtual camera shows: takes it from the window, turns it upright with the graphics card and leaves it in the shared memory. And when the desktop view of the prop is turned on |
| `camera/` | The virtual camera, `vrcam_camera.dll`. `shared`, the memory between the app and the programs; `picture`, the formats and the cards that say what is missing; `camera`, the DirectShow filter; `lib`, what Windows calls and how it is registered |
| `ui.rs` | Drawing of the interface on an image, the same for the window and the tab |
| `vr.rs` | OpenVR: haptics, dashboard tab and resolution per eye |
| `protocol.rs` | Format of the pages. **It has to match `Assets/VRCam/Shaders/VRCamProtocol.cginc`** |
| `capture.rs` | Capture of the window with `Windows.Graphics.Capture` |
| `dng.rs` | Writer of DNG, Exif and XMP |
| `nominal.rs` | Nominal values of shutter speed, aperture and ISO. A test compares them with `VRCamNominal.cginc` |
| `osc.rs`, `vrclog.rs`, `output.rs`, `config.rs`, `wintime.rs` | OSC, VRChat log, output files, configuration and local time |
| `demo.rs`, `selftest.rs` | Synthetic scene, self-test and simulated prop |

A text the buyer sees is written with `t!(english, spanish, japanese, …)` or `ts!(…)`, so the three versions sit together and a missing one does not compile. The layout of the interface is fixed: a new text has to be looked at in the three languages with `ui-test`.

Tests: `cargo test`, `cargo test --lib -- --ignored another_program` (the virtual camera from the window of a simulated game, for some seconds) and `cargo run --bin vrcam-companion-cli -- selftest`. The self-test also changes the RAW folder between two photos and checks where each file ended up. The tests of the window, of OSCQuery, of the tab and of the installer, without VRChat or a headset, are described in [`tools/dev/README.md`](../tools/dev/README.md).
