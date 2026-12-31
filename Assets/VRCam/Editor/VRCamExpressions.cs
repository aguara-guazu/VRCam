// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.

using System.Collections.Generic;
using System.Linq;
using UnityEngine;
using VRC.SDK3.Avatars.ScriptableObjects;
using Control = VRC.SDK3.Avatars.ScriptableObjects.VRCExpressionsMenu.Control;
using ValueType = VRC.SDK3.Avatars.ScriptableObjects.VRCExpressionParameters.ValueType;

namespace VRCam.EditorTools
{
    // Expression parameters and menu of the prop.
    internal static class VRCamExpressions
    {
        public struct Param
        {
            public string Name;
            public ValueType Type;
            public float Default;
            public bool Saved;
            public bool Synced;
        }

        static Param Make(string name, ValueType type, float value, bool saved, bool synced)
        {
            return new Param { Name = name, Type = type, Default = value, Saved = saved, Synced = synced };
        }

        // Only what the others need to see and hear the prop is synced: ten
        // bits. The rest lives in the client of whoever carries it and uses no
        // synced parameter memory.
        //
        // Everything the user sets is saved, so the camera is found as it
        // was left in the last session. What is not saved is what belongs to
        // the moment: whether it is on, a shot or a count in progress, the
        // phone left in the air, the selfie, what is open on the screen, a
        // real phone in its place and what the touch of the screen and the
        // companion app write.
        public static readonly Param[] All =
        {
            Make("On", ValueType.Bool, 0f, false, true),
            Make("Left", ValueType.Bool, 0f, true, true),
            Make("Silent", ValueType.Bool, 0f, true, true),
            Make("Shoot", ValueType.Bool, 0f, false, true),
            // Touch panel and pen. Synced because the others see the pen.
            Make("UiTouch", ValueType.Bool, 1f, true, true),
            // The phone was let go and stays where it is, fixed in the world.
            Make("Loose", ValueType.Bool, 0f, false, true),
            // The phone is in the hand as it was taken, not at the standard
            // grip: the others have to see it the same way.
            Make("Taken", ValueType.Bool, 0f, false, true),
            // Self-timer. `TimerOn` says that the next shot waits, so that the
            // others do not hear the shutter when the trigger is pressed;
            // `Count`, that it is counting, for the lamp and the ticks.
            Make("TimerOn", ValueType.Bool, 0f, false, true),
            Make("Count", ValueType.Bool, 0f, false, true),
            // Who made the prop and where it comes from, on its screen: synced
            // so that the others can read it too. The license asks to keep
            // this switch and its message (Assets/VRCam/LICENSE.md, part 4).
            Make("Credits", ValueType.Bool, 0f, true, true),

            // Holding and self-timer, in the client of whoever carries it.
            Make("Timer", ValueType.Int, 0f, true, false),            // 0 off, 1 to N a time of Spec.TimerSeconds
            Make("TimerLeft", ValueType.Int, 0f, false, false),       // seconds left; the animator writes it
            Make("Tripod", ValueType.Bool, 0f, false, false),         // left fixed in the air from the menu
            Make("GripHold", ValueType.Bool, 1f, true, false),        // the grip of the controller holds and lets go
            // A phone that was let go is taken as it is, in any direction.
            // It is not the `FreeGrip` of earlier versions, which was off
            // unless asked: a saved parameter keeps its value in an avatar
            // that already had it, and this one is on from the start.
            Make("GripFree", ValueType.Bool, 1f, true, false),

            // What the screen shows, which is what the app for phones shows:
            // with a real phone the app writes these, and reads them, so that
            // both screens are always the same (see docs/phone-link.md).
            Make("UiGrid", ValueType.Bool, 0f, true, false),
            Make("UiLevel", ValueType.Bool, 1f, true, false),
            Make("UiLeft", ValueType.Bool, 0f, true, false),          // the button that shoots is at the left
            Make("UiOpen", ValueType.Int, 0f, false, false),          // what is open on it (Spec.Open...)
            Make("UiScroll", ValueType.Float, 0f, false, false),      // how far the settings are scrolled (Spec.ScrollUnit)
            Make("UiShot", ValueType.Bool, 0f, false, false),         // there is a photo to look at; the animator writes it
            // Only the app says these.
            Make("UiSay", ValueType.Int, 0f, false, false),           // what it has to say (Spec.Messages)
            Make("UiMove", ValueType.Int, 0f, false, false),          // what moves the camera without a headset (Spec.MoveCenter)
            Make("UiTurn", ValueType.Int, 0f, false, false),          // how its signs are turned, and one more; 0 when it does not say
            Make("UiRead", ValueType.Float, 0f, false, false),        // how much of the photo the computer has read
            Make("UiSteady", ValueType.Bool, 0f, false, false),
            Make("UiButtons", ValueType.Bool, 0f, false, false),
            Make("UiVibrate", ValueType.Bool, 0f, false, false),
            Make("UiKeep", ValueType.Bool, 0f, false, false),
            // What is closer to the lens than this is hidden (Spec.Near): 0
            // nothing is, 1 what is within 5 cm, 2 within 10 and 3 within 20.
            Make("Near", ValueType.Int, Spec.NearDefault, true, false),
            // Where the pen is on the screen, written by the contacts. They
            // are listed so that what copies them finds them.
            Make("T/TapX", ValueType.Float, 0f, false, false),
            Make("T/TapY", ValueType.Float, 0f, false, false),
            // And where it was put down, when it drags something.
            Make("DragX", ValueType.Float, 0f, false, false),
            Make("DragY", ValueType.Float, 0f, false, false),
            // The focus point that a touch on the image leaves: across and up
            // the image, as the camera sees it.
            Make("AFX", ValueType.Float, 0.5f, false, false),
            Make("AFY", ValueType.Float, 0.5f, false, false),
            Make("Tap", ValueType.Bool, 0f, false, false),            // the image was touched; the trigger layer takes it
            // Follow focus: the camera follows what was touched on the image
            // until the image is touched again or the focus mode changes.
            Make("Follow", ValueType.Bool, 0f, false, false),
            // The camera looks out of the screen, at whoever holds the phone.
            Make("Selfie", ValueType.Bool, 0f, false, false),

            Make("Shutter", ValueType.Float, 0.6667f, true, false),   // 1/125 s
            Make("Aperture", ValueType.Float, 0.375f, true, false),   // f/4
            Make("ISO", ValueType.Float, 0.0909f, true, false),       // ISO 100
            Make("EVComp", ValueType.Float, 0.5f, true, false),       // 0 EV
            Make("Zoom", ValueType.Float, Spec.DefaultZoom, true, false),
            Make("Focus", ValueType.Float, 0.5f, true, false),
            Make("SceneEV", ValueType.Float, 0.6667f, true, false),   // EV 12

            Make("Mode", ValueType.Int, 1f, true, false),             // 0 P, 1 A, 2 S, 3 M
            Make("AFMode", ValueType.Int, 0f, true, false),           // 0 AF-S, 1 AF-C, 2 MF
            // The focus area is the middle of the image unless this asks for
            // its very centre. It is not the `AFArea` of earlier versions,
            // which was the other way round: a saved parameter keeps its
            // value in an avatar that already had it, and the camera has to
            // start with the middle of the image.
            Make("AFSpot", ValueType.Bool, 0f, true, false),
            Make("Peaking", ValueType.Bool, 0f, true, false),
            Make("AutoISO", ValueType.Bool, 1f, true, false),
            Make("VRCOut", ValueType.Bool, 0f, true, false),
            Make("Monitor", ValueType.Bool, 0f, true, false),
            // The image and the screen stop turning with the phone.
            Make("TurnLock", ValueType.Bool, 0f, true, false),
            // Sensor size: 0 automatic, 1 to N a fixed one of Spec.Sensors.
            Make("Sensor", ValueType.Int, 0f, true, false),

            // Link with the companion app, over OSC.
            Make("Link", ValueType.Bool, 0f, false, false),
            Make("Page", ValueType.Float, 0f, false, false),
            Make("Half", ValueType.Bool, 0f, false, false),
            Make("Full", ValueType.Bool, 0f, false, false),
            Make("AFLock", ValueType.Bool, 0f, false, false),
            // Sensor size the app proposes from the headset; 0 = no proposal.
            Make("SensorAuto", ValueType.Int, 0f, false, false),

            // Phone mode: a real phone takes the place of the prop. The app
            // writes where it is (see docs/phone-link.md): the place, -1 to
            // 1, and the turn, 0 to 1, where 0.5 is none.
            Make("Phone", ValueType.Bool, 0f, false, false),
            Make("PhX", ValueType.Float, 0f, false, false),
            Make("PhY", ValueType.Float, 0f, false, false),
            Make("PhZ", ValueType.Float, 0f, false, false),
            Make("PhYaw", ValueType.Float, 0.5f, false, false),
            Make("PhPitch", ValueType.Float, 0.5f, false, false),
            Make("PhRoll", ValueType.Float, 0.5f, false, false),
        };

