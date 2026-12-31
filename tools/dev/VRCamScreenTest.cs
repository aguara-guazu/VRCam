using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;
using UnityEngine.Rendering;
using VRC.SDK3.Dynamics.Constraint.Components;

namespace VRCam.EditorTools.Dev
{
    // The screen of the prop, which is the one of the app for phones: how it is
    // drawn, in every position, and what a touch on it does. It is part of the
    // suite (VRCamDevTest.cs) and can be run on its own:
    // tools/dev/unity-test.sh screen, or touch
    public static partial class VRCamDevTest
    {
        public static void RunScreen()
        {
            Batch("testout-screen", ScreenTest);
        }

        public static void RunTouch()
        {
            Batch("testout-touch", TouchTest);
        }

        // ---- Drawing it ------------------------------------------------------
        static Mesh glass;

        // Draws the screen as it is on the body, with the phone held so that it
        // is read upright with its signs turned `quarters` clockwise (1 is the
        // right hand lying down), and `lean` degrees off: the level looks at
        // where the up of the world is.
        static void DrawLcd(Material lcd, RenderTexture target, int quarters = 1, float lean = 0f)
        {
            if (glass == null)
            {
                glass = new Mesh { name = "Glass", hideFlags = HideFlags.HideAndDontSave };
                float w = Spec.ScreenW * 0.0005f, h = Spec.ScreenH * 0.0005f;
                glass.vertices = new[] { new Vector3(-w, -h), new Vector3(w, -h), new Vector3(w, h), new Vector3(-w, h) };
                glass.uv = new[] { new Vector2(0f, 0f), new Vector2(1f, 0f), new Vector2(1f, 1f), new Vector2(0f, 1f) };
                glass.triangles = new[] { 0, 2, 1, 0, 3, 2 };
            }
            var held = Matrix4x4.Rotate(Quaternion.Euler(0f, 0f, 90f * (quarters - 1) + lean));
            var view = Matrix4x4.TRS(new Vector3(0f, 0f, -1f), Quaternion.identity, new Vector3(1f, 1f, 1f)) * held.inverse;
            var commands = new CommandBuffer { name = "Screen" };
            commands.SetRenderTarget(target);
            // The corners of the glass are cut: there, the body shows.
            commands.ClearRenderTarget(true, true, new Color(0.02f, 0.02f, 0.02f, 1f));
            commands.SetViewProjectionMatrices(view, Matrix4x4.Ortho(-Spec.ScreenW * 0.0005f, Spec.ScreenW * 0.0005f, -Spec.ScreenH * 0.0005f, Spec.ScreenH * 0.0005f, 0.1f, 2f));
            commands.DrawMesh(glass, held, lcd, 0, 0);
            Graphics.ExecuteCommandBuffer(commands);
            commands.Release();
        }

        // What is seen, at `density` pixels per dp, as it is read: a picture
        // like the ones of the app.
        static Texture2D ReadLcd(Material lcd, int quarters = 1, float lean = 0f, float density = 3f)
        {
            int along = Mathf.RoundToInt(Spec.Along * density), across = Mathf.RoundToInt(Spec.Across * density);
            var target = new RenderTexture(along, across, 0, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB);
            DrawLcd(lcd, target, quarters, lean);
            var previous = RenderTexture.active;
            RenderTexture.active = target;
            var texture = new Texture2D(along, across, TextureFormat.RGBA32, false, false);
            texture.ReadPixels(new Rect(0, 0, along, across), 0, 0);
            RenderTexture.active = previous;
            target.Release();
            var pixels = texture.GetPixels32();
            int w = along, h = across;
            for (int turn = 0; turn < (5 - quarters) % 4; turn++)
            {
                pixels = Quarter(pixels, w, h);
                int swap = w;
                w = h;
                h = swap;
            }
            if (w != along)
            {
                UnityEngine.Object.DestroyImmediate(texture);
                texture = new Texture2D(w, h, TextureFormat.RGBA32, false, false);
            }
            texture.SetPixels32(pixels);
            texture.Apply();
            return texture;
        }

        static void SaveScreen(Material lcd, string file, int quarters, float lean = 0f)
        {
            var texture = ReadLcd(lcd, quarters, lean);
            File.WriteAllBytes(Path.Combine(OutDir, file + ".png"), texture.EncodeToPNG());
            UnityEngine.Object.DestroyImmediate(texture);
        }

        // A point of the image, from 0 to 1 as the camera has it, in the
        // millimeters of Spec.ScreenPoint, for the right hand.
        static Vector2 OnImage(float across, float up)
        {
            var band = Spec.ImageBand(false);
            return Spec.Millimeters(new Vector2(up * Spec.Across, Mathf.Lerp(band.From, band.To, across)));
        }

        static int CountDifferent(Texture2D a, Texture2D b, float limit = 0.1f)
        {
            var one = a.GetPixels32();
            var other = b.GetPixels32();
            return Enumerable.Range(0, one.Length).Count(i => Mathf.Abs(one[i].g - other[i].g) > 255f * limit);
        }

        static void ScreenTest()
        {
            GameObject root;
            NewSceneWithProp(out root);
            Find(root, Spec.Rig).gameObject.SetActive(true);
            Find(root, Spec.Local).gameObject.SetActive(true);
            var pipeline = SensorMaterial("Pipeline", Spec.DefaultSensor);
            var lcd = SensorMaterial("LCD", Spec.DefaultSensor);
            UseSensor(root, Spec.DefaultSensor);
            var cameras = SensorCameras(root, Spec.DefaultSensor);
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                failures += ok ? 0 : 1;
            };

