// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.

using System.Collections.Generic;
using UnityEngine;

namespace VRCam.EditorTools
{
    // Names, paths and measurements shared by the parts of the generator.
    // The paths are relative to the root of the prop (the "VRCam" object).
    internal static class Spec
    {
        // ---- Folders ----
        public const string Root = "Assets/VRCam";
        public const string Shaders = Root + "/Shaders";
        public const string Generated = Root + "/Generated";
        public const string PrefabPath = Root + "/Prefabs/VRCam.prefab";

        // ---- Hierarchy ----
        public const string AnchorR = "Anchor-R";
        public const string AnchorL = "Anchor-L";
        // Mount is where the phone sits in the hand that holds it; Rig is the
        // phone, which can stay behind, fixed in the world (see "Holding").
        public const string Mount = AnchorR + "/Mount";
        public const string HandSender = Mount + "/Hand";
        public const string Rig = Mount + "/Rig";
        // The one source of sound of the prop: the shutter, the tick of the
        // self-timer and the beep of the focus, which the sound layer of the
        // animator plays on it.
        public const string Sound = Rig + "/Sound";
        // The body of the phone and, as the second part of its mesh, with a
        // material of its own, the screen: one for everybody, on standby for
        // the others and live for whoever carries the prop (see the sensor
        // layer of the animator).
        public const string Lcd = Rig + "/Body";
        public const int LcdSlot = 1;
        public const string Local = Rig + "/Local";
        public const string Pipeline = Local + "/Pipeline";
        public const string Cameras = Local + "/Cameras";
        public const string CamOutput = Cameras + "/CAM-Output";
        public const string Touch = Local + "/Touch";
        public const string Grab = Local + "/Grab";
        // The touch pen goes on the index finger of the hand that does not
        // hold the camera. There is one pen: it sits on the left index and a
        // constraint takes it to the right one for a left-handed user.
        public const string StylusL = "Stylus-L";
        public const string StylusR = "Stylus-R";
        public const string Pen = StylusL + "/Pen";

        // ---- Phone mode ----
        // A real phone takes the place of the prop: the companion app says
        // where it is with six parameters (see docs/phone-link.md). `Stage`
        // stays fixed in the world while the mode is on, and inside it there
        // is one object per parameter, each one moved or turned by its own.
        // The mount follows the last one instead of the hand.
        // Only for whoever carries the prop: the others see it in the hand.
        public const string Stage = "Stage";
        public const string PhoneX = Stage + "/X";
        public const string PhoneY = PhoneX + "/Y";
        public const string PhoneZ = PhoneY + "/Z";
        public const string PhoneYaw = PhoneZ + "/Yaw";
        public const string PhonePitch = PhoneYaw + "/Pitch";
        public const string PhonePose = PhonePitch + "/Roll";
        // How far from the stage the phone can be, to each side, in units of
        // the stage. It must match `companion/src/phone/align.rs`.
        public const float PhoneRange = 100f;
        // The place of each source in the constraint of the mount.
        public const int MountHand = 0;
        public const int MountPhone = 1;

        // ---- Sensors ----
        // The avatar cannot change the size of a texture inside the game,
        // so it carries one set of cameras and textures per size and the
        // animator leaves only one active. The numbers go from 1 to Sensors.Length;
        // 0 in the parameter means "automatic".
        // The list must match `companion/src/sensor.rs`.
        public static readonly Vector2Int[] Sensors =
        {
            new Vector2Int(1620, 1080),
            new Vector2Int(2160, 1440),
            new Vector2Int(2700, 1800),
            new Vector2Int(3240, 2160),
            new Vector2Int(3840, 2560),
        };

        // The one used when nobody chose: neither the menu nor the companion app.
        // It must match `companion/src/sensor.rs`.
        public const int DefaultSensor = 1;

        public static string SensorLabel(int number) { var s = Sensors[number - 1]; return s.x + " × " + s.y; }
        public static string SensorGroup(int number) { return Cameras + "/S" + number; }

