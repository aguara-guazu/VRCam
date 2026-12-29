using System;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using UnityEditor;
using UnityEditor.Animations;
using UnityEditor.SceneManagement;
using UnityEngine;
using VRC.SDK3.Avatars.ScriptableObjects;
using VRC.SDK3.Dynamics.Constraint.Components;

namespace VRCam.EditorTools.Dev
{
    // Development test: builds the prefab, simulates frames by hand and saves
    // images and pages to review outside Unity. It is not part of the package.
    public static class VRCamDevTest
    {
        static string OutDir { get { return Path.GetFullPath(Path.Combine(Application.dataPath, "..", "testout")); } }
        static readonly StringBuilder Report = new StringBuilder();
        static float clock = 100f;

        static void Log(string text)
        {
            Report.AppendLine(text);
            Debug.Log("VRCAM: " + text);
        }

        static string F(float v) { return v.ToString("0.######", CultureInfo.InvariantCulture); }

        public static void Run()
        {
            int code = 0;
            try
            {
                Directory.CreateDirectory(OutDir);
                foreach (var old in Directory.GetFiles(OutDir))
                {
                    File.Delete(old);
                }
                VRCamBuilder.BuildBatch();
                ShaderTest();
                RenderTest();
                TrailTest();
                PatchTest();
                AnimatorTest();
                HoldTest();
                StatsTest();
                BodyTest();
                PlacementTest();
                VrcfuryTest();
                LanguageTest();
                UploadTest();
                // The simulation writes values in the generated materials. It is
                // rebuilt so that only what the generator writes stays on disk.
                EditorSceneManager.NewScene(NewSceneSetup.DefaultGameObjects, NewSceneMode.Single);
                VRCamBuilder.BuildBatch();
                AssetDatabase.SaveAssets();
                var clean = AssetDatabase.LoadAssetAtPath<Material>(Spec.Generated + "/Materials/MAT-VRCam-Pipeline-S" + Spec.DefaultSensor + ".mat");
                Log("rebuilt material: _Shutter " + F(clean.GetFloat("_Shutter")) + " _Aperture " + F(clean.GetFloat("_Aperture")) + " _Mode " + F(clean.GetFloat("_Mode")) + " _Full " + F(clean.GetFloat("_Full")));
            }
            catch (Exception e)
            {
                Log("FAILED " + e);
                code = 1;
            }
            File.WriteAllText(Path.Combine(OutDir, "report.txt"), Report.ToString());
            EditorApplication.Exit(code);
        }

        // ---- Test scene -----------------------------------------------------
        static void Box(string name, PrimitiveType type, Vector3 position, Vector3 scale, Color color)
        {
            var go = GameObject.CreatePrimitive(type);
            go.name = name;
            go.transform.position = position;
            go.transform.localScale = scale;
            var material = new Material(Shader.Find("Standard"));
            material.color = color;
            go.GetComponent<MeshRenderer>().sharedMaterial = material;
        }

        static GameObject NewSceneWithProp(out GameObject root)
        {
            EditorSceneManager.NewScene(NewSceneSetup.DefaultGameObjects, NewSceneMode.Single);
            Box("Ground", PrimitiveType.Plane, Vector3.zero, new Vector3(6f, 1f, 6f), new Color(0.45f, 0.45f, 0.42f));
            Box("Near", PrimitiveType.Cube, new Vector3(-0.38f, 1.38f, 1.2f), Vector3.one * 0.28f, new Color(0.85f, 0.2f, 0.15f));
            Box("Subject", PrimitiveType.Sphere, new Vector3(0.0f, 1.5f, 2.6f), Vector3.one * 0.6f, new Color(0.2f, 0.7f, 0.25f));
            Box("Far", PrimitiveType.Cube, new Vector3(1.6f, 1.2f, 9f), Vector3.one * 2.4f, new Color(0.2f, 0.3f, 0.85f));
            for (int i = 0; i < 12; i++)
            {
                Box("Post " + i, PrimitiveType.Cylinder, new Vector3(-2.2f + i * 0.4f, 0.6f, 1.5f + i * 1.3f), new Vector3(0.07f, 0.6f, 0.07f), Color.HSVToRGB(i / 12f, 0.7f, 0.9f));
            }
            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(Spec.PrefabPath);
            root = (GameObject)PrefabUtility.InstantiatePrefab(prefab);
            root.transform.position = new Vector3(0f, 1.5f, 0f);
            return prefab;
        }

        static Transform Find(GameObject root, string path)
        {
            var found = root.transform.Find(path);
            if (found == null)
            {
                throw new Exception("Missing: " + path);
            }
            return found;
        }

        static Camera Cam(GameObject root, string name)
        {
            return Find(root, Spec.Cameras + "/" + name).GetComponent<Camera>();
        }

        // The cameras that work with one sensor size, in the order they draw:
        // the ones of the live view, which draw always, and the ones of the
        // capture of that size (under `Shot`), which draw while the shutter
        // is open.
        static Camera[] SensorCameras(GameObject root, int number)
        {
            Func<string, Camera> view = n => Find(root, Spec.View + "/" + n).GetComponent<Camera>();
            Func<string, Camera> shot = n => Find(root, Spec.ShotGroup(number) + "/" + n).GetComponent<Camera>();
            return new[]
            {
                Cam(root, "CAM-StateA"), Cam(root, "CAM-StateB"),
                view("CAM-Depth"), view("CAM-Scene"), shot("CAM-Depth"), shot("CAM-Scene"),
                Cam(root, "CAM-Prev"), Cam(root, "CAM-Now"),
                view("CAM-Tile"), view("CAM-Dof"), shot("CAM-Tile"), shot("CAM-Dof"),
                Cam(root, "CAM-Flow"), Cam(root, "CAM-Path"), shot("CAM-Accum"),
                Find(root, Spec.SensorGroup(number) + "/CAM-Raw").GetComponent<Camera>(),
            };
        }

        // The material of the screen: the second one of the phone.
        static Material Screen(MeshRenderer phone)
        {
            return phone.sharedMaterials[Spec.LcdSlot];
        }

        static void SetScreen(MeshRenderer phone, Material material)
        {
            var all = phone.sharedMaterials;
            all[Spec.LcdSlot] = material;
            phone.sharedMaterials = all;
        }

        static Material SensorMaterial(string kind, int number)
        {
            string path = Spec.Generated + "/Materials/MAT-VRCam-" + kind + "-S" + number + ".mat";
            var material = AssetDatabase.LoadAssetAtPath<Material>(path);
            if (material == null)
            {
                throw new Exception("Missing: " + path);
            }
            return material;
        }

        // The screen as the others see it: the material of the prefab.
        static Material StandbyMaterial()
        {
            string path = Spec.Generated + "/Materials/MAT-VRCam-LCD-Standby.mat";
            var material = AssetDatabase.LoadAssetAtPath<Material>(path);
            if (material == null)
            {
                throw new Exception("Missing: " + path);
            }
            return material;
        }

        // Leaves the prop as the sensor layer of the animator leaves it.
        static void UseSensor(GameObject root, int number)
        {
            for (int n = 1; n <= Spec.Sensors.Length; n++)
            {
                Find(root, Spec.SensorGroup(n)).gameObject.SetActive(n == number);
            }
            Find(root, Spec.Pipeline).GetComponent<MeshRenderer>().sharedMaterial = SensorMaterial("Pipeline", number);
            SetScreen(Find(root, Spec.Lcd).GetComponent<MeshRenderer>(), SensorMaterial("LCD", number));
        }

        static int PageCount(Material pipeline, RenderTexture screen)
        {
            int capW = screen.width - 32;
            int capH = screen.height - 32 - 8;
            var sensor = pipeline.GetVector("_VRCamSensor");
            return Mathf.CeilToInt(sensor.x / capW) * Mathf.CeilToInt(sensor.y / capH) * 3;
        }

        // Seconds the cameras of the capture still stay on, and a time to
        // use instead of the one the animator would (less than zero: none).
        static float shotLeft;
        static float windowForced = -1f;

        // One frame. The cameras of the capture draw as the exposure layer of
        // the animator has them: with the full pull of the trigger, and after
        // it for the time of Spec.Window, which here starts when the pull
        // ends. The material is told, as the animator tells it.
        static void Frame(Camera[] cameras, float dt)
        {
            clock += dt;
            Shader.SetGlobalFloat("_VRCamTimeOffset", clock);
            Shader.SetGlobalFloat("_VRCamTestDt", dt);
            var pipeline = Find(cameras[0].transform.root.gameObject, Spec.Pipeline).GetComponent<MeshRenderer>().sharedMaterial;
            bool on;
            if (pipeline.GetFloat("_Full") > 0.5f)
            {
                bool byTime = Mathf.RoundToInt(pipeline.GetFloat("_Mode")) >= 2;
                float window = byTime ? Spec.Window(Mathf.RoundToInt(Mathf.Clamp01(pipeline.GetFloat("_Shutter")) * Spec.ShutterSteps)) : Spec.WindowAuto;
                shotLeft = windowForced >= 0f ? windowForced : window;
                on = true;
            }
            else
            {
                on = shotLeft > 0f;
                shotLeft -= dt;
            }
            pipeline.SetFloat("_ShotOn", on ? 1f : 0f);
            foreach (var camera in cameras)
            {
                if (on || camera.transform.parent.name != "Shot")
                {
                    camera.Render();
                }
            }
        }

        // Mean color of a texture, from a small copy of it.
        static Vector3 Mean(RenderTexture source)
        {
            var small = RenderTexture.GetTemporary(64, 64, 0, RenderTextureFormat.ARGBFloat, RenderTextureReadWrite.Linear);
            Graphics.Blit(source, small);
            var pixels = ReadState(small);
            RenderTexture.ReleaseTemporary(small);
            var sum = Vector3.zero;
            foreach (var pixel in pixels)
            {
                sum += new Vector3(pixel.r, pixel.g, pixel.b);
            }
            return sum / pixels.Length;
        }

        // Megabytes of video memory of a texture: what Unity accounts for it
        // and, beside it, what its size, its format, its levels and its
        // samples add up to.
        static double[] Megabytes(RenderTexture texture)
        {
            bool was = texture.IsCreated();
            if (!was)
            {
                texture.Create();
            }
            double unity = UnityEngine.Profiling.Profiler.GetRuntimeMemorySizeLong(texture) / 1048576.0;
            if (!was)
            {
                texture.Release();
            }
            double perPixel;
            switch (texture.format)
            {
                case RenderTextureFormat.ARGBFloat: perPixel = 16.0; break;
                case RenderTextureFormat.ARGBHalf: perPixel = 8.0; break;
                case RenderTextureFormat.ARGB64: perPixel = 8.0; break;
                case RenderTextureFormat.RFloat: perPixel = 4.0; break;
                case RenderTextureFormat.Depth: perPixel = 0.0; break;
                default: throw new Exception("The test does not know the size of " + texture.format + " (" + texture.name + ").");
            }
            double pixels = (double)texture.width * texture.height;
            double color = pixels * perPixel * (texture.useMipMap ? 4.0 / 3.0 : 1.0);
            // With several samples there is the surface that is drawn on and the one that is read.
            double samples = texture.antiAliasing > 1 ? pixels * perPixel * texture.antiAliasing : 0.0;
            double depth = texture.depth > 0 ? pixels * 4.0 * Mathf.Max(texture.antiAliasing, 1) : 0.0;
            return new[] { unity, (color + samples + depth) / 1048576.0 };
        }

        // Samples the spiral of the defocus blur takes when it stops at `limit`
        // pixels of the sensor (see VRCamDefocus in VRCamPipeline.cginc). The
        // live view takes the same ones, at its own size.
        static int BlurTaps(float limit)
        {
            float radius = 9f;
            int taps = 0;
            while (taps < 96 && radius < limit)
            {
                radius += 9f / radius;
                taps++;
            }
            return taps;
        }

        // How far the defocus blur looked in the last frame, by the texture
        // that tells it (see BLUR_TILE and DOF in the same shader): the
        // largest blur among the blocks one can reach each block from.
        static void LogBlurReach(Material pipeline, string label, bool shot = false)
        {
            var tiles = (RenderTexture)pipeline.GetTexture(shot ? "_VRCamShotTile" : "_VRCamBlurTile");
            // The blocks keep the blur in pixels of their image.
            float pixel = shot ? 1f : pipeline.GetVector("_VRCamImage").x / pipeline.GetVector("_VRCamSensor").x;
            var previous = RenderTexture.active;
            RenderTexture.active = tiles;
            var texture = new Texture2D(tiles.width, tiles.height, TextureFormat.RGBAFloat, false, true);
            texture.ReadPixels(new Rect(0, 0, tiles.width, tiles.height), 0, 0);
            texture.Apply();
            RenderTexture.active = previous;
            var blocks = texture.GetPixels();
            UnityEngine.Object.DestroyImmediate(texture);
            int around = Mathf.CeilToInt(40f / Spec.BlurTile);
            double taps = 0.0;
            float largest = 0f;
            int none = 0;
            for (int y = 0; y < tiles.height; y++)
            {
                for (int x = 0; x < tiles.width; x++)
                {
                    float reach = 0f;
                    for (int dy = -around; dy <= around; dy++)
                    {
                        for (int dx = -around; dx <= around; dx++)
                        {
                            int bx = Mathf.Clamp(x + dx, 0, tiles.width - 1);
                            int by = Mathf.Clamp(y + dy, 0, tiles.height - 1);
                            reach = Mathf.Max(reach, blocks[by * tiles.width + bx].r / pixel);
                        }
                    }
                    int own = BlurTaps(Mathf.Min(reach + 0.51f, 40f));
                    taps += own;
                    none += own == 0 ? 1 : 0;
                    largest = Mathf.Max(largest, reach);
                }
            }
            Log("defocus blur of the " + (shot ? "capture" : "live view") + ", " + label + ": " + F((float)(taps / blocks.Length)) + " samples per pixel on average, of " + BlurTaps(40f)
                + "; " + F(100f * none / blocks.Length) + " % of the image takes none; largest blur " + F(largest) + " pixels of the sensor");
        }

        // How long the graphics card takes over `draw`, in milliseconds. It is
        // drawn `times` times and then a pixel of `last` is read back, which
        // waits for all of it to be done. The time of handing the work over
        // is in the figure too.
        static float GpuMs(Action draw, RenderTexture last, int times)
        {
            var pixel = new Texture2D(1, 1, TextureFormat.RGBAFloat, false, true);
            Action wait = () =>
            {
                var previous = RenderTexture.active;
                RenderTexture.active = last;
                pixel.ReadPixels(new Rect(0, 0, 1, 1), 0, 0);
                RenderTexture.active = previous;
            };
            draw();
            wait();
            var watch = System.Diagnostics.Stopwatch.StartNew();
            for (int i = 0; i < times; i++)
            {
                draw();
            }
            wait();
            watch.Stop();
            UnityEngine.Object.DestroyImmediate(pixel);
            return (float)(watch.Elapsed.TotalMilliseconds / times);
        }

        // What the defocus blur costs on this graphics card: looking as far as
        // the largest blur everywhere, which is what it did before, and only
        // as far as each zone of the image needs, with the step that works
        // that out. The last figure is a processing camera with nothing to
        // draw (the development, with the shutter closed): what handing a camera
        // over costs here, which is in the other figures too.
        static void LogBlurCost(GameObject root, Material pipeline, int sensor, string label, bool shot = false)
        {
            string group = shot ? Spec.ShotGroup(sensor) : Spec.View;
            string blocks = shot ? "_VRCamShotTile" : "_VRCamBlurTile";
            float pixel = shot ? 1f : pipeline.GetVector("_VRCamImage").x / pipeline.GetVector("_VRCamSensor").x;
            var tile = Find(root, group + "/CAM-Tile").GetComponent<Camera>();
            var dof = Find(root, group + "/CAM-Dof").GetComponent<Camera>();
            // The camera that holds the capture: with the shutter closed it draws nothing.
            var idle = Find(root, Spec.SensorGroup(sensor) + "/CAM-Raw").GetComponent<Camera>();
            var tiles = pipeline.GetTexture(blocks);
            var everywhere = new Texture2D(1, 1, TextureFormat.RFloat, false, true);
            everywhere.SetPixel(0, 0, new Color(40f * pixel, 0f, 0f, 0f));
            everywhere.Apply();
            pipeline.SetTexture(blocks, everywhere);
            float before = GpuMs(() => dof.Render(), dof.targetTexture, 30);
            pipeline.SetTexture(blocks, tiles);
            float step = GpuMs(() => tile.Render(), tile.targetTexture, 30);
            float after = GpuMs(() => dof.Render(), dof.targetTexture, 30);
            float nothing = GpuMs(() => idle.Render(), idle.targetTexture, 30);
            UnityEngine.Object.DestroyImmediate(everywhere);
            Log("cost of the defocus blur on " + SystemInfo.graphicsDeviceName + ", " + label + ", " + (shot ? "capture" : "live view") + " of " + (shot ? pipeline.GetVector("_VRCamSensor") : pipeline.GetVector("_VRCamImage")).x + " x " + (shot ? pipeline.GetVector("_VRCamSensor") : pipeline.GetVector("_VRCamImage")).y
                + ", worked out at " + dof.targetTexture.width + " x " + dof.targetTexture.height
                + ": " + F(before) + " ms looking everywhere; " + F(after) + " ms looking where it has to, plus " + F(step) + " ms of the step that says where; a camera with nothing to draw, " + F(nothing) + " ms");
        }

        // What the screen costs on this graphics card, drawn at ten pixels per
        // millimeter.
        static void LogLcdCost(Material lcd, string label)
        {
            int width = Mathf.RoundToInt(Spec.ScreenW * 10f);
            int height = Mathf.RoundToInt(Spec.ScreenH * 10f);
            var target = new RenderTexture(width, height, 0, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB);
            float ms = GpuMs(() => Graphics.Blit(null, target, lcd), target, 30);
            target.Release();
            float millions = width * height / 1.0e6f;
            Log("cost of the screen, " + label + ": " + F(ms) + " ms for " + F(millions) + " million pixels, " + F(ms / millions) + " ms per million");
        }

        static Color[] ReadState(RenderTexture state)
        {
            var previous = RenderTexture.active;
            RenderTexture.active = state;
            var texture = new Texture2D(state.width, state.height, TextureFormat.RGBAFloat, false, true);
            texture.ReadPixels(new Rect(0, 0, state.width, state.height), 0, 0);
            texture.Apply();
            RenderTexture.active = previous;
            var pixels = texture.GetPixels();
            UnityEngine.Object.DestroyImmediate(texture);
            return pixels;
        }

        static string Slot(Color c)
        {
            return "(" + F(c.r) + ", " + F(c.g) + ", " + F(c.b) + ", " + F(c.a) + ")";
        }

        static void LogState(string label, RenderTexture state)
        {
            var s = ReadState(state);
            Log(label + ": focus " + Slot(s[0]) + " expo " + Slot(s[1]) + " shot " + Slot(s[2]) + " live " + Slot(s[3]) + " misc " + Slot(s[7]) + " in3 " + Slot(s[10]));
        }

        static void SavePng(RenderTexture source, string file)
        {
            var previous = RenderTexture.active;
            RenderTexture.active = source;
            var texture = new Texture2D(source.width, source.height, TextureFormat.RGBA32, false, false);
            texture.ReadPixels(new Rect(0, 0, source.width, source.height), 0, 0);
            texture.Apply();
            RenderTexture.active = previous;
            File.WriteAllBytes(Path.Combine(OutDir, file), texture.EncodeToPNG());
            UnityEngine.Object.DestroyImmediate(texture);
        }

        // The pixels of a picture after a quarter turn clockwise. The rows go from
        // the bottom up, as Unity keeps them; the result is `height` wide.
        static Color32[] Quarter(Color32[] source, int width, int height)
        {
            var turned = new Color32[source.Length];
            for (int y = 0; y < width; y++)
            {
                for (int x = 0; x < height; x++)
                {
                    turned[y * height + x] = source[x * width + (width - 1 - y)];
                }
            }
            return turned;
        }

        // Whether the middle column of a picture is bluer near its top than near
        // its bottom: in the test scene, the sky against the grey ground.
        static bool SkyOnTop(RenderTexture source, out string detail)
        {
            var previous = RenderTexture.active;
            RenderTexture.active = source;
            var texture = new Texture2D(source.width, source.height, TextureFormat.RGBA32, false, false);
            texture.ReadPixels(new Rect(0, 0, source.width, source.height), 0, 0);
            texture.Apply();
            RenderTexture.active = previous;
            var top = Color.clear;
            var bottom = Color.clear;
            int count = 0;
            for (int y = -6; y <= 6; y++)
            {
                for (int x = -6; x <= 6; x++)
                {
                    top += texture.GetPixel(source.width / 2 + x, Mathf.RoundToInt(source.height * 0.88f) + y);
                    bottom += texture.GetPixel(source.width / 2 + x, Mathf.RoundToInt(source.height * 0.12f) + y);
                    count++;
                }
            }
            UnityEngine.Object.DestroyImmediate(texture);
            top /= count;
            bottom /= count;
            detail = "top (" + F(top.r) + ", " + F(top.g) + ", " + F(top.b) + "), bottom (" + F(bottom.r) + ", " + F(bottom.g) + ", " + F(bottom.b) + ")";
            return top.b - top.r > bottom.b - bottom.r + 0.03f;
        }

        // What the screen shows at some points, given in millimeters from its
        // bottom left corner as it is on the body: the mean of a small square
        // around each one.
        static Color[] LcdSamples(Material lcd, params Vector2[] points)
        {
            return LcdSquares(lcd, 4, points);
        }

        // The same with a square small enough for one dot of a letter.
        static Color[] LcdDots(Material lcd, params Vector2[] points)
        {
            return LcdSquares(lcd, 1, points);
        }

        static Color[] LcdSquares(Material lcd, int reach, Vector2[] points)
        {
            int width = Mathf.RoundToInt(Spec.ScreenW * 5f);
            int height = Mathf.RoundToInt(Spec.ScreenH * 5f);
            var target = new RenderTexture(width, height, 0, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB);
            Graphics.Blit(null, target, lcd);
            var previous = RenderTexture.active;
            RenderTexture.active = target;
            var texture = new Texture2D(width, height, TextureFormat.RGBA32, false, false);
            texture.ReadPixels(new Rect(0, 0, width, height), 0, 0);
            texture.Apply();
            RenderTexture.active = previous;
            var found = new Color[points.Length];
            for (int i = 0; i < points.Length; i++)
            {
                var sum = Color.clear;
                int count = 0;
                for (int y = -reach; y <= reach; y++)
                {
                    for (int x = -reach; x <= reach; x++)
                    {
                        sum += texture.GetPixel(Mathf.RoundToInt(points[i].x * 5f) + x, Mathf.RoundToInt(points[i].y * 5f) + y);
                        count++;
                    }
                }
                found[i] = sum / count;
            }
            UnityEngine.Object.DestroyImmediate(texture);
            target.Release();
            return found;
        }

        // The screen as a left-handed user sees it, who holds the phone turned
        // half a turn.
        static void SaveLcd(Material lcd, string file, bool turned)
        {
            SaveLcd(lcd, file, turned ? 2 : 0);
        }

        // The screen, as it is on the body. `quarters` saves it as it is seen
        // with the body turned that many quarter turns clockwise.
        static void SaveLcd(Material lcd, string file, int quarters = 0)
        {
            bool turned = quarters != 0;
            int width = Mathf.RoundToInt(Spec.ScreenW * 5f);
            int height = Mathf.RoundToInt(Spec.ScreenH * 5f);
            var target = new RenderTexture(width, height, 0, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB);
            // The corners of the glass are cut: there, the body shows.
            var before = RenderTexture.active;
            RenderTexture.active = target;
            GL.Clear(true, true, new Color(0.02f, 0.02f, 0.02f, 1f));
            RenderTexture.active = before;
            Graphics.Blit(null, target, lcd);
            if (!turned)
            {
                SavePng(target, file);
            }
            else
            {
                var previous = RenderTexture.active;
                RenderTexture.active = target;
                var texture = new Texture2D(width, height, TextureFormat.RGBA32, false, false);
                texture.ReadPixels(new Rect(0, 0, width, height), 0, 0);
                RenderTexture.active = previous;
                var pixels = texture.GetPixels32();
                int w = width;
                int h = height;
                for (int q = 0; q < (quarters % 4 + 4) % 4; q++)
                {
                    pixels = Quarter(pixels, w, h);
                    int swap = w;
                    w = h;
                    h = swap;
                }
                if (w != width)
                {
                    UnityEngine.Object.DestroyImmediate(texture);
                    texture = new Texture2D(w, h, TextureFormat.RGBA32, false, false);
                }
                texture.SetPixels32(pixels);
                texture.Apply();
                File.WriteAllBytes(Path.Combine(OutDir, file), texture.EncodeToPNG());
                UnityEngine.Object.DestroyImmediate(texture);
            }
            target.Release();
        }