            var screens = Enumerable.Range(1, Spec.Sensors.Length).Select(n => SensorMaterial("LCD", n)).Concat(new[] { StandbyMaterial() }).ToArray();
            check("the " + screens.Length + " materials of the screen have the texture of the texts", screens.All(m => m.GetTexture("_VRCamLabels") != null));
            check("the " + screens.Length + " materials of the screen have the texture of the icons", screens.All(m => m.GetTexture("_VRCamIcons") != null));

            // Both materials, as the animator writes them.
            Action<string, float> set = (property, value) =>
            {
                if (pipeline.HasProperty(property)) pipeline.SetFloat(property, value);
                if (lcd.HasProperty(property)) lcd.SetFloat(property, value);
            };
            Action<int> wait = frames =>
            {
                for (int i = 0; i < frames; i++)
                {
                    Frame(cameras, 1f / 60f);
                }
            };
            foreach (string looking in Spec.LookingPaths())
            {
                Find(root, looking).GetComponent<Camera>().fieldOfView = Spec.FieldOfView(Spec.DefaultZoom);
            }
            var start = new Dictionary<string, float>
            {
                { "_Zoom", Spec.DefaultZoom }, { "_Mode", 1f }, { "_Aperture", 9f / 24f }, { "_Shutter", 36f / 54f }, { "_ISO", 3f / 33f }, { "_AutoISO", 1f }, { "_AFMode", 0f }, { "_AFArea", 1f },
                { "_Peaking", 0f }, { "_Link", 1f }, { "_Half", 0f }, { "_Full", 0f }, { "_Page", 0f }, { "_SceneEV", 0.6667f }, { "_EVComp", 0.5f }, { "_Focus", 0.5f },
                { "_Quarter", 0f }, { "_UiOpen", 0f }, { "_UiScroll", 0f }, { "_UiSay", 0f }, { "_UiMove", 0f }, { "_UiRead", 0f }, { "_UiGrid", 0f }, { "_UiLevel", 1f }, { "_UiTouch", 1f }, { "_UiLeft", 0f }, { "_Credits", 0f },
                { "_NearPick", 1f }, { "_Phone", 0f }, { "_Lang", 0f }, { "_Timer", 0f }, { "_TimerLeft", 0f }, { "_Left", 0f }, { "_Selfie", 0f }, { "_GripHold", 1f }, { "_GripFree", 1f },
            };
            foreach (var pair in start)
            {
                set(pair.Key, pair.Value);
            }
            wait(60);

            var names = new[] { "camera", "zoom", "shutter", "aperture", "iso", "bias", "focus", "mode" };
            Action<int, string> all = (quarters, suffix) =>
            {
                set("_Quarter", quarters);
                for (int open = 0; open < names.Length; open++)
                {
                    set("_UiOpen", open);
                    wait(30);
                    SaveScreen(lcd, "ui_" + names[open] + suffix, quarters);
                }
                set("_UiOpen", 0f);
            };
            all(0, "_up");
            all(1, "_lying");

            // The other ways to hold it, with what may be drawn over the image.
            set("_UiGrid", 1f);
            for (int quarters = 0; quarters < 4; quarters++)
            {
                set("_Quarter", quarters);
                set("_UiMove", 2f);
                set("_UiSay", 11f + quarters);
                wait(30);
                SaveScreen(lcd, "ui_says_" + quarters, quarters, 3f);
                set("_UiSay", 0f);
                wait(2);
                SaveScreen(lcd, "ui_moves_" + quarters, quarters, 3f);
            }
            set("_UiMove", 0f);
            set("_UiGrid", 0f);
            set("_Quarter", 1f);
            set("_UiLeft", 1f);
            set("_UiOpen", Spec.OpenZoom);
            set("_Timer", 3f);
            wait(30);
            SaveScreen(lcd, "ui_swapped", 1);
            set("_TimerLeft", 7f);
            wait(30);
            SaveScreen(lcd, "ui_count", 1);
            set("_TimerLeft", 0f);
            set("_Timer", 0f);
            set("_UiLeft", 0f);
            set("_UiOpen", 0f);

            // Who made it: over the image, unless the app has something to say.
            foreach (int quarter in new[] { 0, 1 })
            {
                set("_Quarter", quarter);
                wait(40);
                var without = ReadLcd(lcd, quarter);
                set("_Credits", 1f);
                var shown = ReadLcd(lcd, quarter);
                SaveScreen(lcd, "ui_credits_" + quarter, quarter);
                set("_Lang", 1f);
                SaveScreen(lcd, "ui_credits_es_" + quarter, quarter);
                set("_Lang", 0f);
                set("_UiSay", 14f);
                var said = ReadLcd(lcd, quarter);
                set("_Credits", 0f);
                var saidAlone = ReadLcd(lcd, quarter);
                set("_UiSay", 0f);
                int more = CountDifferent(without, shown), twice = CountDifferent(said, saidAlone);
                check("the credits are on the screen (" + more + " pixels), and not over what the app says (" + twice + ")", more > 2000 && twice == 0);
            }