        // ---- Live view and capture ----
        // The world is drawn at the size of the sensor only while a photo is
        // being taken. The rest of the time the screen shows a live view of
        // one small size, whatever the sensor: it has its own cameras and
        // textures, and the focus and the light meter read from them.
        //
        // The cameras of the capture of each size hang from `Shot`, which is
        // off until the shutter opens (see the exposure layer of the
        // animator). Antialiasing is kept where it is cheap, on the live view.
        public static readonly Vector2Int ViewSize = new Vector2Int(1080, 720);
        public const int ViewSamples = 2;
        public const int ShotSamples = 1;
        // The defocus blur is worked out at a part of the size of its image:
        // half for the capture, and whole for the live view, which is small
        // already and would show the grain of the blur twice as large.
        public const int ViewBlurDivide = 1;
        public const int ShotBlurDivide = 2;
        public const string View = Cameras + "/View";
        public const string ViewScene = View + "/CAM-Scene";
        public const string ViewDepth = View + "/CAM-Depth";
        public static string ShotGroup(int number) { return SensorGroup(number) + "/Shot"; }
        // The cameras that look at the world: the two of the live view and
        // the two of each size. For a selfie they turn half a turn and look
        // out of the screen.
        public static readonly string[] LookingCameras = { "CAM-Scene", "CAM-Depth" };
        public static IEnumerable<string> LookingPaths()
        {
            foreach (string name in LookingCameras)
            {
                yield return View + "/" + name;
            }
            for (int number = 1; number <= Sensors.Length; number++)
            {
                foreach (string name in LookingCameras)
                {
                    yield return ShotGroup(number) + "/" + name;
                }
            }
        }

        // How long the cameras of the capture stay on after the shutter
        // opens. The animator cannot read the state texture, where the
        // camera keeps the exposure time it resolved, so it works the time
        // out by itself. In S and M the time is the one of the control
        // (`Shutter`, in thirds of a stop: the same indices as the shader),
        // and the cameras stay on one third longer than it. In P and A the
        // camera decides the time from the light it meters, which the
        // animator does not know: the cameras stay on WindowAuto seconds,
        // and an exposure longer than that sums the frames of that time (see
        // the STATE pass of VRCamPipeline.shader), with the same brightness.
        public const int ShutterSteps = 54;
        public static float ShutterTime(int index) { return Mathf.Pow(2f, (15 - index) / 3f); }
        public const float WindowAuto = 1f;
        public const float WindowMin = 0.1f;
        public static float Window(int index) { return Mathf.Max(WindowMin, ShutterTime(index - 1)); }

        // The texts of the screen, drawn by tools/dev/make-labels.py.
        public const string Labels = Shaders + "/TEX-VRCam-Labels.png";

        // The icons, drawn by tools/dev/make-icons.py: the ones of the screen
        // in one texture and, for the expression menu, an image each.
        public const string Icons = Shaders + "/TEX-VRCam-Icons.png";
        public const string MenuIcons = Root + "/Icons";
        public static string MenuIcon(string name) { return MenuIcons + "/TEX-VRCam-Icon-" + name + ".png"; }
        // The most VRChat takes for an icon of the menu, in pixels.
        public const int MenuIconSize = 256;
        // The icon of a size of the sensor says its megapixels: 3.1 MP is "Sensor31".
        public static string SensorIcon(int number) { var s = Sensors[number - 1]; return "Sensor" + Mathf.RoundToInt(s.x * s.y / 100000f); }

        // ---- Parameters ----
        public const string Prefix = "VRCam/";
        public static string P(string name) { return Prefix + name; }

        // ---- VRChat layers (https://creators.vrchat.com/worlds/layers/) ----
        public const int LayerUI = 5;
        public const int LayerPlayerLocal = 10;
        public const int LayerUiMenu = 12;
        public const int LayerInternalUI = 19;
        public const int LayerHardwareObjects = 20;