        static void RenderTest()
        {
            GameObject root;
            NewSceneWithProp(out root);
            Find(root, Spec.Rig).gameObject.SetActive(true);
            Find(root, Spec.Local).gameObject.SetActive(true);

            var pipeline = Find(root, Spec.Pipeline).GetComponent<MeshRenderer>().sharedMaterial;
            // One screen. In the prefab it is on standby, which is how the
            // others see it; the animator gives whoever carries the prop the
            // material of the sensor, and so does this test from here on.
            var screenRenderer = Find(root, Spec.Lcd).GetComponent<MeshRenderer>();
            var standbyScreen = Screen(screenRenderer);
            var lcd = SensorMaterial("LCD", Spec.DefaultSensor);
            {
                var shader = standbyScreen.shader;
                bool bare = Enumerable.Range(0, shader.GetPropertyCount())
                    .Where(i => shader.GetPropertyType(i) == UnityEngine.Rendering.ShaderPropertyType.Texture)
                    .All(i => !(standbyScreen.GetTexture(shader.GetPropertyNameId(i)) is RenderTexture));
                int screens = root.GetComponentsInChildren<MeshRenderer>(true).Where(r => r.tag != "EditorOnly").Sum(r => r.sharedMaterials.Count(m => m != null && m.shader == shader));
                Log((bare && screens == 1 && standbyScreen == StandbyMaterial() ? "ok    " : "WRONG ")
                    + "one screen (" + screens + "), on standby in the prefab (" + standbyScreen.name + ") and without processing textures: the others reserve no memory for them");
            }
            SaveLcd(standbyScreen, "lcd_0_standby.png");
            LogLcdCost(standbyScreen, "on standby, as the others see it");
            SetScreen(screenRenderer, lcd);
            var stateA = (RenderTexture)pipeline.GetTexture("_VRCamStateA");
            var stateB = (RenderTexture)pipeline.GetTexture("_VRCamStateB");
            // Clean state: the test does not depend on earlier runs.
            foreach (var texture in new[] { stateA, stateB })
            {
                var previous = RenderTexture.active;
                RenderTexture.active = texture;
                GL.Clear(true, true, Color.clear);
                RenderTexture.active = previous;
            }

            var groups = Enumerable.Range(1, Spec.Sensors.Length).Where(n => Find(root, Spec.SensorGroup(n)).gameObject.activeSelf).ToArray();
            var sensorNow = pipeline.GetVector("_VRCamSensor");
            Log("sensor of the prefab: active groups [" + string.Join(", ", groups) + "], material " + pipeline.name + " of " + F(sensorNow.x) + " x " + F(sensorNow.y));
            if (groups.Length != 1 || groups[0] != Spec.DefaultSensor || pipeline != SensorMaterial("Pipeline", Spec.DefaultSensor) || standbyScreen != StandbyMaterial())
            {
                throw new Exception("The prefab does not come out with the default sensor.");
            }

            var cameras = SensorCameras(root, Spec.DefaultSensor);
            var output = Cam(root, "CAM-Output");
            Log("far planes: " + string.Join(", ", cameras.Select(c => c.name + "=" + F(c.farClipPlane))));

            const float zoom = Spec.DefaultZoom;
            foreach (string looking in Spec.LookingPaths())
            {
                Find(root, looking).GetComponent<Camera>().fieldOfView = Spec.FieldOfView(zoom);
            }
            pipeline.SetFloat("_Zoom", zoom);
            pipeline.SetFloat("_Mode", 1f);
            pipeline.SetFloat("_Aperture", 3f / 24f);   // f/2: visible blur
            pipeline.SetFloat("_AutoISO", 1f);
            pipeline.SetFloat("_AFMode", 0f);
            pipeline.SetFloat("_AFArea", 0f);
            pipeline.SetFloat("_Peaking", 1f);
            pipeline.SetFloat("_Link", 1f);
            pipeline.SetFloat("_Half", 0f);
            pipeline.SetFloat("_Full", 0f);
            pipeline.SetFloat("_Page", 0f);
            pipeline.SetFloat("_SceneEV", 0.6667f);
            pipeline.SetFloat("_EVComp", 0.5f);

            const float dt = 1f / 60f;
            for (int i = 0; i < 45; i++)
            {
                Frame(cameras, dt);
            }
            LogState("idle", stateA);
            LogBlurReach(pipeline, "idle at f/2");
            LogBlurCost(root, pipeline, Spec.DefaultSensor, "idle at f/2");
            // Until a photo is taken nothing draws on the textures of the
            // capture, of any size, so the graphics card has not made them.
            {
                var capture = new[] { "_VRCamShotScene", "_VRCamShotDepth", "_VRCamShotDof", "_VRCamShotTile", "_VRCamAccum" };
                var made = Enumerable.Range(1, Spec.Sensors.Length)
                    .SelectMany(n => capture.Select(name => (RenderTexture)SensorMaterial("Pipeline", n).GetTexture(name)))
                    .Where(texture => texture.IsCreated()).Select(texture => texture.name).ToArray();
                var live = new[] { "_VRCamScene", "_VRCamDepth", "_VRCamDof", "_VRCamBlurTile" }.Select(name => (RenderTexture)pipeline.GetTexture(name)).ToArray();
                bool small = live.All(texture => texture.IsCreated()) && live[0].width == Spec.ViewSize.x && live[0].height == Spec.ViewSize.y;
                Log((made.Length == 0 && small ? "ok    " : "WRONG ") + "with no photo taken, the live view of " + live[0].width + " x " + live[0].height + " is drawn and no texture of the capture exists yet"
                    + (made.Length > 0 ? "; these do: " + string.Join(", ", made) : ""));
                if (made.Length > 0 || !small)
                {
                    throw new Exception("The capture is drawn with the shutter closed.");
                }
            }
            SaveLcd(lcd, "lcd_1_idle.png");
            LogLcdCost(lcd, "live image with its data");

            pipeline.SetFloat("_Half", 1f);
            for (int i = 0; i < 25; i++)
            {
                Frame(cameras, dt);
            }
            LogState("half press", stateA);
            SaveLcd(lcd, "lcd_2_locked.png");

            pipeline.SetFloat("_Full", 1f);
            int frames = 0;
            for (; frames < 400; frames++)
            {
                Frame(cameras, dt);
                if (ReadState(stateA)[1].r > 1.5f)
                {
                    break;
                }
            }
            pipeline.SetFloat("_Full", 0f);
            LogState("capture after " + (frames + 1) + " frames", stateA);
            LogBlurReach(pipeline, "capture at f/2", true);
            LogBlurCost(root, pipeline, Spec.DefaultSensor, "capture at f/2", true);
            Frame(cameras, dt);
            SaveLcd(lcd, "lcd_3_review.png");

            // ---- Pages, as the VRChat window would see them ----
            var screen = new RenderTexture(1920, 1080, 24, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB);
            output.targetTexture = screen;
            int pages = PageCount(pipeline, screen);
            Log("pages: " + pages);
            for (int page = 1; page <= pages; page++)
            {
                pipeline.SetFloat("_Page", page);
                Frame(cameras, dt);
                output.Render();
                SavePng(screen, "page_" + page.ToString("00") + ".png");
            }
            pipeline.SetFloat("_Page", 0f);
            Frame(cameras, dt);
            output.Render();
            SavePng(screen, "output_review.png");

            // Live view (once the review time has passed) with another exposure.
            pipeline.SetFloat("_Half", 0f);
            pipeline.SetFloat("_EVComp", 0.5f + 3f / 18f);
            for (int i = 0; i < 120; i++)
            {
                Frame(cameras, dt);
            }
            LogState("live +1 EV", stateA);
            output.Render();
            SavePng(screen, "output_live.png");
            SaveLcd(lcd, "lcd_4_live_plus1.png");

            // Long exposure in manual: 1/4 s must add about 15 frames.
            pipeline.SetFloat("_Mode", 3f);
            pipeline.SetFloat("_AutoISO", 0f);
            pipeline.SetFloat("_EVComp", 0.5f);
            pipeline.SetFloat("_Shutter", 21f / 54f);
            pipeline.SetFloat("_Aperture", (15f - 3f) / 24f);
            pipeline.SetFloat("_ISO", 3f / 33f);
            for (int i = 0; i < 10; i++)
            {
                Frame(cameras, dt);
            }
            pipeline.SetFloat("_Full", 1f);
            for (frames = 0; frames < 400; frames++)
            {
                Frame(cameras, dt);
                var expo = ReadState(stateA)[1];
                if (frames == 3)
                {
                    SaveLcd(lcd, "lcd_5_busy.png");
                }
                if (expo.r > 1.5f)
                {
                    break;
                }
            }
            pipeline.SetFloat("_Full", 0f);
            LogState("long exposure after " + (frames + 1) + " frames", stateA);
            Frame(cameras, dt);
            SaveLcd(lcd, "lcd_6_long.png");

            // ---- The cameras of the capture go off before the exposure ends ----
            // In P and A the animator does not know the time the camera
            // resolved, and keeps them on for Spec.WindowAuto. A longer
            // exposure sums the frames they drew and is as bright. Here, the
            // same exposure of 1/4 s with the cameras on for a third of it.
            {
                var held = (RenderTexture)pipeline.GetTexture("_VRCamRaw");
                Vector3 whole = Mean(held);
                var wholeState = ReadState(stateA);
                windowForced = 0.07f;
                pipeline.SetFloat("_Full", 1f);
                Frame(cameras, dt);
                pipeline.SetFloat("_Full", 0f);
                for (int i = 0; i < 400 && ReadState(stateA)[1].r < 1.5f; i++)
                {
                    Frame(cameras, dt);
                }
                windowForced = -1f;
                Frame(cameras, dt);
                Vector3 part = Mean(held);
                var partState = ReadState(stateA);
                float off = Mathf.Max(Mathf.Abs(part.x / whole.x - 1f), Mathf.Abs(part.y / whole.y - 1f), Mathf.Abs(part.z / whole.z - 1f));
                bool fewer = partState[12].a > 1.5f && partState[12].a < partState[1].b - 1.5f && Mathf.Abs(wholeState[12].a - wholeState[1].b) < 0.5f;
                bool taken = partState[1].r > 1.5f && partState[1].a > wholeState[1].a + 0.5f;
                Log((fewer && taken && off < 0.02f ? "ok    " : "WRONG ") + "the cameras of the capture go off 0.07 s into an exposure of 1/4 s: it sums " + F(partState[12].a) + " frames of " + F(partState[1].b)
                    + " (the whole one, " + F(wholeState[12].a) + " of " + F(wholeState[1].b) + ") and the photo is as bright: mean " + whole.ToString("0.0000") + " and " + part.ToString("0.0000") + ", " + F(off * 100f) + " % apart");
                if (!(fewer && taken && off < 0.02f))
                {
                    throw new Exception("An exposure that outlasts the cameras of the capture does not come out right.");
                }
            }

            // ---- Another sensor size, with a held capture of the previous one ----
            const int other = 4;
            var pipelineOther = SensorMaterial("Pipeline", other);
            var lcdOther = SensorMaterial("LCD", other);
            foreach (var property in new[] { "_Zoom", "_Mode", "_Aperture", "_AutoISO", "_AFMode", "_AFArea", "_Peaking", "_Link", "_Half", "_Full", "_Page", "_SceneEV", "_EVComp", "_Shutter", "_ISO" })
            {
                pipelineOther.SetFloat(property, pipeline.GetFloat(property));
            }
            float phaseBefore = ReadState(stateA)[1].r;
            float idBefore = ReadState(stateA)[1].a;
            UseSensor(root, other);
            var camerasOther = SensorCameras(root, other);
            Frame(camerasOther, dt);
            var changed = ReadState(stateA);
            Log("change to sensor " + other + " (" + Spec.SensorLabel(other) + "): phase " + F(phaseBefore) + " -> " + F(changed[1].r) +
                ", capture " + F(idBefore) + " -> " + F(changed[1].a) + ", recorded width " + F(changed[11].a));
            if (phaseBefore < 1.5f || changed[1].r > 0.5f || Mathf.Abs(changed[1].a - idBefore) > 0.5f || Mathf.Abs(changed[11].a - Spec.Sensors[other - 1].x) > 0.5f)
            {
                throw new Exception("The change of sensor did not discard the held capture.");
            }
            // Automatic mode again, for a short capture with the new size.
            pipelineOther.SetFloat("_Mode", 1f);
            pipelineOther.SetFloat("_AutoISO", 1f);
            pipelineOther.SetFloat("_Aperture", 3f / 24f);
            for (int i = 0; i < 45; i++)
            {
                Frame(camerasOther, dt);
            }
            pipelineOther.SetFloat("_Half", 1f);
            for (int i = 0; i < 25; i++)
            {
                Frame(camerasOther, dt);
            }
            pipelineOther.SetFloat("_Full", 1f);
            for (frames = 0; frames < 400; frames++)
            {
                Frame(camerasOther, dt);
                if (ReadState(stateA)[1].r > 1.5f)
                {
                    break;
                }
            }
            pipelineOther.SetFloat("_Full", 0f);
            LogState("capture with sensor " + other + " after " + (frames + 1) + " frames", stateA);
            if (ReadState(stateA)[1].r < 1.5f)
            {
                throw new Exception("There was no capture with sensor " + other + ".");
            }
            Frame(camerasOther, dt);
            SaveLcd(lcdOther, "lcd_7_sensor" + other + ".png");
            int pagesOther = PageCount(pipelineOther, screen);
            Log("pages with sensor " + other + ": " + pagesOther);
            for (int page = 1; page <= pagesOther; page++)
            {
                pipelineOther.SetFloat("_Page", page);
                Frame(camerasOther, dt);
                output.Render();
                SavePng(screen, "s" + other + "_page_" + page.ToString("00") + ".png");
            }
            pipelineOther.SetFloat("_Page", 0f);
            pipelineOther.SetFloat("_Half", 0f);

            // Back to the default size: nothing of the other one is left either.
            UseSensor(root, Spec.DefaultSensor);
            pipeline.SetFloat("_Mode", 1f);
            pipeline.SetFloat("_AutoISO", 1f);
            pipeline.SetFloat("_Half", 0f);
            Frame(cameras, dt);
            var back = ReadState(stateA);
            Log("back to sensor " + Spec.DefaultSensor + ": phase " + F(back[1].r) + ", recorded width " + F(back[11].a));
            if (back[1].r > 0.5f || Mathf.Abs(back[11].a - Spec.Sensors[Spec.DefaultSensor - 1].x) > 0.5f)
            {
                throw new Exception("Going back to the default sensor did not discard the capture of the other one.");
            }
            for (int i = 0; i < 30; i++)
            {
                Frame(cameras, dt);
            }
            SaveLcd(lcd, "lcd_8_back.png");

            // ---- The touch panel, with the values the animator would write ----
            lcd.SetFloat("_UiMenu", 1f);
            lcd.SetFloat("_UiTarget", 1f);
            lcd.SetFloat("_UiPress", Spec.PressTile(Spec.TilePeaking));
            SaveLcd(lcd, "lcd_9_menu.png");
            LogLcdCost(lcd, "quick menu open");
            // The second page, with the orientation locked and the slider on the light of the scene.
            lcd.SetFloat("_UiMenu", 2f);
            lcd.SetFloat("_TurnLock", 1f);
            lcd.SetFloat("_UiTarget", Spec.TargetLight);
            lcd.SetFloat("_UiPress", Spec.PressTile(Spec.TileSensor));
            SaveLcd(lcd, "lcd_30_menu_phone.png");
            // The third page, with the pen on the tile of the language.
            lcd.SetFloat("_UiMenu", 3f);
            lcd.SetFloat("_UiPress", Spec.PressTile(Spec.TileLang));
            SaveLcd(lcd, "lcd_38_menu_screen.png");
            lcd.SetFloat("_UiMenu", 2f);
            lcd.SetFloat("_UiPress", Spec.PressTile(Spec.TileSensor));
            // The texts of the screen come from a texture: every material of
            // the screen has it, and the two languages do not draw the same.
            {
                var screens = Enumerable.Range(1, Spec.Sensors.Length).Select(n => SensorMaterial("LCD", n))
                    .Concat(new[] { StandbyMaterial() }).ToArray();
                bool bound = screens.All(m => m.GetTexture("_VRCamLabels") != null);
                Log((bound ? "ok    " : "WRONG ") + "the " + screens.Length + " materials of the screen have the texture of the texts");
                if (!bound)
                {
                    throw new Exception("A material of the screen has no texts.");
                }
                bool iconsBound = screens.All(m => m.GetTexture("_VRCamIcons") != null);
                Log((iconsBound ? "ok    " : "WRONG ") + "the " + screens.Length + " materials of the screen have the texture of the icons");
                if (!iconsBound)
                {
                    throw new Exception("A material of the screen has no icons.");
                }
                var grid = new Vector2[60 * 40];
                for (int i = 0; i < grid.Length; i++)
                {
                    grid[i] = new Vector2(Spec.PanelW + (i % 60 + 0.5f) * Spec.ImageW / 60f, (i / 60 + 0.5f) * Spec.ScreenH / 40f);
                }
                lcd.SetFloat("_Lang", 0f);
                var english = LcdDots(lcd, grid);
                lcd.SetFloat("_Lang", 1f);
                var spanish = LcdDots(lcd, grid);
                SaveLcd(lcd, "lcd_35_menu_phone_es.png");
                lcd.SetFloat("_UiMenu", 1f);
                SaveLcd(lcd, "lcd_36_menu_es.png");
                lcd.SetFloat("_Lang", 0f);
                int differ = Enumerable.Range(0, grid.Length).Count(i => Mathf.Abs(english[i].g - spanish[i].g) > 0.1f);
                Log((differ > 5 ? "ok    " : "WRONG ") + "the menu in English and in Spanish differ at " + differ + " of " + grid.Length + " points of the screen");
                if (differ <= 5)
                {
                    throw new Exception("The screen does not change its texts with the language.");
                }
            }
            lcd.SetFloat("_UiMenu", 0f);
            lcd.SetFloat("_UiPress", Spec.PressSlider);
            SaveLcd(lcd, "lcd_31_locked_sliding.png");
            lcd.SetFloat("_TurnLock", 0f);
            lcd.SetFloat("_UiPress", 0f);
            // Follow focus: the camera follows what was touched on the image,
            // here the red box, while the box moves and when the camera turns.
            {
                var eyeNow = Find(root, Spec.ViewScene).GetComponent<Camera>();
                var redBox = GameObject.Find("Near").transform;
                Vector3 boxStart = redBox.position;
                Func<Vector3> face = () => redBox.position - Vector3.forward * 0.14f;
                Vector3 tapAt = eyeNow.WorldToViewportPoint(face() + Vector3.right * 0.08f);
                pipeline.SetFloat("_AFX", tapAt.x);
                pipeline.SetFloat("_AFY", tapAt.y);
                pipeline.SetFloat("_Follow", 1f);
                for (int i = 0; i < 30; i++)
                {
                    Frame(cameras, dt);
                }
                Func<Color[], string> followed = st => "followed point " + Slot(st[19]) + ", on the image " + Slot(st[20]) + ", focus at " + F(st[0].r) + " m";
                Func<Color[], bool> onTheBox = st =>
                {
                    Vector3 at = eyeNow.WorldToViewportPoint(face());
                    var point = new Vector3(st[19].r, st[19].g, st[19].b);
                    return st[19].a > 0.5f && st[20].a > 0.5f && Mathf.Abs(point.x - redBox.position.x) < 0.16f && Mathf.Abs(point.y - redBox.position.y) < 0.16f && Mathf.Abs(point.z - face().z) < 0.05f
                        && Mathf.Abs(st[0].r - at.z) < 0.06f * at.z;
                };
                var follow = ReadState(stateA);
                Log((onTheBox(follow) ? "ok    " : "WRONG ") + "follow focus on the red box, touched at " + F(tapAt.x) + ", " + F(tapAt.y) + " of the image: " + followed(follow));
                SaveLcd(lcd, "lcd_37_follow_focus.png");
                var around = new Vector2[21 * 21];
                for (int i = 0; i < around.Length; i++)
                {
                    around[i] = new Vector2(Spec.PanelW + follow[20].r * Spec.ImageW + (i % 21 - 10) * 0.8f, follow[20].g * Spec.ScreenH + (i / 21 - 10) * 0.8f);
                }
                var during = LcdDots(lcd, around);

                // While the box moves, the edge of it that trails pushes the
                // point along, and part of what is read there is the side of
                // the box: the point is on the box, somewhere in its depth.
                Func<Color[], bool> onItsDepth = st =>
                {
                    Vector3 at = eyeNow.WorldToViewportPoint(face());
                    var point = new Vector3(st[19].r, st[19].g, st[19].b);
                    float deep = redBox.localScale.z;
                    return st[19].a > 0.5f && st[20].a > 0.5f && Mathf.Abs(point.x - redBox.position.x) < 0.16f && Mathf.Abs(point.y - redBox.position.y) < 0.16f
                        && point.z > face().z - 0.05f && point.z < face().z + deep + 0.05f && st[0].r > 0.94f * at.z && st[0].r < 1.06f * (at.z + deep);
                };
                string depths = "";
                for (int i = 0; i < 50; i++)
                {
                    redBox.position += Vector3.right * 0.01f;
                    Frame(cameras, dt);
                    if (i % 10 == 9)
                    {
                        depths += " " + F(ReadState(stateA)[19].b);
                    }
                }
                follow = ReadState(stateA);
                Log((onItsDepth(follow) ? "ok    " : "WRONG ") + "the box goes half a meter to the right, seen from " + eyeNow.transform.position.ToString("0.000") + ": " + followed(follow)
                    + "; the point every ten frames, at z" + depths + " (the face of the box is at " + F(face().z) + ")");
                for (int i = 0; i < 10; i++)
                {
                    Frame(cameras, dt);
                }
                follow = ReadState(stateA);
                Log((onTheBox(follow) ? "ok    " : "WRONG ") + "and, with the box still, the point is on its face: " + followed(follow));
                for (int i = 0; i < 60; i++)
                {
                    if (i < 40)
                    {
                        redBox.position += Vector3.forward * 0.025f;
                    }
                    Frame(cameras, dt);
                }
                follow = ReadState(stateA);
                Log((onTheBox(follow) ? "ok    " : "WRONG ") + "and a meter away: " + followed(follow));
                // The camera turns: the point belongs to the world, so it is known where it went.
                root.transform.rotation = Quaternion.Euler(0f, 6f, 0f);
                for (int i = 0; i < 6; i++)
                {
                    Frame(cameras, dt);
                }
                follow = ReadState(stateA);
                Vector3 expectedAt = eyeNow.WorldToViewportPoint(new Vector3(follow[19].r, follow[19].g, follow[19].b));
                bool turnedWith = onTheBox(follow) && Mathf.Abs(follow[20].r - expectedAt.x) < 0.02f && Mathf.Abs(follow[20].g - expectedAt.y) < 0.02f;
                Log((turnedWith ? "ok    " : "WRONG ") + "the camera turns 6 degrees: " + followed(follow) + "; the point is at " + F(expectedAt.x) + ", " + F(expectedAt.y) + " of the image");
                root.transform.rotation = Quaternion.identity;

                // It ends: the camera focuses by itself on the middle of the image.
                pipeline.SetFloat("_Follow", 0f);
                pipeline.SetFloat("_AFArea", 1f);
                redBox.position = boxStart;
                for (int i = 0; i < 60; i++)
                {
                    Frame(cameras, dt);
                }
                follow = ReadState(stateA);
                var after = LcdDots(lcd, around);
                float sphereAt = eyeNow.WorldToViewportPoint(new Vector3(0f, 1.5f, 2.3f)).z;
                bool ended = follow[19].a < 0.5f && Mathf.Abs(follow[0].r - sphereAt) < 0.08f * sphereAt;
                Log((ended ? "ok    " : "WRONG ") + "follow focus ended: the camera focuses on the middle of the image again, at " + F(follow[0].r) + " m (the sphere is " + F(sphereAt) + " m away)");
                int framed = Enumerable.Range(0, around.Length).Count(i => Mathf.Abs(during[i].g - after[i].g) + Mathf.Abs(during[i].r - after[i].r) > 0.15f);
                Log((framed > 3 ? "ok    " : "WRONG ") + "the frame of the follow focus was drawn on what it followed (" + framed + " of " + around.Length + " points change)");
                pipeline.SetFloat("_AFArea", 0f);
                for (int i = 0; i < 30; i++)
                {
                    Frame(cameras, dt);
                }
            }
            lcd.SetFloat("_UiPress", Spec.PressButton(Spec.ButtonMode));
            lcd.SetFloat("_UiTarget", 0f);
            lcd.SetFloat("_Zoom", 0.75f);
            lcd.SetFloat("_UiGrid", 1f);
            SaveLcd(lcd, "lcd_10_grid.png");
            lcd.SetFloat("_UiPress", 0f);
            lcd.SetFloat("_UiDisp", 1f);
            SaveLcd(lcd, "lcd_11_detail.png");
            LogLcdCost(lcd, "detailed view");
            lcd.SetFloat("_UiDisp", 2f);
            SaveLcd(lcd, "lcd_12_clean.png");
            lcd.SetFloat("_UiDisp", 3f);
            SaveLcd(lcd, "lcd_12b_hidden.png");
            lcd.SetFloat("_UiDisp", 0f);
            lcd.SetFloat("_UiTouch", 0f);
            SaveLcd(lcd, "lcd_13_no_touch.png");
            lcd.SetFloat("_UiTouch", 1f);
            lcd.SetFloat("_UiGrid", 0f);
            lcd.SetFloat("_UiShutter", 0f);
            lcd.SetFloat("_UiModeBtn", 0f);
            lcd.SetFloat("_UiSlider", 0f);
            lcd.SetFloat("_UiInfo", 0f);
            lcd.SetFloat("_UiFrame", 0f);
            SaveLcd(lcd, "lcd_14_few.png");
            foreach (var property in new[] { "_UiShutter", "_UiModeBtn", "_UiSlider", "_UiInfo", "_UiFrame" })
            {
                lcd.SetFloat(property, 1f);
            }
            // Left hand: the phone is held turned half a turn and the animator
            // turns the cameras back.
            var cameraGroup = Find(root, Spec.Cameras);
            root.transform.rotation = Quaternion.Euler(0f, 0f, 180f);
            cameraGroup.localRotation = Quaternion.Euler(0f, 0f, 180f);
            lcd.SetFloat("_Left", 1f);
            // The bottom of the body is up: the slider grows towards it.
            lcd.SetFloat("_Flip", 1f);
            lcd.SetFloat("_UiTarget", 4f);
            lcd.SetFloat("_EVComp", 0.5f + 3f / 18f);
            pipeline.SetFloat("_EVComp", 0.5f + 3f / 18f);
            for (int i = 0; i < 20; i++)
            {
                Frame(cameras, dt);
            }
            SaveLcd(lcd, "lcd_15_left.png", true);
            lcd.SetFloat("_UiMenu", 1f);
            SaveLcd(lcd, "lcd_16_left_menu.png", true);
            lcd.SetFloat("_UiMenu", 0f);
            lcd.SetFloat("_Left", 0f);
            lcd.SetFloat("_Flip", 0f);
            lcd.SetFloat("_UiTarget", 0f);
            pipeline.SetFloat("_EVComp", 0.5f);
            cameraGroup.localRotation = Quaternion.identity;
            root.transform.rotation = Quaternion.identity;
            for (int i = 0; i < 20; i++)
            {
                Frame(cameras, dt);
            }
            // Self-timer and tripod: on the quick menu, armed, and while it counts.
            lcd.SetFloat("_Timer", 3f);
            lcd.SetFloat("_Tripod", 1f);
            lcd.SetFloat("_UiMenu", 1f);
            SaveLcd(lcd, "lcd_18_menu_timer.png");
            lcd.SetFloat("_UiMenu", 0f);
            SaveLcd(lcd, "lcd_19_timer_armed.png");
            lcd.SetFloat("_TimerLeft", 7f);
            SaveLcd(lcd, "lcd_20_countdown.png");
            lcd.SetFloat("_Timer", 0f);
            lcd.SetFloat("_Tripod", 0f);
            lcd.SetFloat("_TimerLeft", 0f);

            // ---- Orientation: the phone turned around the lens ----
            // Slot 12 of the state: r the quarter turns that leave the image
            // upright now, g those of the shot.
            Action<Quaternion> hold = rotation =>
            {
                root.transform.rotation = rotation;
                for (int i = 0; i < 3; i++)
                {
                    Frame(cameras, dt);
                }
            };
            Action<string, Quaternion, int> turnCheck = (what, rotation, expected) =>
            {
                hold(rotation);
                int found = Mathf.RoundToInt(ReadState(stateA)[12].r);
                Log((found == expected ? "ok    " : "WRONG ") + "orientation, " + what + ": " + found + " (expected " + expected + ")");
            };
            string sky;
            output.Render();
            bool skyUp = SkyOnTop(screen, out sky);
            Log((skyUp ? "ok    " : "WRONG ") + "lying down, the window shows the sky on top: " + sky);
            turnCheck("lying down", Quaternion.identity, 0);
            turnCheck("40 degrees to one side, still lying down", Quaternion.Euler(0f, 0f, -40f), 0);
            turnCheck("60 degrees, standing up", Quaternion.Euler(0f, 0f, -60f), 1);
            turnCheck("back to 40 degrees, still standing up", Quaternion.Euler(0f, 0f, -40f), 1);
            turnCheck("back to 30 degrees, lying down again", Quaternion.Euler(0f, 0f, -30f), 0);
            turnCheck("standing up", Quaternion.Euler(0f, 0f, -90f), 1);
            turnCheck("lens towards the floor, the last one stays", Quaternion.Euler(80f, 0f, 0f), 1);
            turnCheck("upside down", Quaternion.Euler(0f, 0f, 180f), 2);
            turnCheck("standing up on the other side", Quaternion.Euler(0f, 0f, 90f), 3);
            turnCheck("lens towards the sky, the last one stays", Quaternion.Euler(-80f, 0f, 0f), 3);
            // Locked from the menu, the orientation stays as it is.
            pipeline.SetFloat("_TurnLock", 1f);
            turnCheck("locked, lying down: it stays", Quaternion.identity, 3);
            pipeline.SetFloat("_TurnLock", 0f);
            turnCheck("unlocked, lying down", Quaternion.identity, 0);

            // Standing up: the screen as it is seen, and a shot.
            hold(Quaternion.Euler(0f, 0f, -90f));
            for (int i = 0; i < 45; i++)
            {
                Frame(cameras, dt);
            }
            SaveLcd(lcd, "lcd_21_tall.png", 1);
            output.Render();
            SavePng(screen, "turn_output_live.png");
            skyUp = SkyOnTop(screen, out sky);
            Log((skyUp ? "ok    " : "WRONG ") + "standing up, the window shows the sky on top: " + sky);
            lcd.SetFloat("_UiMenu", 1f);
            SaveLcd(lcd, "lcd_22_tall_menu.png", 1);
            lcd.SetFloat("_UiMenu", 2f);
            SaveLcd(lcd, "lcd_32_tall_menu_phone.png", 1);
            lcd.SetFloat("_UiMenu", 3f);
            SaveLcd(lcd, "lcd_41_tall_menu_screen.png", 1);
            lcd.SetFloat("_UiMenu", 0f);
            // Only the padlock of the screen: the orientation itself is the pipeline's.
            lcd.SetFloat("_TurnLock", 1f);
            SaveLcd(lcd, "lcd_33_tall_locked.png", 1);
            lcd.SetFloat("_TurnLock", 0f);
            lcd.SetFloat("_Timer", 3f);
            lcd.SetFloat("_TimerLeft", 7f);
            SaveLcd(lcd, "lcd_23_tall_countdown.png", 1);
            lcd.SetFloat("_Timer", 0f);
            lcd.SetFloat("_TimerLeft", 0f);
            pipeline.SetFloat("_Half", 1f);
            for (int i = 0; i < 25; i++)
            {
                Frame(cameras, dt);
            }
            pipeline.SetFloat("_Full", 1f);
            for (frames = 0; frames < 400; frames++)
            {
                Frame(cameras, dt);
                if (ReadState(stateA)[1].r > 1.5f)
                {
                    break;
                }
            }
            pipeline.SetFloat("_Full", 0f);
            LogState("capture standing up after " + (frames + 1) + " frames", stateA);
            Frame(cameras, dt);
            SaveLcd(lcd, "lcd_24_tall_review.png", 1);
            // The phone lies down again while the shot is held: the shot keeps
            // the orientation it was taken with.
            hold(Quaternion.identity);
            var kept = ReadState(stateA)[12];
            Log((Mathf.RoundToInt(kept.r) == 0 && Mathf.RoundToInt(kept.g) == 1 ? "ok    " : "WRONG ") +
                "orientation of the shot: now " + F(kept.r) + ", of the shot " + F(kept.g) + " (expected 0 and 1)");
            // The review on the phone itself: the shot is shown whole and
            // upright, with a band at each side of the image.
            SaveLcd(lcd, "lcd_29_review_laid.png");
            float imageMiddle = Spec.PanelW + Spec.ImageW * 0.5f;
            var seen = LcdSamples(
                lcd,
                new Vector2(Spec.PanelW + 12f, Spec.ScreenH * 0.5f),
                new Vector2(Spec.PanelW + Spec.ImageW - 12f, Spec.ScreenH * 0.5f),
                new Vector2(imageMiddle, Spec.ScreenH * 0.78f),
                new Vector2(imageMiddle, Spec.ScreenH * 0.22f));
            bool bands = seen[0].maxColorComponent < 0.02f && seen[1].maxColorComponent < 0.02f;
            bool reviewUp = seen[2].b - seen[2].r > seen[3].b - seen[3].r + 0.03f;
            Log((bands && reviewUp ? "ok    " : "WRONG ") + "review with the phone lying down: the shot taken standing up is upright between two bands: bands " +
                F(seen[0].maxColorComponent) + " and " + F(seen[1].maxColorComponent) + ", top (" + F(seen[2].r) + ", " + F(seen[2].g) + ", " + F(seen[2].b) + "), bottom (" + F(seen[3].r) + ", " + F(seen[3].g) + ", " + F(seen[3].b) + ")");
            for (int page = 1; page <= pages; page++)
            {
                pipeline.SetFloat("_Page", page);
                Frame(cameras, dt);
                output.Render();
                SavePng(screen, "turn_page_" + page.ToString("00") + ".png");
            }
            pipeline.SetFloat("_Page", 0f);
            Frame(cameras, dt);
            output.Render();
            SavePng(screen, "turn_output_review.png");
            skyUp = SkyOnTop(screen, out sky);
            Log((skyUp ? "ok    " : "WRONG ") + "the shot taken standing up is shown with the sky on top: " + sky);
            pipeline.SetFloat("_Half", 0f);

            // The other way of standing it up, and upside down.
            hold(Quaternion.Euler(0f, 0f, 90f));
            for (int i = 0; i < 120; i++)
            {
                Frame(cameras, dt);
            }
            // The end of the hand is up, and then the bottom of the body: the
            // slider grows towards the bottom of the body.
            lcd.SetFloat("_Flip", 1f);
            SaveLcd(lcd, "lcd_25_tall_other.png", 3);
            lcd.SetFloat("_UiMenu", 1f);
            SaveLcd(lcd, "lcd_26_tall_other_menu.png", 3);
            lcd.SetFloat("_UiMenu", 0f);
            hold(Quaternion.Euler(0f, 0f, 180f));
            for (int i = 0; i < 20; i++)
            {
                Frame(cameras, dt);
            }
            SaveLcd(lcd, "lcd_27_upside_down.png", 2);
            // Left hand, standing up: the body is a quarter turn from where the
            // left hand holds it lying down, and the cameras are turned back.
            cameraGroup.localRotation = Quaternion.Euler(0f, 0f, 180f);
            lcd.SetFloat("_Left", 1f);
            turnCheck("left hand, standing up", Quaternion.Euler(0f, 0f, 90f), 1);
            for (int i = 0; i < 20; i++)
            {
                Frame(cameras, dt);
            }
            SaveLcd(lcd, "lcd_28_left_tall.png", 3);
            lcd.SetFloat("_Left", 0f);
            lcd.SetFloat("_Flip", 0f);
            cameraGroup.localRotation = Quaternion.identity;
            turnCheck("lying down at the end", Quaternion.identity, 0);
            for (int i = 0; i < 20; i++)
            {
                Frame(cameras, dt);
            }

            // ---- Selfie: the cameras that look at the world turn round ----
            {
                var looking = Spec.LookingPaths().Select(path => Find(root, path)).ToArray();
                var eyeBack = Find(root, Spec.ViewScene).GetComponent<Camera>();
                Box("Behind", PrimitiveType.Cube, new Vector3(0.35f, 1.5f, -1.5f), Vector3.one * 0.3f, new Color(0.9f, 0.8f, 0.1f));
                foreach (var each in looking)
                {
                    each.localRotation = Quaternion.Euler(0f, 180f, 0f);
                }
                pipeline.SetFloat("_Selfie", 1f);
                lcd.SetFloat("_Selfie", 1f);
                for (int i = 0; i < 130; i++)
                {
                    Frame(cameras, dt);
                }
                var selfie = ReadState(stateA);
                var camRight = new Vector3(selfie[13].r, selfie[13].g, selfie[13].b);
                var camForward = new Vector3(selfie[15].r, selfie[15].g, selfie[15].b);
                bool poseOk = Vector3.Dot(camForward, eyeBack.transform.forward) > 0.999f && Vector3.Dot(camRight, eyeBack.transform.right) > 0.999f;
                Log((poseOk ? "ok    " : "WRONG ") + "selfie: the state has the camera that looks out of the screen: forward " + camForward + ", right " + camRight);
                SaveLcd(lcd, "lcd_39_selfie.png");
                // As in a mirror: what is at the right of whoever looks at the
                // screen is at the right of the screen.
                Vector3 seenAt = eyeBack.WorldToViewportPoint(new Vector3(0.35f, 1.5f, -1.35f));
                var mirror = LcdSamples(
                    lcd,
                    new Vector2(Spec.PanelW + (1f - seenAt.x) * Spec.ImageW, seenAt.y * Spec.ScreenH),
                    new Vector2(Spec.PanelW + seenAt.x * Spec.ImageW, seenAt.y * Spec.ScreenH));
                // The camera sees the side of the box that the light does not
                // reach: it is the box if it is yellow or dark.
                Func<Color, bool> isBox = c => c.r - c.b > 0.25f || c.r + c.g + c.b < 0.2f;
                bool mirrored = seenAt.x < 0.5f && isBox(mirror[0]) && !isBox(mirror[1]);
                Log((mirrored ? "ok    " : "WRONG ") + "selfie: the yellow box, at " + F(seenAt.x) + " of the image, is at the other side of the screen, as in a mirror: there (" + F(mirror[0].r) + ", " + F(mirror[0].g) + ", " + F(mirror[0].b) + "), at its place in the image (" + F(mirror[1].r) + ", " + F(mirror[1].g) + ", " + F(mirror[1].b) + ")");

                // Standing up: the image needs the opposite turn.
                hold(Quaternion.Euler(0f, 0f, -90f));
                for (int i = 0; i < 20; i++)
                {
                    Frame(cameras, dt);
                }
                var turnNow = ReadState(stateA)[12];
                output.Render();
                bool upright = SkyOnTop(screen, out sky);
                SavePng(screen, "selfie_output_live.png");
                SaveLcd(lcd, "lcd_40_selfie_tall.png", 1);
                Log((Mathf.RoundToInt(turnNow.r) == 1 && Mathf.RoundToInt(turnNow.b) == 3 && upright ? "ok    " : "WRONG ") +
                    "selfie standing up: the screen turns " + F(turnNow.r) + " and the image " + F(turnNow.b) + " (expected 1 and 3); the window shows the sky on top: " + sky);
                pipeline.SetFloat("_Half", 1f);
                for (int i = 0; i < 25; i++)
                {
                    Frame(cameras, dt);
                }
                pipeline.SetFloat("_Full", 1f);
                for (int i = 0; i < 400; i++)
                {
                    Frame(cameras, dt);
                    if (ReadState(stateA)[1].r > 1.5f)
                    {
                        break;
                    }
                }
                pipeline.SetFloat("_Full", 0f);
                Frame(cameras, dt);
                var shotTurn = ReadState(stateA)[12];
                output.Render();
                upright = SkyOnTop(screen, out sky);
                SavePng(screen, "selfie_output_review.png");
                Log((Mathf.RoundToInt(shotTurn.g) == 3 && upright ? "ok    " : "WRONG ") + "selfie shot standing up: the photo is saved with the turn " + F(shotTurn.g) + " (expected 3) and is shown with the sky on top: " + sky);
                pipeline.SetFloat("_Half", 0f);

                foreach (var each in looking)
                {
                    each.localRotation = Quaternion.identity;
                }
                pipeline.SetFloat("_Selfie", 0f);
                lcd.SetFloat("_Selfie", 0f);
                hold(Quaternion.identity);
                for (int i = 0; i < 120; i++)
                {
                    Frame(cameras, dt);
                }
                UnityEngine.Object.DestroyImmediate(GameObject.Find("Behind"));
            }

            var standby = StandbyMaterial();
            standby.SetFloat("_Left", 1f);
            SaveLcd(standby, "lcd_17_standby_left.png", true);
            standby.SetFloat("_Left", 0f);

            // ---- The prop seen from outside, with the pen on the first button ----
            foreach (var each in root.GetComponentsInChildren<Transform>(true))
            {
                // The editor previews would cover the prop itself.
                if (each.name == "Preview")
                {
                    each.gameObject.SetActive(false);
                }
            }
            var pen = Find(root, Spec.Pen);
            pen.gameObject.SetActive(true);
            // The lamp of the self-timer, lit as the animator lights it: with
            // a value of the material of the screen, which draws it.
            {
                var lit = new MaterialPropertyBlock();
                screenRenderer.GetPropertyBlock(lit);
                lit.SetFloat("_Lamp", 1f);
                screenRenderer.SetPropertyBlock(lit);
            }
            var stylus = Find(root, Spec.StylusL);
            stylus.rotation = root.transform.rotation * Quaternion.Euler(-20f, 25f, 0f);
            var touched = Find(root, Spec.Rig).TransformPoint(Spec.ScreenPoint(Spec.ButtonCentre(0), -Spec.StylusTip));
            stylus.position = touched - stylus.forward * Spec.PenTip;
            var view = Camera.main;
            var beauty = new RenderTexture(1280, 860, 24, RenderTextureFormat.ARGB32, RenderTextureReadWrite.sRGB);
            view.targetTexture = beauty;
            view.fieldOfView = 30f;
            view.nearClipPlane = 0.02f;
            view.transform.position = root.transform.position + new Vector3(-0.14f, 0.12f, -0.5f);
            view.transform.LookAt(root.transform.position);
            view.Render();
            SavePng(beauty, "prop_back.png");
            view.transform.position = root.transform.position + new Vector3(0.2f, 0.14f, 0.5f);
            view.transform.LookAt(root.transform.position);
            view.Render();
            SavePng(beauty, "prop_front.png");
            view.transform.position = root.transform.position + new Vector3(-0.3f, 0.3f, -0.1f);
            view.transform.LookAt(root.transform.position);
            view.Render();
            SavePng(beauty, "prop_edge.png");
            view.targetTexture = null;

            output.targetTexture = null;
            Shader.SetGlobalFloat("_VRCamTimeOffset", 0f);
            Shader.SetGlobalFloat("_VRCamTestDt", 0f);
        }

        // ---- Animator --------------------------------------------------------
        static void AnimatorTest()
        {
            GameObject root;
            NewSceneWithProp(out root);
            var controller = AssetDatabase.LoadAssetAtPath<AnimatorController>(Spec.Generated + "/Animator/VRCam FX.controller");
            var animator = root.AddComponent<Animator>();
            AnimatorChecks("prefab", root, animator, controller);
        }

        static Transform FindDeep(Transform from, string name)
        {
            foreach (var t in from.GetComponentsInChildren<Transform>(true))
            {
                if (t.name == name)
                {
                    return t;
                }
            }
            return null;
        }

        // Finds an object of the prop by its original path, also in an avatar that
        // was already processed, where VRCFury moved the anchors to the hand bones.
        static Transform Locate(GameObject root, string path)
        {
            var direct = root.transform.Find(path);
            if (direct != null)
            {
                return direct;
            }
            // The pens are moved to the index fingers.
            foreach (var stylus in new[] { Spec.StylusL, Spec.StylusR })
            {
                if (path != stylus && !path.StartsWith(stylus + "/"))
                {
                    continue;
                }
                // VRCFury leaves it as "[VF…] Stylus-L/Original Object/Pen".
                var moved = root.GetComponentsInChildren<Transform>(true).FirstOrDefault(t => t.name.Contains(stylus) && FindDeep(t, "Pen") != null);
                var part = moved == null || path == stylus ? moved : FindDeep(moved, path.Substring(stylus.Length + 1));
                if (part == null)
                {
                    var seen = root.GetComponentsInChildren<Transform>(true)
                        .Where(t => t.name.Contains("Stylus") || t.name == "Pen" || t.name.Contains("Index"))
                        .Select(t => (t.parent != null ? t.parent.name + "/" : "") + t.name + "[" + string.Join(",", t.Cast<Transform>().Select(c => c.name)) + "]");
                    throw new Exception("Missing: " + path + ". Found: " + string.Join(" ; ", seen));
                }
                return part;
            }
            // The mount stays under its anchor, which VRCFury moves to the hand.
            if (path == Spec.Mount || (path.StartsWith(Spec.Mount + "/") && !path.StartsWith(Spec.Rig)))
            {
                var mount = FindDeep(root.transform, "Mount");
                var part = mount == null || path == Spec.Mount ? mount : mount.Find(path.Substring(Spec.Mount.Length + 1));
                if (part == null)
                {
                    throw new Exception("Missing: " + path);
                }
                return part;
            }
            var rig = FindDeep(root.transform, "Rig");
            if (rig == null || !path.StartsWith(Spec.Rig))
            {
                throw new Exception("Missing: " + path);
            }
            if (path == Spec.Rig)
            {
                return rig;
            }
            var found = rig.Find(path.Substring(Spec.Rig.Length + 1));
            if (found == null)
            {
                throw new Exception("Missing: " + path);
            }
            return found;
        }