            // The settings, from the top to the end of the list.
            foreach (bool phone in new[] { true, false })
            {
                set("_Phone", phone ? 1f : 0f);
                foreach (bool lying in new[] { false, true })
                {
                    set("_Quarter", lying ? 1f : 0f);
                    set("_UiOpen", Spec.OpenSettings);
                    float most = Spec.ScrollMost(phone, lying);
                    int parts = lying ? 4 : 2;
                    for (int part = 0; part < parts; part++)
                    {
                        set("_UiScroll", most * part / (parts - 1f) / Spec.ScrollUnit);
                        wait(40);
                        SaveScreen(lcd, "ui_settings_" + (phone ? "phone" : "hand") + (lying ? "_lying_" : "_up_") + part, lying ? 1 : 0);
                    }
                }
            }
            // Its texts change with the language.
            set("_UiScroll", 0f);
            set("_Quarter", 0f);
            wait(40);
            var english = ReadLcd(lcd, 0);
            set("_Lang", 1f);
            var spanish = ReadLcd(lcd, 0);
            int differ = CountDifferent(english, spanish);
            check("the settings in English and in Spanish differ in " + differ + " pixels", differ > 2000);
            SaveScreen(lcd, "ui_settings_es", 0);
            set("_UiScroll", Spec.ScrollMost(false, false) / Spec.ScrollUnit);
            wait(40);
            SaveScreen(lcd, "ui_settings_es_end", 0);
            set("_Lang", 0f);
            set("_UiScroll", 0f);
            set("_UiOpen", 0f);
            wait(30);

            // A photo: its small one beside the button, and the whole one.
            set("_Half", 1f);
            wait(25);
            SaveScreen(lcd, "ui_locked", 0);
            set("_Full", 1f);
            for (int i = 0; i < 400 && ReadState((RenderTexture)pipeline.GetTexture("_VRCamStateA"))[1].r < 1.5f; i++)
            {
                wait(1);
            }
            set("_Full", 0f);
            set("_Half", 0f);
            set("_Phone", 1f);
            set("_UiRead", 0.4f);
            wait(130);
            SaveScreen(lcd, "ui_shot_up", 0);
            set("_UiRead", 0f);
            set("_UiOpen", Spec.OpenPhoto);
            wait(30);
            SaveScreen(lcd, "ui_photo_up", 0);
            set("_Quarter", 1f);
            wait(40);
            SaveScreen(lcd, "ui_photo_lying", 1);
            set("_UiOpen", 0f);
            set("_Phone", 0f);
            // The left hand holds the phone turned half a turn.
            set("_Left", 1f);
            set("_Quarter", 3f);
            wait(40);
            SaveScreen(lcd, "ui_left", 3);
            set("_Left", 0f);
            foreach (var pair in start)
            {
                set(pair.Key, pair.Value);
            }
            // What the others see, with the credits and without them.
            var standby = StandbyMaterial();
            SaveScreen(standby, "ui_standby", 1);
            standby.SetFloat("_Credits", 1f);
            SaveScreen(standby, "ui_standby_credits", 1);
            standby.SetFloat("_Credits", 0f);
            Shader.SetGlobalFloat("_VRCamTimeOffset", 0f);
            Shader.SetGlobalFloat("_VRCamTestDt", 0f);
            if (failures > 0)
            {
                throw new Exception(failures + " checks of the screen failed.");
            }
        }

        // ---- Touching it -----------------------------------------------------
        static void TouchTest()
        {
            GameObject root;
            NewSceneWithProp(out root);
            var controller = AssetDatabase.LoadAssetAtPath<AnimatorController>(Spec.Generated + "/Animator/VRCam FX.controller");
            var animator = root.AddComponent<Animator>();
            animator.runtimeAnimatorController = controller;
            animator.cullingMode = AnimatorCullingMode.AlwaysAnimate;
            animator.Rebind();
            var drivers = new DriverEmulator(animator, controller);
            Action advance = () =>
            {
                animator.Update(1f / 60f);
                drivers.Step();
            };
            SetParam(animator, "IsLocal", 1f);
            SetParam(animator, Spec.P("On"), 1f);
            for (int i = 0; i < 10; i++)
            {
                advance();
            }
            int failures = TouchChecks(root, animator, controller, advance);
            if (failures > 0)
            {
                throw new Exception(failures + " checks of the touch failed.");
            }
        }

        // What each touch on the screen does, on a prop that is on, in the right
        // hand and with its values from the start. It leaves it the same way.
        static int TouchChecks(GameObject root, Animator animator, AnimatorController controller, Action advance)
        {
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                failures += ok ? 0 : 1;
            };
            Func<float, float, bool> near = (a, b) => Mathf.Abs(a - b) < 0.002f;
            Action<float> run = seconds =>
            {
                for (float t = 0f; t < seconds; t += 1f / 60f)
                {
                    advance();
                }
            };
            Func<string, string> state = name =>
            {
                int index = Enumerable.Range(0, animator.layerCount).First(i => animator.GetLayerName(i).EndsWith(name));
                var info = animator.GetCurrentAnimatorStateInfo(index);
                var found = controller.layers[index].stateMachine.states.FirstOrDefault(child => info.IsName(child.state.name));
                return found.state != null ? found.state.name : "?";
            };
            var blocks = new Dictionary<string, MaterialPropertyBlock>();
            Func<string, string, float> material = (path, property) =>
            {
                var block = new MaterialPropertyBlock();
                Locate(root, path).GetComponent<MeshRenderer>().GetPropertyBlock(block);
                return block.HasFloat(property) ? block.GetFloat(property) : float.NaN;
            };
            Func<string, float> lcd = property => material(Spec.Lcd, property);
            Func<string, float> mat = property => material(Spec.Pipeline, property);
            Func<string, float> par = name => GetParam(animator, Spec.P(name));
            Action<string, float> put = (name, value) => SetParam(animator, Spec.P(name), value);
            Action<string, float> contact = (name, value) => SetParam(animator, Spec.T(name), value);
            Func<string> touch = () => state("VRCam Touch");