        // ---- Processing cameras: they must match VRCamCommon.cginc ----
        public const float ProcessNear = 0.001f;
        public const float CodeStateA = 0.011f;
        public const float CodeStateB = 0.012f;
        public const float CodeDof = 0.013f;
        public const float CodeAccum = 0.014f;
        public const float CodeRaw = 0.015f;
        public const float CodeOutput = 0.016f;
        // How far the defocus blur has to look (see BLUR_TILE in
        // VRCamPipeline.shader): the image in blocks of BlurTile pixels.
        public const float CodeTile = 0.021f;
        public const int BlurTile = 20;
        // The same two steps of the defocus blur, on the textures of the capture.
        public const float CodeShotTile = 0.022f;
        public const float CodeShotDof = 0.023f;
        // What moves while the shutter is open: they must match VRCamMotion.cginc.
        public const float CodePrev = 0.017f;
        public const float CodeFlow = 0.018f;
        public const float CodePath = 0.019f;
        public const float CodeNow = 0.020f;
        public const int PrevWidth = 384;            // the small copy of a frame
        public const int FlowWidth = 96;             // blocks across the image; a block is four texels of the small copy
        public const int FlowHeight = 64;
        // Records of the state texture: it must match VRCAM_STATE_W in VRCamCommon.cginc.
        public const int StateWidth = 32;
        public static float SceneNear { get { return Near[NearDefault]; } }
        public const float SceneFar = 1999.5f;

        // ---- Lens ----
        public const float FocalMin = 16f;
        public const float FocalRatio = 12.5f;       // 16 mm to 200 mm
        public const float SensorHalfHeightMM = 12f; // 36 x 24 mm sensor
        public const float DefaultZoom = 0.4511f;    // 50 mm

        public static float FocalMM(float zoom) { return FocalMin * Mathf.Pow(FocalRatio, Mathf.Clamp01(zoom)); }
        public static float FieldOfView(float zoom) { return 2f * Mathf.Atan(SensorHalfHeightMM / FocalMM(zoom)) * Mathf.Rad2Deg; }

        // ---- Body: a large phone held in landscape, in meters ----
        // +Z is the direction the lens faces (the back of the phone) and -Z the
        // screen. The hand holds the +X end; the camera island is at the other
        // end, at the top. The model comes from Models/ and is baked by
        // VRCamMeshes.Body, which checks these measurements.
        public const string Models = Root + "/Models";
        public const string PhoneModel = Models + "/GEO-VRCam-Phone.fbx";
        public const string PhoneBaseColor = Models + "/TEX-VRCam-Phone-BaseColor.png";
        public const string PhoneNormal = Models + "/TEX-VRCam-Phone-Normal.png";
        public const string PhoneMask = Models + "/TEX-VRCam-Phone-MetallicSmoothness.png";
        public static readonly Vector3 BodySize = new Vector3(0.210f, 0.094f, 0.0095f);
        public const float IslandHeight = 0.0034f;   // how far the camera island stands out of the back
        public static readonly Vector3 LensAxis = new Vector3(-0.076f, 0.018f, 0f);   // centre of the island
        public static Vector3 LensFront { get { return new Vector3(LensAxis.x, LensAxis.y, BodySize.z * 0.5f + IslandHeight + 0.001f); } }
        // Lamp of the self-timer: on the flat of the back, beside the island
        // (which ends at x = -52 mm), where whoever poses sees it. It is part
        // of the mesh of the screen, and the animator lights it with a value
        // of its material (`_Lamp`).
        public static readonly Vector3 LampCentre = new Vector3(-0.044f, 0.018f, BodySize.z * 0.5f);
        public const float LampRadius = 0.003f;
        public const float LampHeight = 0.0006f;

        // ---- Screen ----
        // It takes the whole front of the phone, and it is the screen of the app
        // for phones (see VRCamLCD.shader).
        public static readonly Vector2 LcdSize = new Vector2(0.204f, 0.088f);
        public static readonly Vector3 LcdCenter = new Vector3(0f, 0f, -BodySize.z * 0.5f - 0.0006f);