        static void SetParam(Animator animator, string name, float value)
        {
            foreach (var p in animator.parameters)
            {
                if (p.name != name)
                {
                    continue;
                }
                if (p.type == AnimatorControllerParameterType.Float) animator.SetFloat(name, value);
                else if (p.type == AnimatorControllerParameterType.Int) animator.SetInteger(name, Mathf.RoundToInt(value));
                else animator.SetBool(name, value > 0.5f);
                return;
            }
            throw new Exception("The controller does not have the parameter " + name);
        }

        static float GetParam(Animator animator, string name)
        {
            foreach (var p in animator.parameters)
            {
                if (p.name == name)
                {
                    if (p.type == AnimatorControllerParameterType.Float) return animator.GetFloat(name);
                    if (p.type == AnimatorControllerParameterType.Int) return animator.GetInteger(name);
                    return animator.GetBool(name) ? 1f : 0f;
                }
            }
            throw new Exception("The controller does not have the parameter " + name);
        }

        // In the editor nothing runs the parameter drivers of the states, which
        // in VRChat write their values on entering a state
        // (https://creators.vrchat.com/avatars/state-behaviors/). This does it
        // after each step of the animator. A copy with a range is taken as
        // clamped to the range; the page does not say what VRChat does beyond it.
        // A driver marked as local only runs for whoever wears the prop.
        sealed class DriverEmulator
        {
            readonly Animator animator;
            readonly AnimatorController controller;
            readonly int[] current;

            public DriverEmulator(Animator animator, AnimatorController controller)
            {
                this.animator = animator;
                this.controller = controller;
                current = new int[controller.layers.Length];
            }

            public void Step()
            {
                for (int layer = 0; layer < current.Length && layer < animator.layerCount; layer++)
                {
                    var info = animator.IsInTransition(layer) ? animator.GetNextAnimatorStateInfo(layer) : animator.GetCurrentAnimatorStateInfo(layer);
                    if (info.fullPathHash == current[layer])
                    {
                        continue;
                    }
                    current[layer] = info.fullPathHash;
                    foreach (var child in controller.layers[layer].stateMachine.states)
                    {
                        if (!info.IsName(child.state.name))
                        {
                            continue;
                        }
                        foreach (var behaviour in child.state.behaviours)
                        {
                            var driver = behaviour as VRC.SDK3.Avatars.Components.VRCAvatarParameterDriver;
                            if (driver != null && (!driver.localOnly || GetParam(animator, "IsLocal") > 0.5f))
                            {
                                Apply(driver);
                            }
                        }
                        break;
                    }
                }
            }

            void Apply(VRC.SDK3.Avatars.Components.VRCAvatarParameterDriver driver)
            {
                foreach (var p in driver.parameters)
                {
                    switch (p.type)
                    {
                        case VRC.SDKBase.VRC_AvatarParameterDriver.ChangeType.Set:
                            SetParam(animator, p.name, p.value);
                            break;
                        case VRC.SDKBase.VRC_AvatarParameterDriver.ChangeType.Add:
                            SetParam(animator, p.name, GetParam(animator, p.name) + p.value);
                            break;
                        case VRC.SDKBase.VRC_AvatarParameterDriver.ChangeType.Copy:
                            float value = GetParam(animator, p.source);
                            if (p.convertRange)
                            {
                                // Without clamping: VRChat does not document it, so
                                // the prop must not need it.
                                value = p.destMin + (value - p.sourceMin) / (p.sourceMax - p.sourceMin) * (p.destMax - p.destMin);
                            }
                            SetParam(animator, p.name, value);
                            break;
                        default:
                            throw new Exception("The test does not know the driver operation " + p.type);
                    }
                }
            }
        }

        static void AnimatorChecks(string label, GameObject root, Animator animator, AnimatorController controller)
        {
            Log("---- animator on " + label + " ----");
            animator.runtimeAnimatorController = controller;
            // Imported avatars cull the animator when nothing renders them, and here
            // nothing does: the states would advance without writing any value.
            animator.cullingMode = AnimatorCullingMode.AlwaysAnimate;
            animator.Rebind();

            var renderer = Locate(root, Spec.Pipeline).GetComponent<MeshRenderer>();
            var block = new MaterialPropertyBlock();
            Func<string, float> mat = property =>
            {
                renderer.GetPropertyBlock(block);
                return block.HasFloat(property) ? block.GetFloat(property) : float.NaN;
            };
            var drivers = new DriverEmulator(animator, controller);
            // What the self-timer shows and sounds, and the shutter, counted at
            // every step: each time one of them comes on.
            // The lamp is part of the screen, lit by a value of its material.
            var lampRenderer = Locate(root, Spec.Lcd).GetComponent<MeshRenderer>();
            var lampBlock = new MaterialPropertyBlock();
            Func<bool> lampOn = () =>
            {
                lampRenderer.GetPropertyBlock(lampBlock);
                return lampBlock.HasFloat("_Lamp") && lampBlock.GetFloat("_Lamp") > 0.5f;
            };
            // What sounds: the state of the sound layer, which plays each
            // sound on the one source of the prop as it enters its state.
            int soundLayer = Enumerable.Range(0, animator.layerCount).First(i => animator.GetLayerName(i).EndsWith("VRCam Sound"));
            Func<string> sounding = () =>
            {
                var info = animator.GetCurrentAnimatorStateInfo(soundLayer);
                return info.IsName("Shutter") ? "Shutter" : info.IsName("Tick") ? "Tick" : info.IsName("Beep") ? "Beep" : info.IsName("Quiet") ? "Quiet" : "?";
            };
            int flashes = 0, ticks = 0, shutters = 0;
            bool lampWas = false;
            string soundWas = "Quiet";
            Action advance = () =>
            {
                animator.Update(1f / 60f);
                drivers.Step();
                bool lampNow = lampOn();
                string soundNow = sounding();
                if (lampNow && !lampWas) flashes++;
                if (soundNow == "Tick" && soundWas != "Tick") ticks++;
                if (soundNow == "Shutter" && soundWas != "Shutter") shutters++;
                lampWas = lampNow;
                soundWas = soundNow;
            };
            Action<float> run = seconds =>
            {
                for (float t = 0f; t < seconds; t += 1f / 60f)
                {
                    advance();
                }
            };
            // Runs until `done`, `limit` seconds at most, and says how long it took.
            Func<Func<bool>, float, float> until = (done, limit) =>
            {
                float t = 0f;
                while (!done() && t < limit)
                {
                    advance();
                    t += 1f / 60f;
                }
                return t;
            };
            Func<string, int> layer = name => Enumerable.Range(0, animator.layerCount).First(i => animator.GetLayerName(i).EndsWith(name));
            Func<string, string> state = name =>
            {
                int index = layer(name);
                var info = animator.GetCurrentAnimatorStateInfo(index);
                foreach (var child in controller.layers[index].stateMachine.states)
                {
                    if (info.IsName(child.state.name))
                    {
                        return child.state.name;
                    }
                }
                return "?";
            };
            Func<string, bool> active = path => Locate(root, path).gameObject.activeSelf;
            // The one pen: hidden, on the left index or, by its constraint, on the right one.
            var penObject = Locate(root, Spec.Pen);
            var penLink = penObject.GetComponent<VRCParentConstraint>();
            Func<string> penAt = () => !penObject.gameObject.activeSelf ? "none" : penLink.GlobalWeight > 0.5f ? "right" : "left";
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                if (!ok)
                {
                    failures++;
                }
            };
            Func<float, float, bool> near = (a, b) => Mathf.Abs(a - b) < 0.002f;

            run(0.1f);
            check("initial values: _Shutter " + F(mat("_Shutter")) + " _Aperture " + F(mat("_Aperture")) + " _Mode " + F(mat("_Mode")) + " _AutoISO " + F(mat("_AutoISO")) + " _Zoom " + F(mat("_Zoom")),
                near(mat("_Shutter"), 0.6667f) && near(mat("_Aperture"), 0.375f) && near(mat("_Mode"), 1f) && near(mat("_AutoISO"), 1f) && near(mat("_Zoom"), Spec.DefaultZoom));
            check("off at the start", !active(Spec.Rig) && !active(Spec.Local));

            // One screen: with the material of the sensor for whoever carries
            // the prop, and on standby, as it is in the prefab, for the others.
            var lcdRenderer = Locate(root, Spec.Lcd).GetComponent<MeshRenderer>();
            check("the screen starts on standby: " + Screen(lcdRenderer).name + ", " + state("VRCam Sensor"),
                Screen(lcdRenderer).name == "MAT-VRCam-LCD-Standby" && state("VRCam Sensor").StartsWith("Standby"));
            SetParam(animator, Spec.P("On"), 1f);
            SetParam(animator, "IsLocal", 1f);
            run(0.1f);
            check("on, local: " + state("VRCam Power") + "; screen " + Screen(lcdRenderer).name + ", " + state("VRCam Sensor"),
                active(Spec.Rig) && active(Spec.Local) && Screen(lcdRenderer).name == "MAT-VRCam-LCD-S" + Spec.DefaultSensor);
            SetParam(animator, Spec.P("On"), 0f);
            run(0.1f);
            SetParam(animator, "IsLocal", 0f);
            SetParam(animator, Spec.P("On"), 1f);
            run(0.1f);
            check("on, remote: " + state("VRCam Power") + "; screen " + Screen(lcdRenderer).name + ", " + state("VRCam Sensor"),
                active(Spec.Rig) && !active(Spec.Local) && Screen(lcdRenderer).name == "MAT-VRCam-LCD-Standby" && state("VRCam Sensor").StartsWith("Standby"));
            // The others are not told the size of the sensor; even if they were, their screen stays as it is.
            SetParam(animator, Spec.P("Sensor"), 4f);
            run(0.1f);
            check("remote, with a sensor chosen: screen " + Screen(lcdRenderer).name + ", " + state("VRCam Sensor"),
                Screen(lcdRenderer).name == "MAT-VRCam-LCD-Standby" && state("VRCam Sensor").StartsWith("Standby"));
            SetParam(animator, Spec.P("Sensor"), 0f);
            SetParam(animator, Spec.P("On"), 0f);
            run(0.1f);
            SetParam(animator, "IsLocal", 1f);
            SetParam(animator, Spec.P("On"), 1f);
            // The hand is where it holds the phone; in VRChat a contact says so.
            SetParam(animator, Spec.T("Hand"), 1f);
            run(0.1f);

            var scene = Locate(root, Spec.ViewScene).GetComponent<Camera>();
            var depth = Locate(root, Spec.ViewDepth).GetComponent<Camera>();
            foreach (var z in new[] { 0f, 0.25f, 0.4511f, 0.61f, 1f })
            {
                SetParam(animator, Spec.P("Zoom"), z);
                run(0.05f);
                float expected = Spec.FieldOfView(z);
                check("zoom " + F(z) + ": field " + F(scene.fieldOfView) + " expected " + F(expected) + " focal length " + F(Spec.FocalMM(z)),
                    Mathf.Abs(scene.fieldOfView - expected) < expected * 0.002f && near(depth.fieldOfView, scene.fieldOfView) && near(mat("_Zoom"), z));
            }

            // Every camera that looks at the world follows the zoom: the ones
            // of the live view and of every sensor, also the ones that are off.
            var fields = Spec.LookingPaths().Select(p => Locate(root, p).GetComponent<Camera>().fieldOfView).ToArray();
            check("zoom on the " + fields.Length + " cameras that look at the world: field " + F(fields.Min()) + " to " + F(fields.Max()),
                fields.Length == 2 * (Spec.Sensors.Length + 1) && near(fields.Min(), scene.fieldOfView) && near(fields.Max(), scene.fieldOfView));

            // Sensor size: the menu rules; in automatic, the app.
            Func<string> sensorNow = () =>
            {
                var on = Enumerable.Range(1, Spec.Sensors.Length).Where(n => active(Spec.SensorGroup(n))).ToArray();
                return "groups [" + string.Join(", ", on) + "], " + renderer.sharedMaterial.name + ", " + Screen(lcdRenderer).name;
            };
            Func<int, bool> uses = number =>
                Enumerable.Range(1, Spec.Sensors.Length).All(n => active(Spec.SensorGroup(n)) == (n == number)) &&
                renderer.sharedMaterial.name == "MAT-VRCam-Pipeline-S" + number &&
                Screen(lcdRenderer).name == "MAT-VRCam-LCD-S" + number &&
                Mathf.Abs(renderer.sharedMaterial.GetVector("_VRCamSensor").x - Spec.Sensors[number - 1].x) < 0.5f;
            Action<string, float, float, int> sensor = (what, chosen, automatic, expected) =>
            {
                SetParam(animator, Spec.P("Sensor"), chosen);
                SetParam(animator, Spec.P("SensorAuto"), automatic);
                run(0.1f);
                check("sensor, " + what + ": " + state("VRCam Sensor") + "; " + sensorNow(), uses(expected));
            };
            sensor("nothing chosen", 0f, 0f, Spec.DefaultSensor);
            sensor("the app proposes 4", 0f, 4f, 4);
            check("the new material keeps the animated values: _Zoom " + F(mat("_Zoom")), near(mat("_Zoom"), 1f));
            sensor("the menu chooses 1", 1f, 4f, 1);
            sensor("the menu chooses 5", 5f, 4f, 5);
            sensor("menu on automatic again", 0f, 4f, 4);
            sensor("the app proposes 3", 0f, 3f, 3);
            sensor("the app stops proposing", 0f, 0f, Spec.DefaultSensor);
            sensor("the menu chooses the default one", Spec.DefaultSensor, 5f, Spec.DefaultSensor);
            sensor("everything at zero at the end", 0f, 0f, Spec.DefaultSensor);

            // ---- The cameras of the capture ----
            // They come on in the frame the shutter opens, with the full
            // pull, and stay on for as long as the exposure can last: by the
            // time of the control in S and M, and a fixed time in P and A.
            {
                Func<bool> drawing = () => Enumerable.Range(1, Spec.Sensors.Length).All(n => active(Spec.ShotGroup(n))) && near(mat("_ShotOn"), 1f);
                Func<bool> resting = () => Enumerable.Range(1, Spec.Sensors.Length).All(n => !active(Spec.ShotGroup(n))) && near(mat("_ShotOn"), 0f) && near(mat("_Full"), 0f);
                check("with the shutter closed the live view draws and the cameras of the capture do not: " + state("VRCam Exposure"),
                    resting() && active(Spec.View) && state("VRCam Exposure") == "Closed");
                Func<float, float, float[]> shoot = (mode, shutter) =>
                {
                    SetParam(animator, Spec.P("Mode"), mode);
                    SetParam(animator, Spec.P("Shutter"), shutter);
                    run(0.1f);
                    SetParam(animator, Spec.P("Shoot"), 1f);
                    until(() => mat("_Full") > 0.5f, 2f);
                    bool together = mat("_Full") > 0.5f && drawing();
                    float pulled = until(() => mat("_Full") < 0.5f, 2f);
                    together &= drawing();
                    float on = pulled + until(() => !drawing(), 60f);
                    SetParam(animator, Spec.P("Shoot"), 0f);
                    run(0.3f);
                    return new[] { together ? 1f : 0f, pulled, on };
                };
                var auto = shoot(1f, 24f / 54f);
                check("mode A: the cameras of the capture come on with the full pull (" + (auto[0] > 0.5f) + "), which lasts " + F(auto[1]) + " s, and stay on " + F(auto[2]) + " s in all: " + state("VRCam Exposure"),
                    auto[0] > 0.5f && Mathf.Abs(auto[2] - (auto[1] + Spec.WindowAuto)) < 0.06f && resting());
                foreach (int index in new[] { 36, 21, 12 })
                {
                    var manual = shoot(3f, index / (float)Spec.ShutterSteps);
                    float time = Spec.ShutterTime(index);
                    check("mode M at " + F(time) + " s: on for " + F(manual[2]) + " s, the pull of " + F(manual[1]) + " s and " + F(Spec.Window(index)) + " s more",
                        manual[0] > 0.5f && manual[2] > time + 2f / 60f && Mathf.Abs(manual[2] - (manual[1] + Spec.Window(index))) < 0.06f + 0.02f * Spec.Window(index) && resting());
                }
                // Another shot while they are still on starts the time again.
                SetParam(animator, Spec.P("Mode"), 1f);
                SetParam(animator, Spec.P("Shutter"), 0.6667f);
                run(0.1f);
                SetParam(animator, Spec.P("Shoot"), 1f);
                until(() => mat("_Full") > 0.5f, 2f);
                until(() => mat("_Full") < 0.5f, 2f);
                SetParam(animator, Spec.P("Shoot"), 0f);
                run(0.5f);
                bool between = drawing() && state("VRCam Exposure") == "Open";
                SetParam(animator, Spec.P("Shoot"), 1f);
                until(() => mat("_Full") > 0.5f, 2f);
                bool again = drawing() && state("VRCam Exposure") == "Shot";
                until(() => mat("_Full") < 0.5f, 2f);
                SetParam(animator, Spec.P("Shoot"), 0f);
                float more = until(() => !drawing(), 5f);
                check("a second shot while they are on: they stay on (" + between + ", " + again + ") and " + F(more) + " s more after it", between && again && Mathf.Abs(more - Spec.WindowAuto) < 0.06f && resting());
                run(0.3f);
            }

            SetParam(animator, Spec.P("Page"), 0.07f);
            SetParam(animator, Spec.P("Mode"), 3f);
            SetParam(animator, Spec.P("AFMode"), 2f);
            run(0.05f);
            check("page 7: _Page " + F(mat("_Page")) + ", output " + state("VRCam Output"), Mathf.Abs(mat("_Page") - 7f) < 0.01f && active(Spec.CamOutput));
            check("mode M and MF: " + F(mat("_Mode")) + " " + F(mat("_AFMode")), near(mat("_Mode"), 3f) && near(mat("_AFMode"), 2f));
            SetParam(animator, Spec.P("Page"), 0f);
            SetParam(animator, Spec.P("AFMode"), 0f);
            run(0.05f);
            check("no page: output off", !active(Spec.CamOutput));

            // Trigger with the right hand. Closing the hand and pressing must
            // shoot and nothing else: the zoom is changed only from the menu.
            float zoomBefore = GetParam(animator, Spec.P("Zoom"));
            Func<float> gripNow = () => GetParam(animator, Spec.P("Grip"));
            // The trigger alone, without the grip: VRChat gives Rock N Roll,
            // and the phone is still in the hand. The emulator of the editor
            // gives it a weight of 1, as here.
            shutters = 0;
            SetParam(animator, "GestureRight", Spec.GestureRockNRoll);
            SetParam(animator, "GestureRightWeight", 1f);
            run(0.1f);
            check("trigger without the grip: " + state("VRCam Grip") + ", grip " + F(gripNow()) + ", trigger " + state("VRCam Trigger"),
                state("VRCam Grip") == "Trigger in another gesture" && near(gripNow(), 1f) && state("VRCam Trigger").StartsWith("Half (focusing"));
            float pulledFor = 0.1f + until(() => state("VRCam Trigger") == "Full", 1f);
            run(0.05f);
            check("trigger without the grip: the shot comes after " + F(pulledFor) + " s (" + shutters + ")", pulledFor < 0.6f && shutters == 1);
            SetParam(animator, "GestureRight", 0);
            SetParam(animator, "GestureRightWeight", 0f);
            run(0.5f);
            check("trigger let go: " + state("VRCam Trigger") + ", one shot (" + shutters + "), and the phone still in the hand (" + state("VRCam Grab") + ")",
                state("VRCam Trigger") == "Idle" && shutters == 1 && state("VRCam Grab") == "In the hand" && near(gripNow(), 0f));
            SetParam(animator, "GestureRight", 1);
            SetParam(animator, "GestureRightWeight", 0.1f);
            run(0.1f);
            check("fist, trigger not pressed: " + state("VRCam Trigger") + " grip " + F(GetParam(animator, Spec.P("Grip"))) + " trig " + F(GetParam(animator, Spec.P("Trig"))),
                state("VRCam Trigger") == "Idle" && near(GetParam(animator, Spec.P("Grip")), 1f) && near(GetParam(animator, Spec.P("Trig")), 0.1f));
            SetParam(animator, "GestureRightWeight", 0.5f);
            run(0.1f);
            check("half press: " + state("VRCam Trigger") + " _Half " + F(mat("_Half")), state("VRCam Trigger") == "Half (focusing)" && near(mat("_Half"), 1f));
            run(0.3f);
            check("focus locked: " + state("VRCam Trigger") + ", sound " + sounding(), state("VRCam Trigger") == "Half (locked)" && sounding() == "Beep");
            SetParam(animator, "GestureRightWeight", 1f);
            run(0.05f);
            check("full press: " + state("VRCam Trigger") + " _Full " + F(mat("_Full")) + ", sound " + sounding() + ", cameras of the capture " + active(Spec.ShotGroup(Spec.DefaultSensor)),
                state("VRCam Trigger") == "Full" && near(mat("_Full"), 1f) && sounding() == "Shutter" && active(Spec.ShotGroup(Spec.DefaultSensor)) && near(mat("_ShotOn"), 1f));
            run(0.3f);
            check("held: " + state("VRCam Trigger") + " _Full " + F(mat("_Full")), state("VRCam Trigger") == "Full (held)" && near(mat("_Full"), 0f));
            SetParam(animator, "GestureRightWeight", 0.5f);
            run(0.05f);
            check("eases to half: " + state("VRCam Trigger"), state("VRCam Trigger") == "Half (after shot)");
            SetParam(animator, "GestureRightWeight", 1f);
            run(0.05f);
            check("second shot: " + state("VRCam Trigger"), state("VRCam Trigger") == "Full");
            run(0.3f);
            SetParam(animator, "GestureRightWeight", 0f);
            run(0.1f);
            check("released: " + state("VRCam Trigger") + " _Half " + F(mat("_Half")), state("VRCam Trigger") == "Idle" && near(mat("_Half"), 0f));

            // A quick full pull, let go before the focus is there: the shot is kept.
            shutters = 0;
            SetParam(animator, "GestureRightWeight", 1f);
            run(0.1f);
            SetParam(animator, "GestureRightWeight", 0f);
            run(0.1f);
            check("quick pull, let go while it focuses: " + state("VRCam Trigger"), state("VRCam Trigger") == "Half (focusing, shot asked)");
            run(0.7f);
            check("quick pull: one shot (" + shutters + "), then " + state("VRCam Trigger"), shutters == 1 && state("VRCam Trigger") == "Idle");

            // The thumb lifted with the trigger at rest: Thumbs Up. Its weight
            // may be fixed at 1, and that is not a pull.
            shutters = 0;
            SetParam(animator, "GestureRight", Spec.GestureThumbsUp);
            SetParam(animator, "GestureRightWeight", 1f);
            run(0.6f);
            check("fist to thumbs up with the weight at 1: " + state("VRCam Grip") + ", trigger " + state("VRCam Trigger") + ", shots " + shutters,
                state("VRCam Grip") == "Waiting for the trigger" && state("VRCam Trigger") == "Idle" && shutters == 0);
            // A weight that follows the trigger is read once it has been low.
            SetParam(animator, "GestureRightWeight", 0.05f);
            run(0.1f);
            SetParam(animator, "GestureRightWeight", 0.5f);
            run(0.1f);
            check("thumbs up with a weight that follows the trigger: half a pull focuses: " + state("VRCam Grip") + ", " + state("VRCam Trigger"),
                state("VRCam Grip") == "Trigger in another gesture" && state("VRCam Trigger") == "Half (focusing)");
            SetParam(animator, "GestureRightWeight", 0f);
            run(0.2f);
            // The index off the trigger (Hand Gun) and then on it (Thumbs Up)
            // with the weight at 1: the gesture itself is the press.
            SetParam(animator, "GestureRight", 6);
            run(0.1f);
            check("index off the trigger: " + state("VRCam Grip") + ", grip " + F(gripNow()), state("VRCam Grip") == "Index off the trigger" && near(gripNow(), 0f) && state("VRCam Trigger") == "Idle");
            SetParam(animator, "GestureRight", Spec.GestureThumbsUp);
            SetParam(animator, "GestureRightWeight", 1f);
            float thumbShot = until(() => state("VRCam Trigger") == "Full", 1f);
            run(0.05f);
            check("index put on the trigger with the thumb up: the shot comes after " + F(thumbShot) + " s (" + shutters + ")", thumbShot < 0.6f && shutters == 1);
            SetParam(animator, "GestureRight", 6);
            SetParam(animator, "GestureRightWeight", 0f);
            run(0.5f);
            check("index off again: " + state("VRCam Trigger") + ", shots " + shutters, state("VRCam Trigger") == "Idle" && shutters == 1);
            SetParam(animator, "GestureRight", 1);
            run(0.1f);
            SetParam(animator, "GestureRight", 3);
            SetParam(animator, "GestureRightWeight", 1f);
            run(0.1f);
            check("another gesture does not shoot: " + state("VRCam Trigger"), state("VRCam Trigger") == "Idle");
            SetParam(animator, "GestureRight", 0);
            SetParam(animator, "GestureRightWeight", 0f);

            // Shot from the menu.
            SetParam(animator, Spec.P("Shoot"), 1f);
            run(0.05f);
            check("menu: " + state("VRCam Trigger"), state("VRCam Trigger") == "Menu shot (focusing)");
            SetParam(animator, Spec.P("Shoot"), 0f);
            run(0.3f);
            check("menu, a short tap shoots anyway: " + state("VRCam Trigger"), state("VRCam Trigger") == "Full" || state("VRCam Trigger") == "Full (held)" || state("VRCam Trigger") == "Half (after shot)" || state("VRCam Trigger") == "Idle");
            run(0.5f);
            check("menu, back to idle: " + state("VRCam Trigger"), state("VRCam Trigger") == "Idle");

            // Left-handed mode.
            var constraint = Locate(root, Spec.Mount).GetComponent<VRCParentConstraint>();
            SetParam(animator, Spec.P("Left"), 1f);
            SetParam(animator, "GestureLeft", 1);
            SetParam(animator, "GestureLeftWeight", 0.6f);
            run(0.2f);
            check("left-handed: weight " + F(constraint.GlobalWeight) + ", trigger " + state("VRCam Trigger") + " _Left " + F(mat("_Left")),
                near(constraint.GlobalWeight, 1f) && state("VRCam Trigger") == "Half (focusing)" && near(mat("_Left"), 1f));
            SetParam(animator, Spec.P("Left"), 0f);
            SetParam(animator, "GestureLeft", 0);
            SetParam(animator, "GestureLeftWeight", 0f);
            run(0.15f);
            check("right-handed again: weight " + F(constraint.GlobalWeight), near(constraint.GlobalWeight, 0f));
            check("the trigger of either hand did not move the zoom: " + F(GetParam(animator, Spec.P("Zoom"))), near(GetParam(animator, Spec.P("Zoom")), zoomBefore));

            // ---- Screen: pen, buttons, quick menu and slider ----
            // The contacts are written here by hand; in VRChat the pen does it.
            var lcdBlock = new MaterialPropertyBlock();
            Func<string, float> lcd = property =>
            {
                lcdRenderer.GetPropertyBlock(lcdBlock);
                return lcdBlock.HasFloat(property) ? lcdBlock.GetFloat(property) : float.NaN;
            };
            Func<string, float> par = name => GetParam(animator, Spec.P(name));
            Action<string, float> contact = (name, value) => SetParam(animator, Spec.T(name), value);
            Action<string> tap = name =>
            {
                contact(name, 1f);
                run(0.25f);
                contact(name, 0f);
                run(0.1f);
            };
            // The pen at a place of the track: 0 at the lower end of the body and
            // 1 at the upper one; less or more, beyond them. Each sphere reads
            // zero from the far end on.
            Action<float> slide = place =>
            {
                contact("SlideR", Mathf.Clamp01(place * Spec.SlideNear));
                contact("SlideL", Mathf.Clamp01((1f - place) * Spec.SlideNear));
            };
            var cameraGroup = Locate(root, Spec.Cameras);
            Func<float> roll = () => Quaternion.Angle(cameraGroup.localRotation, Quaternion.identity);

            run(0.1f);
            check("right-handed: pen on the left index, contacts on, cameras upright (" + F(roll()) + "°)",
                penAt() == "left" && active(Spec.Touch) && roll() < 0.5f);
            check("the screen starts with everything shown: _UiTouch " + F(lcd("_UiTouch")) + " _UiSlider " + F(lcd("_UiSlider")) + " _UiInfo " + F(lcd("_UiInfo")) + " _UiGrid " + F(lcd("_UiGrid")) + " _UiDisp " + F(lcd("_UiDisp")),
                near(lcd("_UiTouch"), 1f) && near(lcd("_UiSlider"), 1f) && near(lcd("_UiShutter"), 1f) && near(lcd("_UiModeBtn"), 1f) && near(lcd("_UiQuick"), 1f) &&
                near(lcd("_UiInfo"), 1f) && near(lcd("_UiFrame"), 1f) && near(lcd("_UiGrid"), 0f) && near(lcd("_UiDisp"), Spec.DispDefault) && near(lcd("_UiMenu"), 0f));
            // The checks below count the views from the first one.
            SetParam(animator, Spec.P("UiDisp"), 0f);
            run(0.1f);

            // First button: what is shown.
            tap("B0");
            check("display button, once: the detailed view, UiDisp " + F(par("UiDisp")) + ", on the screen " + F(lcd("_UiDisp")), near(par("UiDisp"), 1f) && near(lcd("_UiDisp"), 1f) && near(par("UiPress"), 0f));
            tap("B0");
            check("display button, twice: the clean image, UiDisp " + F(par("UiDisp")) + ", on the screen " + F(lcd("_UiDisp")), near(par("UiDisp"), 2f) && near(lcd("_UiDisp"), 2f));
            float modeClean = par("Mode");
            tap("B2");
            check("with the clean image the buttons still answer: mode " + F(modeClean) + " -> " + F(par("Mode")), near(par("Mode"), (modeClean + 1f) % 4f));
            tap("B2");
            tap("B2");
            tap("B2");
            tap("B0");
            check("display button, three times: nothing shown, UiDisp " + F(par("UiDisp")) + ", on the screen " + F(lcd("_UiDisp")), near(par("UiDisp"), 3f) && near(lcd("_UiDisp"), 3f));
            float modeBefore = par("Mode");
            tap("B2");
            tap("B3");
            tap("B4");
            check("with everything hidden the other buttons do nothing: mode " + F(par("Mode")) + ", selfie " + F(par("Selfie")) + ", trigger " + state("VRCam Trigger"),
                near(par("Mode"), modeBefore) && near(par("Selfie"), 0f) && state("VRCam Trigger") == "Idle");
            tap("B0");
            check("display button, four times: UiDisp " + F(par("UiDisp")), near(par("UiDisp"), 0f));

            // Mode button, and a press that is held.
            tap("B2");
            check("mode button: M -> P: " + F(par("Mode")) + ", in the shader " + F(mat("_Mode")), near(par("Mode"), 0f) && near(mat("_Mode"), 0f));
            contact("B2", 1f);
            run(0.6f);
            check("held press: one step only, mode " + F(par("Mode")) + ", pressed control " + F(par("UiPress")) + " (screen " + F(lcd("_UiPress")) + ")",
                near(par("Mode"), 1f) && near(par("UiPress"), Spec.PressButton(Spec.ButtonMode)) && near(lcd("_UiPress"), Spec.PressButton(Spec.ButtonMode)));
            contact("B2", 0f);
            run(0.1f);
            check("released: pressed control " + F(par("UiPress")) + ", ready for the next touch (" + state("VRCam Touch") + ")", near(par("UiPress"), 0f) && state("VRCam Touch") == "Armed");

            // Nothing stops a finger: it goes through the phone. `Depth` says
            // how deep the tip is; a touch counts only when the tip comes from
            // the front of the glass.
            // `meters`: the centre of the tip behind the glass; negative, before it.
            Action<float> deep = meters => contact("Depth", Mathf.Clamp01(Spec.DepthAt(meters)));
            float modeNow = par("Mode");
            int steps = 0;
            Func<string> stepped = () => "mode " + F(par("Mode")) + ", " + state("VRCam Touch");
            Func<string, bool> after = wanted => near(par("Mode"), (modeNow + steps) % 4f) && state("VRCam Touch") == wanted;
            deep(-0.02f);
            run(0.1f);
            // The column answers from 5 mm before the glass (the tip is 3 mm of radius).
            deep(-0.005f);
            contact("B2", 1f);
            run(0.05f);
            deep(0.02f);
            run(0.1f);
            deep(0.05f);
            run(0.2f);
            steps++;
            check("finger pushed 5 cm into the phone: one step, " + stepped(), after("Wait for release"));
            // Out through the back of the column, and back in from there.
            deep(0.09f);
            contact("B2", 0f);
            run(0.1f);
            check("out of the back of the phone: " + stepped() + ", pressed control " + F(par("UiPress")), after("Idle") && near(par("UiPress"), 0f));
            deep(0.05f);
            contact("B2", 1f);
            run(0.2f);
            deep(0f);
            run(0.1f);
            check("back through the same button: no second step, " + stepped(), after("Idle"));
            deep(-0.006f);
            contact("B2", 0f);
            run(0.1f);
            check("out of the glass by 6 mm, coming from behind: not armed yet, " + stepped(), after("Idle"));
            contact("B2", 1f);
            deep(0.01f);
            run(0.2f);
            contact("B2", 0f);
            deep(-0.006f);
            run(0.1f);
            check("and back in from there: nothing, " + stepped(), after("Idle"));
            deep(-0.012f);
            run(0.1f);
            check("out by more than " + F(-1000f * (Spec.DepthFar * Spec.DepthRadius - Spec.DepthReach - Spec.StylusTip)) + " mm: armed, " + stepped(), after("Armed"));
            // A finger that is behind the phone, as when both hands hold it,
            // and that comes through the glass a little now and then.
            deep(0.04f);
            run(0.1f);
            foreach (float through in new[] { 0.004f, -0.005f, 0.003f, -0.008f, 0.02f })
            {
                deep(through);
                contact("B2", through > -0.005f ? 1f : 0f);
                contact("B1", 0f);
                run(0.1f);
                contact("B2", 0f);
                contact("B1", through > -0.005f ? 1f : 0f);
                run(0.1f);
            }
            contact("B1", 0f);
            run(0.1f);
            check("finger behind the phone, through the glass now and then: it presses nothing, menu " + F(par("UiMenu")) + ", " + stepped(), near(par("UiMenu"), 0f) && after("Idle"));
            // Through the glass where there is no control, and then sideways
            // into one, inside the phone.
            deep(-0.02f);
            run(0.1f);
            deep(0.03f);
            run(0.1f);
            contact("B2", 1f);
            run(0.2f);
            contact("B2", 0f);
            run(0.1f);
            check("into a button from inside the phone: nothing, " + stepped(), after("Idle"));
            // Armed, a tip that rests on the glass stays armed: sliding it
            // onto a control presses it.
            deep(-0.02f);
            run(0.1f);
            deep(0.004f);
            run(0.2f);
            check("tip resting on the glass: " + stepped(), after("Armed"));
            contact("B2", 1f);
            run(0.2f);
            steps++;
            check("slid along the glass onto a button: it counts, " + stepped(), after("Wait for release"));
            // Out sideways, inside the phone: the next one has to come from the front.
            deep(0.015f);
            contact("B2", 0f);
            run(0.1f);
            check("out of the button sideways, inside the phone: " + stepped(), after("Idle"));
            // A quick tap at a low frame rate: the tip is seen in front and,
            // one frame later, deep inside the button.
            deep(-0.03f);
            run(0.1f);
            deep(0.04f);
            contact("B2", 1f);
            run(0.2f);
            steps++;
            check("quick tap, first seen 4 cm deep: it counts, " + stepped(), after("Wait for release"));
            // Quick taps: between two of them the tip only leaves the glass.
            for (int again = 0; again < 3; again++)
            {
                contact("B2", 0f);
                deep(-0.006f);
                run(0.1f);
                deep(0.01f);
                contact("B2", 1f);
                run(0.2f);
                steps++;
            }
            check("three more taps, lifting the tip 6 mm each time: all count, " + stepped(), after("Wait for release"));
            contact("B2", 0f);
            deep(-0.03f);
            run(0.1f);
            // Back to the mode the rest of the test expects.
            while (steps % 4 != 0)
            {
                tap("B2");
                steps++;
            }
            contact("Depth", 0f);
            run(0.1f);
            check("mode back to " + F(par("Mode")), near(par("Mode"), modeNow));