        // Language of the texts of the screen: 0 English, 1 Spanish (the
        // texture of texts has no Japanese). It starts in the language of
        // the menu that was installed, so it travels with each menu and not
        // with the rest of the parameters (see VRCamBuilder.Build).
        public const string Language = "Lang";

        public static float ScreenLanguage(VRCamLanguage language)
        {
            return language == VRCamLanguage.Spanish ? 1f : 0f;
        }

        public const string Folder = Spec.Generated + "/Expressions";

        // The menus of one language.
        public static string MenuFolder(VRCamLanguage language)
        {
            return Folder + "/" + VRCamLanguages.Code(language);
        }

        static VRCExpressionParameters ParameterAsset(IEnumerable<Param> list, string file)
        {
            var asset = ScriptableObject.CreateInstance<VRCExpressionParameters>();
            asset.parameters = list
                .Select(p => new VRCExpressionParameters.Parameter
                {
                    name = Spec.P(p.Name),
                    valueType = p.Type,
                    defaultValue = p.Default,
                    saved = p.Saved,
                    networkSynced = p.Synced,
                })
                .ToArray();
            return VRCamBuilder.Save(asset, file);
        }

        public static VRCExpressionParameters Parameters()
        {
            return ParameterAsset(All, Folder + "/VRCam Parameters.asset");
        }