        // The same in millimeters, from the corner at the free end (-X) and the
        // bottom. The materials of the screen receive these numbers.
        public const float ScreenW = 204f;
        public const float ScreenH = 88f;
        // The corners of the model have a radius of 14 mm and the screen stops
        // 3 mm before the edge.
        public const float ScreenCorner = 9.5f;

        // The layout is the one of the app, in dp, and it is fixed to the body
        // for either hand: `x` across the short side and `y` along the long one,
        // from the end of the lens, as the phone is seen standing up. These
        // measures must match the ones of VRCamLCD.shader. They are all parts of
        // the screen, so nothing here depends on the size of the prop, which is
        // the one of the avatar.
        public const float Across = 360f;
        public static float Along { get { return ScreenW * Across / ScreenH; } }
        public const float EdgeLens = 24f;
        const float EdgeHand = 10f, EdgeRail = 4f;
        const float RailSettings = 52f, RailValues = 64f, RailShutter = 100f;
        public const float ImageLong = 540f;
        public const float SettingsWide = 420f;      // lying down
        public const float SettingsHead = 56f;
        public const float Part = 42f, Row = 48f, ChoiceRow = 85f, LightRow = 35f, DialHigh = 56f;

        // A part of the screen, across the whole of it.
        public struct Band
        {
            public float From, To;
        }

        // Where each part is. `swapped`: lying down with the end of the lens at
        // the left, who asked for the button that shoots at the left has the two
        // ends the other way round.
        public static Band SettingsRail(bool swapped)
        {
            float at = swapped ? Along - EdgeHand - EdgeRail - RailSettings : EdgeLens + EdgeRail;
            return new Band { From = at, To = at + RailSettings };
        }

        public static Band ShutterRail(bool swapped)
        {
            float at = swapped ? EdgeLens + EdgeRail : Along - EdgeHand - EdgeRail - RailShutter;
            return new Band { From = at, To = at + RailShutter };
        }

        public static Band ValuesRail(bool swapped)
        {
            float to = swapped ? SettingsRail(true).From : ShutterRail(false).From;
            return new Band { From = to - RailValues, To = to };
        }

        public static Band ImageBand(bool swapped)
        {
            float from = swapped ? ShutterRail(true).To : SettingsRail(false).To;
            float middle = (from + ValuesRail(swapped).From) * 0.5f;
            return new Band { From = middle - ImageLong * 0.5f, To = middle + ImageLong * 0.5f };
        }

        // The settings, by how far each one is from the top of the list. With a
        // real phone they are the ones of the app; without one, the last part has
        // the ones of holding the prop.
        public static readonly string[] ImageRows = { "UiGrid", "UiLevel", "Peaking" };
        public static string[] CameraRows(bool phone)
        {
            return phone
                ? new[] { "UiSteady", "UiTouch", "On", "AFSpot", "Silent", "Monitor" }
                : new[] { "UiTouch", "On", "AFSpot", "Silent", "Monitor" };
        }

        public static string[] PhoneRows(bool phone)
        {
            return phone
                ? new[] { "UiButtons", "UiLeft", "UiVibrate", "UiKeep", "Credits" }
                : new[] { "Tripod", "GripHold", "GripFree", "TurnLock", "Left", "UiLeft", "VRCOut", "Lang", "Credits" };
        }

        public static float ImageRowsAt { get { return Part; } }
        public static float CameraRowsAt { get { return ImageRowsAt + ImageRows.Length * Row + Part; } }
        public static float NearAt(bool phone) { return CameraRowsAt + CameraRows(phone).Length * Row; }
        public static float SizeAt(bool phone) { return NearAt(phone) + ChoiceRow; }
        public static float LightAt(bool phone) { return SizeAt(phone) + ChoiceRow + LightRow; }
        public static float PhoneRowsAt(bool phone) { return LightAt(phone) + DialHigh + Part; }
        public static float SettingsHigh(bool phone) { return PhoneRowsAt(phone) + PhoneRows(phone).Length * Row + 24f; }
        // How far they can be scrolled; `UiScroll` is this over ScrollUnit.
        public const float ScrollUnit = 1000f;
        public static float ScrollMost(bool phone, bool lying)
        {
            return SettingsHigh(phone) + SettingsHead - (lying ? Across : Along - EdgeLens);
        }