            // ---- The image: a touch makes the camera follow what is there ----
            // The pen over a place of the image, as it is on the body: 0 to 1
            // across it from the panel, and up it.
            Action<float, float> over = (across, up) =>
            {
                contact("TapX", Mathf.Clamp01((1f - across) * Spec.TapNearX));
                contact("TapY", Mathf.Clamp01((1f - up) * Spec.TapNearY));
            };
            Func<string> focusAt = () => "point " + F(par("AFX")) + ", " + F(par("AFY")) + ", follow " + F(par("Follow")) + ", " + state("VRCam Touch") + ", trigger " + state("VRCam Trigger");
            // The cameras that look at the world, turned round for a selfie.
            Func<float> lookBack = () => Quaternion.Angle(scene.transform.localRotation, Quaternion.identity);
            deep(-0.02f);
            over(0.25f, 0.7f);
            run(0.1f);
            check("pen over the image, 2 cm away: nothing yet: " + focusAt(), near(par("AFX"), 0.5f) && near(par("AFY"), 0.5f) && near(par("Follow"), 0f) && state("VRCam Touch") == "Armed");
            deep(0f);
            run(0.08f);
            check("pen on the image: the camera follows what is there: " + focusAt() + "; in the shader " + F(mat("_AFX")) + ", " + F(mat("_AFY")) + ", _Follow " + F(mat("_Follow")) + ", _Half " + F(mat("_Half")),
                near(par("AFX"), 0.25f) && near(par("AFY"), 0.7f) && near(mat("_AFX"), 0.25f) && near(mat("_AFY"), 0.7f) && near(par("Follow"), 1f) && near(mat("_Follow"), 1f) &&
                state("VRCam Touch") == "Follow focus" && state("VRCam Trigger") == "Touch (focusing)" && near(mat("_Half"), 1f) && near(par("UiPress"), Spec.PressTap));
            run(0.35f);
            check("a moment later the focus is there: " + focusAt() + ", sound " + sounding(), state("VRCam Trigger") == "Touch (locked)" && sounding() == "Beep" && state("VRCam Touch") == "Wait for the tip to lift");
            over(0.8f, 0.2f);
            run(0.6f);
            check("pen dragged on the glass: nothing changes: " + focusAt() + ", _Half " + F(mat("_Half")),
                near(par("AFX"), 0.25f) && near(par("AFY"), 0.7f) && near(par("Follow"), 1f) && state("VRCam Trigger") == "Idle" && near(mat("_Half"), 0f));
            deep(-0.008f);
            run(0.1f);
            deep(0.001f);
            run(0.08f);
            check("lifted 8 mm and down again: the follow focus ends and the camera focuses by itself: " + focusAt() + ", _Follow " + F(mat("_Follow")),
                near(par("Follow"), 0f) && near(mat("_Follow"), 0f) && near(par("AFX"), 0.25f) && near(par("AFY"), 0.7f) && state("VRCam Touch") == "Follow focus ends" && state("VRCam Trigger") == "Touch (focusing)");
            // A touch while the camera still focuses starts again.
            deep(-0.008f);
            over(0.4f, 0.5f);
            run(0.1f);
            deep(0.001f);
            run(0.15f);
            check("another touch while it focuses: it follows what is there: " + focusAt(), near(par("AFX"), 0.4f) && near(par("AFY"), 0.5f) && near(par("Follow"), 1f) && state("VRCam Trigger") == "Touch (focusing)");
            deep(-0.02f);
            run(0.8f);
            // Where a touch does not count.
            foreach (float outside in new[] { -0.1f, 1.1f })
            {
                over(outside, 0.5f);
                deep(0.001f);
                run(0.2f);
                deep(-0.02f);
                run(0.1f);
            }
            check("pen beside the image, at either end: " + focusAt(), near(par("AFX"), 0.4f) && near(par("Follow"), 1f) && state("VRCam Touch") == "Armed");
            over(0.6f, 0.6f);
            tap("B1");
            deep(0.001f);
            run(0.2f);
            deep(-0.02f);
            run(0.1f);
            tap("B1");
            check("with the quick menu open the image is not touched: " + focusAt(), near(par("AFX"), 0.4f) && near(par("Follow"), 1f) && near(par("UiMenu"), 0f));
            // What else ends the follow focus: another way of focusing.
            SetParam(animator, Spec.P("AFMode"), 2f);
            run(0.1f);
            bool endedByMode = near(par("Follow"), 0f);
            deep(0.001f);
            run(0.2f);
            deep(-0.02f);
            run(0.1f);
            check("manual focus ends the follow focus (" + endedByMode + "), and a touch does nothing in it: " + focusAt() + ", layer " + state("VRCam Focus"),
                endedByMode && near(par("Follow"), 0f) && near(par("AFX"), 0.4f) && state("VRCam Trigger") == "Idle");
            SetParam(animator, Spec.P("AFMode"), 0f);
            run(0.1f);
            Action touchImage = () =>
            {
                deep(0.001f);
                run(0.2f);
                deep(-0.02f);
                run(0.6f);
            };
            touchImage();
            bool followsAgain = near(par("Follow"), 1f);
            tap("B1");
            tap("Q" + Spec.TileAfArea);
            bool endedByArea = near(par("Follow"), 0f) && near(par("AFSpot"), 1f);
            tap("Q" + Spec.TileAfArea);
            tap("B1");
            check("following again (" + followsAgain + "), the tile of the focus area ends it (" + endedByArea + "): " + focusAt() + ", AFSpot " + F(par("AFSpot")),
                followsAgain && endedByArea && near(par("Follow"), 0f) && near(par("AFSpot"), 0f));
            touchImage();
            followsAgain = near(par("Follow"), 1f);
            tap("B3");
            check("following again (" + followsAgain + "), the selfie button turns the camera round and ends it: selfie " + F(par("Selfie")) + " (shader " + F(mat("_Selfie")) + ", screen " + F(lcd("_Selfie")) + "), cameras turned " + F(lookBack()) + "°, " + focusAt() + ", layer " + state("VRCam Selfie"),
                followsAgain && near(par("Selfie"), 1f) && near(mat("_Selfie"), 1f) && near(lcd("_Selfie"), 1f) && Mathf.Abs(lookBack() - 180f) < 0.5f && near(par("Follow"), 0f) && state("VRCam Selfie") == "Out of the screen");
            tap("B3");
            check("selfie button again: the camera looks out of the lens: selfie " + F(par("Selfie")) + ", cameras turned " + F(lookBack()) + "°", near(par("Selfie"), 0f) && lookBack() < 0.5f && state("VRCam Selfie") == "Out of the lens");
            contact("TapX", 0f);
            contact("TapY", 0f);
            contact("Depth", 0f);
            run(0.1f);

            // Shutter of the screen.
            contact("B4", 1f);
            run(0.05f);
            check("screen shutter: Shoot " + F(par("Shoot")) + ", trigger " + state("VRCam Trigger"), near(par("Shoot"), 1f) && state("VRCam Trigger") == "Menu shot (focusing)");
            run(0.3f);
            check("screen shutter: " + state("VRCam Trigger") + ", sound " + sounding(), state("VRCam Trigger") == "Full" && sounding() == "Shutter");
            run(0.3f);
            contact("B4", 0f);
            run(0.3f);
            check("screen shutter, after: Shoot " + F(par("Shoot")) + ", trigger " + state("VRCam Trigger"), near(par("Shoot"), 0f) && state("VRCam Trigger") == "Idle");

            // Quick menu: the tiles answer only while it is open.
            string timeTile = "Q" + (Spec.TileTarget + 1);
            string gridTile = "Q" + Spec.TileGrid;
            string selfieTile = "Q" + Spec.TileSelfie;
            tap(timeTile);
            check("menu closed: a tile does nothing, slider target " + F(par("UiTarget")), near(par("UiTarget"), 0f));
            tap("B1");
            check("menu button: UiMenu " + F(par("UiMenu")) + ", on the screen " + F(lcd("_UiMenu")), near(par("UiMenu"), 1f) && near(lcd("_UiMenu"), 1f));
            tap(timeTile);
            check("tile " + timeTile + ": the slider moves the exposure time: " + F(par("UiTarget")) + " (screen " + F(lcd("_UiTarget")) + ")", near(par("UiTarget"), 1f) && near(lcd("_UiTarget"), 1f));
            tap("Q2");
            check("tile 2: peaking on " + F(par("Peaking")), near(par("Peaking"), 1f) && near(mat("_Peaking"), 1f));
            tap("Q2");
            check("tile 2 again: peaking off " + F(par("Peaking")), near(par("Peaking"), 0f));
            tap("Q0");
            check("tile 0: AF-S -> AF-C: " + F(par("AFMode")), near(par("AFMode"), 1f));
            tap("Q0");
            tap("Q0");
            check("tile 0, twice more: back to AF-S: " + F(par("AFMode")), near(par("AFMode"), 0f));
            tap("Q1");
            check("tile 1: the focus area is the very centre: AFSpot " + F(par("AFSpot")) + ", in the shader " + F(mat("_AFArea")), near(par("AFSpot"), 1f) && near(mat("_AFArea"), 0f));
            tap("Q1");
            check("tile 1 again: the middle of the image: AFSpot " + F(par("AFSpot")) + ", in the shader " + F(mat("_AFArea")), near(par("AFSpot"), 0f) && near(mat("_AFArea"), 1f));
            tap("Q3");
            check("tile 3: auto ISO off " + F(par("AutoISO")), near(par("AutoISO"), 0f));
            tap("Q3");
            tap(gridTile);
            check("tile " + gridTile + ": grid on " + F(par("UiGrid")) + " (screen " + F(lcd("_UiGrid")) + ")", near(par("UiGrid"), 1f) && near(lcd("_UiGrid"), 1f));
            tap(gridTile);
            tap(selfieTile);
            check("tile " + selfieTile + ": selfie " + F(par("Selfie")) + " (screen " + F(lcd("_Selfie")) + "), cameras turned " + F(lookBack()) + "°", near(par("Selfie"), 1f) && near(lcd("_Selfie"), 1f) && Mathf.Abs(lookBack() - 180f) < 0.5f);
            tap(selfieTile);
            check("tile " + selfieTile + " again: out of the lens, and the rest as it was", near(par("Selfie"), 0f) && lookBack() < 0.5f && near(par("AFSpot"), 0f) && near(par("AutoISO"), 1f) && near(par("UiGrid"), 0f));
            for (int target = 0; target < Spec.TargetTiles; target++)
            {
                tap("Q" + (Spec.TileTarget + target));
                check("tile " + (Spec.TileTarget + target) + ": the slider moves " + Spec.SliderTargets[target], near(par("UiTarget"), target));
            }

            // Second page of the quick menu: the phone.
            Action<int> tile = number => tap("Q" + number);
            // Tiles that turn something on and off.
            Action<System.Collections.Generic.KeyValuePair<int, string>[]> toggles = entries =>
            {
                foreach (var entry in entries)
                {
                    float before = par(entry.Value);
                    tile(entry.Key);
                    float changed = par(entry.Value);
                    tile(entry.Key);
                    check("tile " + entry.Key + " turns " + entry.Value + " " + (before > 0.5f ? "off and on" : "on and off") + ": " + F(before) + " -> " + F(changed) + " -> " + F(par(entry.Value)),
                        near(changed, 1f - before) && near(par(entry.Value), before));
                }
            };
            tile(Spec.TilePage);
            check("last tile: second page, UiMenu " + F(par("UiMenu")) + " (screen " + F(lcd("_UiMenu")) + ")", near(par("UiMenu"), 2f) && near(lcd("_UiMenu"), 2f));
            tile(Spec.TileLock);
            check("tile of the orientation lock: " + F(par("TurnLock")) + ", in the shader " + F(mat("_TurnLock")) + ", on the screen " + F(lcd("_TurnLock")) + "; the tile of the first page at that place did nothing: auto ISO " + F(par("AutoISO")),
                near(par("TurnLock"), 1f) && near(mat("_TurnLock"), 1f) && near(lcd("_TurnLock"), 1f) && near(par("AutoISO"), 1f));
            tile(Spec.TileLock);
            check("tile of the orientation lock again: " + F(par("TurnLock")), near(par("TurnLock"), 0f) && near(mat("_TurnLock"), 0f) && near(lcd("_TurnLock"), 0f));
            tile(Spec.TileSilent);
            check("tile of the silent shutter: " + F(par("Silent")) + " (screen " + F(lcd("_Silent")) + ")", near(par("Silent"), 1f) && near(lcd("_Silent"), 1f) && sounding() == "Quiet");
            tile(Spec.TileSilent);
            check("tile of the silent shutter again: sound back", near(par("Silent"), 0f) && near(lcd("_Silent"), 0f));
            toggles(new[]
            {
                new System.Collections.Generic.KeyValuePair<int, string>(Spec.TileGrip, "GripHold"),
                new System.Collections.Generic.KeyValuePair<int, string>(Spec.TileMonitor, "Monitor"),
                new System.Collections.Generic.KeyValuePair<int, string>(Spec.TileVrcOut, "VRCOut"),
            });
            tile(Spec.TileGrip);
            float gripShown = lcd("_GripHold");
            tile(Spec.TileGrip);
            tile(Spec.TileMonitor);
            float monitorShown = lcd("_Monitor");
            tile(Spec.TileMonitor);
            tile(Spec.TileVrcOut);
            check("the screen knows what those tiles say: grip " + F(gripShown) + " -> " + F(lcd("_GripHold")) + ", monitor " + F(monitorShown) + " -> " + F(lcd("_Monitor")) + ", image in the VRChat camera " + F(lcd("_VRCOut")) + " (shader " + F(mat("_VRCOut")) + ")",
                near(gripShown, 0f) && near(lcd("_GripHold"), 1f) && near(monitorShown, 1f) && near(lcd("_Monitor"), 0f) && near(lcd("_VRCOut"), 1f) && near(mat("_VRCOut"), 1f));
            tile(Spec.TileVrcOut);
            bool sizes = true;
            for (int number = 1; number <= Spec.Sensors.Length; number++)
            {
                tile(Spec.TileSensor);
                sizes &= near(par("Sensor"), number) && near(lcd("_SensorPick"), number) && state("VRCam Sensor").StartsWith("Sensor " + number + " ");
            }
            tile(Spec.TileSensor);
            check("tile of the sensor: through the " + Spec.Sensors.Length + " sizes and back to automatic: " + F(par("Sensor")) + ", " + state("VRCam Sensor"), sizes && near(par("Sensor"), 0f));
            float modeAtTile = par("Mode");
            bool allModes = true;
            for (int modeStep = 1; modeStep <= 4; modeStep++)
            {
                tile(Spec.TileExpMode);
                allModes &= near(par("Mode"), (modeAtTile + modeStep) % 4f) && near(mat("_Mode"), par("Mode"));
            }
            check("tile of the exposure mode: through the four modes and back: " + F(modeAtTile) + " -> " + F(par("Mode")), allModes && near(par("Mode"), modeAtTile));
            check("the slider still moves the light of the scene, chosen on the first page: UiTarget " + F(par("UiTarget")), near(par("UiTarget"), Spec.TargetLight));
            float lightBefore = par("SceneEV");
            slide(0.2f);
            contact("Gate", 1f);
            run(0.1f);
            check("slider on the light of the scene: SceneEV " + F(par("SceneEV")) + ", in the shader " + F(mat("_SceneEV")) + ", on the screen " + F(lcd("_SceneEV")) + ", pressed control " + F(par("UiPress")),
                Mathf.Abs(par("SceneEV") - 0.2f) < 0.002f && near(mat("_SceneEV"), par("SceneEV")) && near(lcd("_SceneEV"), par("SceneEV")) && near(par("UiPress"), Spec.PressSlider));
            contact("Gate", 0f);
            contact("SlideR", 0f);
            contact("SlideL", 0f);
            SetParam(animator, Spec.P("SceneEV"), lightBefore);
            run(0.1f);
            // Left-handed from the screen: the phone changes hands, and from
            // then on the same tile is read from the opposite contact.
            tile(Spec.TileLeft);
            check("tile of the left hand: Left " + F(par("Left")) + ", pen on the right index", near(par("Left"), 1f) && penAt() == "right");
            tile(Spec.Tiles - 1 - Spec.TileLeft);
            check("the same tile, now at the opposite contact: Left " + F(par("Left")) + ", pen on the left index", near(par("Left"), 0f) && penAt() == "left");
            tile(Spec.TilePage);
            check("last tile of the second page: the third one, UiMenu " + F(par("UiMenu")) + " (screen " + F(lcd("_UiMenu")) + ")", near(par("UiMenu"), 3f) && near(lcd("_UiMenu"), 3f));

            // Third page: the screen.
            toggles(new[]
            {
                new System.Collections.Generic.KeyValuePair<int, string>(Spec.TileInfo, "UiInfo"),
                new System.Collections.Generic.KeyValuePair<int, string>(Spec.TileFrame, "UiFrame"),
                new System.Collections.Generic.KeyValuePair<int, string>(Spec.TileSlider, "UiSlider"),
                new System.Collections.Generic.KeyValuePair<int, string>(Spec.TileShutter, "UiShutter"),
                new System.Collections.Generic.KeyValuePair<int, string>(Spec.TileModeBtn, "UiModeBtn"),
            });
            float langBefore = par(VRCamExpressions.Language);
            tile(Spec.TileLang);
            float langChanged = par(VRCamExpressions.Language);
            float langShown = lcd("_Lang");
            tile(Spec.TileLang);
            check("tile of the language of the screen: " + F(langBefore) + " -> " + F(langChanged) + " (screen " + F(langShown) + ") -> " + F(par(VRCamExpressions.Language)) + "; " + state("VRCam Touch") + ", UiMenu " + F(par("UiMenu")),
                near(langChanged, 1f - langBefore) && near(langShown, langChanged) && near(par(VRCamExpressions.Language), langBefore) && state("VRCam Touch") == "Armed" && near(par("UiMenu"), 3f));
            // Three of its tiles turn off what they are part of; the menu of
            // VRChat brings each back, here the test itself.
            Action thirdPage = () =>
            {
                tap("B1");
                tile(Spec.TilePage);
                tile(Spec.TilePage);
            };
            tile(Spec.TileQuick);
            check("tile of the quick menu: it hides itself: UiQuick " + F(par("UiQuick")) + ", UiMenu " + F(par("UiMenu")), near(par("UiQuick"), 0f) && near(par("UiMenu"), 0f));
            SetParam(animator, Spec.P("UiQuick"), 1f);
            run(0.1f);
            thirdPage();
            tile(Spec.TileTouch);
            check("tile of the touch panel: it turns itself off: UiTouch " + F(par("UiTouch")) + ", UiMenu " + F(par("UiMenu")) + ", contacts " + active(Spec.Touch), near(par("UiTouch"), 0f) && near(par("UiMenu"), 0f) && !active(Spec.Touch));
            SetParam(animator, Spec.P("UiTouch"), 1f);
            run(0.3f);
            thirdPage();
            tile(Spec.TilePower);
            check("tile that turns the camera off: On " + F(par("On")) + ", UiMenu " + F(par("UiMenu")), near(par("On"), 0f) && near(par("UiMenu"), 0f));
            SetParam(animator, Spec.P("On"), 1f);
            run(0.3f);
            thirdPage();
            check("the third page again, with everything back: UiMenu " + F(par("UiMenu")) + ", " + state("VRCam Touch"), near(par("UiMenu"), 3f));
            tile(Spec.TilePage);
            check("last tile of the third page: back to the first one, UiMenu " + F(par("UiMenu")), near(par("UiMenu"), 1f));
            tap("B1");
            check("menu button: closed from any page, UiMenu " + F(par("UiMenu")), near(par("UiMenu"), 0f));
            tap("B1");
            tile(Spec.TilePage);
            tap("B1");
            check("closed from the second page: UiMenu " + F(par("UiMenu")), near(par("UiMenu"), 0f));
            tap("B1");
            check("and it opens on the first one again: UiMenu " + F(par("UiMenu")), near(par("UiMenu"), 1f));

            tap("Q" + Spec.TileTarget);
            tap("B0");
            check("the display button closes the menu: UiMenu " + F(par("UiMenu")) + ", UiDisp " + F(par("UiDisp")), near(par("UiMenu"), 0f) && near(par("UiDisp"), 1f));
            tap("B0");
            tap("B0");
            tap("B0");

            // Slider: the value follows the pen while it is on the track.
            slide(0.25f);
            contact("Gate", 1f);
            run(0.1f);
            check("slider at a quarter: zoom " + F(par("Zoom")) + ", in the shader " + F(mat("_Zoom")) + ", on the screen " + F(lcd("_Zoom")),
                Mathf.Abs(par("Zoom") - 0.25f) < 0.002f && near(mat("_Zoom"), par("Zoom")) && near(lcd("_Zoom"), par("Zoom")));
            slide(0.8f);
            run(0.05f);
            check("slider moved to 80 %: zoom " + F(par("Zoom")) + ", field " + F(scene.fieldOfView), Mathf.Abs(par("Zoom") - 0.8f) < 0.002f && Mathf.Abs(scene.fieldOfView - Spec.FieldOfView(0.8f)) < 0.05f);
            slide(0.5f);
            run(0.05f);
            check("slider in the middle: zoom " + F(par("Zoom")), Mathf.Abs(par("Zoom") - 0.5f) < 0.002f);
            float lowest = 1f, highest = 0f;
            for (int step = 0; step <= 40; step++)
            {
                // From well beyond one end to well beyond the other.
                slide(-0.25f + 1.5f * step / 40f);
                run(0.05f);
                lowest = Mathf.Min(lowest, par("Zoom"));
                highest = Mathf.Max(highest, par("Zoom"));
            }
            check("pen swept past both ends of the track: zoom from " + F(lowest) + " to " + F(highest) + ", never outside", near(lowest, 0f) && near(highest, 1f));
            check("pen beyond the upper end of the track: zoom " + F(par("Zoom")), near(par("Zoom"), 1f));
            slide(-0.2f);
            run(0.05f);
            check("pen beyond the lower end of the track: zoom " + F(par("Zoom")), near(par("Zoom"), 0f));
            slide(0.6f);
            run(0.05f);
            contact("Gate", 0f);
            slide(0.1f);
            run(0.1f);
            check("pen lifted: the zoom stays at " + F(par("Zoom")), Mathf.Abs(par("Zoom") - 0.6f) < 0.002f && state("VRCam Slider") == "Idle");
            tap("B1");
            tap("Q" + (Spec.TileTarget + 4));
            tap("B1");
            slide(0.75f);
            contact("Gate", 1f);
            run(0.1f);
            check("slider on the compensation: EVComp " + F(par("EVComp")) + ", zoom untouched " + F(par("Zoom")), Mathf.Abs(par("EVComp") - 0.75f) < 0.002f && Mathf.Abs(par("Zoom") - 0.6f) < 0.002f && near(mat("_EVComp"), par("EVComp")));
            contact("Gate", 0f);
            run(0.1f);

            // Left-handed: the phone is held turned half a turn, so each control
            // is read from the contact at the opposite place of the body.
            SetParam(animator, Spec.P("Left"), 1f);
            run(0.15f);
            check("left-handed: pen on the right index, cameras turned " + F(roll()) + "°, screen turned " + F(lcd("_Left")),
                penAt() == "right" && active(Spec.Touch) && Mathf.Abs(roll() - 180f) < 0.5f && near(lcd("_Left"), 1f));
            tap("B4");
            check("left-handed: the contact at the other end is the display button: UiDisp " + F(par("UiDisp")), near(par("UiDisp"), 1f) && state("VRCam Trigger") == "Idle");
            tap("B4");
            tap("B4");
            tap("B4");
            tap("B3");
            check("left-handed: menu button: UiMenu " + F(par("UiMenu")), near(par("UiMenu"), 1f));
            string peakTurned = "Q" + (Spec.Tiles - 1 - Spec.TilePeaking);
            string zoomTurned = "Q" + (Spec.Tiles - 1 - Spec.TileTarget);
            tap(peakTurned);
            check("left-handed: the tile opposite to the peaking one (" + peakTurned + ") is the peaking one: " + F(par("Peaking")) + ", AF mode " + F(par("AFMode")), near(par("Peaking"), 1f) && near(par("AFMode"), 0f));
            tap(peakTurned);
            tap(zoomTurned);
            check("left-handed: the tile opposite to the zoom one (" + zoomTurned + ") chooses the zoom for the slider: " + F(par("UiTarget")), near(par("UiTarget"), 0f));
            tap("B3");
            // 70 % up the body is 30 % up for whoever holds it turned.
            slide(0.7f);
            contact("Gate", 1f);
            run(0.1f);
            check("left-handed: the slider reads the other end: zoom " + F(par("Zoom")), Mathf.Abs(par("Zoom") - 0.3f) < 0.002f);
            slide(-0.2f);
            run(0.05f);
            check("left-handed: beyond the lower end of the body, the highest value: zoom " + F(par("Zoom")), near(par("Zoom"), 1f));
            slide(0.7f);
            run(0.05f);
            contact("Gate", 0f);
            contact("SlideR", 0f);
            contact("SlideL", 0f);
            // Left-handed, the image is the other way round on the body.
            deep(-0.02f);
            over(0.25f, 0.7f);
            run(0.1f);
            deep(0f);
            run(0.08f);
            check("left-handed: a touch at a quarter of the body and 70 % up is the point " + F(par("AFX")) + ", " + F(par("AFY")) + " of the image: " + state("VRCam Touch"),
                near(par("AFX"), 0.75f) && near(par("AFY"), 0.3f) && near(par("Follow"), 1f) && state("VRCam Touch") == "Follow focus (left hand)");
            deep(-0.02f);
            contact("TapX", 0f);
            contact("TapY", 0f);
            run(0.1f);
            contact("Depth", 0f);
            SetParam(animator, Spec.P("AFX"), 0.5f);
            SetParam(animator, Spec.P("AFY"), 0.5f);
            SetParam(animator, Spec.P("Follow"), 0f);
            run(0.8f);
            SetParam(animator, Spec.P("Left"), 0f);
            run(0.15f);
            check("right-handed again: pen on the left index, cameras upright (" + F(roll()) + "°)", penAt() == "left" && roll() < 0.5f && near(par("Silent"), 0f) && near(par("UiMenu"), 0f));

            // Which side of the phone is up decides the way the slider grows.
            // The contacts of the level are written by hand, like the others;
            // -1 is "none": between two sides, or with the lens to the floor.
            Func<float> flip = () => GetParam(animator, Spec.Prefix + "Flip");
            Action<int> sideUp = side =>
            {
                for (int s = 0; s < Spec.LevelSides.Length; s++)
                {
                    contact(Spec.LevelSides[s], s == side ? 1f : 0f);
                }
                run(0.1f);
            };
            check("no side read yet, the hand decides: " + state("VRCam Level") + ", Flip " + F(flip()) + ", on the screen " + F(lcd("_Flip")),
                state("VRCam Level") == "Right hand" && near(flip(), 0f) && near(lcd("_Flip"), 0f));
            sideUp(3);
            slide(0.6f);
            contact("Gate", 1f);
            run(0.1f);
            check("the end of the hand up: " + state("VRCam Level") + ", the slider grows towards the bottom of the body: zoom " + F(par("Zoom")) + ", on the screen " + F(lcd("_Flip")),
                state("VRCam Level") == "Bottom or hand end up" && near(flip(), 1f) && near(lcd("_Flip"), 1f) && Mathf.Abs(par("Zoom") - 0.4f) < 0.002f);
            contact("Gate", 0f);
            run(0.05f);
            sideUp(-1);
            check("no side read: it stays as it was, Flip " + F(flip()), state("VRCam Level") == "Bottom or hand end up" && near(flip(), 1f));
            sideUp(2);
            check("the bottom up: Flip " + F(flip()), state("VRCam Level") == "Bottom or hand end up" && near(flip(), 1f));
            SetParam(animator, Spec.P("TurnLock"), 1f);
            sideUp(0);
            check("orientation locked: the top comes up and nothing changes: Flip " + F(flip()) + ", in the shader " + F(mat("_TurnLock")),
                state("VRCam Level") == "Bottom or hand end up" && near(flip(), 1f) && near(mat("_TurnLock"), 1f));
            SetParam(animator, Spec.P("TurnLock"), 0f);
            run(0.1f);
            check("unlocked: the top is read, Flip " + F(flip()) + ", in the shader " + F(mat("_TurnLock")),
                state("VRCam Level") == "Top or free end up" && near(flip(), 0f) && near(lcd("_Flip"), 0f) && near(mat("_TurnLock"), 0f));
            sideUp(2);
            sideUp(1);
            slide(0.3f);
            contact("Gate", 1f);
            run(0.1f);
            check("the free end up: " + state("VRCam Level") + ", the slider grows towards the top of the body: zoom " + F(par("Zoom")),
                state("VRCam Level") == "Top or free end up" && near(flip(), 0f) && Mathf.Abs(par("Zoom") - 0.3f) < 0.002f);
            contact("Gate", 0f);
            contact("SlideR", 0f);
            contact("SlideL", 0f);
            sideUp(-1);

            // What the menu turns off.
            SetParam(animator, Spec.P("UiShutter"), 0f);
            tap("B4");
            check("shutter button off: no shot", near(par("Shoot"), 0f) && state("VRCam Trigger") == "Idle" && near(lcd("_UiShutter"), 0f));
            SetParam(animator, Spec.P("UiShutter"), 1f);
            SetParam(animator, Spec.P("UiModeBtn"), 0f);
            modeBefore = par("Mode");
            tap("B2");
            check("mode button off: mode stays " + F(par("Mode")), near(par("Mode"), modeBefore));
            SetParam(animator, Spec.P("UiModeBtn"), 1f);
            SetParam(animator, Spec.P("UiQuick"), 0f);
            tap("B1");
            check("quick menu off: it does not open", near(par("UiMenu"), 0f));
            SetParam(animator, Spec.P("UiQuick"), 1f);
            SetParam(animator, Spec.P("UiSlider"), 0f);
            slide(0.9f);
            contact("Gate", 1f);
            run(0.1f);
            check("slider off: zoom stays " + F(par("Zoom")), Mathf.Abs(par("Zoom") - 0.3f) < 0.002f);
            contact("Gate", 0f);
            contact("SlideR", 0f);
            contact("SlideL", 0f);
            SetParam(animator, Spec.P("UiSlider"), 1f);
            SetParam(animator, Spec.P("UiTouch"), 0f);
            run(0.1f);
            float dispBefore = par("UiDisp");
            tap("B0");
            check("touch panel off: no pen, no contacts, nothing answers", penAt() == "none" && !active(Spec.Touch) && near(par("UiDisp"), dispBefore) && near(lcd("_UiTouch"), 0f));
            SetParam(animator, Spec.P("UiTouch"), 1f);
            run(0.1f);
            SetParam(animator, Spec.P("On"), 0f);
            run(0.1f);
            check("camera off: no pen", penAt() == "none");
            SetParam(animator, Spec.P("On"), 1f);
            run(0.1f);

            // ---- Holding: the grip of the controller takes the phone and lets it go ----
            // The constraint of the phone: frozen while it is let go, and with
            // weight 1 while it is in the hand as it was taken (`Taken`).
            var hold = Locate(root, Spec.Rig).GetComponent<VRCParentConstraint>();
            Func<string> holding = () => state("VRCam Grab") + ", Loose " + F(par("Loose")) + ", Taken " + F(par("Taken")) + ", frozen " + hold.FreezeToWorld + ", weight " + F(hold.GlobalWeight);
            Func<string, bool, float, bool> holds = (name, frozen, weight) =>
                state("VRCam Grab") == name && near(par("Loose"), frozen ? 1f : 0f) && near(par("Taken"), weight) && hold.FreezeToWorld == frozen && near(hold.GlobalWeight, weight);
            float letGo = Spec.GrabRelease + 0.15f;
            float take = Spec.GrabTake + 0.15f;
            check("the constraint takes its offset again whenever it stops being frozen: " + hold.RebakeOffsetsWhenUnfrozen, hold.RebakeOffsetsWhenUnfrozen);
            check("camera on: at the standard grip: " + holding() + "; free grip " + F(par("GripFree")) + " (screen " + F(lcd("_GripFree")) + ")", holds("In the hand", false, 0f) && near(par("GripFree"), 1f) && near(lcd("_GripFree"), 1f));
            SetParam(animator, "GestureRight", 1);
            run(0.1f);
            check("grip closed: " + holding(), holds("Held", false, 0f));
            SetParam(animator, "GestureRightWeight", 0.15f);
            run(0.05f);
            check("the screen shows the trigger of the hand that holds: grip " + F(lcd("_GripOn")) + ", pull " + F(lcd("_TrigPull")), near(lcd("_GripOn"), 1f) && near(lcd("_TrigPull"), 0.15f) && state("VRCam Trigger") == "Idle");
            SetParam(animator, "GestureRightWeight", 0f);
            SetParam(animator, "GestureRight", 2);
            run(0.1f);
            check("grip open for a moment: " + holding(), holds("Letting go", false, 0f));
            SetParam(animator, "GestureRight", 1);
            run(0.1f);
            check("closed again in time: " + holding(), holds("Held", false, 0f));
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            check("grip open: the phone stays where it is: " + holding() + "; on the screen, grip " + F(lcd("_GripOn")), holds("Loose", true, 0f) && near(lcd("_GripOn"), 0f));