        // The same parameters and the language of the screen, for the menu of one language.
        public static VRCExpressionParameters Parameters(VRCamLanguage language)
        {
            var list = All.Concat(new[] { Make(Language, ValueType.Int, ScreenLanguage(language), true, false) });
            return ParameterAsset(list, MenuFolder(language) + "/VRCam Parameters " + VRCamLanguages.Code(language) + ".asset");
        }

        // Every entry has its icon. `icon` is the name of its image, which
        // tools/dev/make-icons.py draws: what is a thing is white and what is
        // camera notation (P, ISO, AF-S, the seconds, the megapixels), amber,
        // the color of the values on the screen. The languages share them.
        static Control Toggle(string icon, string label, string parameter, float value = 1f)
        {
            return new Control { name = label, icon = VRCamBuilder.MenuIcon(icon), type = Control.ControlType.Toggle, parameter = new Control.Parameter { name = Spec.P(parameter) }, value = value };
        }

        static Control Button(string icon, string label, string parameter)
        {
            return new Control { name = label, icon = VRCamBuilder.MenuIcon(icon), type = Control.ControlType.Button, parameter = new Control.Parameter { name = Spec.P(parameter) }, value = 1f };
        }

        static Control Radial(string icon, string label, string parameter)
        {
            return new Control
            {
                name = label,
                icon = VRCamBuilder.MenuIcon(icon),
                type = Control.ControlType.RadialPuppet,
                parameter = new Control.Parameter { name = string.Empty },
                subParameters = new[] { new Control.Parameter { name = Spec.P(parameter) } },
            };
        }

        static Control Sub(string icon, string label, VRCExpressionsMenu menu)
        {
            return new Control { name = label, icon = VRCamBuilder.MenuIcon(icon), type = Control.ControlType.SubMenu, parameter = new Control.Parameter { name = string.Empty }, subMenu = menu };
        }