            // The tip of the pen: `at` is a point of the screen in dp, as the
            // phone is seen standing up with the lens on top, and `meters` how far
            // its centre is behind the glass. The contacts read zero from their
            // far edge on, and one at most.
            Action<Vector2, float> pen = (at, meters) =>
            {
                contact("TapX", Mathf.Clamp01(Spec.TapXAt(at.y)));
                contact("TapY", Mathf.Clamp01(Spec.TapYAt(at.x)));
                contact("Depth", Mathf.Clamp01(Spec.DepthAt(meters)));
            };
            const float away = -0.03f, down = 0.002f;
            Action<Vector2> tap = at =>
            {
                pen(at, away);
                run(0.08f);
                pen(at, down);
                run(0.2f);
                pen(at, away);
                run(0.2f);
            };
            // The signs, turned as the side of the phone that is up says; -1 is none.
            Action<int> up = side =>
            {
                for (int s = 0; s < Spec.LevelSides.Length; s++)
                {
                    contact(Spec.LevelSides[s], s == side ? 1f : 0f);
                }
                run(0.1f);
            };
            Func<int, int> sideOf = quarters => Enumerable.Range(0, 4).First(s => Spec.LevelQuarters(s) == quarters);
            Func<Spec.Band, float> middle = band => (band.From + band.To) * 0.5f;
            // Places of the screen.
            bool swapped = false;
            int q = 1;
            Func<int, Vector2> setting = i => new Vector2(32f + 74f * i, middle(Spec.SettingsRail(swapped)));
            Func<int, Vector2> value = i => new Vector2(30f + 60f * i, middle(Spec.ValuesRail(swapped)));
            Func<float, Vector2> below = x => new Vector2(x, middle(Spec.ShutterRail(swapped)));
            // On the image, as it is read: from its right side and from its foot.
            Func<float, float, Vector2> foot = (right, over) =>
            {
                var band = Spec.ImageBand(swapped);
                var size = q % 2 == 1 ? new Vector2(Spec.ImageLong, Spec.Across) : new Vector2(Spec.Across, Spec.ImageLong);
                var read = size - new Vector2(right, over);
                switch (q)
                {
                    case 1: return new Vector2(Spec.Across - read.y, band.From + read.x);
                    case 2: return new Vector2(Spec.Across - read.x, band.To - read.y);
                    case 3: return new Vector2(read.y, band.To - read.x);
                    default: return new Vector2(read.x, band.From + read.y);
                }
            };
            // On the settings and the photo.
            Func<float, float, Vector2> sheet = (u, v) => Spec.FromUpright(new Vector2(u + Spec.InsetLeft(q), v + Spec.InsetTop(q)), q);
            // Moves the pen on the glass, as it is read, in `seconds`.
            Action<Vector2, Vector2, float> drag = (from, to, seconds) =>
            {
                pen(from, away);
                run(0.08f);
                pen(from, down);
                run(0.15f);
                int steps = Mathf.Max(1, Mathf.RoundToInt(seconds * 60f));
                for (int i = 1; i <= steps; i++)
                {
                    pen(Vector2.Lerp(from, to, i / (float)steps), down);
                    advance();
                }
                run(0.5f);
            };
            Action lift = () =>
            {
                pen(new Vector2(Spec.Across, Spec.Along) * 0.5f, away);
                run(0.2f);
            };

            run(0.2f);
            lift();
            var restore = new[] { "Mode", "Zoom", "Shutter", "Aperture", "ISO", "EVComp", "Focus", "SceneEV", "AutoISO", "AFMode", "UiGrid", "UiLevel", "UiTouch", "Near", "Sensor", "AFX", "AFY", "Lang" }
                .ToDictionary(name => name, par);
            check("it starts with nothing open, the level on and what is within 5 cm hidden: _UiOpen " + F(lcd("_UiOpen")) + ", _UiLevel " + F(lcd("_UiLevel")) + ", _UiGrid " + F(lcd("_UiGrid")) + ", _NearPick " + F(lcd("_NearPick")),
                near(lcd("_UiOpen"), 0f) && near(lcd("_UiLevel"), 1f) && near(lcd("_UiGrid"), 0f) && near(lcd("_NearPick"), 1f));
            check("no side read yet, the hand decides: " + state("VRCam Level") + ", _Quarter " + F(mat("_Quarter")), state("VRCam Level") == "Right hand" && near(mat("_Quarter"), 1f));