            contact("Hand", 0f);
            SetParam(animator, "GestureRight", 1);
            SetParam(animator, "GestureRightWeight", 1f);
            run(0.4f);
            check("fist away from the phone: " + holding() + "; trigger " + state("VRCam Trigger") + ", grip " + F(GetParam(animator, Spec.P("Grip"))),
                holds("Loose", true, 0f) && state("VRCam Trigger") == "Idle" && near(GetParam(animator, Spec.P("Grip")), 0f));
            SetParam(animator, "GestureRightWeight", 0f);
            SetParam(animator, "GestureRight", 0);
            contact("Hand", 1f);
            bool openHand = true;
            foreach (int gesture in new[] { 2, 4, 5 })
            {
                SetParam(animator, "GestureRight", gesture);
                SetParam(animator, "GestureRightWeight", 1f);
                run(0.3f);
                openHand &= holds("Loose", true, 0f) && state("VRCam Trigger") == "Idle";
            }
            SetParam(animator, "GestureRightWeight", 0f);
            check("a hand on the phone with the grip open does not take it, and its trigger does nothing: " + holding(), openHand);
            // Taken again, the phone stays as it is: the weight goes to 1
            // while it is still frozen, and then it stops being frozen.
            SetParam(animator, "GestureRight", 1);
            run(0.02f);
            check("the grip closes on the phone that was let go: " + holding(), state("VRCam Grab") == "Taking it as it is" && near(par("Taken"), 1f) && near(par("Loose"), 1f) && hold.FreezeToWorld);
            run(take);
            check("and it is in the hand as it was taken: " + holding(), holds("Held", false, 1f));
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            check("let go again: " + holding(), holds("Loose", true, 1f));
            bool everyGrip = true;
            foreach (int gesture in Spec.GripGestures)
            {
                SetParam(animator, "GestureRight", gesture);
                run(take);
                everyGrip &= holds("Held", false, 1f);
                SetParam(animator, "GestureRight", 0);
                run(letGo);
                everyGrip &= holds("Loose", true, 1f);
            }
            check("each gesture that closes the lower fingers (" + string.Join(", ", Spec.GripGestures) + ") takes it as it is, and opening lets it go", everyGrip);

            // Tripod: the menu leaves it fixed and only the menu brings it
            // back, to the standard grip.
            SetParam(animator, "GestureRight", 1);
            run(take);
            SetParam(animator, Spec.P("Tripod"), 1f);
            run(0.1f);
            check("tripod, while held: " + holding(), holds("Tripod", true, 1f));
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            SetParam(animator, "GestureRight", 1);
            run(take);
            check("on the tripod the grip does nothing: " + holding(), holds("Tripod", true, 1f));
            SetParam(animator, Spec.P("Tripod"), 0f);
            run(0.1f);
            check("tripod off: back in the hand, at the standard grip: " + holding(), holds("Held", false, 0f));

            // The same from the quick menu, on its second page, and the
            // option of the free grip.
            Action freeTile = () => tap("Q" + Spec.TileFree);
            tap("B1");
            tap("Q" + Spec.TilePage);
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            SetParam(animator, "GestureRight", 1);
            run(take);
            check("taken as it is once more: " + holding(), holds("Held", false, 1f));
            tap("Q" + Spec.TileTripod);
            check("tile of the tripod: " + F(par("Tripod")) + " (screen " + F(lcd("_Tripod")) + "); " + holding(), near(par("Tripod"), 1f) && near(lcd("_Tripod"), 1f) && holds("Tripod", true, 1f));
            tap("Q" + Spec.TileTripod);
            check("tile of the tripod again: called back to the standard grip: " + holding(), near(par("Tripod"), 0f) && holds("Held", false, 0f));
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            SetParam(animator, "GestureRight", 1);
            run(take);
            freeTile();
            check("free grip turned off while the phone is held as it was taken: back to the standard grip: " + F(par("GripFree")) + " (screen " + F(lcd("_GripFree")) + "); " + holding(),
                near(par("GripFree"), 0f) && near(lcd("_GripFree"), 0f) && holds("Held", false, 0f));
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            check("free grip off, let go: " + holding(), holds("Loose", true, 0f));
            SetParam(animator, "GestureRight", 1);
            run(take);
            check("free grip off, taken again: at the standard grip: " + holding(), holds("Held", false, 0f));
            freeTile();
            check("free grip on again: " + F(par("GripFree")) + "; " + holding(), near(par("GripFree"), 1f) && holds("Held", false, 0f));
            // The self-timer is on the first page.
            tap("Q" + Spec.TilePage);
            tap("Q" + Spec.TilePage);
            bool cycle = true;
            for (int choice = 1; choice <= Spec.TimerSeconds.Length; choice++)
            {
                tap("Q" + Spec.TileTimer);
                cycle &= near(par("Timer"), choice) && near(lcd("_Timer"), choice) && near(par("TimerOn"), 1f);
            }
            tap("Q" + Spec.TileTimer);
            check("tile of the self-timer: through the " + Spec.TimerSeconds.Length + " times and off again: " + F(par("Timer")) + ", TimerOn " + F(par("TimerOn")), cycle && near(par("Timer"), 0f) && near(par("TimerOn"), 0f));
            tap("B1");

            // The option that turns the grip off: the phone is simply attached.
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            SetParam(animator, "GestureRight", 1);
            run(take);
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            check("let go after being taken as it was: " + holding(), holds("Loose", true, 1f));
            SetParam(animator, Spec.P("GripHold"), 0f);
            run(0.1f);
            check("holding with the grip turned off, loose: back in the hand, at the standard grip: " + holding(), holds("In the hand", false, 0f));
            SetParam(animator, "GestureRight", 1);
            run(0.1f);
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            check("holding with the grip turned off: closing and opening the hand changes nothing: " + holding(), holds("In the hand", false, 0f));
            SetParam(animator, Spec.P("GripHold"), 1f);

            SetParam(animator, Spec.P("Left"), 1f);
            SetParam(animator, "GestureLeft", 1);
            run(0.15f);
            check("left-handed: the left grip holds: " + holding(), holds("Held", false, 0f));
            SetParam(animator, "GestureLeft", 0);
            SetParam(animator, "GestureRight", 1);
            run(letGo);
            check("left-handed: the right grip does not: " + holding(), holds("Loose", true, 0f));
            SetParam(animator, "GestureRight", 0);
            SetParam(animator, "GestureLeft", 1);
            run(take);
            check("left-handed: taken again with the left grip, as it is: " + holding(), holds("Held", false, 1f));
            SetParam(animator, "GestureLeft", 0);
            SetParam(animator, Spec.P("Left"), 0f);
            run(letGo);
            SetParam(animator, Spec.P("Tripod"), 1f);
            run(0.1f);
            SetParam(animator, Spec.P("On"), 0f);
            run(0.1f);
            check("camera off: " + state("VRCam Grab") + ", Loose " + F(par("Loose")) + ", Tripod " + F(par("Tripod")) + ", Taken " + F(par("Taken")), state("VRCam Grab") == "Off" && near(par("Loose"), 0f) && near(par("Tripod"), 0f) && near(par("Taken"), 0f));
            SetParam(animator, Spec.P("On"), 1f);
            run(0.1f);
            check("camera on again: at the standard grip: " + holding(), holds("In the hand", false, 0f));

            // ---- Self-timer ----
            Func<string> counting = () => state("VRCam Trigger") + ", Count " + F(par("Count")) + ", left " + F(par("TimerLeft")) + " (screen " + F(lcd("_TimerLeft")) + ")";
            Func<bool> atRest = () => state("VRCam Trigger") == "Idle" && near(par("Count"), 0f) && near(par("TimerLeft"), 0f) && near(par("Shoot"), 0f) && !lampOn();
            SetParam(animator, Spec.P("Timer"), 1f);
            run(0.1f);
            check("self-timer at " + Spec.TimerSeconds[0] + " s: TimerOn " + F(par("TimerOn")) + ", on the screen " + F(lcd("_Timer")), near(par("TimerOn"), 1f) && near(lcd("_Timer"), 1f));
            flashes = ticks = shutters = 0;
            SetParam(animator, Spec.P("Shoot"), 1f);
            run(0.1f);
            SetParam(animator, Spec.P("Shoot"), 0f);
            check("shot asked for with the self-timer: it counts: " + counting(),
                state("VRCam Trigger").StartsWith("Timer fast") && near(par("Count"), 1f) && near(par("TimerLeft"), 3f) && near(lcd("_TimerLeft"), 3f) && shutters == 0);
            float waited = 0.1f + until(() => state("VRCam Trigger") == "Full", 6f);
            run(2f / 60f);  // the sound layer answers a frame after the one that asks
            check("3 s: the shot comes after " + F(waited) + " s, with " + flashes + " flashes of the lamp, " + ticks + " ticks and the shutter " + shutters + " time",
                waited > 3f + Spec.AfTime - 0.02f && waited < 3f + Spec.AfTime + 0.2f && flashes == 9 && ticks == 9 && shutters == 1);
            run(0.6f);
            check("3 s, after: " + counting(), atRest());

            SetParam(animator, Spec.P("Timer"), 2f);
            run(0.1f);
            flashes = ticks = shutters = 0;
            SetParam(animator, Spec.P("Shoot"), 1f);
            run(0.1f);
            SetParam(animator, Spec.P("Shoot"), 0f);
            run(1.4f);
            check("5 s, in its second second: " + counting(), (state("VRCam Trigger") == "Timer A" || state("VRCam Trigger") == "Timer B") && near(par("TimerLeft"), 4f) && near(lcd("_TimerLeft"), 4f));
            waited = 1.5f + until(() => state("VRCam Trigger") == "Full", 8f);
            run(2f / 60f);
            check("5 s: the shot comes after " + F(waited) + " s, with " + flashes + " flashes (one a second, three in each of the last " + Spec.TimerFast + ") and " + ticks + " ticks",
                waited > 5f + Spec.AfTime - 0.02f && waited < 5f + Spec.AfTime + 0.2f && flashes == 2 + 3 * Spec.TimerFast && ticks == flashes && shutters == 1);
            run(0.6f);

            // The shutter of the screen starts it and, while it counts, stops it.
            SetParam(animator, Spec.P("Timer"), 3f);
            run(0.1f);
            shutters = 0;
            tap("B4");
            run(0.1f);
            check("screen shutter with the self-timer: " + counting() + ", Shoot " + F(par("Shoot")), state("VRCam Trigger").StartsWith("Timer") && near(par("Count"), 1f) && near(par("Shoot"), 0f));
            run(1f);
            tap("B4");
            run(0.5f);
            check("screen shutter again: the count stops, without a shot: " + counting(), atRest() && shutters == 0);

            SetParam(animator, Spec.P("Shoot"), 1f);
            run(0.1f);
            SetParam(animator, Spec.P("Shoot"), 0f);
            run(0.5f);
            SetParam(animator, Spec.P("Timer"), 0f);
            run(0.2f);
            check("self-timer turned off while it counts: " + counting() + ", TimerOn " + F(par("TimerOn")), atRest() && near(par("TimerOn"), 0f) && shutters == 0);
            SetParam(animator, Spec.P("Shoot"), 1f);
            run(0.05f);
            check("without the self-timer the shot does not wait: " + state("VRCam Trigger"), state("VRCam Trigger") == "Menu shot (focusing)");
            SetParam(animator, Spec.P("Shoot"), 0f);
            run(0.8f);

            // The trigger asks for it the same way.
            SetParam(animator, Spec.P("Timer"), 1f);
            run(0.1f);
            shutters = 0;
            SetParam(animator, "GestureRight", 1);
            SetParam(animator, "GestureRightWeight", 1f);
            run(0.6f);
            check("trigger with the self-timer: " + counting(), state("VRCam Trigger").StartsWith("Timer fast") && near(par("Count"), 1f) && shutters == 0);
            SetParam(animator, "GestureRightWeight", 0f);
            waited = 0.6f + until(() => state("VRCam Trigger") == "Full", 6f);
            run(2f / 60f);
            check("trigger with the self-timer: the shot comes after " + F(waited) + " s", waited > 3f + Spec.AfTime - 0.02f && waited < 3f + 2f * Spec.AfTime + 0.3f && shutters == 1);
            run(0.6f);
            SetParam(animator, "GestureRight", 0);
            run(letGo);
            check("after it: " + counting(), atRest());
            SetParam(animator, Spec.P("Timer"), 0f);
            run(0.1f);

            // For the others only the synced values arrive: `TimerOn`, `Count`,
            // `Shoot`, `Loose` and `Taken`.
            SetParam(animator, Spec.P("On"), 0f);
            run(0.1f);
            SetParam(animator, "IsLocal", 0f);
            SetParam(animator, Spec.P("On"), 1f);
            run(0.1f);
            SetParam(animator, Spec.P("TimerOn"), 1f);
            run(0.1f);
            flashes = ticks = shutters = 0;
            SetParam(animator, Spec.P("Shoot"), 1f);
            run(0.3f);
            SetParam(animator, Spec.P("Shoot"), 0f);
            run(0.2f);
            check("others: asking for the shot does not sound the shutter: " + state("VRCam Trigger"), state("VRCam Trigger") == "Idle" && shutters == 0);
            SetParam(animator, Spec.P("Count"), 1f);
            run(2.5f);
            check("others: while it counts, " + flashes + " flashes and " + ticks + " ticks in 2.5 s: " + state("VRCam Trigger") + ", left " + F(par("TimerLeft")),
                (state("VRCam Trigger") == "Timer A" || state("VRCam Trigger") == "Timer B") && flashes == 3 && ticks == 3 && shutters == 0 && near(par("TimerLeft"), 0f));
            SetParam(animator, Spec.P("Count"), 0f);
            SetParam(animator, Spec.P("Shoot"), 1f);
            waited = until(() => state("VRCam Trigger") == "Full", 2f);
            run(0.05f);
            check("others: at the end of the count, the shot, " + F(waited) + " s later, with its sound (" + shutters + ") and no camera of the capture: " + state("VRCam Exposure"),
                waited < Spec.AfTime + 0.15f && shutters == 1 && !active(Spec.ShotGroup(Spec.DefaultSensor)) && state("VRCam Exposure") == "Closed");
            SetParam(animator, Spec.P("Shoot"), 0f);
            run(0.6f);
            SetParam(animator, Spec.P("Count"), 1f);
            run(1f);
            SetParam(animator, Spec.P("Count"), 0f);
            shutters = 0;
            run(0.8f);
            check("others: a count that is stopped ends without a shot: " + state("VRCam Trigger"), state("VRCam Trigger") == "Idle" && shutters == 0 && !lampOn());
            SetParam(animator, Spec.P("Loose"), 1f);
            run(0.1f);
            bool frozenForOthers = hold.FreezeToWorld;
            SetParam(animator, Spec.P("Loose"), 0f);
            run(0.1f);
            SetParam(animator, Spec.P("Taken"), 1f);
            run(0.1f);
            float takenForOthers = hold.GlobalWeight;
            SetParam(animator, Spec.P("Taken"), 0f);
            run(0.1f);
            check("others: the phone is fixed while `Loose` says so, and as it was taken while `Taken` does (weight " + F(takenForOthers) + " -> " + F(hold.GlobalWeight) + ")",
                frozenForOthers && !hold.FreezeToWorld && near(takenForOthers, 1f) && near(hold.GlobalWeight, 0f));
            SetParam(animator, Spec.P("TimerOn"), 0f);
            SetParam(animator, Spec.P("On"), 0f);
            run(0.1f);
            SetParam(animator, "IsLocal", 1f);
            SetParam(animator, Spec.P("On"), 1f);
            run(0.1f);

            // Every contact of the prop writes a parameter the controller has.
            var known = Enumerable.Range(0, animator.parameterCount).Select(i => animator.GetParameter(i).name).ToArray();
            var receivers = root.GetComponentsInChildren<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver>(true).Where(r => r.parameter.StartsWith(Spec.Prefix)).ToArray();
            var unknown = receivers.Where(r => !known.Contains(r.parameter)).Select(r => r.parameter).ToArray();
            check(receivers.Length + " contacts of the prop, each with its parameter in the controller" + (unknown.Length > 0 ? "; missing: " + string.Join(", ", unknown) : ""), receivers.Length == Spec.Buttons + Spec.Tiles + 7 + Spec.LevelSides.Length && unknown.Length == 0);

            // Muted from the menu: the shot comes and nothing sounds, for
            // anybody. Without it, the same shot sounds.
            Func<int> shotSounds = () =>
            {
                SetParam(animator, Spec.P("Timer"), 0f);
                run(0.1f);
                shutters = 0;
                SetParam(animator, Spec.P("Shoot"), 1f);
                until(() => state("VRCam Trigger") == "Full", 2f);
                bool shot = state("VRCam Trigger") == "Full";
                run(0.1f);
                SetParam(animator, Spec.P("Shoot"), 0f);
                run(0.6f);
                return shot ? shutters : -1;
            };
            int heard = shotSounds();
            SetParam(animator, Spec.P("Silent"), 1f);
            run(0.05f);
            int muted = shotSounds();
            check("a shot sounds (" + heard + ") and, muted from the menu, it does not (" + muted + "): " + sounding(), heard == 1 && muted == 0 && sounding() == "Quiet");
            // In the middle of a sound, muting stops it.
            SetParam(animator, Spec.P("Silent"), 0f);
            run(0.1f);
            SetParam(animator, Spec.P("Shoot"), 1f);
            until(() => sounding() == "Shutter", 2f);
            bool playing = sounding() == "Shutter";
            SetParam(animator, Spec.P("Silent"), 1f);
            run(2f / 60f);
            check("muted while the shutter sounds (" + playing + "): it stops: " + sounding(), playing && sounding() == "Quiet");
            SetParam(animator, Spec.P("Shoot"), 0f);
            run(0.6f);

            Log("animator (" + label + "): " + failures + " failures; layers " + animator.layerCount + ", parameters " + animator.parameterCount);
            if (failures > 0)
            {
                throw new Exception("The animator does not behave as expected (" + label + ").");
            }
        }

        // ---- VRCFury on a minimal avatar ----------------------------------------
        // A humanoid in T-pose, palms down. With `fingers` it has the bones the
        // installer reads (index, and the first of the middle and little
        // fingers) and a claw on the right index finger, as a rigid mesh.
        static GameObject MakeAvatar(bool fingers = false)
        {
            var root = new GameObject("TestAvatar");
            var bones = new System.Collections.Generic.Dictionary<string, Transform>();
            Action<string, string, Vector3> bone = (name, parent, position) =>
            {
                var t = new GameObject(name).transform;
                t.SetParent(parent == null ? root.transform : bones[parent], false);
                t.position = position;
                bones[name] = t;
            };
            bone("Hips", null, new Vector3(0f, 0.95f, 0f));
            bone("Spine", "Hips", new Vector3(0f, 1.05f, 0f));
            bone("Chest", "Spine", new Vector3(0f, 1.2f, 0f));
            bone("Neck", "Chest", new Vector3(0f, 1.45f, 0f));
            bone("Head", "Neck", new Vector3(0f, 1.55f, 0f));
            foreach (var side in new[] { "Left", "Right" })
            {
                float x = side == "Left" ? -1f : 1f;
                bone(side + "UpperLeg", "Hips", new Vector3(0.1f * x, 0.9f, 0f));
                bone(side + "LowerLeg", side + "UpperLeg", new Vector3(0.1f * x, 0.5f, 0f));
                bone(side + "Foot", side + "LowerLeg", new Vector3(0.1f * x, 0.08f, 0f));
                bone(side + "Shoulder", "Chest", new Vector3(0.05f * x, 1.4f, 0f));
                bone(side + "UpperArm", side + "Shoulder", new Vector3(0.18f * x, 1.4f, 0f));
                bone(side + "LowerArm", side + "UpperArm", new Vector3(0.45f * x, 1.4f, 0f));
                bone(side + "Hand", side + "LowerArm", new Vector3(0.7f * x, 1.4f, 0f));
                if (fingers)
                {
                    bone(side + " Middle Proximal", side + "Hand", new Vector3(0.78f * x, 1.4f, 0f));
                    bone(side + " Index Proximal", side + "Hand", new Vector3(0.78f * x, 1.4f, 0.025f));
                    bone(side + " Index Intermediate", side + " Index Proximal", new Vector3(0.82f * x, 1.4f, 0.025f));
                    bone(side + " Index Distal", side + " Index Intermediate", new Vector3(0.845f * x, 1.4f, 0.025f));
                    bone(side + " Little Proximal", side + "Hand", new Vector3(0.77f * x, 1.4f, -0.03f));
                }
            }
            var description = new HumanDescription
            {
                human = bones.Keys.Select(n => new HumanBone { humanName = n, boneName = n, limit = new HumanLimit { useDefaultValues = true } }).ToArray(),
                skeleton = new[] { root.transform }.Concat(bones.Values)
                    .Select(t => new SkeletonBone { name = t.name, position = t.localPosition, rotation = t.localRotation, scale = t.localScale }).ToArray(),
                upperArmTwist = 0.5f,
                lowerArmTwist = 0.5f,
                upperLegTwist = 0.5f,
                lowerLegTwist = 0.5f,
                armStretch = 0.05f,
                legStretch = 0.05f,
            };
            var avatar = AvatarBuilder.BuildHumanAvatar(root, description);
            avatar.name = "TestAvatar";
            if (!avatar.isValid || !avatar.isHuman)
            {
                throw new Exception("The humanoid test avatar could not be built.");
            }
            if (!AssetDatabase.IsValidFolder("Assets/_VRCamTest"))
            {
                AssetDatabase.CreateFolder("Assets", "_VRCamTest");
            }
            AssetDatabase.DeleteAsset("Assets/_VRCamTest/TestAvatar.asset");
            AssetDatabase.CreateAsset(avatar, "Assets/_VRCamTest/TestAvatar.asset");
            root.AddComponent<Animator>().avatar = avatar;
            var descriptor = root.AddComponent<VRC.SDK3.Avatars.Components.VRCAvatarDescriptor>();
            descriptor.ViewPosition = new Vector3(0f, 1.6f, 0.1f);
            if (fingers)
            {
                var claw = GameObject.CreatePrimitive(PrimitiveType.Cube);
                claw.name = "Claw";
                UnityEngine.Object.DestroyImmediate(claw.GetComponent<Collider>());
                claw.transform.SetParent(bones["Right Index Distal"], false);
                claw.transform.localScale = new Vector3(ClawReach * 2f - 0.05f, 0.01f, 0.01f);
                claw.transform.position = bones["Right Index Distal"].position + new Vector3(0.025f, 0f, 0f);
            }
            return root;
        }

        // How far the claw of the test avatar reaches beyond the last joint.
        const float ClawReach = 0.035f;