        // What is laid out upright is moved from the end of the lens by this
        // much, in dp, where its first `quarters` leave that end: up or at the left.
        public static float InsetTop(int quarters) { return quarters == 0 ? EdgeLens : 0f; }
        public static float InsetLeft(int quarters) { return quarters == 1 ? EdgeLens : 0f; }

        // A point of the screen in dp, as it is read with the signs turned
        // `quarters` clockwise, from the top left; and the other way round.
        public static Vector2 Upright(Vector2 at, int quarters)
        {
            switch (quarters)
            {
                case 1: return new Vector2(at.y, Across - at.x);
                case 2: return new Vector2(Across - at.x, Along - at.y);
                case 3: return new Vector2(Along - at.y, at.x);
                default: return at;
            }
        }

        public static Vector2 FromUpright(Vector2 read, int quarters)
        {
            switch (quarters)
            {
                case 1: return new Vector2(Across - read.y, read.x);
                case 2: return new Vector2(Across - read.x, Along - read.y);
                case 3: return new Vector2(read.y, Along - read.x);
                default: return read;
            }
        }

        // A point in dp, in the millimeters of ScreenPoint.
        public static Vector2 Millimeters(Vector2 at) { return new Vector2(at.y, at.x) * ScreenH / Across; }

        // A point of the screen, given in millimeters, in the space of the rig.
        // `sink` meters behind the glass.
        public static Vector3 ScreenPoint(Vector2 mm, float sink)
        {
            return new Vector3((mm.x - ScreenW * 0.5f) * 0.001f, (mm.y - ScreenH * 0.5f) * 0.001f, LcdCenter.z + sink);
        }

        // ---- Touch ----
        // Only the tip of the pen carries this tag, so nothing else of the
        // avatar, such as the finger on the trigger, can press a control.
        // (https://creators.vrchat.com/avatars/avatar-dynamics/contacts/)
        public const string StylusTag = "VRCamStylus";
        public const float PenTip = 0.032f;          // from the tip of the finger to the centre of the pen's tip
        public const float StylusTip = 0.003f;       // radius of the tip
        // A touch only counts when the tip comes from the front, as on a real
        // screen. Nothing stops a finger in VRChat: it goes through the glass,
        // through the phone and out of its back. `Depth` is a very large capsule
        // far behind the phone, with its axis along the long side of the screen:
        // its proximity says how deep the tip is, the same all along the screen
        // and within 1 mm across it. The touch layer arms itself when the tip is
        // well in front of the glass, and a control is pressed only from there. A
        // tip that went through, that comes from behind the phone or that entered
        // through its side is behind the glass: nothing is armed, and nothing is
        // pressed again on the way out. Depths of the centre of the tip, behind
        // the glass:
        //  - DepthFar: this far before the glass the layer arms itself. A
        //    finger that rests behind the phone and comes through the glass
        //    by less than this arms nothing.
        //  - DepthTap: the tip touches the glass.
        //  - DepthLift: after a press the tip has to be this far out of the glass
        //    for the next one, so that quick taps all count and a pen that
        //    rests on the glass touches once.
        //  - DepthBehind: armed, and this deep without having pressed
        //    anything, the tip is inside the phone: disarmed.
        // They are all parts of the radius of the capsule, which grows with
        // the avatar as the phone and the pen do.
        public const float DepthCentre = 1.0f;       // of the axis, behind the glass
        public const float DepthReach = 0.030f;      // the capsule starts this far before the glass
        public static float DepthRadius { get { return DepthCentre + DepthReach; } }
        public static float DepthSpan { get { return ScreenW * 0.001f + 0.04f; } }            // length of the axis
        public static float DepthHeight { get { return DepthSpan + 2f * DepthRadius; } }      // of the capsule, ends included
        // Proximity of `Depth` with the centre of the tip `depth` meters behind the glass.
        public static float DepthAt(float depth) { return (DepthReach + StylusTip + depth) / DepthRadius; }
        public static float DepthFar { get { return DepthAt(-0.010f); } }
        public static float DepthTap { get { return DepthAt(-0.001f); } }
        public static float DepthLift { get { return DepthAt(-0.004f); } }
        public static float DepthBehind { get { return DepthAt(0.006f); } }