            // ---- The same, whichever way the phone is held ----
            for (int turn = 0; turn < 5; turn++)
            {
                // The last one: lying down, with the button that shoots at the left.
                swapped = turn == 4;
                q = swapped ? 1 : turn;
                put("UiLeft", swapped ? 1f : 0f);
                up(sideOf(q));
                string way = "signs turned " + q + (swapped ? ", ends swapped" : string.Empty) + ": ";
                check(way + state("VRCam Level") + ", _Quarter " + F(mat("_Quarter")), near(mat("_Quarter"), q) && state("VRCam Level") == "Quarter " + q + (swapped ? ", swapped" : string.Empty));

                // The rail of the settings.
                tap(setting(0));
                bool ok = near(par("Peaking"), 1f) && near(mat("_Peaking"), 1f);
                tap(setting(0));
                ok &= near(par("Peaking"), 0f);
                tap(setting(1));
                ok &= near(par("Selfie"), 1f) && near(mat("_Selfie"), 1f);
                tap(setting(1));
                ok &= near(par("Selfie"), 0f);
                for (int choice = 1; choice <= Spec.TimerSeconds.Length + 1; choice++)
                {
                    tap(setting(2));
                    ok &= near(par("Timer"), choice % (Spec.TimerSeconds.Length + 1));
                }
                check(way + "peaking, selfie and self-timer, on and off again", ok);
                tap(setting(3));
                ok = near(par("UiOpen"), Spec.OpenMode) && near(lcd("_UiOpen"), Spec.OpenMode);
                var modes = new List<float>();
                for (int mode = 3; mode >= 0; mode--)
                {
                    tap(foot(23f + 48f * (3 - mode) + 24f, 38f));
                    modes.Add(par("Mode"));
                }
                ok &= modes.SequenceEqual(new[] { 3f, 2f, 1f, 0f });
                tap(setting(3));
                check(way + "the letter of the mode opens the four, chosen one by one (" + string.Join(", ", modes) + "), and closes them", ok && near(par("UiOpen"), 0f));

                // Each value opens its dial; dragging it changes the value.
                put("Mode", 3f);
                put("AutoISO", 0f);
                put("AFMode", 2f);
                foreach (int what in Spec.Values)
                {
                    string name = Spec.Dials[what - 1];
                    put(name, 0.5f);
                    if (name == "EVComp") put("AutoISO", 1f);
                    run(0.05f);
                    int place = Array.IndexOf(Spec.Values, what);
                    tap(value(place));
                    bool opens = near(par("UiOpen"), what) && near(lcd("_UiOpen"), what);
                    float gap = Spec.DialGap(name);
                    int notches = Mathf.RoundToInt(78f / gap);
                    // To the left, it grows.
                    drag(foot(200f, 34f), foot(200f + notches * gap, 34f), 0.4f);
                    float more = par(name);
                    lift();
                    drag(foot(300f, 34f), foot(300f - 2f * notches * gap, 34f), 0.6f);
                    float less = par(name);
                    lift();
                    float step = 1f / Spec.DialSteps(name);
                    bool moved = Mathf.Abs(more - 0.5f - notches * step) < 1.6f * step && Mathf.Abs(less - more + 2f * notches * step) < 2.1f * step;
                    // To the end, and it does not go beyond.
                    put(name, 1f - 1.5f * step);
                    run(0.05f);
                    drag(foot(100f, 34f), foot(100f + 5f * gap + 60f, 34f), 0.4f);
                    float end = par(name);
                    drag(foot(100f + 5f * gap + 60f, 34f), foot(100f + 5f * gap + 60f - 6f * gap, 34f), 0.3f);
                    float back = par(name);
                    lift();
                    bool stops = end > 1f - 0.8f * step && end < 1f + 0.8f * step && back < end - 3f * step;
                    tap(value(place));
                    check(way + name + " opens (" + opens + "), " + notches + " notches: 0.5 -> " + F(more) + " -> " + F(less) + "; at the end " + F(end) + " and back " + F(back), opens && moved && stops && near(par("UiOpen"), 0f));
                    put(name, restore[name]);
                    put("AutoISO", 0f);
                }
                put("AFMode", 0f);
                put("AutoISO", 1f);
                put("Mode", 1f);

                // The image: a touch focuses there, and held it follows. The point
                // is where the camera has it.
                var band = Spec.ImageBand(swapped);
                var point = new Vector2(0.7f * Spec.Across, Mathf.Lerp(band.From, band.To, 0.25f));
                tap(point);
                ok = Mathf.Abs(par("AFX") - 0.25f) < 0.003f && Mathf.Abs(par("AFY") - 0.7f) < 0.003f && near(par("Follow"), 0f);
                run(1f);
                var other = new Vector2(0.4f * Spec.Across, Mathf.Lerp(band.From, band.To, 0.6f));
                pen(other, away);
                run(0.08f);
                pen(other, down);
                run(Spec.TouchFollow + 0.15f);
                ok &= Mathf.Abs(par("AFX") - 0.6f) < 0.003f && Mathf.Abs(par("AFY") - 0.4f) < 0.003f && near(par("Follow"), 1f) && near(mat("_Follow"), 1f) && state("VRCam Trigger").StartsWith("Touch");
                lift();
                run(0.8f);
                check(way + "a touch on the image focuses there, and held it follows: " + F(par("AFX")) + ", " + F(par("AFY")) + ", follow " + F(par("Follow")), ok);
                put("Follow", 0f);

                // The button that shoots.
                pen(below(180f), away);
                run(0.08f);
                pen(below(180f), down);
                run(0.05f);
                ok = near(par("Shoot"), 1f) && state("VRCam Trigger") == "Menu shot (focusing)";
                put("UiShot", 0f);
                run(0.6f);
                lift();
                run(0.6f);
                ok &= near(par("Shoot"), 0f) && near(par("UiShot"), 1f) && state("VRCam Trigger") == "Idle";
                tap(below(62f));
                ok &= near(par("UiOpen"), Spec.OpenPhoto);
                tap(sheet(36f, 32f));
                check(way + "the button shoots, and the small photo opens and closes", ok && near(par("UiOpen"), 0f));

                // The settings: every row, reached by dragging the list.
                foreach (bool real in new[] { true, false })
                {
                    put("Link", 1f);
                    put("Phone", real ? 1f : 0f);
                    // What the app had open is put away a second after it leaves.
                    run(1.2f);
                    run(0.1f);
                    tap(setting(4));
                    ok = near(par("UiOpen"), Spec.OpenSettings) && near(par("UiScroll"), 0f);
                    bool lying = q % 2 == 1;
                    float wide = lying ? Spec.SettingsWide : Spec.Across;
                    float high = (lying ? Spec.Across : Spec.Along - Spec.EdgeLens) - Spec.SettingsHead;
                    float most = Spec.ScrollMost(real, lying);
                    var wrong = new List<string>();
                    // Drags the list until the row at `at` is in sight, and says where it is.
                    Func<float, float, Vector2> reach = (u, at) =>
                    {
                        for (int tries = 0; tries < 40; tries++)
                        {
                            float seen = at - par("UiScroll") * Spec.ScrollUnit;
                            if (seen > 20f && seen < high - 20f)
                            {
                                return sheet(u, Spec.SettingsHead + seen);
                            }
                            float by = Mathf.Clamp(seen - high * 0.5f, -high * 0.7f, high * 0.7f);
                            var from = sheet(wide * 0.4f, Spec.SettingsHead + high * 0.5f + by * 0.5f);
                            var to = sheet(wide * 0.4f, Spec.SettingsHead + high * 0.5f - by * 0.5f);
                            drag(from, to, 0.35f);
                            lift();
                        }
                        return Vector2.zero;
                    };
                    Action<string[], float> rows = (list, at) =>
                    {
                        for (int i = 0; i < list.Length; i++)
                        {
                            // These two would turn it off, or change hands: the
                            // last ones are checked apart.
                            if (list[i] == "On" || list[i] == "UiTouch" || list[i] == "Left" || list[i] == "UiLeft" || list[i] == "Tripod")
                            {
                                continue;
                            }
                            float before = par(list[i]);
                            var place = reach(wide * 0.8f, at + (i + 0.5f) * Spec.Row);
                            tap(place);
                            float changed = par(list[i]);
                            tap(place);
                            if (!near(changed, 1f - before) || !near(par(list[i]), before))
                            {
                                wrong.Add(list[i] + " " + F(before) + " " + F(changed) + " " + F(par(list[i])));
                            }
                        }
                    };
                    rows(Spec.ImageRows, Spec.ImageRowsAt);
                    rows(Spec.CameraRows(real), Spec.CameraRowsAt);
                    rows(Spec.PhoneRows(real), Spec.PhoneRowsAt(real));
                    foreach (var few in new[] { new { Name = "Near", Count = Spec.Near.Length, At = Spec.NearAt(real) }, new { Name = "Sensor", Count = Spec.Sensors.Length + 1, At = Spec.SizeAt(real) } })
                    {
                        float each = (wide - 54f) / few.Count;
                        float was = par(few.Name);
                        for (int option = few.Count - 1; option >= 0; option--)
                        {
                            tap(reach(27f + (option + 0.5f) * each, few.At + 62f));
                            if (!near(par(few.Name), option))
                            {
                                wrong.Add(few.Name + " " + option + " " + F(par(few.Name)));
                            }
                        }
                        put(few.Name, was);
                    }
                    put("SceneEV", 0.5f);
                    var light = reach(wide * 0.5f, Spec.LightAt(real) + 28f);
                    Vector2 left = light + (sheet(wide * 0.5f - 65f, 0f) - sheet(wide * 0.5f, 0f));
                    float scrolled = par("UiScroll");
                    drag(light, left, 0.3f);
                    lift();
                    if (Mathf.Abs(par("SceneEV") - 0.5f - 5f / 36f) > 1.6f / 36f || !near(par("UiScroll"), scrolled))
                    {
                        wrong.Add("SceneEV " + F(par("SceneEV")));
                    }
                    put("SceneEV", restore["SceneEV"]);
                    // The app has more to scroll: the pen starts from the end of what is here.
                    if (most < 950f)
                    {
                        put("UiScroll", 1f);
                        drag(sheet(wide * 0.4f, Spec.SettingsHead + high * 0.3f), sheet(wide * 0.4f, Spec.SettingsHead + high * 0.5f), 0.3f);
                        lift();
                        float from = par("UiScroll") * Spec.ScrollUnit;
                        if (from > most - high * 0.2f + 26f || from < most - high * 0.2f - 14f)
                        {
                            wrong.Add("from beyond the end " + F(from) + " of " + F(most));
                        }
                    }
                    // The end of the list, and beyond.
                    for (int i = 0; i < (lying ? 7 : 3); i++)
                    {
                        drag(sheet(wide * 0.4f, Spec.SettingsHead + high * 0.85f), sheet(wide * 0.4f, Spec.SettingsHead + high * 0.1f), 0.3f);
                        lift();
                    }
                    float last = par("UiScroll") * Spec.ScrollUnit;
                    if (last < most - 1f || last > most + 13f)
                    {
                        wrong.Add("end of the list " + F(last) + " of " + F(most));
                    }
                    tap(lying ? sheet(Spec.SettingsWide + 150f, 200f) : sheet(wide - 32f, 32f));
                    check(way + "the settings " + (real ? "with a real phone" : "in the hand") + " open (" + ok + "), every row answers and they close" + (wrong.Count > 0 ? "; not these: " + string.Join("; ", wrong) : string.Empty), ok && wrong.Count == 0 && near(par("UiOpen"), 0f));
                }
                put("Phone", 0f);
                run(0.1f);
            }
            put("UiLeft", 0f);
            swapped = false;
            q = 1;
            up(sideOf(1));

