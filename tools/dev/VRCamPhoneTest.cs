using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using UnityEditor;
using UnityEditor.Animations;
using UnityEditor.SceneManagement;
using UnityEngine;
using VRC.SDK3.Dynamics.Constraint.Components;

namespace VRCam.EditorTools.Dev
{
    // Tests the phone mode of the prop (see docs/phone-link.md): the
    // parameters move the camera where they say, the stage stays in the world
    // and the strip carries the truth. Apart from the rest of the suite, so
    // that it can be run on its own: tools/dev/unity-test.sh phone
    public static class VRCamPhoneTest
    {
        static string OutDir { get { return Path.GetFullPath(Path.Combine(Application.dataPath, "..", "testout-phone")); } }
        static readonly StringBuilder Report = new StringBuilder();
        static int failures;

        static void Log(string text)
        {
            Report.AppendLine(text);
            Debug.Log("VRCAM: " + text);
        }

        static void Check(string what, bool ok)
        {
            Log((ok ? "ok    " : "WRONG ") + what);
            failures += ok ? 0 : 1;
        }

        static string F(float v) { return v.ToString("0.######", CultureInfo.InvariantCulture); }
        static string F(Vector3 v) { return "(" + F(v.x) + ", " + F(v.y) + ", " + F(v.z) + ")"; }

        public static void Run()
        {
            int code = 0;
            try
            {
                Directory.CreateDirectory(OutDir);
                VRCamBuilder.BuildBatch();
                PhoneTest();
                code = failures > 0 ? 1 : 0;
                Log(failures + " failures");
            }
            catch (Exception e)
            {
                Log("FAILED " + e);
                code = 1;
            }
            File.WriteAllText(Path.Combine(OutDir, "report.txt"), Report.ToString());
            EditorApplication.Exit(code);
        }

        // Steps the constraints as VRChat does, in the editor (see HoldTest in VRCamDevTest.cs).
        sealed class Constraints
        {
            readonly VRCParentConstraint[] all;
            readonly MethodInfo update, finish;

            public Constraints(params VRCParentConstraint[] constraints)
            {
                all = constraints;
                var assembly = typeof(VRC.Dynamics.VRCConstraintSource).Assembly;
                var manager = assembly.GetType("VRC.Dynamics.VRCConstraintManager");
                var scheduler = assembly.GetType("VRC.Dynamics.VRCDynamicsScheduler");
                const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;
                manager.GetProperty("CanExecuteConstraintJobsInEditMode", flags).SetValue(null, true);
                foreach (var constraint in all)
                {
                    manager.GetMethod("RegisterConstraint", flags).Invoke(null, new object[] { constraint });
                }
                update = scheduler.GetMethod("UpdateConstraints", flags);
                finish = scheduler.GetMethod("FinalizeJob", flags);
            }

            public void Step()
            {
                foreach (var constraint in all)
                {
                    constraint.ApplyConfigurationChanges();
                }
                update.Invoke(null, new object[] { true });
                finish.Invoke(null, null);
            }
        }

        static void Set(Animator animator, string name, float value)
        {
            var p = animator.parameters.First(x => x.name == name);
            if (p.type == AnimatorControllerParameterType.Float) animator.SetFloat(name, value);
            else if (p.type == AnimatorControllerParameterType.Int) animator.SetInteger(name, Mathf.RoundToInt(value));
            else animator.SetBool(name, value > 0.5f);
        }

        static uint[] Strip(Color32[] pixels, int width, int height)
        {
            var bytes = new byte[192];
            for (int i = 0; i < 64; i++)
            {
                // GetPixels32 starts at the bottom row.
                var p = pixels[(height - 1 - 17) * width + 80 + i];
                bytes[i * 3] = p.r;
                bytes[i * 3 + 1] = p.g;
                bytes[i * 3 + 2] = p.b;
            }
            return Enumerable.Range(0, 48).Select(i => BitConverter.ToUInt32(bytes, i * 4)).ToArray();
        }