        // Two more capsules say where the tip is on the screen: TapX has its
        // axis along the short side, beyond the end of the lens, and TapY
        // along the long one, below the bottom of the body. The surface of
        // each one passes through the far edge of the screen, where the
        // proximity is zero, and its axis is so far away that a finger sinking
        // into the phone moves the reading by a tenth of a millimeter. So
        // every control of the screen is a rectangle of these two readings, and
        // a new one needs no contact.
        public const float TapReach = 0.300f;        // from the near edge of the screen to the axis
        public const float TapSink = 0.003f;         // of the axes, behind the glass
        public static float TapRadiusX { get { return TapReach + ScreenW * 0.001f - StylusTip; } }
        public static float TapRadiusY { get { return TapReach + ScreenH * 0.001f - StylusTip; } }
        // Proximity with the tip at the near edge of the screen; at the far one it is zero.
        public static float TapNearX { get { return ScreenW * 0.001f / TapRadiusX; } }
        public static float TapNearY { get { return ScreenH * 0.001f / TapRadiusY; } }
        // Height of each capsule, ends included: its axis covers the screen and a margin.
        public static float TapHeightX { get { return ScreenH * 0.001f + 0.1f + 2f * TapRadiusX; } }
        public static float TapHeightY { get { return ScreenW * 0.001f + 0.1f + 2f * TapRadiusY; } }
        // Proximity that counts as being over the screen: half a millimeter inside its edges.
        public const float TapMargin = 0.001f;
        // The readings with the tip at a point of the screen, in dp.
        public static float TapXAt(float along) { return TapNearX * (1f - along / Along); }
        public static float TapYAt(float across) { return TapNearY * (1f - across / Across); }

        // Parameters the contacts write: TapX and TapY (where the tip is on the
        // screen), Depth (how deep it is), Hand (the hand is where it would
        // hold the phone) and the side that is up (LevelSides). All of them by
        // their place on the body.
        public static string T(string name) { return Prefix + "T/" + name; }