            // ---- What the camera decides ----
            foreach (var auto in new[]
            {
                new { Name = "Shutter", Open = Spec.OpenShutter, From = 0f, To = 2f }, new { Name = "Shutter", Open = Spec.OpenShutter, From = 1f, To = 3f },
                new { Name = "Aperture", Open = Spec.OpenAperture, From = 0f, To = 1f }, new { Name = "Aperture", Open = Spec.OpenAperture, From = 2f, To = 3f },
            })
            {
                put("Mode", auto.From);
                put("UiOpen", auto.Open);
                run(0.1f);
                drag(foot(200f, 34f), foot(260f, 34f), 0.3f);
                lift();
                float byHand = par("Mode");
                tap(foot(50f, 90f));
                float again = par("Mode");
                tap(foot(50f, 90f));
                check("turning the dial of " + auto.Name + " in " + "PASM"[(int)auto.From] + " takes it by hand: mode " + F(byHand) + "; Auto gives it back " + F(again) + " and takes it " + F(par("Mode")), near(byHand, auto.To) && near(again, auto.From) && near(par("Mode"), auto.To));
            }
            put("Mode", 1f);
            put("AutoISO", 1f);
            put("UiOpen", Spec.OpenIso);
            run(0.1f);
            drag(foot(200f, 34f), foot(260f, 34f), 0.3f);
            lift();
            bool isoByHand = near(par("AutoISO"), 0f);
            tap(foot(50f, 90f));
            check("the same with the ISO: by hand " + isoByHand + ", and Auto gives it back", isoByHand && near(par("AutoISO"), 1f));
            put("AFMode", 0f);
            put("UiOpen", Spec.OpenFocus);
            run(0.1f);
            drag(foot(200f, 34f), foot(260f, 34f), 0.3f);
            lift();
            bool focusByHand = near(par("AFMode"), 2f);
            tap(foot(100f, 90f));
            bool continuous = near(par("AFMode"), 1f);
            tap(foot(160f, 90f));
            check("the same with the focus: by hand " + focusByHand + ", and its three ways are chosen", focusByHand && continuous && near(par("AFMode"), 0f));
            tap(foot(47f, 90f));
            check("and MF: " + F(par("AFMode")), near(par("AFMode"), 2f));
            put("AFMode", 0f);
            put("Mode", 3f);
            put("AutoISO", 0f);
            put("UiOpen", Spec.OpenBias);
            put("EVComp", 0.5f);
            run(0.1f);
            drag(foot(200f, 34f), foot(260f, 34f), 0.3f);
            lift();
            check("with everything by hand there is nothing to compensate: " + F(par("EVComp")), near(par("EVComp"), 0.5f));
            put("Mode", 1f);
            put("AutoISO", 1f);
            put("UiOpen", 0f);
            run(0.1f);