        // ---- The installer puts the phone and the pens in the hands -----------
        static void PlacementTest()
        {
            Log("---- placement in the hands ----");
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                if (!ok)
                {
                    failures++;
                }
            };
            float half = Spec.BodySize.x * 0.5f;
            foreach (bool fingers in new[] { true, false })
            {
                string kind = fingers ? "with fingers" : "without fingers";
                EditorSceneManager.NewScene(NewSceneSetup.DefaultGameObjects, NewSceneMode.Single);
                var avatar = MakeAvatar(fingers);
                var animator = avatar.GetComponent<Animator>();
                var prop = VRCamInstaller.Install(avatar, VRCamLanguages.Default);
                foreach (bool left in new[] { false, true })
                {
                    string side = kind + ", " + (left ? "left" : "right");
                    var hand = animator.GetBoneTransform(left ? HumanBodyBones.LeftHand : HumanBodyBones.RightHand);
                    var other = animator.GetBoneTransform(left ? HumanBodyBones.RightHand : HumanBodyBones.LeftHand);
                    var forearm = animator.GetBoneTransform(left ? HumanBodyBones.LeftLowerArm : HumanBodyBones.RightLowerArm);
                    var anchor = prop.transform.Find(left ? Spec.AnchorL : Spec.AnchorR);
                    var pen = prop.transform.Find(left ? Spec.StylusL : Spec.StylusR);
                    // The T-pose of the test avatar: the fingers point along the
                    // arm, the palm faces the ground and the thumb is in front.
                    Vector3 along = (hand.position - forearm.position).normalized;
                    Vector3 palm = Vector3.down;
                    Vector3 thumb = Vector3.forward;
                    Vector3 held = anchor.TransformPoint(new Vector3(half, 0f, 0f));
                    Vector3 free = anchor.TransformPoint(new Vector3(-half, 0f, 0f));
                    Vector3 centre = anchor.position - hand.position;
                    check(
                        side + ": lens the way the fingers point " + F(Vector3.Dot(anchor.forward, along)) + ", top toward the thumb " + F(Vector3.Dot(anchor.up, thumb)),
                        Vector3.Dot(anchor.forward, along) > 0.999f && Vector3.Dot(anchor.up, left ? -thumb : thumb) > 0.999f);
                    check(
                        side + ": held end " + F((held - hand.position).magnitude * 1000f) + " mm from the wrist, free end " + F((free - hand.position).magnitude * 1000f) + " mm, on the side of the palm",
                        (held - hand.position).magnitude < 0.09f && (free - hand.position).magnitude > 0.2f && Vector3.Dot(free - held, palm) > 0.2f &&
                        (held - hand.position).magnitude < (held - other.position).magnitude);
                    check(
                        side + ": phone " + F(Vector3.Dot(centre, along) * 1000f) + " mm toward the knuckles, " + F(Vector3.Dot(centre, palm) * 1000f) + " mm off the palm, " + F(Vector3.Dot(centre, thumb) * 1000f) + " mm toward the thumb",
                        Vector3.Dot(centre, along) > 0.02f && Vector3.Dot(centre, along) < 0.12f && Mathf.Abs(Vector3.Dot(centre, thumb)) < 0.03f);

                    var last = fingers ? animator.GetBoneTransform(left ? HumanBodyBones.LeftIndexDistal : HumanBodyBones.RightIndexDistal) : hand;
                    float beyond = Vector3.Dot(pen.position - last.position, along);
                    Vector3 off = Vector3.ProjectOnPlane(pen.position - last.position, along);
                    bool placed;
                    if (!fingers)
                    {
                        // Where the tip of a pointing index finger would be.
                        placed = beyond > 0.1f && beyond < 0.25f && Vector3.Dot(off, thumb) > 0.01f;
                    }
                    else if (!left)
                    {
                        // At the end of the claw.
                        placed = Mathf.Abs(beyond - ClawReach) < 2.0e-4f && off.magnitude < 2.0e-4f;
                    }
                    else
                    {
                        // No mesh and no end bone: a little less than the phalanx before it.
                        placed = Mathf.Abs(beyond - 0.02f) < 2.0e-4f && off.magnitude < 2.0e-4f;
                    }
                    check(
                        side + ": pen " + F(beyond * 1000f) + " mm beyond " + last.name + ", " + F(off.magnitude * 1000f) + " mm off its line, pointing " + F(Vector3.Dot(pen.forward, along)),
                        placed && Vector3.Dot(pen.forward, along) > 0.999f);
                }

                // What was moved by hand stays; asking for it places everything again.
                var anchorR = prop.transform.Find(Spec.AnchorR);
                var before = anchorR.position;
                anchorR.position += new Vector3(0.02f, 0.01f, 0f);
                int kept = VRCamInstaller.PlaceInHands(avatar, prop, false);
                bool stayed = (anchorR.position - before - new Vector3(0.02f, 0.01f, 0f)).magnitude < 1.0e-5f;
                int again = VRCamInstaller.PlaceInHands(avatar, prop, true);
                check(
                    kind + ": placing without asking moves " + kept + " parts, asking for it " + again,
                    kept == 0 && stayed && again == 4 && (anchorR.position - before).magnitude < 1.0e-5f);
            }
            Log("placement: " + failures + " failures");
            if (failures > 0)
            {
                throw new Exception("The installer does not place the prop as expected.");
            }
        }

        // Builds a copy of the avatar the way VRChat's tools do before an upload.
        static GameObject Process(GameObject avatar)
        {
            var clone = UnityEngine.Object.Instantiate(avatar);
            clone.name = avatar.name + "(Clone)";
            Type callbacks = null;
            foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
            {
                callbacks = assembly.GetType("VRC.SDKBase.Editor.BuildPipeline.VRCBuildPipelineCallbacks");
                if (callbacks != null)
                {
                    break;
                }
            }
            bool built = (bool)callbacks.GetMethod("OnPreprocessAvatar").Invoke(null, new object[] { clone });
            Log("VRCFury: avatar preprocessing " + (built ? "succeeded" : "REJECTED"));
            if (!built)
            {
                throw new Exception("The preprocessing of the avatar failed.");
            }
            return clone;
        }

        static void VrcfuryTest()
        {
            EditorSceneManager.NewScene(NewSceneSetup.DefaultGameObjects, NewSceneMode.Single);
            var avatar = MakeAvatar(true);
            var prop = (GameObject)PrefabUtility.InstantiatePrefab(AssetDatabase.LoadAssetAtPath<GameObject>(Spec.PrefabPath), avatar.transform);
            // As whoever installs it by hand would do: each anchor, placed in its hand.
            prop.transform.Find(Spec.AnchorR).position = new Vector3(0.74f, 1.4f, 0.03f);
            prop.transform.Find(Spec.AnchorL).position = new Vector3(-0.74f, 1.4f, 0.03f);
            prop.transform.Find(Spec.StylusR).position = new Vector3(0.88f, 1.4f, 0.025f);
            prop.transform.Find(Spec.StylusL).position = new Vector3(-0.865f, 1.4f, 0.025f);

            var clone = Process(avatar);
            // One pen: it is on the left index, and the place its constraint
            // takes it to is on the right one.
            {
                var pen = Locate(clone, Spec.Pen);
                var link = pen.GetComponent<VRCParentConstraint>();
                var other = link != null && link.Sources.Count == 1 ? link.Sources[0].SourceTransform : null;
                foreach (string name in new[] { Spec.StylusL, Spec.StylusR })
                {
                    var part = name == Spec.StylusL ? pen : other;
                    string bone = (name == Spec.StylusL ? "Left" : "Right") + " Index Distal";
                    bool under = false;
                    for (var t = part; t != null; t = t.parent)
                    {
                        under |= t.name == bone;
                    }
                    var original = prop.transform.Find(name);
                    bool placed = part != null && (part.position - original.position).magnitude < 1.0e-4f;
                    Log((under && placed ? "ok    " : "WRONG ") + "VRCFury: " + name + " follows " + bone + " and stays where it was placed" + (part == null ? " (NOT FOUND)" : ""));
                    if (!under || !placed)
                    {
                        throw new Exception("The pen did not reach " + bone + " of the processed avatar.");
                    }
                }
            }
            var descriptor = clone.GetComponent<VRC.SDK3.Avatars.Components.VRCAvatarDescriptor>();
            AnimatorController fx = null;
            foreach (var layer in descriptor.baseAnimationLayers)
            {
                if (layer.type == VRC.SDK3.Avatars.Components.VRCAvatarDescriptor.AnimLayerType.FX)
                {
                    fx = layer.animatorController as AnimatorController;
                }
            }
            if (fx == null)
            {
                throw new Exception("The processed avatar has no FX controller.");
            }
            Log("FX: " + fx.layers.Length + " layers: " + string.Join(" | ", fx.layers.Select(l => l.name)));
            Log("FX: parameters " + string.Join(", ", fx.parameters.Select(p => p.name + ":" + p.type)));
            Log("FX: write defaults " + string.Join(" | ", fx.layers.Select(l => l.name + "=" + string.Join("", l.stateMachine.states.Select(st => st.state.writeDefaultValues ? "1" : "0")))));
            var parameters = descriptor.expressionParameters;
            Log("expressions: " + parameters.parameters.Length + " parameters, " + parameters.CalcTotalCost() + " bits: " +
                string.Join(", ", parameters.parameters.Select(p => p.name + ":" + p.valueType + (p.networkSynced ? ":sync" : ""))));
            Log("root menu: " + string.Join(" | ", descriptor.expressionsMenu.controls.Select(c => c.name + ":" + c.type)));
            var sub = descriptor.expressionsMenu.controls.First(c => c.name == "VRCam").subMenu;
            Log("VRCam menu: " + string.Join(" | ", sub.controls.Select(c => c.name + ":" + c.type + ":" + (c.type == VRCExpressionsMenu.Control.ControlType.RadialPuppet ? c.subParameters[0].name : c.parameter.name))));

            var rig = FindDeep(clone.transform, "Rig");
            var path = new System.Collections.Generic.List<string>();
            for (var t = rig; t != null && t != clone.transform; t = t.parent)
            {
                path.Insert(0, t.name);
            }
            Log("path of the prop in the processed avatar: " + string.Join("/", path));
            var leftovers = clone.GetComponentsInChildren<Transform>(true).Where(t => t.name == "Preview" || t.CompareTag("EditorOnly")).Select(t => t.name).ToArray();
            Log("editor-only objects left: " + (leftovers.Length > 0 ? "YES: " + string.Join(", ", leftovers) : "none"));
            bool kept = true;
            foreach (var holder in new[] { rig.parent, rig })
            {
                var constraint = holder.GetComponent<VRCParentConstraint>();
                bool has = constraint != null && constraint.Sources.Count > 0 && constraint.Sources[0].SourceTransform != null;
                kept &= has;
                Log((has ? "ok    " : "WRONG ") + "constraint of " + holder.name + ": source " + (has ? constraint.Sources[0].SourceTransform.name + " under " + constraint.Sources[0].SourceTransform.parent.name : "LOST"));
            }
            bool mounted = kept && rig.parent.name == "Mount" && rig.GetComponent<VRCParentConstraint>().Sources[0].SourceTransform == rig.parent;
            Log((mounted ? "ok    " : "WRONG ") + "the phone is still under its mount, and follows it");
            if (leftovers.Length > 0)
            {
                throw new Exception("Editor-only objects were left in the processed avatar.");
            }
            if (!kept || !mounted)
            {
                throw new Exception("The constraints of the prop did not survive the processing of the avatar.");
            }
            // The sounds: each state of the sound layer still finds the one
            // source of the prop, wherever the processing left it.
            {
                var plays = fx.layers.SelectMany(l => l.stateMachine.states).SelectMany(st => st.state.behaviours)
                    .OfType<VRC.SDK3.Avatars.Components.VRCAnimatorPlayAudio>().ToArray();
                bool found = plays.Length >= 3 && plays.All(play =>
                {
                    var at = clone.transform.Find(play.SourcePath);
                    return at != null && at.GetComponent<AudioSource>() != null && play.Clips != null && play.Clips.Length == 1 && play.Clips[0] != null;
                });
                Log((found ? "ok    " : "WRONG ") + "the " + plays.Length + " sounds of the animator find the source of the prop: " + string.Join(", ", plays.Select(play => play.SourcePath).Distinct()));
                if (!found)
                {
                    throw new Exception("The sounds of the prop lost their source in the processed avatar.");
                }
            }

            AnimatorChecks("avatar processed by VRCFury", clone, clone.GetComponent<Animator>(), fx);

            var statsType = typeof(VRC.SDKBase.Validation.Performance.Stats.AvatarPerformanceStats);
            var stats = (VRC.SDKBase.Validation.Performance.Stats.AvatarPerformanceStats)Activator.CreateInstance(statsType, new object[] { false });
            VRC.SDKBase.Validation.Performance.AvatarPerformance.CalculatePerformanceStats("TestAvatar", clone, stats, false);
            foreach (var rating in new[] { "Excellent", "Good", "Medium", "Poor" })
            {
                var ratingType = typeof(VRC.SDKBase.Validation.Performance.PerformanceRating);
                var level = statsType.GetMethod("GetStatLevelForRating").Invoke(null, new object[] { Enum.Parse(ratingType, rating), false });
                var fields = level.GetType().GetFields().Where(f => new[] { "aabb", "audioSourceCount", "materialCount", "meshCount", "constraintsCount", "contactCount", "textureMegabytes" }.Contains(f.Name));
                Log("SDK limit for " + rating + ": " + string.Join(", ", fields.Select(f => f.Name + "=" + f.GetValue(level))));
            }
            Log("processed avatar: size " + stats.aabb + ", contacts " + stats.contactCount + ", constraints " + stats.constraintsCount + ", audio " + stats.audioSourceCount + ", textures " + stats.textureMegabytes + " MB");
        }

        // ---- The menu in each language, installed as the window does it ---------
        // What the main menu has to say in each language, in the order of
        // VRCamLanguages.All. It is written here again, apart from the generator,
        // so that a change there does not go unnoticed.
        static readonly string[] ExpectedMain =
        {
            "Power | Shoot | Zoom | Mode | Exposure | Focus | Tripod | Settings",
            "Encender | Disparar | Zoom | Modo | Exposición | Enfoque | Trípode | Ajustes",
            "電源 | シャッター | ズーム | モード | 露出 | フォーカス | 三脚 | 設定",
        };

        static string Labels(VRCExpressionsMenu menu)
        {
            return string.Join(" | ", menu.controls.Select(c => c.name));
        }

        // Every text of a menu, with the ones of its submenus.
        static string Texts(VRCExpressionsMenu menu)
        {
            return string.Join(" | ", menu.controls.Select(c => c.name + (c.type == VRCExpressionsMenu.Control.ControlType.SubMenu ? " { " + Texts(c.subMenu) + " }" : "")));
        }

        // An entry of a menu and the ones under it: how many there are, which
        // have no icon and which have one VRChat would not take (it takes them
        // up to 256 pixels and compressed).
        static int MenuIcons(
            VRCExpressionsMenu.Control control, string path,
            System.Collections.Generic.List<string> without, System.Collections.Generic.List<string> refused)
        {
            string here = path + "/" + control.name;
            var icon = control.icon;
            if (icon == null)
            {
                without.Add(here);
            }
            else
            {
                var importer = AssetImporter.GetAtPath(AssetDatabase.GetAssetPath(icon)) as TextureImporter;
                bool compressed = icon.format == TextureFormat.DXT5 || icon.format == TextureFormat.DXT1 || icon.format == TextureFormat.BC7;
                bool fine = icon.width <= Spec.MenuIconSize && icon.height <= Spec.MenuIconSize && compressed &&
                    (importer == null || (importer.maxTextureSize <= Spec.MenuIconSize && importer.textureCompression != TextureImporterCompression.Uncompressed));
                if (!fine)
                {
                    refused.Add(icon.name + " " + icon.width + "x" + icon.height + " " + icon.format);
                }
            }
            int count = 1;
            if (control.type == VRCExpressionsMenu.Control.ControlType.SubMenu && control.subMenu != null)
            {
                foreach (var each in control.subMenu.controls)
                {
                    count += MenuIcons(each, here, without, refused);
                }
            }
            return count;
        }

        // A menu without its texts: type, parameter and value of each entry.
        static string Shape(VRCExpressionsMenu menu)
        {
            return string.Join(" ", menu.controls.Select(c =>
                c.type + ":" + (c.type == VRCExpressionsMenu.Control.ControlType.RadialPuppet ? c.subParameters[0].name : c.parameter.name) + ":" + F(c.value) +
                (c.type == VRCExpressionsMenu.Control.ControlType.SubMenu ? "[" + Shape(c.subMenu) + "]" : "")));
        }

        static void LanguageTest()
        {
            Log("---- menu languages ----");
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                if (!ok)
                {
                    failures++;
                }
            };

            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(Spec.PrefabPath);
            check("the installer finds the prefab: " + VRCamInstaller.PrefabPath, prefab != null && VRCamInstaller.LoadPrefab() == prefab);
            check("the project has what the window asks for: VRChat SDK " + VRCamInstaller.HasVrcSdk + ", VRCFury " + VRCamInstaller.HasVrcFury, VRCamInstaller.HasVrcSdk && VRCamInstaller.HasVrcFury);
            check("the prefab comes out with the menu in " + VRCamLanguages.NativeName(VRCamLanguages.Default), VRCamInstaller.Language(prefab) == VRCamLanguages.Default);
            foreach (var language in VRCamLanguages.All)
            {
                var holder = prefab.transform.Find(VRCamLanguages.MenuObject(language));
                bool chosen = language == VRCamLanguages.Default;
                check(
                    "prefab, " + VRCamLanguages.MenuObject(language) + ": " + (holder == null ? "MISSING" : "tag " + holder.tag + ", active " + holder.gameObject.activeSelf),
                    holder != null && holder.CompareTag(chosen ? "Untagged" : "EditorOnly") && holder.gameObject.activeSelf == chosen);
            }

            string shape = null;
            for (int i = 0; i < VRCamLanguages.All.Length; i++)
            {
                var language = VRCamLanguages.All[i];
                var other = VRCamLanguages.All[(i + 1) % VRCamLanguages.All.Length];
                string code = VRCamLanguages.Code(language);
                EditorSceneManager.NewScene(NewSceneSetup.DefaultGameObjects, NewSceneMode.Single);
                var avatar = MakeAvatar();
                check(code + ": the avatar is in the list of the window", VRCamInstaller.Avatars().Contains(avatar));
                check(code + ": nothing installed at the start", VRCamInstaller.FindInstalled(avatar) == null);

                var prop = VRCamInstaller.Install(avatar, language);
                check(
                    code + ": installed under the avatar, as an instance of the prefab",
                    prop.transform.parent == avatar.transform && PrefabUtility.GetCorrespondingObjectFromSource(prop) == prefab && VRCamInstaller.FindInstalled(avatar) == prop);
                check(code + ": the language can be read back", VRCamInstaller.Language(prop) == language);
                var animator = avatar.GetComponent<Animator>();
                var handR = animator.GetBoneTransform(HumanBodyBones.RightHand);
                var handL = animator.GetBoneTransform(HumanBodyBones.LeftHand);
                var anchorR = prop.transform.Find(Spec.AnchorR);
                var anchorL = prop.transform.Find(Spec.AnchorL);
                var penR = prop.transform.Find(Spec.StylusR);
                var penL = prop.transform.Find(Spec.StylusL);
                check(
                    code + ": phone and pen by each hand: " + anchorR.position.ToString("0.###") + " " + anchorL.position.ToString("0.###") + " " + penR.position.ToString("0.###") + " " + penL.position.ToString("0.###"),
                    handR != null && handL != null &&
                    (anchorR.position - handR.position).magnitude < 0.2f && (anchorL.position - handL.position).magnitude < 0.2f &&
                    (penR.position - handR.position).magnitude < 0.25f && (penL.position - handL.position).magnitude < 0.25f &&
                    (penR.position - handR.position).magnitude > 0.05f && (penL.position - handL.position).magnitude > 0.05f);

                // Installing again adds no second prop: it only changes the
                // language, and the anchors stay where they were moved to.
                anchorR.position += new Vector3(0.04f, 0f, 0.03f);
                var moved = anchorR.position;
                var again = VRCamInstaller.Install(avatar, other);
                int props = avatar.GetComponentsInChildren<Transform>(true).Count(t => t.name == Spec.AnchorR);
                check(
                    code + ": installing again keeps one prop (" + props + ") and changes the language to " + VRCamLanguages.Code(other),
                    again == prop && props == 1 && VRCamInstaller.Language(prop) == other && (anchorR.position - moved).magnitude < 1e-5f);
                VRCamInstaller.SetLanguage(prop, language);

                var clone = Process(avatar);
                var descriptor = clone.GetComponent<VRC.SDK3.Avatars.Components.VRCAvatarDescriptor>();
                var entries = descriptor.expressionsMenu.controls.Where(c => c.name == "VRCam").ToArray();
                bool single = entries.Length == 1 && entries[0].type == VRCExpressionsMenu.Control.ControlType.SubMenu && entries[0].subMenu != null;
                check(code + ": one VRCam entry in the menu of the avatar (" + entries.Length + ")", single);
                if (!single)
                {
                    continue;
                }
                var main = entries[0].subMenu;
                check(code + ": " + Labels(main), Labels(main) == ExpectedMain[i]);
                Log(code + " whole menu: " + Texts(main));
                var source = AssetDatabase.LoadAssetAtPath<VRCExpressionsMenu>(VRCamExpressions.MenuFolder(language) + "/VRCam Menu.asset");
                check(code + ": every text is the one of the generated menu", source != null && Texts(main) == Texts(source));
                // Every entry has its icon, the one of the avatar's menu too,
                // and VRChat takes them all.
                var without = new System.Collections.Generic.List<string>();
                var refused = new System.Collections.Generic.List<string>();
                int entryCount = MenuIcons(entries[0], "", without, refused);
                check(
                    code + ": " + entryCount + " entries, each with its icon" + (without.Count > 0 ? "; without: " + string.Join(", ", without) : ""),
                    without.Count == 0 && entryCount > 50);
                check(
                    code + ": every icon is at most " + Spec.MenuIconSize + " pixels and compressed" + (refused.Count > 0 ? "; not so: " + string.Join(", ", refused.Distinct()) : ""),
                    refused.Count == 0);
                string own = Shape(main);
                if (shape == null)
                {
                    shape = own;
                }
                check(code + ": same entries, parameters and values as in " + VRCamLanguages.Code(VRCamLanguages.All[0]), own == shape);
                var names = descriptor.expressionParameters.parameters.Select(p => p.name).Where(n => n.StartsWith(Spec.Prefix)).ToArray();
                check(
                    code + ": " + names.Length + " parameters of the prop, none repeated; " + descriptor.expressionParameters.CalcTotalCost() + " bits in the avatar",
                    names.Length == VRCamExpressions.All.Length + 1 && names.Distinct().Count() == names.Length);
                var screenLanguage = descriptor.expressionParameters.parameters.FirstOrDefault(each => each.name == Spec.P(VRCamExpressions.Language));
                check(
                    code + ": the screen starts in the language of the menu: " + (screenLanguage == null ? "MISSING" : F(screenLanguage.defaultValue) + ", saved " + screenLanguage.saved + ", synced " + screenLanguage.networkSynced),
                    screenLanguage != null && Mathf.Abs(screenLanguage.defaultValue - VRCamExpressions.ScreenLanguage(language)) < 0.001f && screenLanguage.saved && !screenLanguage.networkSynced);
                var leftovers = clone.GetComponentsInChildren<Transform>(true).Where(t => t.name.StartsWith("Menu-") && t.name != VRCamLanguages.MenuObject(language)).Select(t => t.name).ToArray();
                check(code + ": the menus of the other languages did not reach the avatar" + (leftovers.Length > 0 ? ": " + string.Join(", ", leftovers) : ""), leftovers.Length == 0);
                // An avatar without finger bones carries the pen on its hands.
                bool onHands = true;
                var handPen = Locate(clone, Spec.Pen);
                foreach (string stylus in new[] { Spec.StylusL, Spec.StylusR })
                {
                    var part = stylus == Spec.StylusL ? handPen : handPen.GetComponent<VRCParentConstraint>().Sources[0].SourceTransform;
                    string bone = (stylus == Spec.StylusL ? "Left" : "Right") + "Hand";
                    bool under = false;
                    for (var t = part; t != null; t = t.parent)
                    {
                        under |= t.name == bone;
                    }
                    onHands &= under;
                }
                check(code + ": without finger bones, the pen follows the hands", onHands);
                UnityEngine.Object.DestroyImmediate(clone);
            }
            Log("menu languages: " + failures + " failures");
            if (failures > 0)
            {
                throw new Exception("The menu languages do not behave as expected.");
            }
        }

        // ---- What the SDK refuses at upload -------------------------------------
        static void UploadTest()
        {
            Log("---- upload ----");
            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(Spec.PrefabPath);
            // The SDK's panel shows an error, and does not upload, when a sound is
            // decompressed on load and not loaded in the background.
            // The source of the prop has one of them; the animator gives it the others.
            var sounds = AssetDatabase.FindAssets("t:AudioClip", new[] { Spec.Generated })
                .Select(guid => AssetDatabase.LoadAssetAtPath<AudioClip>(AssetDatabase.GUIDToAssetPath(guid)))
                .Concat(prefab.GetComponentsInChildren<AudioSource>(true).Select(source => source.clip))
                .Where(clip => clip != null).Distinct().ToArray();
            var wrong = sounds
                .Where(clip => clip.loadType == AudioClipLoadType.DecompressOnLoad && !clip.loadInBackground)
                .Select(clip => clip.name).Distinct().ToArray();
            if (sounds.Length < 3 || prefab.GetComponentsInChildren<AudioSource>(true).Length != 1)
            {
                throw new Exception("The prop should have three sounds and one source for them.");
            }
            Log((wrong.Length == 0 ? "ok    " : "WRONG ") + "every sound of the prop loads in the background" + (wrong.Length > 0 ? ": " + string.Join(", ", wrong) : ""));
            if (wrong.Length > 0)
            {
                throw new Exception("The SDK would refuse an avatar with these sounds.");
            }
        }

        // ---- Shaders: every way VRChat can ask for them --------------------
        // Unity compiles a variant of a shader the first time something needs
        // it. One that fails only in VR looks fine in the editor, where nothing
        // is drawn in stereo, until the SDK builds the avatar and compiles them
        // all. Here every pass is compiled for every stereo mode.
        static void ShaderTest()
        {
            Log("---- shaders ----");
            int failures = 0;
            var modes = new[] { new string[0], new[] { "STEREO_INSTANCING_ON" }, new[] { "UNITY_SINGLE_PASS_STEREO" }, new[] { "STEREO_MULTIVIEW_ON" } };
            var stages = new[] { UnityEditor.Rendering.ShaderType.Vertex, UnityEditor.Rendering.ShaderType.Fragment };
            int shaders = 0;
            foreach (string guid in AssetDatabase.FindAssets("t:Shader", new[] { Spec.Shaders }))
            {
                var shader = AssetDatabase.LoadAssetAtPath<Shader>(AssetDatabase.GUIDToAssetPath(guid));
                var data = ShaderUtil.GetShaderData(shader);
                int compiled = 0;
                int wrong = 0;
                bool eye = false;
                for (int s = 0; s < data.SubshaderCount; s++)
                {
                    var sub = data.GetSubshader(s);
                    for (int p = 0; p < sub.PassCount; p++)
                    {
                        var pass = sub.GetPass(p);
                        foreach (var mode in modes)
                        {
                            foreach (var stage in stages)
                            {
                                var result = pass.CompileVariant(stage, mode, UnityEditor.Rendering.ShaderCompilerPlatform.D3D, BuildTarget.StandaloneWindows64);
                                compiled++;
                                if (!result.Success || result.Messages.Length > 0)
                                {
                                    wrong++;
                                    string said = result.Messages.Length > 0 ? result.Messages[0].message + " at " + result.Messages[0].file + "(" + result.Messages[0].line + ")" : "no message";
                                    Log("WRONG " + shader.name + ", pass " + p + " '" + pass.Name + "', " + stage + " [" + string.Join(", ", mode) + "]: " + said);
                                }
                                // With both eyes in one pass, the vertex stage says which eye each copy is for.
                                if (result.Success && result.ShaderData != null && stage == UnityEditor.Rendering.ShaderType.Vertex && mode.Contains("STEREO_INSTANCING_ON")
                                    && Encoding.ASCII.GetString(result.ShaderData).Contains("SV_RenderTargetArrayIndex"))
                                {
                                    eye = true;
                                }
                            }
                        }
                    }
                }
                shaders++;
                bool ok = wrong == 0 && compiled > 0 && eye && !ShaderUtil.ShaderHasError(shader);
                Log((ok ? "ok    " : "WRONG ") + shader.name + ": " + compiled + " compilations (every pass, " + modes.Length + " stereo modes, vertex and fragment), " + wrong + " with messages; in VR it is drawn in both eyes: " + eye);
                failures += ok ? 0 : 1;
            }
            Log("shaders: " + shaders + " checked, " + failures + " failures");
            if (failures > 0 || shaders < 2)
            {
                throw new Exception("A shader of the prop does not compile in every stereo mode: the SDK would report errors on the avatar.");
            }
        }

        // ---- Trails: what moves during a long exposure -----------------------
        // A box crosses the image, more than its own width per frame, while the
        // shutter is open, and passes behind a pole. Added frame by frame it
        // would be a row of copies; it must be a trail, and the pole must stay
        // in front of it.
        static Vector3[] BandColumns(RenderTexture source, int row, int rows)
        {
            var previous = RenderTexture.active;
            RenderTexture.active = source;
            var texture = new Texture2D(source.width, source.height, TextureFormat.RGBAFloat, false, true);
            texture.ReadPixels(new Rect(0, 0, source.width, source.height), 0, 0);
            texture.Apply();
            RenderTexture.active = previous;
            var pixels = texture.GetPixels();
            UnityEngine.Object.DestroyImmediate(texture);
            var columns = new Vector3[source.width];
            for (int x = 0; x < source.width; x++)
            {
                var sum = Vector3.zero;
                for (int y = row; y < row + rows; y++)
                {
                    var c = pixels[y * source.width + x];
                    sum += new Vector3(c.r, c.g, c.b);
                }
                columns[x] = sum / rows;
            }
            return columns;
        }

        // A band of rows of a linear texture, as a picture to look at.
        static void SaveBand(RenderTexture source, int row, int rows, string file)
        {
            var previous = RenderTexture.active;
            RenderTexture.active = source;
            var texture = new Texture2D(source.width, source.height, TextureFormat.RGBAFloat, false, true);
            texture.ReadPixels(new Rect(0, 0, source.width, source.height), 0, 0);
            texture.Apply();
            RenderTexture.active = previous;
            var band = texture.GetPixels(0, row, source.width, rows);
            UnityEngine.Object.DestroyImmediate(texture);
            for (int i = 0; i < band.Length; i++)
            {
                band[i] = new Color(Mathf.LinearToGammaSpace(Mathf.Clamp01(band[i].r)), Mathf.LinearToGammaSpace(Mathf.Clamp01(band[i].g)), Mathf.LinearToGammaSpace(Mathf.Clamp01(band[i].b)), 1f);
            }
            var picture = new Texture2D(source.width, rows, TextureFormat.RGBA32, false, false);
            picture.SetPixels(band);
            picture.Apply();
            File.WriteAllBytes(Path.Combine(OutDir, file), picture.EncodeToPNG());
            UnityEngine.Object.DestroyImmediate(picture);
        }

        static void TrailTest()
        {
            Log("---- trails ----");
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                if (!ok)
                {
                    failures++;
                }
            };

            // What the shader and the generator must agree on.
            string motion = File.ReadAllText(Spec.Shaders + "/VRCamMotion.cginc");
            Func<string, float, bool> defined = (name, value) =>
                System.Text.RegularExpressions.Regex.IsMatch(motion, "#define " + name + @"\s+" + System.Text.RegularExpressions.Regex.Escape(value.ToString("0.0##", CultureInfo.InvariantCulture)) + @"\s");
            check("the shader has the cameras and the sizes of the generator",
                defined("VRCAM_CODE_PREV", Spec.CodePrev) && defined("VRCAM_CODE_FLOW", Spec.CodeFlow) && defined("VRCAM_CODE_PATH", Spec.CodePath) && defined("VRCAM_CODE_NOW", Spec.CodeNow)
                && defined("VRCAM_PREV_W", Spec.PrevWidth) && defined("VRCAM_FLOW_W", Spec.FlowWidth) && defined("VRCAM_FLOW_H", Spec.FlowHeight)
                && Spec.PrevWidth == 4 * Spec.FlowWidth);
            string common = File.ReadAllText(Spec.Shaders + "/VRCamCommon.cginc");
            Func<string, string, bool> inCommon = (name, value) =>
                System.Text.RegularExpressions.Regex.IsMatch(common, "#define " + name + @"\s+" + System.Text.RegularExpressions.Regex.Escape(value) + @"\s");
            check("the shader has the camera and the blocks of the defocus blur of the generator, every sensor is made of whole blocks, the largest blur stays within the blocks that are read, and the spiral takes " + BlurTaps(40f) + " samples",
                inCommon("VRCAM_CODE_TILE", Spec.CodeTile.ToString("0.0##", CultureInfo.InvariantCulture))
                && inCommon("VRCAM_CODE_SHOT_TILE", Spec.CodeShotTile.ToString("0.0##", CultureInfo.InvariantCulture))
                && inCommon("VRCAM_CODE_SHOT_DOF", Spec.CodeShotDof.ToString("0.0##", CultureInfo.InvariantCulture))
                && Spec.ViewSize.x % Spec.BlurTile == 0 && Spec.ViewSize.y % Spec.BlurTile == 0 && Spec.ViewSize.x * 2 == Spec.ViewSize.y * 3
                // The animator works the time of an exposure out as the shader does.
                && common.Contains("float VRCamShutterTime(float k) { return exp2((15.0 - k) / 3.0); }") && Mathf.Abs(Spec.ShutterTime(21) - 0.25f) < 1.0e-6f
                && File.ReadAllText(Spec.Shaders + "/VRCamPipeline.shader").Contains("float k = round(saturate(_Shutter) * " + Spec.ShutterSteps + ".0);")
                && inCommon("VRCAM_BLUR_TILE", Spec.BlurTile.ToString(CultureInfo.InvariantCulture))
                && inCommon("VRCAM_BLUR_REACH", Mathf.CeilToInt(40f / Spec.BlurTile).ToString(CultureInfo.InvariantCulture))
                && inCommon("VRCAM_MAX_COC", "40.0")
                && inCommon("VRCAM_DOF_TAPS", BlurTaps(40f).ToString("0.0", CultureInfo.InvariantCulture))
                && Spec.Sensors.All(s => s.x % Spec.BlurTile == 0 && s.y % Spec.BlurTile == 0));

            GameObject root;
            NewSceneWithProp(out root);
            Find(root, Spec.Rig).gameObject.SetActive(true);
            Find(root, Spec.Local).gameObject.SetActive(true);
            var pipeline = Find(root, Spec.Pipeline).GetComponent<MeshRenderer>().sharedMaterial;
            var stateA = (RenderTexture)pipeline.GetTexture("_VRCamStateA");
            var stateB = (RenderTexture)pipeline.GetTexture("_VRCamStateB");
            var raw = (RenderTexture)pipeline.GetTexture("_VRCamRaw");
            var flowTexture = (RenderTexture)pipeline.GetTexture("_VRCamFlow");
            var pathTexture = (RenderTexture)pipeline.GetTexture("_VRCamPath");
            var kept = (RenderTexture)pipeline.GetTexture("_VRCamPrev");
            var small = (RenderTexture)pipeline.GetTexture("_VRCamNow");
            foreach (var texture in new[] { stateA, stateB })
            {
                var previous = RenderTexture.active;
                RenderTexture.active = texture;
                GL.Clear(true, true, Color.clear);
                RenderTexture.active = previous;
            }
            check("textures of the motion: previous frame " + kept.width + " x " + kept.height + " with " + kept.mipmapCount + " levels, flow " + flowTexture.width + " x " + flowTexture.height + ", path " + pathTexture.width + " x " + pathTexture.height,
                kept.width == Spec.PrevWidth && kept.useMipMap && small != null && small != kept && small.width == kept.width && small.height == kept.height && small.useMipMap
                && pipeline.GetFloat("_Trail") > 0.5f && flowTexture.width == Spec.FlowWidth && flowTexture.height == Spec.FlowHeight && flowTexture.filterMode == FilterMode.Point
                && pathTexture.width == Spec.FlowWidth && pathTexture.height == Spec.FlowHeight && pathTexture.filterMode == FilterMode.Point);

            var cameras = SensorCameras(root, Spec.DefaultSensor);
            check("the cameras draw in the order in which the test renders them: " + string.Join(", ", cameras.Select(c => c.name.Replace("CAM-", string.Empty) + " " + F(c.depth))),
                Enumerable.Range(1, cameras.Length - 1).All(n => cameras[n - 1].depth < cameras[n].depth));
            var eye = Find(root, Spec.ViewScene).GetComponent<Camera>();
            foreach (string looking in Spec.LookingPaths())
            {
                Find(root, looking).GetComponent<Camera>().fieldOfView = Spec.FieldOfView(Spec.DefaultZoom);
            }

            // Manual, 1/8 s at f/22 and ISO 100, with the scene at the EV of
            // those settings: gain 1 and everything in focus.
            pipeline.SetFloat("_Zoom", Spec.DefaultZoom);
            pipeline.SetFloat("_Mode", 3f);
            pipeline.SetFloat("_AutoISO", 0f);
            pipeline.SetFloat("_Shutter", 24f / 54f);
            pipeline.SetFloat("_Aperture", 1f);
            pipeline.SetFloat("_ISO", 3f / 33f);
            pipeline.SetFloat("_SceneEV", 0.6667f);
            pipeline.SetFloat("_EVComp", 0.5f);
            pipeline.SetFloat("_AFMode", 2f);
            pipeline.SetFloat("_Focus", 0.9f);
            pipeline.SetFloat("_AFArea", 0f);
            pipeline.SetFloat("_Peaking", 0f);
            pipeline.SetFloat("_Link", 1f);
            pipeline.SetFloat("_Half", 0f);
            pipeline.SetFloat("_Full", 0f);
            pipeline.SetFloat("_Page", 0f);
            pipeline.SetFloat("_Trail", 1f);

            const float dt = 1f / 50f;
            const float stride = 0.16f;
            const float first = -0.33f;
            const float height = 1.16f;
            const float distance = 2f;
            Box("Runner", PrimitiveType.Cube, Vector3.zero, new Vector3(0.08f, 0.2f, 0.08f), new Color(0.9f, 0.5f, 0.1f));
            var runner = GameObject.Find("Runner").transform;
            Box("Pole", PrimitiveType.Cylinder, new Vector3(0.1f, 1.1f, 1.6f), new Vector3(0.03f, 0.25f, 0.03f), new Color(0.9f, 0.9f, 0.9f));
            Func<int, Vector3> place = k => new Vector3(first + k * stride, height, distance);

            for (int i = 0; i < 30; i++)
            {
                runner.position = place(-40);
                Frame(cameras, dt);
            }

            string seen = string.Empty;
            bool pathRight = false;
            // One exposure. Returns how many frames it added.
            Func<bool, int> shoot = moving =>
            {
                runner.gameObject.SetActive(moving);
                // It is already moving when the shutter opens.
                for (int k = -6; k < 0; k++)
                {
                    runner.position = place(k);
                    Frame(cameras, dt);
                }
                pipeline.SetFloat("_Full", 1f);
                int frame = 0;
                for (; frame < 60; frame++)
                {
                    runner.position = place(frame);
                    Frame(cameras, dt);
                    if (ReadState(stateA)[1].r > 1.5f)
                    {
                        break;
                    }
                    if (moving && frame == 2 && pipeline.GetFloat("_Trail") > 0.5f)
                    {
                        // Where the box is and how far it came, in blocks.
                        Vector3 now = eye.WorldToViewportPoint(place(frame));
                        Vector3 before = eye.WorldToViewportPoint(place(frame - 1));
                        var moved = new Vector2((now.x - before.x) * Spec.FlowWidth, (now.y - before.y) * Spec.FlowHeight);
                        var flows = ReadState(flowTexture);
                        var paths = ReadState(pathTexture);
                        Func<Vector3, int> block = at => Mathf.Clamp(Mathf.FloorToInt(at.y * Spec.FlowHeight), 0, Spec.FlowHeight - 1) * Spec.FlowWidth + Mathf.Clamp(Mathf.FloorToInt(at.x * Spec.FlowWidth), 0, Spec.FlowWidth - 1);
                        var onIt = paths[block(now)];
                        var between = paths[block((now + before) * 0.5f)];
                        var away = paths[block(new Vector3(now.x, 0.75f, 0f))];
                        int known = flows.Count(f => f.b > 0.5f && f.r * f.r + f.g * f.g > 0.2f);
                        seen = "it came " + F(moved.x) + ", " + F(moved.y) + " blocks; flow on it " + Slot(flows[block(now)]) + ", blocks that moved " + known
                            + "; path on it " + Slot(onIt) + ", half way " + Slot(between) + ", far from it " + Slot(away);
                        var others = flows.Select((f, n) => new { f, n }).Where(e => e.f.b > 0.5f && (Mathf.Abs(e.f.r - moved.x) > 2.6f || Mathf.Abs(e.f.g - moved.y) > 1f)).ToArray();
                        seen += "; blocks that go another way " + others.Length + ": " + string.Join(" ", others.Take(10).Select(e => "[" + (e.n % Spec.FlowWidth) + "," + (e.n / Spec.FlowWidth) + ": " + F(e.f.r) + "," + F(e.f.g) + " z " + F(e.f.a) + "]").ToArray());
                        pathRight = onIt.b > 0.5f && between.b > 0.5f && away.b < 0.5f
                            && Mathf.Abs(onIt.r - moved.x) < 0.6f && Mathf.Abs(onIt.g - moved.y) < 0.6f
                            && Mathf.Abs(between.r - moved.x) < 0.6f && Mathf.Abs(between.g - moved.y) < 0.6f;
                    }
                }
                pipeline.SetFloat("_Full", 0f);
                return (int)Mathf.Round(ReadState(stateA)[1].b);
            };

            // The rows the box crosses, and the columns of each of its places.
            int row = Mathf.RoundToInt(eye.WorldToViewportPoint(place(0) - Vector3.up * 0.07f).y * raw.height);
            int rows = Mathf.RoundToInt(eye.WorldToViewportPoint(place(0) + Vector3.up * 0.07f).y * raw.height) - row;
            Func<int, int> column = k => Mathf.RoundToInt(eye.WorldToViewportPoint(place(k)).x * raw.width);
            int calm = Mathf.RoundToInt(raw.height * 0.62f);

            int framesStill = shoot(false);
            var stillBand = BandColumns(raw, row, rows);
            var stillCalm = BandColumns(raw, calm, rows);
            var stillPaths = ReadState(pathTexture);
            Frame(cameras, dt);
            check("nothing moves: " + framesStill + " frames added and no block has a path (" + stillPaths.Count(p => p.b > 0.5f) + ")",
                framesStill >= 6 && framesStill <= 8 && stillPaths.All(p => p.b < 0.5f));

            int framesOn = shoot(true);
            var onBand = BandColumns(raw, row, rows);
            var onCalm = BandColumns(raw, calm, rows);
            SaveBand(raw, Mathf.Max(row - 150, 0), rows + 300, "trail_on.png");
            Frame(cameras, dt);

            pipeline.SetFloat("_Trail", 0f);
            int framesOff = shoot(true);
            var offBand = BandColumns(raw, row, rows);
            SaveBand(raw, Mathf.Max(row - 150, 0), rows + 300, "trail_off.png");
            pipeline.SetFloat("_Trail", 1f);
            Frame(cameras, dt);

            check("the box is followed: " + seen, pathRight);

            // How much each column differs from the same exposure without the box.
            Func<Vector3[], Vector3[], int, float> differs = (a, b, x) =>
            {
                float sum = 0f;
                for (int d = -4; d <= 4; d++)
                {
                    var delta = a[x + d] - b[x + d];
                    sum += Mathf.Abs(delta.x) + Mathf.Abs(delta.y) + Mathf.Abs(delta.z);
                }
                return sum / 9f;
            };
            // Between the second place of the box and the last but one, away from the pole.
            Vector3 poleAt = eye.WorldToViewportPoint(new Vector3(0.1f, 1.1f, 1.6f));
            int poleColumn = Mathf.RoundToInt(poleAt.x * raw.width);
            int poleHalf = Mathf.RoundToInt((eye.WorldToViewportPoint(new Vector3(0.115f, 1.1f, 1.6f)).x - poleAt.x) * raw.width);
            int from = column(1);
            int to = column(framesOn - 2);
            float minOn = float.MaxValue, maxOn = 0f, sumOn = 0f, minOff = float.MaxValue, maxOff = 0f, sumOff = 0f;
            int counted = 0;
            int leastAt = 0, mostAt = 0;
            for (int x = from; x <= to; x++)
            {
                if (Mathf.Abs(x - poleColumn) < poleHalf + 60)
                {
                    continue;
                }
                float on = differs(onBand, stillBand, x);
                float off = differs(offBand, stillBand, x);
                if (on < minOn)
                {
                    leastAt = x;
                }
                if (on > maxOn)
                {
                    mostAt = x;
                }
                minOn = Mathf.Min(minOn, on);
                maxOn = Mathf.Max(maxOn, on);
                sumOn += on;
                minOff = Mathf.Min(minOff, off);
                maxOff = Mathf.Max(maxOff, off);
                sumOff += off;
                counted++;
            }
            float meanOn = sumOn / Mathf.Max(counted, 1);
            float meanOff = sumOff / Mathf.Max(counted, 1);
            Log("exposure of " + framesOn + " frames; the box is " + (column(1) - column(0)) + " columns further each frame; columns " + from + " to " + to + " (" + counted + " counted), rows " + row + " to " + (row + rows) + ", pole at " + poleColumn + " +- " + poleHalf);
            check("added as the game draws it (trail off) the box is a row of copies: between them " + F(minOff) + ", on them " + F(maxOff) + ", mean " + F(meanOff),
                framesOff == framesOn && maxOff > 0.02f && minOff < 0.15f * maxOff);
            check("with the trail it is one streak: least " + F(minOn) + " at column " + leastAt + " (" + F(differs(offBand, stillBand, leastAt)) + " without the trail, the band there " + onBand[leastAt] + ", still " + stillBand[leastAt] + "), most " + F(maxOn) + " at column " + mostAt + ", mean " + F(meanOn),
                minOn > 0.4f * maxOn && minOn > 0.35f * meanOff);
            check("the trail has the light of the copies, spread out: " + F(meanOn) + " against " + F(meanOff), meanOn > 0.7f * meanOff && meanOn < 1.35f * meanOff);
            float onPole = 0f;
            int poleCount = 0;
            for (int x = poleColumn - poleHalf / 2; x <= poleColumn + poleHalf / 2; x++)
            {
                onPole += differs(onBand, stillBand, x);
                poleCount++;
            }
            onPole /= Mathf.Max(poleCount, 1);
            check("the pole stays in front of the trail: on it " + F(onPole) + " against " + F(meanOn) + " beside it", onPole < 0.25f * meanOn);
            float calmSum = 0f;
            for (int x = 8; x < raw.width - 8; x += 8)
            {
                calmSum += differs(onCalm, stillCalm, x);
            }
            float calmMean = calmSum / ((raw.width - 16) / 8);
            check("away from the box nothing changes: " + F(calmMean), calmMean < 0.004f);

            // The camera turns while the shutter is open and nothing else
            // moves: each frame is spread along the way the image came, so
            // what is in it leaves a streak and not a row of copies.
            runner.gameObject.SetActive(false);
            var polePlace = new Vector3(0.1f, 1.1f, 1.6f);
            var places = new System.Collections.Generic.List<float>();
            Vector3 rootPlace = root.transform.position;
            Vector3 pivot = eye.transform.position;
            const float degrees = 1.6f;
            Action<int> aim = k =>
            {
                root.transform.rotation = Quaternion.identity;
                root.transform.position = rootPlace;
                root.transform.RotateAround(pivot, Vector3.up, k * degrees);
            };
            string panSeen = string.Empty;
            Func<int> sweep = () =>
            {
                places.Clear();
                for (int k = -6; k < 0; k++)
                {
                    aim(k);
                    Frame(cameras, dt);
                }
                pipeline.SetFloat("_Full", 1f);
                for (int frame = 0; frame < 60; frame++)
                {
                    aim(frame);
                    Frame(cameras, dt);
                    places.Add(eye.WorldToViewportPoint(polePlace).x * raw.width);
                    if (frame == 2 && pipeline.GetFloat("_Trail") > 0.5f)
                    {
                        // Nothing moves by itself: what the search finds here it should not.
                        var flows = ReadState(flowTexture);
                        var paths = ReadState(pathTexture);
                        float came = (places[2] - places[1]) / raw.width * Spec.FlowWidth;
                        var found = flows.Select((f, n) => new { f, n }).Where(e => e.f.b > 0.5f).ToArray();
                        string some = string.Join(" ", found.Take(12).Select(e => "[" + (e.n % Spec.FlowWidth) + "," + (e.n / Spec.FlowWidth) + ": " + F(e.f.r) + "," + F(e.f.g) + " z " + F(e.f.a) + "]").ToArray());
                        panSeen = "the image came " + F(came) + " blocks; blocks the search says move by themselves " + found.Length
                            + " (" + found.Count(e => Mathf.Abs(e.f.r - came) > 1f || Mathf.Abs(e.f.g) > 1f) + " more than a block away from the camera's way), blocks with a path " + paths.Count(p => p.b > 0.5f) + " of " + paths.Length + ": " + some;
                    }
                    if (ReadState(stateA)[1].r > 1.5f)
                    {
                        break;
                    }
                }
                pipeline.SetFloat("_Full", 0f);
                return (int)Mathf.Round(ReadState(stateA)[1].b);
            };
            pipeline.SetFloat("_Trail", 0f);
            int panOff = sweep();
            var offPan = BandColumns(raw, row, rows);
            var offPlaces = places.ToArray();
            SaveBand(raw, Mathf.Max(row - 150, 0), rows + 300, "trail_pan_off.png");
            aim(0);
            Frame(cameras, dt);
            pipeline.SetFloat("_Trail", 1f);
            int panOn = sweep();
            Log("while the camera turns: " + panSeen);
            var onPan = BandColumns(raw, row, rows);
            SaveBand(raw, Mathf.Max(row - 150, 0), rows + 300, "trail_pan_on.png");
            aim(0);
            Frame(cameras, dt);
            if (panOff >= 4 && offPlaces.Length >= panOff)
            {
                int step = Mathf.Max(Mathf.RoundToInt(Mathf.Abs(offPlaces[1] - offPlaces[2])), 2);
                int start = Mathf.Clamp(Mathf.RoundToInt(Mathf.Min(offPlaces[1], offPlaces[panOff - 2])), 0, raw.width - 1);
                int end = Mathf.Clamp(Mathf.RoundToInt(Mathf.Max(offPlaces[1], offPlaces[panOff - 2])), 0, raw.width - 1);
                Func<Vector3, float> light = c => (c.x + c.y + c.z) / 3f;
                // How much a column differs from the one half a step further on:
                // a lot between a copy and the gap beside it, little along a streak.
                Func<Vector3[], float> rough = band =>
                {
                    float sum = 0f;
                    int counted2 = 0;
                    for (int x = start; x + step / 2 <= end; x++)
                    {
                        sum += Mathf.Abs(light(band[x]) - light(band[x + step / 2]));
                        counted2++;
                    }
                    return sum / Mathf.Max(counted2, 1);
                };
                Func<Vector3[], float> mean = band =>
                {
                    float sum = 0f;
                    for (int x = start; x <= end; x++)
                    {
                        sum += light(band[x]);
                    }
                    return sum / (end - start + 1);
                };
                float roughOff = rough(offPan), roughOn = rough(onPan), lightOff = mean(offPan), lightOn = mean(onPan);
                check("the camera turns " + F(degrees) + " degrees a frame, " + step + " columns: added as the game draws it the pole is a row of copies (columns " + start + " to " + end + " differ by " + F(roughOff) + " half a step apart); with the trail it is one streak (" + F(roughOn) + ")",
                    panOn == panOff && roughOff > 0.003f && roughOn < 0.35f * roughOff);
                check("and the streak has the light of the copies: " + F(lightOn) + " against " + F(lightOff), lightOn > 0.9f * lightOff && lightOn < 1.1f * lightOff);
            }
            else
            {
                check("the exposure while the camera turns added " + panOff + " frames", false);
            }

            Log("trails: " + failures + " failures");
        }

        // ---- Trails: what must not show in a short exposure ------------------
        // A photo of one frame, at full aperture and with a long lens, of a
        // scene like a club: a dancer who sways a little behind a booth whose
        // screens change their picture and whose lights blink, and someone
        // much nearer, out of focus, in front of them. Nothing here moves far
        // enough to leave a trail that is seen, so with the trail or without
        // it the photo must be the same but for the few pixels the dancer
        // moved. What changes without moving is not something that moves.
        static void PatchTest()
        {
            Log("---- patches ----");
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                if (!ok)
                {
                    failures++;
                }
            };

            GameObject root;
            NewSceneWithProp(out root);
            foreach (string hidden in new[] { "Near", "Subject" })
            {
                GameObject.Find(hidden).SetActive(false);
            }
            Find(root, Spec.Rig).gameObject.SetActive(true);
            Find(root, Spec.Local).gameObject.SetActive(true);
            var pipeline = Find(root, Spec.Pipeline).GetComponent<MeshRenderer>().sharedMaterial;
            var stateA = (RenderTexture)pipeline.GetTexture("_VRCamStateA");
            var stateB = (RenderTexture)pipeline.GetTexture("_VRCamStateB");
            var raw = (RenderTexture)pipeline.GetTexture("_VRCamRaw");
            var flowTexture = (RenderTexture)pipeline.GetTexture("_VRCamFlow");
            var pathTexture = (RenderTexture)pipeline.GetTexture("_VRCamPath");
            foreach (var texture in new[] { stateA, stateB })
            {
                var previous = RenderTexture.active;
                RenderTexture.active = texture;
                GL.Clear(true, true, Color.clear);
                RenderTexture.active = previous;
            }
            var cameras = SensorCameras(root, Spec.DefaultSensor);
            var eye = Find(root, Spec.ViewScene).GetComponent<Camera>();
            // 120 mm.
            float zoom = Mathf.Log(120f / Spec.FocalMin) / Mathf.Log(Spec.FocalRatio);
            foreach (string looking in Spec.LookingPaths())
            {
                Find(root, looking).GetComponent<Camera>().fieldOfView = Spec.FieldOfView(zoom);
            }

            // Manual, 1/50 s at f/1.4 and ISO 100, with the scene at the EV of
            // those settings (gain 1), and the focus on the dancer by hand.
            const float dancerAway = 6.3f;
            pipeline.SetFloat("_Zoom", zoom);
            pipeline.SetFloat("_Mode", 3f);
            pipeline.SetFloat("_AutoISO", 0f);
            pipeline.SetFloat("_Shutter", 32f / 54f);
            pipeline.SetFloat("_Aperture", 0f);
            pipeline.SetFloat("_ISO", 3f / 33f);
            pipeline.SetFloat("_SceneEV", (20f / 3f - 4f) / 12f);
            pipeline.SetFloat("_EVComp", 0.5f);
            pipeline.SetFloat("_AFMode", 2f);
            // The control goes from 0.25 m (4 diopters) to infinity.
            pipeline.SetFloat("_Focus", 1f - (1f / dancerAway) / 4f);
            pipeline.SetFloat("_AFArea", 0f);
            pipeline.SetFloat("_Peaking", 0f);
            pipeline.SetFloat("_Link", 1f);
            pipeline.SetFloat("_Half", 0f);
            pipeline.SetFloat("_Full", 0f);
            pipeline.SetFloat("_Page", 0f);
            pipeline.SetFloat("_Trail", 1f);

            // Places are given as the lens sees them: across, up and away.
            Func<string, Vector3, Vector3, Color, Color, GameObject> thing = (name, at, size, color, glow) =>
            {
                Box(name, PrimitiveType.Cube, eye.transform.TransformPoint(at), size, color);
                var made = GameObject.Find(name);
                if (glow.maxColorComponent > 0f)
                {
                    var material = made.GetComponent<MeshRenderer>().sharedMaterial;
                    material.EnableKeyword("_EMISSION");
                    material.SetColor("_EmissionColor", glow);
                }
                return made;
            };
            var cyan = new Color(0.05f, 0.75f, 1f);
            thing("Backdrop", new Vector3(0f, 0f, 8.5f), new Vector3(6f, 4f, 0.1f), new Color(0.12f, 0.13f, 0.16f), Color.black);
            thing("Booth", new Vector3(0f, -0.38f, 6f), new Vector3(1.5f, 0.42f, 0.3f), new Color(0.03f, 0.03f, 0.03f), Color.black);
            var panels = new[]
            {
                thing("Screen L", new Vector3(-0.4f, -0.38f, 5.84f), new Vector3(0.5f, 0.28f, 0.01f), Color.black, cyan),
                thing("Screen R", new Vector3(0.4f, -0.38f, 5.84f), new Vector3(0.5f, 0.28f, 0.01f), Color.black, cyan),
            };
            var lights = new GameObject[10];
            for (int n = 0; n < lights.Length; n++)
            {
                lights[n] = thing("Light " + n, new Vector3(-0.63f + n * 0.14f, -0.13f, 5.84f), new Vector3(0.03f, 0.03f, 0.01f), Color.black, Color.HSVToRGB(n / 10f, 0.8f, 1f));
            }
            // The dancer has bands of two colors, so that a slide along its
            // edge shows as much as one across it.
            var dancer = new GameObject("Dancer").transform;
            dancer.position = eye.transform.TransformPoint(new Vector3(0.05f, 0.08f, dancerAway));
            for (int n = 0; n < 10; n++)
            {
                thing("Dancer " + n, new Vector3(0.05f, 0.08f - 0.3375f + n * 0.075f, dancerAway), new Vector3(0.3f, 0.075f, 0.2f), n % 2 == 0 ? new Color(0.45f, 0.26f, 0.16f) : new Color(0.08f, 0.3f, 0.4f), Color.black).transform.SetParent(dancer, true);
            }
            Vector3 dancerPlace = dancer.position;
            // A metre from the lens, over the left screen and part of the dancer.
            thing("Onlooker", new Vector3(-0.07f, -0.06f, 1f), new Vector3(0.1f, 0.16f, 0.05f), new Color(0.02f, 0.02f, 0.02f), Color.black);

            const float dt = 1f / 45f;
            Action<int> pose = frame =>
            {
                // 12 mm a frame, half a metre a second: ten pixels of the sensor.
                dancer.position = dancerPlace + eye.transform.right * 0.012f * (frame - 15);
                foreach (var panel in panels)
                {
                    panel.GetComponent<MeshRenderer>().sharedMaterial.SetColor("_EmissionColor", cyan * (frame % 2 == 0 ? 1f : 0.55f));
                }
                // One light is switched off and on, and another one goes dark
                // and lights up, each among others like it that stay on.
                lights[6].SetActive(frame % 2 == 1);
                lights[8].GetComponent<MeshRenderer>().sharedMaterial.SetColor("_EmissionColor", frame % 2 == 1 ? Color.black : Color.HSVToRGB(0.8f, 0.8f, 1f));
            };
            for (int i = 0; i < 30; i++)
            {
                pose(0);
                Frame(cameras, dt);
            }

            Color[] flows = null, paths = null;
            int frames = 0;
            Func<bool, Color[]> shoot = trail =>
            {
                pipeline.SetFloat("_Trail", trail ? 1f : 0f);
                int frame = 0;
                for (; frame < 14; frame++)
                {
                    pose(frame);
                    Frame(cameras, dt);
                }
                pipeline.SetFloat("_Full", 1f);
                for (; frame < 50; frame++)
                {
                    pose(frame);
                    Frame(cameras, dt);
                    var expo = ReadState(stateA)[1];
                    if (trail && flows == null && expo.r > 0.5f && expo.r < 1.5f)
                    {
                        flows = ReadState(flowTexture);
                        paths = ReadState(pathTexture);
                    }
                    if (expo.r > 1.5f)
                    {
                        break;
                    }
                }
                pipeline.SetFloat("_Full", 0f);
                frames = (int)Mathf.Round(ReadState(stateA)[12].a);
                var held = ReadState(raw);
                for (int i = 0; i < 6; i++)
                {
                    pose(frame);
                    Frame(cameras, dt);
                }
                return held;
            };
            Action<Color[], string, float> save = (pixels, file, gain) =>
            {
                var shown = new Color[pixels.Length];
                for (int i = 0; i < pixels.Length; i++)
                {
                    shown[i] = new Color(Mathf.LinearToGammaSpace(Mathf.Clamp01(pixels[i].r * gain)), Mathf.LinearToGammaSpace(Mathf.Clamp01(pixels[i].g * gain)), Mathf.LinearToGammaSpace(Mathf.Clamp01(pixels[i].b * gain)), 1f);
                }
                var picture = new Texture2D(raw.width, raw.height, TextureFormat.RGBA32, false, false);
                picture.SetPixels(shown);
                picture.Apply();
                File.WriteAllBytes(Path.Combine(OutDir, file), picture.EncodeToPNG());
                UnityEngine.Object.DestroyImmediate(picture);
            };

            var off = shoot(false);
            int framesOff = frames;
            var on = shoot(true);
            int framesOn = frames;
            pipeline.SetFloat("_Trail", 1f);
            save(off, "patch_off.png", 1f);
            save(on, "patch_on.png", 1f);

            // How much each block of the search differs between the two, and
            // where the dancer is: the blocks it touches, and two more around.
            var differs = new Color[on.Length];
            var sums = new float[Spec.FlowWidth * Spec.FlowHeight];
            var counted = new int[sums.Length];
            for (int y = 0; y < raw.height; y++)
            {
                for (int x = 0; x < raw.width; x++)
                {
                    int i = y * raw.width + x;
                    var d = new Color(Mathf.Abs(on[i].r - off[i].r), Mathf.Abs(on[i].g - off[i].g), Mathf.Abs(on[i].b - off[i].b), 1f);
                    differs[i] = d;
                    int block = (y * Spec.FlowHeight / raw.height) * Spec.FlowWidth + x * Spec.FlowWidth / raw.width;
                    sums[block] += (d.r + d.g + d.b) / 3f;
                    counted[block]++;
                }
            }
            save(differs, "patch_differs.png", 8f);
            Vector3 low = eye.WorldToViewportPoint(dancerPlace - eye.transform.right * 0.17f - Vector3.up * 0.375f);
            Vector3 high = eye.WorldToViewportPoint(dancerPlace + eye.transform.right * 0.17f + Vector3.up * 0.375f);
            float worstAway = 0f, worstOn = 0f, sumAway = 0f;
            int away = 0, badAway = 0, worstAt = 0;
            for (int block = 0; block < sums.Length; block++)
            {
                int bx = block % Spec.FlowWidth, by = block / Spec.FlowWidth;
                float differ = sums[block] / Mathf.Max(counted[block], 1);
                bool near = bx >= Mathf.FloorToInt(low.x * Spec.FlowWidth) - 2 && bx <= Mathf.FloorToInt(high.x * Spec.FlowWidth) + 2
                    && by >= Mathf.FloorToInt(low.y * Spec.FlowHeight) - 2 && by <= Mathf.FloorToInt(high.y * Spec.FlowHeight) + 2;
                if (near)
                {
                    worstOn = Mathf.Max(worstOn, differ);
                }
                else
                {
                    if (differ > worstAway)
                    {
                        worstAt = block;
                    }
                    worstAway = Mathf.Max(worstAway, differ);
                    sumAway += differ;
                    away++;
                    if (differ > 0.01f)
                    {
                        badAway++;
                    }
                }
            }
            int moving = flows == null ? -1 : flows.Count(f => f.b > 0.5f);
            int crossed = paths == null ? -1 : paths.Count(p => p.b > 0.5f);
            string some = flows == null ? string.Empty : string.Join(" ", flows.Select((f, n) => new { f, n }).Where(e => e.f.b > 0.5f).Take(16).Select(e => "[" + (e.n % Spec.FlowWidth) + "," + (e.n / Spec.FlowWidth) + ": " + F(e.f.r) + "," + F(e.f.g) + " kind " + F(e.f.b) + " z " + F(e.f.a) + "]").ToArray());
            Log("one frame of 1/50 s at f/1.4 and 120 mm: " + framesOff + " and " + framesOn + " frames added; the dancer is on blocks " + Mathf.FloorToInt(low.x * Spec.FlowWidth) + " to " + Mathf.FloorToInt(high.x * Spec.FlowWidth) + " across and " + Mathf.FloorToInt(low.y * Spec.FlowHeight) + " to " + Mathf.FloorToInt(high.y * Spec.FlowHeight) + " up; blocks the search says move " + moving + ", blocks with a path " + crossed + ": " + some);
            check("away from the dancer the trail changes nothing: the block that differs most " + F(worstAway) + " at " + (worstAt % Spec.FlowWidth) + "," + (worstAt / Spec.FlowWidth) + ", mean " + F(sumAway / Mathf.Max(away, 1)) + ", blocks above 0.01: " + badAway + " of " + away,
                framesOn == framesOff && worstAway < 0.01f);
            check("on the dancer it changes little: the block that differs most " + F(worstOn), worstOn < 0.05f);
            // The dancer goes across, 12 mm a frame: no block may say it
            // went another way, least of all along its own edge where the
            // onlooker is beside it.
            float came = (eye.WorldToViewportPoint(dancerPlace).x - eye.WorldToViewportPoint(dancerPlace - eye.transform.right * 0.012f).x) * Spec.FlowWidth;
            var astray = flows == null ? null : flows.Select((f, n) => new { f, n }).Where(e => e.f.b > 0.5f && (Mathf.Abs(e.f.r - came) > 1f || Mathf.Abs(e.f.g) > 1f)).ToArray();
            check("the dancer came " + F(came) + " blocks across and every block that moves says so: " + (astray == null ? "no search" : astray.Length + " say something else " + string.Join(" ", astray.Take(8).Select(e => "[" + (e.n % Spec.FlowWidth) + "," + (e.n / Spec.FlowWidth) + ": " + F(e.f.r) + "," + F(e.f.g) + "]").ToArray())),
                astray != null && moving > 20 && astray.Length == 0);

            Log("patches: " + failures + " failures");
        }

        // ---- The body: a phone, all screen at the front, pressed only by the pen --
        static void BodyTest()
        {
            Log("---- body ----");
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                if (!ok)
                {
                    failures++;
                }
            };
            var prefab = AssetDatabase.LoadAssetAtPath<GameObject>(Spec.PrefabPath);

            // Only the tip of the pen may press a control: a finger that closes
            // around the body, or another player, must not change anything.
            var receivers = prefab.GetComponentsInChildren<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver>(true);
            var senders = prefab.GetComponentsInChildren<VRC.SDK3.Dynamics.Contact.Components.VRCContactSender>(true);
            // Depth, Gate, the two of the slider and the two of the image.
            int expected = Spec.Buttons + Spec.Tiles + 6;
            var grabs = receivers.Where(r => r.name == "Grab").ToArray();
            var hands = senders.Where(s => s.name == "Hand").ToArray();
            // The level (which side of the phone is up) has contacts of its own,
            // with their own tag: they are checked further down.
            var levels = receivers.Where(r => Spec.LevelSides.Contains(r.name)).ToArray();
            var ups = senders.Where(s => s.name == "Up").ToArray();
            receivers = receivers.Where(r => r.name != "Grab" && !Spec.LevelSides.Contains(r.name)).ToArray();
            senders = senders.Where(s => s.name != "Hand" && s.name != "Up").ToArray();
            bool own = receivers.All(r => r.localOnly && r.allowSelf && !r.allowOthers && r.collisionTags.Count == 1 && r.collisionTags[0] == Spec.StylusTag && r.parameter == Spec.T(r.name));
            check("the screen has " + receivers.Length + " contact receivers, all local, for the wearer and only for the pen", receivers.Length == expected && own);
            bool pens = senders.All(s => s.localOnly && s.collisionTags.Count == 1 && s.collisionTags[0] == Spec.StylusTag && s.name == "Pen" && Mathf.Abs(s.radius - Spec.StylusTip) < 1.0e-6f && !s.gameObject.activeSelf);
            check("the pen has " + senders.Length + " contact sender, its tip, hidden until the animator shows it", senders.Length == 1 && pens);

            // Taking the phone: the hand that holds it says where it is, with a
            // tag of its own, so the pen cannot take the phone and the hand
            // cannot press the screen.
            bool taking = grabs.Length == 1 && hands.Length == 1 && Spec.HandTag != Spec.StylusTag;
            if (taking)
            {
                var grab = grabs[0];
                var sender = hands[0];
                taking = grab.localOnly && grab.allowSelf && !grab.allowOthers && grab.collisionTags.Count == 1 && grab.collisionTags[0] == Spec.HandTag && grab.parameter == Spec.T("Hand") &&
                    grab.receiverType == VRC.Dynamics.ContactReceiver.ReceiverType.Constant && grab.transform.parent == Find(prefab, Spec.Local) &&
                    sender.localOnly && sender.collisionTags.Count == 1 && sender.collisionTags[0] == Spec.HandTag && sender.transform.parent == Find(prefab, Spec.Mount) &&
                    // Held, the hand is well inside the sphere of the phone.
                    (sender.transform.localPosition - grab.transform.localPosition).magnitude < grab.radius - sender.radius &&
                    // And it is at the end of the body that the hand closes on.
                    sender.transform.localPosition.x > Spec.BodySize.x * 0.25f && sender.transform.localPosition.x < Spec.BodySize.x * 0.5f;
            }
            check("taking the phone: one receiver on the phone and one sender on the mount, local, with their own tag; held, the hand is inside its sphere", taking);

            // The lamp of the self-timer: part of the mesh of the screen, on
            // the flat of the back, off the camera island. Its vertices are
            // the ones with a texture coordinate outside the screen.
            // The phone is one mesh in two parts: the body and, with the
            // material of the screen, the screen and the lamp.
            var phoneMesh = Find(prefab, Spec.Lcd).GetComponent<MeshFilter>().sharedMesh;
            var phonePoints = phoneMesh.vertices;
            var phoneUvs = phoneMesh.uv;
            var screenPart = phoneMesh.GetTriangles(Spec.LcdSlot).Distinct().ToArray();
            var bodyPoints = phoneMesh.GetTriangles(0).Distinct().Select(n => phonePoints[n]).ToArray();
            var lampPoints = screenPart.Where(n => phoneUvs[n].x > 1.5f).Select(n => phonePoints[n]).ToArray();
            var screenPoints = screenPart.Where(n => phoneUvs[n].x <= 1.5f).Select(n => phonePoints[n]).ToArray();
            var phoneRenderer = Find(prefab, Spec.Lcd).GetComponent<MeshRenderer>();
            check("the phone is one object with two materials, the body and the screen on standby: " + string.Join(", ", phoneRenderer.sharedMaterials.Select(m => m.name)),
                phoneMesh.subMeshCount == 2 && phoneRenderer.sharedMaterials.Length == 2 && Screen(phoneRenderer) == StandbyMaterial() && phoneRenderer.sharedMaterials[0].shader != Screen(phoneRenderer).shader
                && screenPoints.Length == 4 && prefab.GetComponentsInChildren<Transform>(true).All(t => t.name != "LCD"));
            float backZ = Spec.BodySize.z * 0.5f;
            float islandEdge = bodyPoints.Where(v => v.z > backZ + 0.0005f).Max(v => v.x);
            {
                bool some = lampPoints.Length > 0;
                var lampAt = some
                    ? new Vector3((lampPoints.Min(v => v.x) + lampPoints.Max(v => v.x)) * 0.5f, (lampPoints.Min(v => v.y) + lampPoints.Max(v => v.y)) * 0.5f, lampPoints.Min(v => v.z))
                    : Vector3.zero;
                float lampOut = some ? lampPoints.Max(v => v.z) - backZ : 0f;
                float lampWide = some ? (lampPoints.Max(v => v.x) - lampPoints.Min(v => v.x)) * 0.5f : 0f;
                var screens = Enumerable.Range(1, Spec.Sensors.Length).Select(n => SensorMaterial("LCD", n)).Concat(new[] { StandbyMaterial() }).ToArray();
                bool lampOff = screens.All(m => m.HasProperty("_Lamp") && m.GetFloat("_Lamp") < 0.5f);
                bool alone = prefab.GetComponentsInChildren<Transform>(true).All(t => t.name != "Lamp");
                check(
                    "the lamp of the self-timer is part of the screen (" + lampPoints.Length + " vertices, no object of its own), off until it counts, on the back at " + F(lampAt.x * 1000f) + ", " + F(lampAt.y * 1000f) + " mm, " + F((lampAt.x - Spec.LampRadius - islandEdge) * 1000f) + " mm from the island, " + F(lampWide * 2000f) + " mm wide, and stands " + F(lampOut * 1000f) + " mm out",
                    some && lampOff && alone && Mathf.Abs(lampAt.z - backZ) < 1.0e-6f && lampOut > 0.0003f && lampOut < 0.002f &&
                    Mathf.Abs(lampAt.x - Spec.LampCentre.x) < 1.0e-5f && Mathf.Abs(lampAt.y - Spec.LampCentre.y) < 1.0e-5f && Mathf.Abs(lampWide - Spec.LampRadius) < Spec.LampRadius * 0.05f &&
                    lampAt.x - Spec.LampRadius > islandEdge + 0.002f && Mathf.Abs(lampAt.x) + Spec.LampRadius < Spec.BodySize.x * 0.5f - 0.01f && Mathf.Abs(lampAt.y) + Spec.LampRadius < Spec.BodySize.y * 0.5f - 0.01f);
            }
            string timerTable = "TIMER_SECONDS[" + (Spec.TimerSeconds.Length + 1) + "] = { 0.0, " + string.Join(", ", Spec.TimerSeconds.Select(s => s + ".0")) + " }";
            check("the screen has the times of the self-timer: " + timerTable, File.ReadAllText(Spec.Shaders + "/VRCamLCD.shader").Contains(timerTable));
            string sliderPress = "#define PRESS_SLIDER " + Spec.PressSlider;
            check("the screen knows what the animator writes while the slider is held: " + sliderPress, File.ReadAllText(Spec.Shaders + "/VRCamLCD.shader").Contains(sliderPress + "\n") || File.ReadAllText(Spec.Shaders + "/VRCamLCD.shader").Contains(sliderPress + "\r"));
            string fullPull = "#define TRIG_FULL " + Spec.TrigFull.ToString("0.0##", CultureInfo.InvariantCulture);
            check("the screen draws the full pull of the trigger where the animator shoots: " + fullPull, System.Text.RegularExpressions.Regex.IsMatch(File.ReadAllText(Spec.Shaders + "/VRCamLCD.shader"), System.Text.RegularExpressions.Regex.Escape(fullPull) + @"\s"));
            // The capsules that read the place of the pen over the image.
            {
                var tapX = prefab.GetComponentsInChildren<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver>(true).First(r => r.name == "TapX");
                var tapY = prefab.GetComponentsInChildren<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver>(true).First(r => r.name == "TapY");
                var screenRoot = Find(prefab, Spec.Touch);
                // What a contact gives for a tip at a place of the screen, in millimeters.
                Func<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver, Vector2, float, float> reads = (receiver, at, depth) =>
                {
                    Vector3 tip = screenRoot.TransformPoint(Spec.ScreenPoint(at, depth));
                    Vector3 centre = receiver.transform.TransformPoint(receiver.position);
                    Vector3 axis = receiver.transform.rotation * receiver.rotation * Vector3.up;
                    float half = receiver.height * 0.5f - receiver.radius;
                    float along = Mathf.Clamp(Vector3.Dot(tip - centre, axis), -half, half);
                    float distance = (tip - (centre + axis * along)).magnitude;
                    return Mathf.Clamp01((receiver.radius + Spec.StylusTip - distance) / receiver.radius);
                };
                float worst = 0f;
                foreach (float a in new[] { 0f, 0.25f, 0.5f, 0.8f, 1f })
                {
                    foreach (float b in new[] { 0f, 0.3f, 0.5f, 0.7f, 1f })
                    {
                        foreach (float depth in new[] { -0.001f, 0.004f })
                        {
                            var at = new Vector2(Spec.PanelW + a * Spec.ImageW, b * Spec.ScreenH);
                            worst = Mathf.Max(worst, Mathf.Abs(1f - reads(tapX, at, depth) / Spec.TapNearX - a));
                            worst = Mathf.Max(worst, Mathf.Abs(1f - reads(tapY, at, depth) / Spec.TapNearY - b));
                        }
                    }
                }
                bool shaped = tapX.shapeType == VRC.Dynamics.ContactBase.ShapeType.Capsule && tapY.shapeType == VRC.Dynamics.ContactBase.ShapeType.Capsule &&
                    tapX.receiverType == VRC.Dynamics.ContactReceiver.ReceiverType.Proximity && tapY.receiverType == VRC.Dynamics.ContactReceiver.ReceiverType.Proximity;
                check("the two capsules of the image give the place of the pen: worst error " + F(worst * 100f) + " % of the image over 25 places", shaped && worst < 0.004f);
            }
            var tickClip = AssetDatabase.LoadAssetAtPath<AudioClip>(Spec.Generated + "/Audio/SND-VRCam-Tick.wav");
            check("the tick of the self-timer ends before the animator stops asking for it: " + F(tickClip.length) + " s of " + F(Spec.LampOn), tickClip.length < Spec.LampOn);

            Func<Vector3[], Bounds> around = points =>
            {
                var box = new Bounds(points[0], Vector3.zero);
                foreach (var point in points)
                {
                    box.Encapsulate(point);
                }
                return box;
            };
            var bodyBox = around(bodyPoints);
            var screenBox = around(screenPoints);
            var screenSize = screenBox.size;
            var bodySize = bodyBox.size;
            float frontX = Spec.BodySize.x;
            float frontY = Spec.BodySize.y;
            int triangles = phoneMesh.GetTriangles(0).Length / 3;
            check(
                "the body is a phone of " + F(bodySize.x * 1000f) + " x " + F(bodySize.y * 1000f) + " x " + F(bodySize.z * 1000f) + " mm with " + triangles + " triangles",
                Mathf.Abs(bodySize.x - frontX) < 0.002f && Mathf.Abs(bodySize.y - frontY) < 0.002f && bodySize.z < 0.02f && triangles <= 1000);
            float share = screenSize.x * screenSize.y / (frontX * frontY);
            check("the screen takes the front of the phone: " + F(screenSize.x * 1000f) + " x " + F(screenSize.y * 1000f) + " mm of " + F(frontX * 1000f) + " x " + F(frontY * 1000f) + " mm, " + F(share * 100f) + " %", share > 0.85f);
            check(
                "the image keeps the 3:2 shape of the sensor: " + F(Spec.ImageW / Spec.ScreenH) + ", and the screen is the one of the layout",
                Mathf.Abs(Spec.ImageW / Spec.ScreenH - 1.5f) < 0.001f && Mathf.Abs(screenSize.x * 1000f - Spec.ScreenW) < 0.01f && Mathf.Abs(screenSize.y * 1000f - Spec.ScreenH) < 0.01f);
            var local = screenBox.center;
            bool inside = Mathf.Abs(local.x) + screenSize.x * 0.5f <= frontX * 0.5f + 1.0e-5f && Mathf.Abs(local.y) + screenSize.y * 0.5f <= frontY * 0.5f + 1.0e-5f;
            check("the screen does not stick out of the front", inside);
            // Nothing of the body, such as a bezel, stands in front of the screen.
            check("nothing of the body covers the screen: body reaches z " + F(bodyBox.min.z * 1000f) + " mm, screen at " + F(local.z * 1000f) + " mm", bodyBox.min.z > local.z);
            check("the lens looks out of the island: " + F(Spec.LensFront.z * 1000f) + " mm, body up to " + F(bodyBox.max.z * 1000f) + " mm", Spec.LensFront.z > bodyBox.max.z - 1.0e-4f && Spec.LensFront.z < bodyBox.max.z + 0.003f);

            // ---- The controls, as the tip of the pen meets them on the glass ----
            // The tip touches the glass with its centre one radius in front of it.
            var touch = Find(prefab, Spec.Touch);
            float glass = local.z;
            float tipZ = glass - Spec.StylusTip;
            Func<string, VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver> get = name => touch.Find(name).GetComponent<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver>();
            // How far from its centre, along the glass, a control still answers;
            // negative if the tip cannot reach it.
            // A button or a tile is a column: a capsule along the lens axis.
            Func<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver, bool> isColumn = r =>
                r.shapeType == VRC.Dynamics.ContactBase.ShapeType.Capsule && Mathf.Abs((r.rotation * Vector3.up).z) > 0.999f;
            Func<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver, float, float> reachAt = (r, z) =>
            {
                float half = isColumn(r) ? r.height * 0.5f - r.radius : 0f;
                float depth = Mathf.Max(0f, Mathf.Abs(r.transform.localPosition.z - z) - half);
                float sum = r.radius + Spec.StylusTip;
                return depth >= sum ? -1f : Mathf.Sqrt(sum * sum - depth * depth);
            };
            var pads = new System.Collections.Generic.List<VRC.SDK3.Dynamics.Contact.Components.VRCContactReceiver>();
            for (int b = 0; b < Spec.Buttons; b++)
            {
                pads.Add(get("B" + b));
            }
            for (int t = 0; t < Spec.Tiles; t++)
            {
                pads.Add(get("Q" + t));
            }
            var gate = get("Gate");
            float least = float.MaxValue, most = 0f, hover = -1f, gap = float.MaxValue;
            foreach (var pad in pads)
            {
                float reach = reachAt(pad, tipZ);
                least = Mathf.Min(least, reach);
                most = Mathf.Max(most, reach);
                // 3 mm above the glass nothing answers.
                hover = Mathf.Max(hover, reachAt(pad, tipZ - 0.003f));
                foreach (var other in pads)
                {
                    if (other != pad)
                    {
                        Vector2 between = (Vector2)(other.transform.localPosition - pad.transform.localPosition);
                        gap = Mathf.Min(gap, between.magnitude - reach - reachAt(other, tipZ));
                    }
                }
                // The slider's track is a capsule along Y.
                Vector2 p = pad.transform.localPosition;
                Vector2 g = gate.transform.localPosition;
                float halfTrack = gate.height * 0.5f - gate.radius;
                float dy = Mathf.Max(0f, Mathf.Abs(p.y - g.y) - halfTrack);
                gap = Mathf.Min(gap, new Vector2(p.x - g.x, dy).magnitude - reach - reachAt(gate, tipZ));
            }
            check(
                "a control answers within " + F(least * 1000f) + " to " + F(most * 1000f) + " mm of its centre, and none with the tip 3 mm above the glass (" + F(hover * 1000f) + ")",
                least > 0.005f && most < 0.011f && hover < 0f && reachAt(gate, tipZ - 0.003f) < 0f);
            check("two controls never answer at once: " + F(gap * 1000f) + " mm between the nearest two", gap > 0.004f);
            bool behind = pads.Concat(new[] { gate }).All(r => r.transform.localPosition.z > glass);
            check("the centre of every control is behind the glass", behind && gate.shapeType == VRC.Dynamics.ContactBase.ShapeType.Capsule && Mathf.Abs(gate.height - (Spec.SliderLength + 2f * gate.radius)) < 1.0e-6f);

            // A finger goes through the phone. Each button and tile answers
            // from just before the glass to well behind the back of the body,
            // and inside the phone their columns still do not touch.
            // The plane the contacts are placed from (Spec.ScreenPoint).
            float pane = Spec.LcdCenter.z;
            float firstAt = float.MinValue, lastAt = float.MaxValue, apart = float.MaxValue;
            bool columns = true;
            foreach (var pad in pads)
            {
                columns &= isColumn(pad) && pad.receiverType == VRC.Dynamics.ContactReceiver.ReceiverType.Constant;
                float half = pad.height * 0.5f - pad.radius;
                // Depth of the centre of the tip, behind the glass, where the column starts and stops answering.
                firstAt = Mathf.Max(firstAt, pad.transform.localPosition.z - half - pad.radius - Spec.StylusTip - pane);
                lastAt = Mathf.Min(lastAt, pad.transform.localPosition.z + half + pad.radius + Spec.StylusTip - pane);
                foreach (var other in pads)
                {
                    if (other != pad)
                    {
                        Vector2 between = (Vector2)(other.transform.localPosition - pad.transform.localPosition);
                        apart = Mathf.Min(apart, between.magnitude - pad.radius - other.radius - 2f * Spec.StylusTip);
                    }
                }
            }
            float backOfBody = Spec.BodySize.z * 0.5f - pane;
            check(
                "every button and tile is a column along the lens axis: it answers from " + F((-firstAt - Spec.StylusTip) * 1000f) + " mm before the glass to " + F(lastAt * 1000f) + " mm behind it (the back of the body is at " + F(backOfBody * 1000f) + "), " + F(apart * 1000f) + " mm apart inside the phone",
                columns && Mathf.Abs(-firstAt - Spec.StylusTip - Spec.TouchLift) < 1.0e-5f && Mathf.Abs(lastAt - Spec.TouchDepth) < 1.0e-5f && lastAt > backOfBody + 0.03f && apart > 0.0002f);

            // How deep the tip is: one very large capsule far behind the
            // screen, along its long side. What it reads, by the formula of
            // the SDK (the distance from the surface of the tip to the axis
            // of the capsule, over its radius), has to be the depth of the
            // tip all over the screen, so that the limits the animator uses
            // mean the same everywhere.
            var depthSensor = get("Depth");
            Vector3 depthAxis = depthSensor.rotation * Vector3.up;
            float depthHalf = depthSensor.height * 0.5f - depthSensor.radius;
            Func<Vector2, float, float> depthRead = (mmOnScreen, behindGlass) =>
            {
                var tip = Spec.ScreenPoint(mmOnScreen, behindGlass);
                Vector3 centre = depthSensor.transform.localPosition;
                Vector3 nearest = centre + depthAxis * Mathf.Clamp(Vector3.Dot(tip - centre, depthAxis), -depthHalf, depthHalf);
                return Mathf.Clamp01(1f - ((tip - nearest).magnitude - Spec.StylusTip) / depthSensor.radius);
            };
            var corners = new[] { new Vector2(0f, 0f), new Vector2(Spec.ScreenW, 0f), new Vector2(0f, Spec.ScreenH), new Vector2(Spec.ScreenW, Spec.ScreenH), new Vector2(Spec.ScreenW, Spec.ScreenH) * 0.5f, Spec.ButtonCentre(0), Spec.ButtonCentre(3), Spec.TileCentre(4, 2) };
            float depthError = 0f;
            foreach (var corner in corners)
            {
                // Around the glass, where the limits are.
                foreach (float at in new[] { -0.025f, -0.010f, 0f, 0.002f, 0.006f, 0.02f })
                {
                    depthError = Mathf.Max(depthError, Mathf.Abs(depthRead(corner, at) - Spec.DepthAt(at)) * depthSensor.radius);
                }
            }
            float armAt = -(Spec.DepthFar * Spec.DepthRadius - Spec.DepthReach - Spec.StylusTip);
            float againAt = Spec.DepthFront * Spec.DepthRadius - Spec.DepthReach - Spec.StylusTip;
            float disarmAt = Spec.DepthBehind * Spec.DepthRadius - Spec.DepthReach - Spec.StylusTip;
            check(
                "the depth of the tip is read within " + F(depthError * 1000f) + " mm all over the screen, around the glass; armed " + F(armAt * 1000f) + " mm before the glass, again after a press up to " + F(againAt * 1000f) + " mm behind it, disarmed " + F(disarmAt * 1000f) + " mm behind it",
                depthSensor.receiverType == VRC.Dynamics.ContactReceiver.ReceiverType.Proximity && depthSensor.shapeType == VRC.Dynamics.ContactBase.ShapeType.Capsule &&
                Mathf.Abs(Mathf.Abs(depthAxis.x) - 1f) < 1.0e-5f && depthHalf * 2f > Spec.ScreenW * 0.001f && depthSensor.height < 6f &&
                Mathf.Abs(depthSensor.radius - Spec.DepthRadius) < 1.0e-6f && depthError < 0.001f &&
                // The tip leaves a column 5 mm before the glass: that has to arm again; and
                // what arms from nothing has to be further out than that.
                Spec.DepthAt(-Spec.TouchLift - Spec.StylusTip) < Spec.DepthFront && Spec.DepthFar < Spec.DepthAt(-Spec.TouchLift - Spec.StylusTip) && Spec.DepthFar > 0f &&
                Spec.DepthFront < Spec.DepthBehind && disarmAt < backOfBody);

            // Each button and tile is under its drawing.
            bool drawn = true;
            for (int b = 0; b < Spec.Buttons; b++)
            {
                Vector2 at = Spec.ButtonCentre(b);
                drawn &= ((Vector2)get("B" + b).transform.localPosition - new Vector2(at.x - Spec.ScreenW * 0.5f, at.y - Spec.ScreenH * 0.5f) * 0.001f).magnitude < 1.0e-6f;
                drawn &= at.x < Spec.PanelW * 0.5f;
            }
            for (int row = 0; row < Spec.TileRows; row++)
            {
                for (int column = 0; column < Spec.TileCols; column++)
                {
                    Vector2 at = Spec.TileCentre(column, row);
                    drawn &= ((Vector2)get("Q" + Spec.TileIndex(column, row)).transform.localPosition - new Vector2(at.x - Spec.ScreenW * 0.5f, at.y - Spec.ScreenH * 0.5f) * 0.001f).magnitude < 1.0e-6f;
                    drawn &= at.x > Spec.PanelW && at.x < Spec.PanelW + Spec.ImageW;
                }
            }
            check("buttons in the panel and tiles over the image, each under its drawing", drawn);

            // The slider: what each sphere reads with the tip on the track, by
            // the formula of the SDK (the distance from the surface of the
            // sender to the centre of the receiver, over the radius).
            foreach (string name in new[] { "SlideR", "SlideL" })
            {
                var sphere = get(name);
                float sign = name == "SlideR" ? 1f : -1f;
                float endY = ((name == "SlideR" ? Spec.SliderY1 : Spec.SliderY0) - Spec.ScreenH * 0.5f) * 0.001f;
                // `sunk`: how far behind the glass the centre of the tip is.
                Func<float, float, float> readAt = (along, sunk) =>
                {
                    var tip = new Vector3(gate.transform.localPosition.x, endY - sign * along, pane + sunk);
                    return 1f - ((tip - sphere.transform.localPosition).magnitude - Spec.StylusTip) / sphere.radius;
                };
                Func<float, float> read = along => readAt(along, Spec.SlideSink);
                check(
                    name + " reads " + F(read(0f)) + " at its end of the track and " + F(read(Spec.SliderLength)) + " at the other (" + F(Spec.SlideNear) + " and " + F(Spec.SlideFar) + " expected)",
                    sphere.receiverType == VRC.Dynamics.ContactReceiver.ReceiverType.Proximity &&
                    Mathf.Abs(read(0f) - Spec.SlideNear) < 1.0e-4f && Mathf.Abs(read(Spec.SliderLength) - Spec.SlideFar) < 1.0e-4f &&
                    Spec.SlideFar == 0f && Spec.SlideNear < 0.9f && Mathf.Abs(sphere.radius - Spec.SlideRadius) < 1.0e-6f);
                // The finger sinks into the phone while it slides. Each sphere
                // reads the half of the track that is far from it: how much
                // of track the reading moves with the tip on the glass, 15 mm
                // inside and as deep as the track still answers.
                float deepest = gate.transform.localPosition.z - pane + gate.radius + Spec.StylusTip;
                float onGlass = 0f, sunken = 0f, atDeepest = 0f;
                for (int part = 0; part <= 10; part++)
                {
                    float along = Spec.SliderLength * (0.5f + 0.05f * part);
                    onGlass = Mathf.Max(onGlass, Mathf.Abs(readAt(along, -Spec.StylusTip) - read(along)) * sphere.radius);
                    sunken = Mathf.Max(sunken, Mathf.Abs(readAt(along, 0.015f) - read(along)) * sphere.radius);
                    atDeepest = Mathf.Max(atDeepest, Mathf.Abs(readAt(along, deepest) - read(along)) * sphere.radius);
                }
                check(
                    name + ", with the finger sinking into the phone: the value moves " + F(onGlass * 1000f) + " mm of track on the glass, " + F(sunken * 1000f) + " mm at 15 mm inside and " + F(atDeepest * 1000f) + " mm at " + F(deepest * 1000f) + " mm, the deepest the track answers",
                    onGlass < 0.0005f && sunken < 0.0005f && atDeepest < 0.004f && deepest > 0.03f);
            }

            // Which side is up, for the slider. The sender stands above the
            // centre of the phone whatever the phone does, because its object
            // keeps the rotation of the root of the prop, and each capsule
            // says whether the sender is over its side. The phone is turned
            // here as the render test turns it, and the answers have to be
            // those of the camera: -1 is "no side", which keeps the last one.
            var levelObject = touch.Find("Level");
            var levelSender = levelObject.Find("Up").GetComponent<VRC.SDK3.Dynamics.Contact.Components.VRCContactSender>();
            var levelConstraint = levelObject.GetComponent<VRCAimConstraint>();
            var horizonObject = touch.Find("Horizon");
            var horizonConstraint = horizonObject.GetComponent<VRCAimConstraint>();
            var foreObject = touch.Find("Fore");
            var sideObject = horizonObject.Find("Side");
            Func<VRCAimConstraint, Transform, bool> aimsUp = (aim, source) =>
                aim != null && aim.Sources.Count == 1 && aim.Sources[0].SourceTransform == source && Mathf.Abs(aim.Sources[0].Weight - 1f) < 1.0e-6f &&
                aim.IsActive && aim.Locked && Mathf.Abs(aim.GlobalWeight - 1f) < 1.0e-6f &&
                aim.AimAxis == Vector3.forward && aim.UpAxis == Vector3.up && aim.WorldUp == VRC.Dynamics.VRCConstraintBase.WorldUpType.SceneUp &&
                aim.RotationAtRest == Vector3.zero && aim.RotationOffset == Vector3.zero;
            check(
                "the level looks for the top of the world, not of the avatar: two aim constraints with the up of the scene, the first at the lens axis and the second at the horizontal the first one finds",
                aimsUp(horizonConstraint, foreObject) && aimsUp(levelConstraint, sideObject) &&
                (foreObject.localPosition - Vector3.forward * Spec.LevelArm).magnitude < 1.0e-6f && (sideObject.localPosition - Vector3.right * Spec.LevelArm).magnitude < 1.0e-6f &&
                horizonObject.localPosition == Vector3.zero && levelObject.localPosition == Vector3.zero &&
                levelObject.GetComponent<VRCRotationConstraint>() == null && prefab.GetComponentsInChildren<VRCAimConstraint>(true).Length == 2);
            var sides = Spec.LevelSides.Select(get).ToArray();
            Func<Quaternion, int> sideUp = phone =>
            {
                Vector3 at = Quaternion.Inverse(phone) * (Vector3.up * levelSender.transform.localPosition.magnitude);
                int found = -1, count = 0;
                for (int s = 0; s < sides.Length; s++)
                {
                    Vector3 centre = sides[s].transform.localPosition;
                    Vector3 axis = sides[s].rotation * Vector3.up;
                    float half = sides[s].height * 0.5f - sides[s].radius;
                    Vector3 nearest = centre + axis * Mathf.Clamp(Vector3.Dot(at - centre, axis), -half, half);
                    if ((at - nearest).magnitude < sides[s].radius + levelSender.radius)
                    {
                        found = s;
                        count++;
                    }
                }
                return count > 1 ? -2 : found;
            };
            check(
                "the sender of the level is " + F(levelSender.transform.localPosition.y * 1000f) + " mm above the centre, and each side has its capsule",
                levelSender.localOnly &&
                levels.Length == Spec.LevelSides.Length && ups.Length == 1 && ups[0] == levelSender && Spec.LevelTag != Spec.StylusTag && Spec.LevelTag != Spec.HandTag &&
                sides.All(s => s.localOnly && s.allowSelf && !s.allowOthers && s.shapeType == VRC.Dynamics.ContactBase.ShapeType.Capsule &&
                    s.receiverType == VRC.Dynamics.ContactReceiver.ReceiverType.Constant && s.collisionTags.Count == 1 && s.collisionTags[0] == Spec.LevelTag && s.parameter == Spec.T(s.name)) &&
                levelSender.collisionTags.Count == 1 && levelSender.collisionTags[0] == Spec.LevelTag && (levelSender.transform.localPosition - Vector3.up * Spec.LevelArm).magnitude < 1.0e-6f);
            var levelNames = new[]
            {
                "lying down", "30 degrees to one side", "40 degrees, between two sides", "60 degrees", "standing up, the free end up", "upside down",
                "standing up, the end of the hand up", "lens towards the floor", "lens towards the sky", "lens 45 degrees down, lying down", "lens 45 degrees down, standing up",
            };
            var levelPoses = new[]
            {
                Quaternion.identity, Quaternion.Euler(0f, 0f, -30f), Quaternion.Euler(0f, 0f, -40f), Quaternion.Euler(0f, 0f, -60f), Quaternion.Euler(0f, 0f, -90f), Quaternion.Euler(0f, 0f, 180f),
                Quaternion.Euler(0f, 0f, 90f), Quaternion.Euler(80f, 0f, 0f), Quaternion.Euler(-80f, 0f, 0f), Quaternion.Euler(45f, 0f, 0f), Quaternion.Euler(45f, 0f, 0f) * Quaternion.Euler(0f, 0f, -90f),
            };
            var levelExpected = new[] { 0, 0, -1, 1, 1, 2, 3, -1, -1, 0, 1 };
            for (int n = 0; n < levelNames.Length; n++)
            {
                int found = sideUp(levelPoses[n]);
                check(
                    "side up, " + levelNames[n] + ": " + (found < 0 ? (found == -1 ? "none" : "several") : Spec.LevelSides[found]) + " (expected " + (levelExpected[n] < 0 ? "none" : Spec.LevelSides[levelExpected[n]]) + ")",
                    found == levelExpected[n]);
            }

            if (failures > 0)
            {
                throw new Exception("The body is not as expected.");
            }
        }

        // ---- Holding, with the solver of the SDK ----------------------------------
        // The animator only writes values of the constraint of the phone; what
        // they do is the SDK's. In the editor nothing steps its constraints
        // outside play mode, so its solver is stepped here by hand.
        static void HoldTest()
        {
            Log("---- holding ----");
            int failures = 0;
            Action<string, bool> check = (what, ok) =>
            {
                Log((ok ? "ok    " : "WRONG ") + what);
                if (!ok)
                {
                    failures++;
                }
            };
            GameObject root;
            NewSceneWithProp(out root);
            var anchorR = Find(root, Spec.AnchorR);
            var anchorL = Find(root, Spec.AnchorL);
            var mount = Find(root, Spec.Mount);
            var rig = Find(root, Spec.Rig);
            rig.gameObject.SetActive(true);
            var hand = mount.GetComponent<VRCParentConstraint>();
            var hold = rig.GetComponent<VRCParentConstraint>();

            var assembly = typeof(VRC.Dynamics.VRCConstraintSource).Assembly;
            var manager = assembly.GetType("VRC.Dynamics.VRCConstraintManager");
            var scheduler = assembly.GetType("VRC.Dynamics.VRCDynamicsScheduler");
            const BindingFlags flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;
            var inEditMode = manager == null ? null : manager.GetProperty("CanExecuteConstraintJobsInEditMode", flags);
            var register = manager == null ? null : manager.GetMethod("RegisterConstraint", flags);
            var unregister = manager == null ? null : manager.GetMethod("UnregisterConstraint", flags);
            var update = scheduler == null ? null : scheduler.GetMethod("UpdateConstraints", flags);
            var finalize = scheduler == null ? null : scheduler.GetMethod("FinalizeJob", flags);
            if (inEditMode == null || register == null || unregister == null || update == null || finalize == null)
            {
                throw new Exception("This version of the SDK does not have what the test steps its constraints with.");
            }
            Action step = () =>
            {
                hand.ApplyConfigurationChanges();
                hold.ApplyConfigurationChanges();
                update.Invoke(null, new object[] { true });
                finalize.Invoke(null, null);
            };
            Func<Vector3, Vector3, bool> same = (a, b) => (a - b).magnitude < 1.0e-4f;
            Func<Transform, Transform, bool> together = (a, b) => same(a.position, b.position) && Quaternion.Angle(a.rotation, b.rotation) < 0.02f;
            Func<Vector3, string> mm = v => "(" + F(Mathf.Round(v.x * 1000f)) + ", " + F(Mathf.Round(v.y * 1000f)) + ", " + F(Mathf.Round(v.z * 1000f)) + ") mm";

            object before = inEditMode.GetValue(null);
            inEditMode.SetValue(null, true);
            var levelRegistered = new object[0];
            register.Invoke(null, new object[] { hand });
            register.Invoke(null, new object[] { hold });
            try
            {
                var home = anchorR.position;
                anchorL.position = home + new Vector3(-0.5f, 0f, 0f);

                anchorR.position = home + new Vector3(0.3f, 0.1f, 0f);
                anchorR.rotation = Quaternion.Euler(10f, 40f, 0f);
                step();
                check("in the hand, the phone is on its mount: " + mm(rig.position - anchorR.position), together(rig, anchorR) && together(mount, anchorR));

                // Let go: frozen in the world.
                var leftAt = rig.position;
                var leftTurned = rig.rotation;
                hold.FreezeToWorld = true;
                step();
                anchorR.position = home + new Vector3(0.6f, -0.2f, 0.3f);
                anchorR.rotation = Quaternion.Euler(-30f, 0f, 20f);
                step();
                check("let go: the hand moves " + mm(anchorR.position - leftAt) + " and the phone stays, " + mm(rig.position - leftAt), same(rig.position, leftAt) && Quaternion.Angle(rig.rotation, leftTurned) < 0.02f && together(mount, anchorR));

                hold.FreezeToWorld = false;
                step();
                check("taken at the standard grip: on its mount again: " + mm(rig.position - anchorR.position), together(rig, anchorR));

                // Taken as it is: the animator raises the weight to 1 while the
                // phone is still frozen and then stops freezing it; the
                // constraint takes its offset again at that moment (it is set
                // so in the prefab), so the phone does not move.
                check("the constraint of the prefab takes its offset again when it stops being frozen", hold.RebakeOffsetsWhenUnfrozen);
                hold.FreezeToWorld = true;
                step();
                var freeAt = rig.position;
                var freeTurned = rig.rotation;
                anchorR.position = home + new Vector3(0.2f, 0.3f, -0.1f);
                anchorR.rotation = Quaternion.Euler(0f, 90f, 45f);
                step();
                hold.GlobalWeight = 1f;
                step();
                check("let go and the weight raised while frozen: the phone does not move: " + mm(rig.position - freeAt), same(rig.position, freeAt) && Quaternion.Angle(rig.rotation, freeTurned) < 0.05f);
                hold.FreezeToWorld = false;
                step();
                check("taken where it was, crooked: the phone does not jump: " + mm(rig.position - freeAt) + ", " + mm(rig.position - anchorR.position) + " from the mount",
                    same(rig.position, freeAt) && Quaternion.Angle(rig.rotation, freeTurned) < 0.05f && !same(rig.position, anchorR.position));
                var offset = anchorR.InverseTransformPoint(rig.position);
                var turn = Quaternion.Inverse(anchorR.rotation) * rig.rotation;
                anchorR.position += new Vector3(0.25f, 0f, 0.1f);
                anchorR.rotation = Quaternion.Euler(20f, -30f, 0f);
                step();
                check("then it follows the hand as it was taken: " + mm(anchorR.InverseTransformPoint(rig.position) - offset),
                    same(anchorR.InverseTransformPoint(rig.position), offset) && Quaternion.Angle(Quaternion.Inverse(anchorR.rotation) * rig.rotation, turn) < 0.05f);

                // Let go and taken again from another side: the new grip is the one kept.
                hold.FreezeToWorld = true;
                step();
                var secondAt = rig.position;
                var secondTurned = rig.rotation;
                anchorR.position += new Vector3(-0.4f, 0.2f, 0f);
                anchorR.rotation = Quaternion.Euler(-50f, 10f, 80f);
                step();
                hold.FreezeToWorld = false;
                step();
                check("let go and taken again from another side: it does not jump either: " + mm(rig.position - secondAt), same(rig.position, secondAt) && Quaternion.Angle(rig.rotation, secondTurned) < 0.05f);

                // For the others both values can arrive in the same frame.
                hold.GlobalWeight = 0f;
                step();
                check("back to the standard grip (weight 0): on its mount: " + mm(rig.position - anchorR.position), together(rig, anchorR));
                hold.FreezeToWorld = true;
                step();
                var thirdAt = rig.position;
                var thirdTurned = rig.rotation;
                anchorR.position += new Vector3(0.15f, -0.25f, 0.2f);
                anchorR.rotation = Quaternion.Euler(15f, 140f, -60f);
                step();
                hold.GlobalWeight = 1f;
                hold.FreezeToWorld = false;
                step();
                bool sameFrame = same(rig.position, thirdAt) && Quaternion.Angle(rig.rotation, thirdTurned) < 0.05f;
                Log((sameFrame ? "ok    " : "note  ") + "weight raised and unfrozen in the same step, as another client may see it: " + (sameFrame ? "the phone does not jump" : "the phone moves " + mm(rig.position - thirdAt)));

                // Called back from the menu, or turned on again: the standard grip.
                hold.FreezeToWorld = true;
                step();
                anchorR.position += new Vector3(-0.4f, 0.2f, 0f);
                step();
                hold.GlobalWeight = 0f;
                hold.FreezeToWorld = false;
                step();
                check("called back from the menu: at the standard grip, on its mount: " + mm(rig.position - anchorR.position), together(rig, anchorR));
                // Taken as it is once more, for what follows.
                hold.FreezeToWorld = true;
                step();
                anchorR.position += new Vector3(0.1f, 0.1f, 0.05f);
                anchorR.rotation = Quaternion.Euler(0f, 30f, 20f);
                step();
                hold.GlobalWeight = 1f;
                step();
                hold.FreezeToWorld = false;
                step();
                offset = anchorR.InverseTransformPoint(rig.position);

                // Left-handed: the mount jumps to the other hand and the phone
                // goes with it in the same step, whatever the grip.
                hand.GlobalWeight = 1f;
                step();
                check("left-handed, free grip: mount in the left hand and the phone with it, in one step: " + mm(mount.InverseTransformPoint(rig.position) - offset),
                    together(mount, anchorL) && same(mount.InverseTransformPoint(rig.position), offset));
                anchorL.position += new Vector3(0f, 0.2f, 0.1f);
                step();
                check("left-handed, free grip: it follows the left hand in one step: " + mm(mount.InverseTransformPoint(rig.position) - offset),
                    together(mount, anchorL) && same(mount.InverseTransformPoint(rig.position), offset));
                hold.GlobalWeight = 0f;
                step();
                check("left-handed, standard grip: on its mount: " + mm(rig.position - anchorL.position), together(rig, anchorL));
                hand.GlobalWeight = 0f;
                step();
                check("right-handed again: " + mm(rig.position - anchorR.position), together(rig, anchorR));

                // ---- The pen ----
                // One for the two hands: it is on the left index, and its
                // constraint takes it to the right one.
                var penAt = Find(root, Spec.Pen);
                var penLink = penAt.GetComponent<VRCParentConstraint>();
                var indexL = Find(root, Spec.StylusL);
                var indexR = Find(root, Spec.StylusR);
                penAt.gameObject.SetActive(true);
                register.Invoke(null, new object[] { penLink });
                levelRegistered = new object[] { penLink };
                indexL.position = home + new Vector3(-0.4f, 0.05f, 0.1f);
                indexL.rotation = Quaternion.Euler(0f, 20f, 0f);
                indexR.position = home + new Vector3(0.4f, -0.05f, 0.2f);
                indexR.rotation = Quaternion.Euler(30f, -50f, 10f);
                penLink.ApplyConfigurationChanges();
                step();
                check("the pen is on the left index: " + mm(penAt.position - indexL.position), together(penAt, indexL) && penAt.parent == indexL);
                penLink.GlobalWeight = 1f;
                penLink.ApplyConfigurationChanges();
                step();
                check("left-handed: the pen is on the right index, in one step: " + mm(penAt.position - indexR.position), together(penAt, indexR));
                indexR.position += new Vector3(0.05f, 0.2f, -0.1f);
                indexR.rotation = Quaternion.Euler(-20f, 15f, 80f);
                step();
                check("left-handed: it follows the right index: " + mm(penAt.position - indexR.position), together(penAt, indexR));
                penLink.GlobalWeight = 0f;
                penLink.ApplyConfigurationChanges();
                step();
                check("right-handed again: the pen is back on the left index: " + mm(penAt.position - indexL.position), together(penAt, indexL));

                // ---- Which way is up: the level ----
                // Its sender has to stand over the centre of the phone along
                // the Y of the world, not along the one of the avatar: here
                // the avatar itself is tilted, as on a seat that leans, and
                // the phone is turned every way, left in the air included.
                Find(root, Spec.Local).gameObject.SetActive(true);
                Find(root, Spec.Touch).gameObject.SetActive(true);
                var horizon =Find(root, Spec.LevelHorizon).GetComponent<VRCAimConstraint>();
                var level = Find(root, Spec.Level).GetComponent<VRCAimConstraint>();
                var centre = Find(root, Spec.Touch);
                var above = Find(root, Spec.Level + "/Up");
                register.Invoke(null, new object[] { horizon });
                register.Invoke(null, new object[] { level });
                levelRegistered = new object[] { level, horizon, penLink };
                horizon.ApplyConfigurationChanges();
                level.ApplyConfigurationChanges();
                Func<string> arm = () =>
                {
                    Vector3 to = above.position - centre.position;
                    return F(Vector3.Angle(to, Vector3.up)) + "° from the top of the world, " + F(to.magnitude * 1000f) + " mm";
                };
                Func<bool> upright = () =>
                {
                    Vector3 to = above.position - centre.position;
                    return Vector3.Angle(to, Vector3.up) < 0.05f && Mathf.Abs(to.magnitude - Spec.LevelArm) < 1.0e-5f;
                };
                var avatars = new[] { Quaternion.identity, Quaternion.Euler(0f, 70f, 0f), Quaternion.Euler(0f, 0f, 40f), Quaternion.Euler(90f, 20f, 0f), Quaternion.Euler(-35f, 110f, 160f) };
                var avatarNames = new[] { "avatar upright", "avatar turned 70 degrees", "avatar leaning 40 degrees", "avatar lying down", "avatar almost upside down" };
                var hands = new[]
                {
                    Quaternion.identity, Quaternion.Euler(0f, 0f, 90f), Quaternion.Euler(0f, 0f, -90f), Quaternion.Euler(0f, 0f, 180f), Quaternion.Euler(30f, 50f, 20f),
                    Quaternion.Euler(-60f, 200f, -75f), Quaternion.Euler(65f, 0f, 0f), Quaternion.Euler(-88f, 0f, 0f),
                };
                for (int a = 0; a < avatars.Length; a++)
                {
                    root.transform.rotation = avatars[a];
                    bool all = true;
                    string worst = string.Empty;
                    float worstAngle = -1f;
                    foreach (var turned in hands)
                    {
                        // The hand in the world, whatever the avatar does.
                        anchorR.rotation = turned;
                        step();
                        float angle = Vector3.Angle(above.position - centre.position, Vector3.up);
                        all &= upright();
                        if (angle > worstAngle)
                        {
                            worstAngle = angle;
                            worst = arm();
                        }
                    }
                    check("level, " + avatarNames[a] + ", the phone turned " + hands.Length + " ways: its sender stays over the centre (worst " + worst + ")", all);
                }
                // The avatar leaning and the phone as the avatar holds it: the
                // sender is over the side that is up in the world, which is
                // not the one that is "up" for the avatar.
                root.transform.rotation = Quaternion.Euler(0f, 0f, -90f);
                anchorR.localRotation = Quaternion.identity;
                step();
                Vector3 seen = centre.InverseTransformPoint(above.position);
                check("avatar on its side holding the phone as always: for the phone, up is towards " + mm(seen) + " (its free end, not its top)", upright() && seen.x < -Spec.LevelArm * 0.99f);
                // Lens straight up and straight down: no side is up; the
                // sender is still over the centre, on the lens axis.
                root.transform.rotation = Quaternion.identity;
                foreach (float pitch in new[] { -90f, 90f })
                {
                    anchorR.rotation = Quaternion.Euler(pitch, 0f, 0f);
                    step();
                    check("lens straight " + (pitch < 0f ? "up" : "down") + ": " + arm(), upright());
                }
                // Left on the tripod: the phone does not move, and neither does its level.
                anchorR.rotation = Quaternion.Euler(20f, 30f, -90f);
                step();
                hold.FreezeToWorld = true;
                step();
                root.transform.rotation = Quaternion.Euler(50f, 0f, 30f);
                anchorR.position += new Vector3(0.3f, 0.2f, 0.1f);
                step();
                seen = centre.InverseTransformPoint(above.position);
                check("left in the air standing up, and the avatar goes away and leans: " + arm() + ", up is towards " + mm(seen), upright() && Mathf.Abs(seen.x) > Spec.LevelArm * 0.8f);
                hold.FreezeToWorld = false;
                root.transform.rotation = Quaternion.identity;
                step();
            }
            finally
            {
                foreach (var constraint in levelRegistered)
                {
                    unregister.Invoke(null, new object[] { constraint });
                }
                unregister.Invoke(null, new object[] { hold });
                unregister.Invoke(null, new object[] { hand });
                inEditMode.SetValue(null, before);
            }
            Log("holding: " + failures + " failures");
            if (failures > 0)
            {
                throw new Exception("The constraints do not hold the phone as expected.");
            }
        }

        // ---- What the SDK measures ----------------------------------------------
        static void StatsTest()
        {
            GameObject root;
            NewSceneWithProp(out root);
            var parameters = AssetDatabase.LoadAssetAtPath<VRCExpressionParameters>(Spec.Generated + "/Expressions/VRCam Parameters.asset");
            Log("parameters: " + parameters.parameters.Length + ", synced cost " + parameters.CalcTotalCost() + " bits");

            var statsType = typeof(VRC.SDKBase.Validation.Performance.Stats.AvatarPerformanceStats);
            object stats;
            try
            {
                stats = Activator.CreateInstance(statsType, new object[] { false });
            }
            catch (MissingMethodException)
            {
                stats = Activator.CreateInstance(statsType);
            }
            var typed = (VRC.SDKBase.Validation.Performance.Stats.AvatarPerformanceStats)stats;
            VRC.SDKBase.Validation.Performance.AvatarPerformance.CalculatePerformanceStats("VRCam", root, typed, false);
            Log("performance of the prop alone: meshes " + typed.meshCount + ", materials " + typed.materialCount + ", audio " + typed.audioSourceCount +
                ", contacts " + typed.contactCount + ", constraints " + typed.constraintsCount + ", polygons " + typed.polyCount +
                ", textures " + typed.textureMegabytes + " MB, size " + typed.aabb);

            // Video memory of the textures the prop draws on, for whoever
            // carries it: the ones that are always drawn, the held capture
            // of the sensor in use and, from the first photo on, the rest of
            // the textures of the capture of that size.
            var targets = AssetDatabase.FindAssets("t:RenderTexture", new[] { Spec.Generated })
                .Select(guid => AssetDatabase.LoadAssetAtPath<RenderTexture>(AssetDatabase.GUIDToAssetPath(guid))).ToArray();
            var ofSensor = new System.Text.RegularExpressions.Regex(@"^RT-VRCam-S(\d)-(\w+)$");
            Func<Func<RenderTexture, bool>, double[]> total = which =>
            {
                var sizes = targets.Where(which).Select(Megabytes).ToArray();
                return new[] { sizes.Sum(s => s[0]), sizes.Sum(s => s[1]) };
            };
            Func<double[], string> both = mb => mb[0].ToString("0.0", CultureInfo.InvariantCulture) + " MB (by its sizes, " + mb[1].ToString("0.0", CultureInfo.InvariantCulture) + ")";
            var always = total(texture => !ofSensor.IsMatch(texture.name));
            Log("video memory, by Unity's account: " + targets.Length + " textures; always drawn (state, motion and the live view of " + Spec.ViewSize.x + " x " + Spec.ViewSize.y + "), " + both(always));
            for (int n = 1; n <= Spec.Sensors.Length; n++)
            {
                string digit = n.ToString(CultureInfo.InvariantCulture);
                var held = total(texture => ofSensor.IsMatch(texture.name) && ofSensor.Match(texture.name).Groups[1].Value == digit && ofSensor.Match(texture.name).Groups[2].Value == "Raw");
                var capture = total(texture => ofSensor.IsMatch(texture.name) && ofSensor.Match(texture.name).Groups[1].Value == digit && ofSensor.Match(texture.name).Groups[2].Value != "Raw");
                Log("video memory, sensor " + n + " (" + Spec.SensorLabel(n) + "): held capture " + both(held) + "; the rest of the capture, from the first photo on, " + both(capture)
                    + "; in all " + (always[0] + held[0]).ToString("0", CultureInfo.InvariantCulture) + " MB before the first photo and " + (always[0] + held[0] + capture[0]).ToString("0", CultureInfo.InvariantCulture) + " MB after it");
            }
        }
    }
}