        // ---- Which way is up, for the controls ----
        // The animator cannot read the state texture, where the camera keeps
        // the orientation of the image, so it asks the contacts. `Level` is an
        // object of the phone whose +Y is the top of the world, whatever the
        // phone and the avatar do, and it carries a small sender a few
        // centimeters above the centre. Four capsules along the lens axis,
        // one towards each side of the screen, say which side that sender is
        // over: the top of the body, its free end, its bottom or the end of
        // the hand.
        //
        // The top of the world comes from two aim constraints with "World
        // Up: Scene Up" (https://creators.vrchat.com/common-components/constraints/),
        // which is the Y of the world and not the one of the avatar: seated
        // on something tilted, lying down or with the phone left on its
        // tripod, up is still up. `Horizon` looks along the lens axis (at
        // `Fore`) with its top as high as that allows, so its +X is level;
        // `Level` looks along that +X (at `Side`), and what looks along a
        // level line with its top as high as it can has its top straight up.
        //
        // A capsule reads the sender as the lens sees it, whatever the tilt,
        // like the camera does (VRCAM_TURN_ANGLE and VRCAM_TURN_FLAT in
        // VRCamCommon.cginc): a side counts within about 35 degrees of it, so
        // between two sides nothing is read and the last one stays, and with
        // the lens within about 25 degrees of the vertical nothing is read.
        public const string Level = Touch + "/Level";
        public const string LevelHorizon = Touch + "/Horizon";
        public const string LevelFore = Touch + "/Fore";
        public const string LevelSide = LevelHorizon + "/Side";
        public const string LevelTag = "VRCamLevel";
        public const float LevelArm = 0.05f;                              // from the centre up to the sender
        public const float LevelTip = 0.002f;                             // radius of the sender
        public const float LevelOut = LevelArm * 1.03f;                   // from the centre to the axis of each capsule
        public const float LevelRadius = LevelArm * 0.61f - LevelTip;     // of each capsule
        public const float LevelHeight = 2f * (LevelArm + LevelRadius);   // of each capsule, ends included
        // The sides, and where each one is in the space of the rig.
        public static readonly string[] LevelSides = { "LvTop", "LvFree", "LvBottom", "LvHand" };
        public static readonly Vector3[] LevelDirections = { Vector3.up, Vector3.left, Vector3.down, Vector3.right };
        // The quarter turns, clockwise, that make the signs of the screen
        // upright with each side up, as the app counts them: none with the
        // phone standing on the end of the hand.
        public static int LevelQuarters(int side) { return new[] { 1, 0, 3, 2 }[side]; }

        // ---- What is open on the screen, by the value of `UiOpen` ----
        // 0 is nothing, 1 to 6 a dial, in this order. The app for phones has the
        // same numbers (`Knob.open`, in Knobs.kt).
        public static readonly string[] Dials = { "Zoom", "Shutter", "Aperture", "ISO", "EVComp", "Focus" };
        public const int OpenZoom = 1, OpenShutter = 2, OpenAperture = 3, OpenIso = 4, OpenBias = 5, OpenFocus = 6;
        public const int OpenMode = 7;
        public const int OpenSettings = 8;
        public const int OpenPhoto = 9;
        // The values under the image, in the order they are in.
        public static readonly int[] Values = { OpenShutter, OpenAperture, OpenIso, OpenBias, OpenZoom, OpenFocus };
        // Of a dial: how many steps it moves in from one end to the other, and
        // how far apart they are, in dp. The zoom and the focus stop anywhere,
        // so theirs are a quarter of a notch of the app.
        public static int DialSteps(string dial)
        {
            switch (dial)
            {
                case "Zoom": return 240;
                case "Shutter": return 54;
                case "Aperture": return 24;
                case "ISO": return 33;
                case "EVComp": return 18;
                case "Focus": return 400;
                default: return 36;     // the light of the scene
            }
        }

        public static float DialGap(string dial) { return dial == "Shutter" ? 16f : dial == "Zoom" || dial == "Focus" ? 3.25f : 13f; }

        // To move without a headset (`UiMove`): 0 there is no need, 1 the
        // buttons are there, 2 the stick is open. The prop writes 3 to ask the
        // app to put the camera in front of the avatar.
        public const int MoveCenter = 3;

        // What the app has to say (`UiSay`): MESSAGES in tools/dev/make-labels.py.
        public const int Messages = 15;

        // ---- What is near is hidden ----
        // The cameras draw nothing closer to the lens than this, in meters, by
        // the value of `Near`: the fingers and the nails that go through the
        // phone do not get into the photo. They are the same meters whatever
        // the size of the avatar. The first one is for off: a camera always
        // needs some distance, and this is the least Unity takes.
        public static readonly float[] Near = { 0.01f, 0.05f, 0.10f, 0.20f };
        public const int NearDefault = 1;

        // A press lasts at least this long, so that the screen shows it.
        public const float TouchHold = 0.12f;
        // Held on the image this long, what is there is followed, as in the app.
        public const float TouchFollow = 0.5f;
        // How far the pen goes before it is dragging and not touching, in dp.
        public const float TouchSlop = 10f;
        // What is dragged moves one step at a time. The animator sees where
        // the pen is one frame late, so each step waits for longer than that.
        public const float DragStep = 0.05f;
        // The shot of the button of the screen: long enough to reach the others.
        public const float TouchShoot = 0.3f;