            // ---- What is near is hidden ----
            var looks = Spec.LookingPaths().Select(path => Locate(root, path).GetComponent<Camera>()).ToArray();
            for (int option = 0; option < Spec.Near.Length; option++)
            {
                put("Near", option);
                run(0.1f);
                check("near " + option + ": the " + looks.Length + " cameras draw from " + F(looks[0].nearClipPlane) + " m on, and the shaders know it: " + F(mat("_SceneNear")) + ", " + F(lcd("_SceneNear")),
                    looks.All(c => near(c.nearClipPlane, Spec.Near[option])) && near(mat("_SceneNear"), Spec.Near[option]) && near(lcd("_SceneNear"), Spec.Near[option]));
            }
            put("Near", 1f);

            // ---- Only from the front of the glass ----
            var peaking = setting(0);
            float now = par("Peaking");
            Func<string, bool> stays = wanted => near(par("Peaking"), now) && touch() == wanted;
            Func<string> says = () => "peaking " + F(par("Peaking")) + ", " + touch();
            pen(peaking, -0.02f);
            run(0.1f);
            pen(peaking, 0.05f);
            run(0.3f);
            now = 1f - now;
            check("finger pushed 5 cm into the phone: it counts once, " + says(), stays("Wait for the tip to lift"));
            pen(peaking, 0.09f);
            run(0.1f);
            pen(peaking, 0.02f);
            run(0.1f);
            check("deeper, and back: nothing more, " + says(), stays("Wait for the tip to lift"));
            pen(new Vector2(-40f, peaking.y), 0.02f);
            run(0.1f);
            check("out by the side of the phone: " + says(), stays("Idle"));
            pen(peaking, 0.02f);
            run(0.2f);
            check("and back in by the side: nothing, " + says(), stays("Idle"));
            pen(peaking, -0.006f);
            run(0.1f);
            pen(peaking, 0.01f);
            run(0.2f);
            check("out of the glass by 6 mm, coming from behind, and in again: nothing, " + says(), stays("Idle"));
            pen(peaking, -0.02f);
            run(0.1f);
            check("well in front of the glass: armed, " + says(), stays("Armed"));
            var nothing = new Vector2(Spec.Across * 0.5f, 10f);
            pen(nothing, 0.03f);
            run(0.1f);
            pen(peaking, 0.03f);
            run(0.2f);
            check("in where there is nothing, and then over a button from inside: nothing, " + says(), stays("Idle"));
            pen(peaking, -0.03f);
            run(0.1f);
            for (int again = 0; again < 3; again++)
            {
                pen(peaking, 0.03f);
                run(0.2f);
                now = 1f - now;
                pen(peaking, -0.006f);
                run(0.1f);
            }
            check("three quick taps, lifting the tip 6 mm each time: all count, " + says(), stays("Armed"));
            if (now > 0.5f)
            {
                tap(peaking);
                now = 0f;
            }
            pen(new Vector2(-10f, peaking.y), away);
            run(0.1f);
            pen(new Vector2(-10f, peaking.y), down);
            run(0.2f);
            check("beside the screen: nothing, " + says(), near(par("Peaking"), 0f));
            lift();