        static float Real(uint word) { return BitConverter.ToSingle(BitConverter.GetBytes(word), 0); }
        static Vector3 Three(uint[] w, int at) { return new Vector3(Real(w[at]), Real(w[at + 1]), Real(w[at + 2])); }

        static bool SumFits(uint[] words)
        {
            uint sum = 0;
            foreach (uint word in words.Take(47))
            {
                sum += (word & 255) + ((word >> 8) & 255) + ((word >> 16) & 255) + (word >> 24);
            }
            return sum == words[47];
        }

        static void PhoneTest()
        {
            EditorSceneManager.NewScene(NewSceneSetup.EmptyScene, NewSceneMode.Single);
            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(Spec.PrefabPath);
            var controller = AssetDatabase.LoadAssetAtPath<AnimatorController>(Spec.Generated + "/Animator/VRCam FX.controller");

            // Everything the controller animates in the new objects exists.
            var instance = (GameObject)PrefabUtility.InstantiatePrefab(prefab);
            var missing = new HashSet<string>();
            int bindings = 0;
            foreach (var clip in controller.animationClips)
            {
                foreach (var binding in AnimationUtility.GetCurveBindings(clip))
                {
                    if (!binding.path.StartsWith(Spec.Stage) && binding.path != Spec.Mount && !binding.propertyName.StartsWith("material._Ph"))
                    {
                        continue;
                    }
                    bindings++;
                    float value;
                    if (!AnimationUtility.GetFloatValue(instance, binding, out value) && !binding.propertyName.StartsWith("localEulerAnglesRaw"))
                    {
                        missing.Add(binding.path + ":" + binding.propertyName);
                    }
                }
            }
            Check(bindings + " animated values of the phone mode, all of them exist" + (missing.Count > 0 ? "; missing " + string.Join(", ", missing) : ""), missing.Count == 0 && bindings > 0);

            // An avatar somewhere, turned and scaled.
            var root = instance;
            root.transform.position = new Vector3(3f, 0.5f, -2f);
            root.transform.rotation = Quaternion.Euler(0f, 40f, 0f);
            root.transform.localScale = Vector3.one * 1.3f;
            Func<string, Transform> at = path => root.transform.Find(path);
            at(Spec.AnchorR).localPosition = new Vector3(0.3f, 1.1f, 0.2f);
            at(Spec.AnchorL).localPosition = new Vector3(-0.3f, 1.1f, 0.2f);
            var stage = at(Spec.Stage);
            var mount = at(Spec.Mount);
            var rig = at(Spec.Rig);
            var animator = root.AddComponent<Animator>();
            animator.runtimeAnimatorController = controller;
            animator.cullingMode = AnimatorCullingMode.AlwaysAnimate;
            foreach (var p in controller.parameters)
            {
                Set(animator, p.name, p.type == AnimatorControllerParameterType.Float ? p.defaultFloat : 0f);
            }
            Set(animator, "IsLocal", 1f);
            Set(animator, Spec.P("On"), 1f);
            Set(animator, Spec.P("Link"), 1f);
            var constraints = new Constraints(stage.GetComponent<VRCParentConstraint>(), mount.GetComponent<VRCParentConstraint>(), rig.GetComponent<VRCParentConstraint>());
            Action<int> run = frames =>
            {
                for (int i = 0; i < frames; i++)
                {
                    animator.Update(1f / 60f);
                    constraints.Step();
                }
            };
            Func<string, string, bool> stateIs = (layer, state) => animator.GetCurrentAnimatorStateInfo(animator.GetLayerIndex(layer)).IsName(state);
            run(4);
            Check("without phone mode the camera is in the hand", (mount.position - at(Spec.AnchorR).position).magnitude < 1e-4f && stateIs("VRCam Phone", "In the hand") && stage.gameObject.activeSelf);

            Set(animator, Spec.P("Link"), 0f);
            Set(animator, Spec.P("Phone"), 1f);
            run(4);
            Check("without the companion app the phone mode does not start", stateIs("VRCam Phone", "In the hand") && stateIs("VRCam Hand", "right hand"));
            Set(animator, Spec.P("Link"), 1f);
            run(4);
            var stageAt = stage.position;
            var stageTurn = stage.rotation;
            Check("phone mode: " + F(stageAt) + " is the place of the avatar", stateIs("VRCam Phone", "Real phone") && (stageAt - root.transform.position).magnitude < 1e-4f);
            Check("the other layers know: grab, grip, hand, output", stateIs("VRCam Grab", "Real phone") && stateIs("VRCam Grip", "Open") && stateIs("VRCam Hand", "Real phone, right hand") && stateIs("VRCam Output", "On") && at(Spec.CamOutput).gameObject.activeSelf);

            // The avatar walks away; the stage stays.
            root.transform.position += new Vector3(4f, 0f, 1f);
            root.transform.rotation = Quaternion.Euler(0f, -100f, 0f);
            run(2);
            Check("the avatar walks and the stage stays: " + F((stage.position - stageAt).magnitude * 1000f) + " mm", (stage.position - stageAt).magnitude < 1e-4f && Quaternion.Angle(stage.rotation, stageTurn) < 0.02f);

            // The trigger of the hand does nothing.
            Set(animator, "GestureRight", Spec.GestureFist);
            Set(animator, "GestureRightWeight", 1f);
            run(20);
            Check("the trigger of the controller does not shoot", stateIs("VRCam Grip", "Open") && stateIs("VRCam Trigger", "Idle"));
            Set(animator, "GestureRight", 0f);
            Set(animator, "GestureRightWeight", 0f);

            // The camera goes where the parameters say.
            var state = at(Spec.Cameras + "/CAM-StateA").GetComponent<Camera>();
            var output = at(Spec.CamOutput).GetComponent<Camera>();
            const int width = 1280, height = 720;
            var target = new RenderTexture(width, height, 24, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB);
            output.targetTexture = target;
            var picture = new Texture2D(width, height, TextureFormat.RGBA32, false);
            Func<Color32[]> shoot = () =>
            {
                state.Render();
                output.Render();
                RenderTexture.active = target;
                picture.ReadPixels(new Rect(0, 0, width, height), 0, 0);
                picture.Apply();
                RenderTexture.active = null;
                return picture.GetPixels32();
            };
            var headAt = new Vector3(3.1f, 2.2f, -1.9f);
            var headTurn = Quaternion.Euler(12f, 77f, -5f);
            Shader.SetGlobalVector("_VRChatScreenCameraPos", headAt);
            Shader.SetGlobalVector("_VRChatScreenCameraRot", new Vector4(headTurn.x, headTurn.y, headTurn.z, headTurn.w));
            Shader.SetGlobalInteger("_VRChatTimeUTCUnixSeconds", 1798454000);
            Shader.SetGlobalInteger("_VRChatTimeEncoded2", 789 | (1 << 11));

            var places = new[]
            {
                new[] { 0f, 0f, 0f, 0f, 0f, 0f },
                new[] { 0.05f, 0f, 0f, 0f, 0f, 0f },
                new[] { 0.0123f, 0.0171f, -0.0214f, 33f, -21f, 14f },
                new[] { -0.7341f, 0.0032f, 0.9124f, -171.3f, 64.2f, -88.8f },
                new[] { 0.000001f, 0.013f, 0.00002f, 0.01f, -0.02f, 0.005f },
                new[] { 0.021f, 0.0141f, 0.0052f, 179.9f, 0.4f, 91.7f },
            };
            float worstPlace = 0f, worstTurn = 0f, worstStrip = 0f, worstStripTurn = 0f;
            uint[] words = null;
            Color32[] pixels = null;
            foreach (var p in places)
            {
                Set(animator, Spec.P("PhX"), p[0]);
                Set(animator, Spec.P("PhY"), p[1]);
                Set(animator, Spec.P("PhZ"), p[2]);
                Set(animator, Spec.P("PhYaw"), (p[3] + 180f) / 360f);
                Set(animator, Spec.P("PhPitch"), (p[4] + 180f) / 360f);
                Set(animator, Spec.P("PhRoll"), (p[5] + 180f) / 360f);
                run(1);
                var place = stage.TransformPoint(new Vector3(p[0], p[1], p[2]) * Spec.PhoneRange);
                var turn = stage.rotation * Quaternion.Euler(p[4], p[3], p[5]);
                float apart = (mount.position - place).magnitude, turned = Quaternion.Angle(mount.rotation, turn);
                worstPlace = Mathf.Max(worstPlace, apart);
                worstTurn = Mathf.Max(worstTurn, turned);
                pixels = shoot();
                words = Strip(pixels, width, height);
                var camera = state.transform;
                float drawn = (Three(words, 17) - camera.position).magnitude;
                var seen = Quaternion.LookRotation(Vector3.Cross(Three(words, 11), Three(words, 14)), Three(words, 14));
                worstStrip = Mathf.Max(worstStrip, drawn);
                worstStripTurn = Mathf.Max(worstStripTurn, Quaternion.Angle(seen, camera.rotation));
                bool same = Enumerable.Range(0, 3).All(i => Mathf.Abs(Real(words[21 + i]) - p[i]) < 2e-7f) && Enumerable.Range(0, 3).All(i => Mathf.Abs(Real(words[24 + i]) * 360f - 180f - p[3 + i]) < 1e-3f);
                Check("place " + string.Join(", ", p.Select(F)) + ": in the same frame, " + F(apart * 1000f) + " mm and " + F(turned) + " degrees off; the strip fits: " + (SumFits(words) && same), apart < 2e-4f * Mathf.Max(1f, new Vector3(p[0], p[1], p[2]).magnitude * 5f) && turned < 0.03f && SumFits(words) && same);
            }
            Log("worst: " + F(worstPlace * 1000f) + " mm, " + F(worstTurn) + " degrees; in the strip " + F(worstStrip * 1000f) + " mm, " + F(worstStripTurn) + " degrees");
            Check("the strip says where the camera was", worstStrip < 1e-4f && worstStripTurn < 0.03f);

            Check("the strip starts as agreed: " + words[0].ToString("X8") + ", version " + (words[1] & 255) + ", flags " + ((words[1] >> 8) & 65535), words[0] == 0x50435256u && (words[1] & 255) == 1 && ((words[1] >> 8) & 512) == 512 && ((words[1] >> 8) & 4) == 4 && ((words[1] >> 8) & 2) == 0);
            Check("the clock: " + words[2] + " s, " + (words[3] & 1023) + " ms", words[2] == 1798454000 && (words[3] & 65535) == 789);
            Check("the head: " + F(Three(words, 4)), (Three(words, 4) - headAt).magnitude < 1e-6f && Mathf.Abs(Real(words[10]) - headTurn.w) < 1e-6f && Mathf.Abs(Real(words[8]) - headTurn.y) < 1e-6f);
            Check("the scale of the prop: " + F(Real(words[20])), Mathf.Abs(Real(words[20]) - 1.3f) < 1e-4f);
            uint x0 = words[27] & 65535, y0 = words[27] >> 16, w = words[28] & 65535, h = words[28] >> 16;
            Check("the image: " + x0 + ", " + y0 + ", " + w + " x " + h, y0 == 24 && w * 2 == h * 3 && w % 2 == 0 && h % 2 == 0 && x0 % 2 == 0 && x0 + w <= width && y0 + h <= height && h > 680);
            Check("the lens: " + F(Real(words[29])) + " mm", Mathf.Abs(Real(words[29]) - 50f) < 0.1f);
            Check("four equal rows", Enumerable.Range(0, 4).All(row => Enumerable.Range(80, 64).All(x => pixels[(height - 1 - 16 - row) * width + x].Equals(pixels[(height - 1 - 16) * width + x]))));

            // For the test of the companion: the strip and what it says.
            var crop = new Texture2D(256, 40, TextureFormat.RGB24, false);
            for (int y = 0; y < 40; y++)
            {
                for (int x = 0; x < 256; x++)
                {
                    crop.SetPixel(x, 39 - y, pixels[(height - 1 - y) * width + x]);
                }
            }
            crop.Apply();
            File.WriteAllBytes(Path.Combine(OutDir, "phone-strip.png"), crop.EncodeToPNG());
            File.WriteAllText(Path.Combine(OutDir, "phone-strip.txt"), string.Join("\n", words.Select(word => word.ToString("x8"))) + "\n");

            // A page and the strip at once: the tracking goes on while a photo is read.
            Set(animator, Spec.P("Page"), 0.01f);
            Set(animator, Spec.P("PhX"), 0.02f);
            run(2);
            pixels = shoot();
            words = Strip(pixels, width, height);
            var first = pixels[(height - 1 - 17) * width + 16];
            Check("with a page on show the strip is still there", SumFits(words) && words[0] == 0x50435256u && words[28] == 0 && words[31] >> 24 == 1 && Mathf.Abs(Real(words[21]) - 0.02f) < 1e-6f && first.r == 'V' && first.g == 'R' && first.b == 'C');
            Set(animator, Spec.P("Page"), 0f);

            // Left-handed: the cameras are turned inside, and the strip says so.
            Set(animator, Spec.P("Left"), 1f);
            run(3);
            pixels = shoot();
            words = Strip(pixels, width, height);
            var upside = Quaternion.LookRotation(Vector3.Cross(Three(words, 11), Three(words, 14)), Three(words, 14));
            Check("left-handed: the camera is half a turn from the phone", stateIs("VRCam Hand", "Real phone, left hand") && ((words[1] >> 8) & 2) == 2 && Quaternion.Angle(upside, mount.rotation * Quaternion.Euler(0f, 0f, 180f)) < 0.03f);
            // A selfie: the strip keeps saying where the lens is.
            Set(animator, Spec.P("Left"), 0f);
            Set(animator, Spec.P("Selfie"), 1f);
            run(3);
            words = Strip(shoot(), width, height);
            upside = Quaternion.LookRotation(Vector3.Cross(Three(words, 11), Three(words, 14)), Three(words, 14));
            Check("selfie: the strip has the camera of the lens", ((words[1] >> 8) & 8) == 8 && Quaternion.Angle(upside, mount.rotation) < 0.03f);
            Set(animator, Spec.P("Selfie"), 0f);

            // And back to the hand.
            Set(animator, Spec.P("Phone"), 0f);
            run(4);
            Check("back to the hand", (mount.position - at(Spec.AnchorR).position).magnitude < 1e-4f && Quaternion.Angle(mount.rotation, at(Spec.AnchorR).rotation) < 0.02f && stateIs("VRCam Grab", "In the hand") && !at(Spec.CamOutput).gameObject.activeSelf);
            Set(animator, Spec.P("Phone"), 1f);
            run(4);
            Check("again, the stage is where the avatar is now: " + F((stage.position - root.transform.position).magnitude * 1000f) + " mm", (stage.position - root.transform.position).magnitude < 1e-4f);
            // The stage is brought closer in a moment (`Mode::Renewing` in the companion
            // app): what is open on the screen is only put away after a second.
            Set(animator, Spec.P("Phone"), 0f);
            run(24);
            bool waits = stateIs("VRCam Phone", "Was a real phone") && (mount.position - at(Spec.AnchorR).position).magnitude < 1e-4f;
            Set(animator, Spec.P("Phone"), 1f);
            run(4);
            Check("a moment without phone mode does not put away what is open", waits && stateIs("VRCam Phone", "Real phone"));
            Set(animator, Spec.P("Phone"), 0f);
            run(70);
            Check("a second later it does", stateIs("VRCam Phone", "In the hand"));

            // The others: the prop stays in the hand.
            Set(animator, "IsLocal", 0f);
            Set(animator, Spec.P("On"), 0f);
            run(3);
            Set(animator, Spec.P("On"), 1f);
            Set(animator, Spec.P("Phone"), 1f);
            run(4);
            Check("for the others there is no phone mode", stateIs("VRCam Phone", "In the hand") && !stage.gameObject.activeSelf && (mount.position - at(Spec.AnchorR).position).magnitude < 1e-4f);
        }
    }
}