        // ---- Holding ----
        // The phone follows the hand while the grip of the controller is held
        // and stays where it is, fixed in the world, when it is let go: the
        // constraint of the rig has "Freeze To World"
        // (https://creators.vrchat.com/common-components/constraints/).
        //
        // An avatar does not receive the buttons of the controller, only the
        // gesture of each hand
        // (https://creators.vrchat.com/avatars/animator-parameters/). The grip
        // is taken as held in the gestures that close the lower fingers:
        // Fist, FingerPoint, HandGun and ThumbsUp
        // (https://docs.vrchat.com/docs/touch, https://docs.vrchat.com/docs/valve-index).
        public static readonly int[] GripGestures = { 1, 3, 6, 7 };
        // The gesture has to stay open this long before the phone is let go.
        public const float GrabRelease = 0.2f;
        // A phone that was let go is taken as it is, in any direction, and
        // stays like that in the hand: its constraint takes its offset again
        // when it stops being frozen ("Rebake Offsets When Unfrozen", same
        // page). The weight of the constraint goes to 1 this long before.
        public const float GrabTake = 0.05f;
        // To take a loose phone the hand has to be where it would hold it:
        // a sender on the mount, a receiver on the phone.
        public const string HandTag = "VRCamHand";
        // Where the hand closes on the phone, in the space of the mount: its
        // +X end (see "Body").
        public static readonly Vector3 HandCentre = new Vector3(0.085f, 0f, 0f);
        public const float HandRadius = 0.03f;
        public const float GrabRadius = 0.12f;

        // ---- Self-timer ----
        // Seconds of each choice of `Timer`, from 1; 0 is off.
        public static readonly int[] TimerSeconds = { 3, 5, 10, 20, 30 };
        public const int TimerFast = 3;         // the last seconds blink and beep faster
        public const float LampOn = 0.12f;      // how long the lamp and the tick last

        // The processing quad is drawn full screen; these bounds only
        // decide when the VRChat camera sees it. Larger counts toward the
        // avatar's size for the performance rank.
        public const float PipelineBounds = 1.2f;

        // ---- Trigger ----
        // The trigger is not a button for an avatar either: VRChat gives the
        // gesture of each hand and a weight that follows the pull of the
        // trigger "in various gestures"
        // (https://creators.vrchat.com/avatars/animator-parameters/); the
        // page names Fist and does not say which others. By the chart of the
        // controllers (https://docs.vrchat.com/docs/touch):
        //  - Fist (1): grip closed, index on the trigger, thumb down.
        //  - Rock N Roll (5): the trigger pulled with the grip open.
        //  - Thumbs Up (7): grip closed, index on the trigger, thumb up.
        //  - Open hand (2), Point (3), Victory (4), Hand Gun (6): index off the trigger.
        // So the trigger is read in the first three (see VRCamAnimator.GripLayer).
        public const int GestureNeutral = 0;
        public const int GestureFist = 1;
        public const int GestureRockNRoll = 5;
        public const int GestureThumbsUp = 7;
        public static readonly int[] TriggerOffGestures = { 2, 3, 4, 6 };
        // A gesture that came from another one with the index already on the
        // trigger has to last this long before its trigger is looked at.
        public const float TrigDwell = 0.15f;

        public const float AfTime = 0.25f;      // a little more than the shader's VRCAM_AF_TIME
        public const float FullTime = 0.15f;    // duration of the shot pulse and of the sound
        public const float TrigHalf = 0.25f;
        public const float TrigHalfRelease = 0.2f;
        public const float TrigFull = 0.75f;
        public const float TrigFullRelease = 0.6f;
        // After a touch on the image the focus frame stays lit this long.
        public const float TouchAfHold = 0.4f;
    }
}