            // ---- Without a headset, the self-timer, the hands ----
            put("UiMove", 1f);
            run(0.05f);
            tap(below(274f));
            bool stick = near(par("UiMove"), 2f) && near(lcd("_UiMove"), 2f);
            tap(below(274f));
            stick &= near(par("UiMove"), 1f);
            tap(below(322f));
            check("the buttons that move the camera open the stick, close it and ask for the camera in front (" + F(par("UiMove")) + ")", stick && near(par("UiMove"), Spec.MoveCenter));
            put("UiMove", 0f);
            run(0.05f);
            tap(below(322f));
            check("with a headset they are not there: " + F(par("UiMove")), near(par("UiMove"), 0f));

            put("Timer", 1f);
            run(0.1f);
            tap(below(180f));
            bool counts = near(par("Count"), 1f) && par("TimerLeft") > 0f;
            tap(below(180f));
            run(0.2f);
            check("the self-timer starts (" + counts + ") and stops from the same button", counts && near(par("Count"), 0f) && near(par("TimerLeft"), 0f));
            put("Timer", 0f);
            run(0.1f);

            // A real phone says how its signs are turned.
            put("UiTurn", 3f);
            run(0.1f);
            bool told = near(mat("_Quarter"), 2f);
            put("UiTurn", 0f);
            run(0.1f);
            check("the app says how the signs are turned (" + told + "), and otherwise the phone itself: " + F(mat("_Quarter")), told && near(mat("_Quarter"), 1f));
            put("TurnLock", 1f);
            up(sideOf(0));
            bool locked = near(mat("_Quarter"), 1f);
            put("TurnLock", 0f);
            run(0.1f);
            check("with the orientation locked they stay (" + locked + ")", locked && near(mat("_Quarter"), 0f));
            up(-1);
            check("no side read: they stay: " + F(mat("_Quarter")), near(mat("_Quarter"), 0f));
            up(sideOf(1));

            // The rows that were left: they change what the others are read with.
            put("Link", 0f);
            q = 1;
            Action<string, float> last_ = (name, scroll) =>
            {
                put("UiOpen", Spec.OpenSettings);
                put("UiScroll", scroll / Spec.ScrollUnit);
                run(0.1f);
                int i = Array.IndexOf(Spec.PhoneRows(false), name);
                float at = i >= 0 ? Spec.PhoneRowsAt(false) + (i + 0.5f) * Spec.Row : Spec.CameraRowsAt + (Array.IndexOf(Spec.CameraRows(false), name) + 0.5f) * Spec.Row;
                tap(sheet(300f, Spec.SettingsHead + at - scroll));
            };
            last_("Tripod", 600f);
            bool tripod = near(par("Tripod"), 1f) && near(lcd("_Tripod"), 1f);
            last_("Tripod", 600f);
            last_("UiLeft", 840f);
            bool shutterLeft = near(par("UiLeft"), 1f);
            last_("UiLeft", 840f);
            check("the row of the tripod (" + tripod + ") and the one of the shutter at the left (" + shutterLeft + "), on and off", tripod && shutterLeft && near(par("Tripod"), 0f) && near(par("UiLeft"), 0f));
            last_("Credits", 900f);
            bool credits = near(par("Credits"), 1f) && near(lcd("_Credits"), 1f);
            last_("Credits", 900f);
            check("the row of the credits, on (" + credits + ") and off", credits && near(par("Credits"), 0f) && near(lcd("_Credits"), 0f));
            last_("Left", 840f);
            put("UiOpen", 0f);
            up(-1);
            run(0.2f);
            var penLink = Locate(root, Spec.Pen).GetComponent<VRCParentConstraint>();
            check("the row of the left hand: Left " + F(par("Left")) + ", the pen goes to the other index (" + F(penLink.GlobalWeight) + ")", near(par("Left"), 1f) && near(lcd("_Left"), 1f) && near(penLink.GlobalWeight, 1f));
            up(sideOf(3));
            q = 3;
            var body = Spec.ImageBand(false);
            tap(new Vector2(0.7f * Spec.Across, Mathf.Lerp(body.From, body.To, 0.25f)));
            check("left-handed, the image is the other way round on the body: " + F(par("AFX")) + ", " + F(par("AFY")), Mathf.Abs(par("AFX") - 0.75f) < 0.003f && Mathf.Abs(par("AFY") - 0.3f) < 0.003f);
            run(1f);
            put("Left", 0f);
            q = 1;
            up(sideOf(1));
            last_("UiTouch", 100f);
            bool off = near(par("UiTouch"), 0f) && !Locate(root, Spec.Touch).gameObject.activeSelf && !Locate(root, Spec.Pen).gameObject.activeSelf;
            put("UiOpen", 0f);
            run(0.1f);
            tap(peaking);
            check("the touch panel turns itself off (" + off + "): no pen, no contacts, nothing answers", off && near(par("Peaking"), 0f));
            put("UiTouch", 1f);
            run(0.3f);
            last_("On", 100f);
            check("and the row of the camera turns it off: On " + F(par("On")), near(par("On"), 0f));
            put("On", 1f);
            put("UiOpen", 0f);
            put("UiScroll", 0f);
            put("UiShot", 0f);
            foreach (var pair in restore)
            {
                put(pair.Key, pair.Value);
            }
            up(-1);
            foreach (string name in new[] { "TapX", "TapY", "Depth" })
            {
                contact(name, 0f);
            }
            run(0.5f);
            return failures;
        }
    }
}