        // The menu is the same in every language: only the text of each entry
        // changes. Each language keeps its files in a folder of its own.
        sealed class Writer
        {
            readonly VRCamLanguage language;

            public Writer(VRCamLanguage language)
            {
                this.language = language;
            }

            public string T(string english, string spanish, string japanese)
            {
                return VRCamLanguages.Pick(language, english, spanish, japanese);
            }

            public VRCExpressionsMenu Menu(string file, params Control[] controls)
            {
                var asset = ScriptableObject.CreateInstance<VRCExpressionsMenu>();
                asset.controls = controls.ToList();
                return VRCamBuilder.Save(asset, MenuFolder(language) + "/" + file + ".asset");
            }
        }

        // What the menu of the avatar gets: one entry, with the mark of the
        // phone, that opens the menu of the prop.
        public const string EntryName = "Nitro Cam";

        public static VRCExpressionsMenu EntryMenu(VRCamLanguage language, VRCExpressionsMenu main)
        {
            return new Writer(language).Menu("VRCam Entry", Sub("Mark", EntryName, main));
        }

        public static VRCExpressionsMenu MainMenu(VRCamLanguage language)
        {
            var w = new Writer(language);

            var mode = w.Menu(
                "VRCam Menu Mode",
                Toggle("ModeP", w.T("P · Program", "P · Programa", "P · プログラム"), "Mode", 0f),
                Toggle("ModeA", w.T("A · Aperture", "A · Apertura", "A · 絞り優先"), "Mode", 1f),
                Toggle("ModeS", w.T("S · Shutter", "S · Velocidad", "S · シャッター優先"), "Mode", 2f),
                Toggle("ModeM", w.T("M · Manual", "M · Manual", "M · マニュアル"), "Mode", 3f));

            var exposure = w.Menu(
                "VRCam Menu Exposure",
                Radial("Shutter", w.T("Shutter speed", "Velocidad", "シャッター速度"), "Shutter"),
                Radial("Aperture", w.T("Aperture", "Apertura", "絞り"), "Aperture"),
                Radial("Iso", "ISO", "ISO"),
                Toggle("IsoAuto", w.T("Auto ISO", "ISO auto", "ISOオート"), "AutoISO"),
                Radial("Exposure", w.T("Exposure comp.", "Compensación", "露出補正"), "EVComp"),
                Radial("Light", w.T("Scene light", "Luz de escena", "シーンの明るさ"), "SceneEV"));

            var focus = w.Menu(
                "VRCam Menu Focus",
                Toggle("AfS", w.T("AF-S · Single", "AF-S · Único", "AF-S · シングル"), "AFMode", 0f),
                Toggle("AfC", w.T("AF-C · Continuous", "AF-C · Continuo", "AF-C · 連続"), "AFMode", 1f),
                Toggle("Mf", w.T("MF · Manual", "MF · Manual", "MF · マニュアル"), "AFMode", 2f),
                Radial("Distance", w.T("Manual focus", "Foco manual", "マニュアルフォーカス"), "Focus"),
                Toggle("Spot", w.T("Center spot", "Punto central", "中央スポット"), "AFSpot"),
                Toggle("Peaking", w.T("Focus peaking", "Resalte", "ピーキング"), "Peaking"));

            var sizes = new List<Control> { Toggle("SensorAuto", w.T("Auto", "Automático", "オート"), "Sensor", 0f) };
            for (int number = 1; number <= Spec.Sensors.Length; number++)
            {
                sizes.Add(Toggle(Spec.SensorIcon(number), Spec.SensorLabel(number), "Sensor", number));
            }
            var sensor = w.Menu("VRCam Menu Sensor", sizes.ToArray());

            // What is near the lens is hidden: the fingers that hold the phone, for one.
            var near = w.Menu(
                "VRCam Menu Near",
                Toggle("NearOff", w.T("Off", "Apagado", "オフ"), "Near", 0f),
                Toggle("Near5", "5 cm", "Near", 1f),
                Toggle("Near10", "10 cm", "Near", 2f),
                Toggle("Near20", "20 cm", "Near", 3f));

            // What the screen shows.
            var screen = w.Menu(
                "VRCam Menu Interface",
                Toggle("Touch", w.T("Touch panel", "Panel táctil", "タッチパネル"), "UiTouch"),
                Toggle("Grid", w.T("Grid", "Cuadrícula", "グリッド"), "UiGrid"),
                Toggle("Level", w.T("Level", "Nivel", "水準器"), "UiLevel"),
                Toggle("ShutterLeft", w.T("Shutter on the left", "Disparador a la izquierda", "シャッターを左に"), "UiLeft"),
                // The texts of the screen; it has English and Spanish.
                Toggle("Language", w.T("Spanish screen", "Texto en español", "スペイン語表示"), Language),
                // Who made it, on the screen. The license asks to keep it.
                Toggle("Credits", w.T("Credits", "Créditos", "クレジット"), "Credits"));

            var timerEntries = new List<Control> { Toggle("TimerOff", w.T("Off", "Apagado", "オフ"), "Timer", 0f) };
            for (int choice = 1; choice <= Spec.TimerSeconds.Length; choice++)
            {
                int seconds = Spec.TimerSeconds[choice - 1];
                timerEntries.Add(Toggle("Timer" + seconds, w.T(seconds + " s", seconds + " s", seconds + "秒"), "Timer", choice));
            }
            var timer = w.Menu("VRCam Menu Timer", timerEntries.ToArray());

            // Holding the phone, leaving it in the air and the self-timer.
            var tripod = w.Menu(
                "VRCam Menu Tripod",
                Toggle("Pin", w.T("Leave it here", "Dejarla aquí", "ここに置く"), "Tripod"),
                Toggle("Selfie", w.T("Selfie", "Selfie", "自撮り"), "Selfie"),
                Sub("Timer", w.T("Self-timer", "Temporizador", "セルフタイマー"), timer),
                Toggle("GripHold", w.T("Grip to hold", "Agarrar y soltar", "グリップで持つ"), "GripHold"),
                Toggle("GripFree", w.T("Free grip", "Agarre libre", "自由な持ち方"), "GripFree"),
                // On while a real phone moves the camera (the app turns it
                // on); from here it is taken back to the hand.
                Toggle("Phone", w.T("Real phone", "Celular real", "実機スマホ"), "Phone"),
                // Of the real phone.
                Toggle("Steady", w.T("Steady shot", "Estabilizador", "手ブレ補正"), "UiSteady"));

            var settings = w.Menu(
                "VRCam Menu Settings",
                Toggle("LeftHand", w.T("Left-handed", "Modo zurdo", "左利きモード"), "Left"),
                Toggle("Silent", w.T("Silent", "Silencio", "サイレント"), "Silent"),
                Toggle("TurnLock", w.T("Lock rotation", "Bloquear giro", "向きをロック"), "TurnLock"),
                Toggle("Monitor", w.T("Desktop view", "Vista en PC", "デスクトップ表示"), "Monitor"),
                Toggle("VrcCamera", w.T("VRChat camera", "Cámara VRChat", "VRChatカメラ"), "VRCOut"),
                Sub("Near", w.T("Hide what is near", "Ocultar lo cercano", "近くを隠す"), near),
                Sub("Sensor", w.T("Sensor", "Sensor", "センサー"), sensor),
                Sub("Interface", w.T("Interface", "Interfaz", "インターフェース"), screen));

            return w.Menu(
                "VRCam Menu",
                Toggle("Power", w.T("Power", "Encender", "電源"), "On"),
                Button("Shoot", w.T("Shoot", "Disparar", "シャッター"), "Shoot"),
                Radial("Zoom", w.T("Zoom", "Zoom", "ズーム"), "Zoom"),
                Sub("Pasm", w.T("Mode", "Modo", "モード"), mode),
                Sub("Exposure", w.T("Exposure", "Exposición", "露出"), exposure),
                Sub("Focus", w.T("Focus", "Enfoque", "フォーカス"), focus),
                Sub("Tripod", w.T("Tripod", "Trípode", "三脚"), tripod),
                Sub("Settings", w.T("Settings", "Ajustes", "設定"), settings));
        }
    }
}
