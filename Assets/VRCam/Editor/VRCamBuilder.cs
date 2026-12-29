using System.Collections.Generic;
using System.IO;
using com.vrcfury.api;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;
using VRC.Dynamics;
using VRC.SDK3.Avatars.Components;
using VRC.SDK3.Avatars.ScriptableObjects;
using VRC.SDK3.Dynamics.Constraint.Components;
using VRC.SDK3.Dynamics.Contact.Components;

namespace VRCam.EditorTools
{
    // Generates everything the prop needs besides the shaders and the model of
    // the phone: processing textures, materials, meshes, sounds, animator,
    // menus and the prefab.
    //
    // It can be run again: the files are rewritten in place and keep their
    // identifier, so an avatar that already uses the prefab does not lose its
    // references.
    public static class VRCamBuilder
    {
        const string RenderTexturesFolder = Spec.Generated + "/RenderTextures";
        const string MaterialsFolder = Spec.Generated + "/Materials";
        const string MeshesFolder = Spec.Generated + "/Meshes";
        const string TexturesFolder = Spec.Generated + "/Textures";
        const string AudioFolder = Spec.Generated + "/Audio";
        const string AnimatorFolder = Spec.Generated + "/Animator";

        [MenuItem("Tools/VRCam/Rebuild prefab", priority = 100)]
        public static void BuildFromMenu()
        {
            Build();
            EditorUtility.DisplayDialog("VRCam", "Prefab rebuilt at " + Spec.PrefabPath, "OK");
        }

        // Entry point to run without a window (-executeMethod).
        public static void BuildBatch()
        {
            Build();
        }

        // Files of earlier versions: from when there was a single sensor, from
        // when the menu had a single language, from when the body had touch
        // buttons, from when the lamp of the self-timer was an object of its
        // own, and from when the screen was one too.
        static readonly string[] Obsolete =
        {
            AudioFolder + "/SND-VRCam-Click.wav",
            RenderTexturesFolder + "/RT-VRCam-Scene.renderTexture",
            RenderTexturesFolder + "/RT-VRCam-Depth.renderTexture",
            RenderTexturesFolder + "/RT-VRCam-Dof.renderTexture",
            RenderTexturesFolder + "/RT-VRCam-Accum.renderTexture",
            RenderTexturesFolder + "/RT-VRCam-Raw.renderTexture",
            MaterialsFolder + "/MAT-VRCam-Pipeline.mat",
            MaterialsFolder + "/MAT-VRCam-LCD.mat",
            MaterialsFolder + "/MAT-VRCam-Lamp.mat",
            MeshesFolder + "/GEO-VRCam-Lamp.asset",
            MeshesFolder + "/GEO-VRCam-LCD.asset",
            VRCamExpressions.Folder + "/VRCam Menu.asset",
            VRCamExpressions.Folder + "/VRCam Menu Mode.asset",
            VRCamExpressions.Folder + "/VRCam Menu Exposure.asset",
            VRCamExpressions.Folder + "/VRCam Menu Focus.asset",
            VRCamExpressions.Folder + "/VRCam Menu Sensor.asset",
            VRCamExpressions.Folder + "/VRCam Menu Settings.asset",
        };

        static void RemoveObsolete()
        {
            foreach (string path in Obsolete)
            {
                if (File.Exists(path))
                {
                    AssetDatabase.DeleteAsset(path);
                }
            }
        }

        // ---- Files ---------------------------------------------------------
        static void EnsureFolder(string path)
        {
            if (AssetDatabase.IsValidFolder(path))
            {
                return;
            }
            string parent = Path.GetDirectoryName(path).Replace('\\', '/');
            EnsureFolder(parent);
            AssetDatabase.CreateFolder(parent, Path.GetFileName(path));
        }

        // Saves `fresh` at `path`. If the file already exists it is rewritten without changing its identifier.
        internal static T Save<T>(T fresh, string path) where T : Object
        {
            EnsureFolder(Path.GetDirectoryName(path).Replace('\\', '/'));
            var existing = AssetDatabase.LoadAssetAtPath<T>(path);
            if (existing == null)
            {
                AssetDatabase.CreateAsset(fresh, path);
                return fresh;
            }
            string name = existing.name;
            EditorUtility.CopySerialized(fresh, existing);
            existing.name = name;
            Object.DestroyImmediate(fresh);
            EditorUtility.SetDirty(existing);
            return existing;
        }

        static T Import<T>(string path, byte[] bytes) where T : Object
        {
            EnsureFolder(Path.GetDirectoryName(path).Replace('\\', '/'));
            File.WriteAllBytes(path, bytes);
            AssetDatabase.ImportAsset(path, ImportAssetOptions.ForceUpdate);
            // VRChat's SDK does not let an avatar be uploaded with a sound that
            // is decompressed on load and not loaded in the background.
            var audio = AssetImporter.GetAtPath(path) as AudioImporter;
            if (audio != null && !audio.loadInBackground)
            {
                audio.loadInBackground = true;
                audio.SaveAndReimport();
            }
            return AssetDatabase.LoadAssetAtPath<T>(path);
        }

        // ---- Processing textures -------------------------------------------
        // Textures of the size of one sensor, for the capture: they are drawn
        // only while the shutter is open. `Number` goes from 1 to Spec.Sensors.Length.
        internal sealed class SensorSet
        {
            public int Number, Width, Height;
            public RenderTexture Scene, Depth, Tile, Dof, Accum, Raw;
            public Material Pipeline, Lcd;
        }

        // The camera has a single state, shared by every sensor: changing the
        // size loses neither the focus nor the exposure.
        //
        // The same goes for what follows the motion while the shutter is open
        // (see VRCamMotion.cginc): it works on a small image, whatever the size.
        //
        // And for the live view (see Spec, "Live view and capture"): what the
        // screen shows, and what the focus and the light meter read, is drawn
        // at one small size whatever the sensor.
        sealed class Shared
        {
            public RenderTexture StateA, StateB;
            public RenderTexture Now, Prev, Flow, Path;
            public RenderTexture Scene, Depth, Tile, Dof;
        }

        static void WholeBlocks(string what, int width, int height)
        {
            if (width % Spec.BlurTile != 0 || height % Spec.BlurTile != 0)
            {
                throw new System.InvalidOperationException(what + " is not made of whole blocks of " + Spec.BlurTile + " pixels.");
            }
        }

        // The four textures a lens image is made of, at any size. The scene is
        // in linear HDR; its mipmaps serve the light meter and the blur. The
        // third one keeps the largest defocus blur in each block of the image:
        // one number per block, read as it is.
        static void LensTargets(string prefix, int width, int height, int samples, int blurDivide, out RenderTexture scene, out RenderTexture depth, out RenderTexture tile, out RenderTexture dof)
        {
            scene = Target(prefix + "Scene", width, height, RenderTextureFormat.ARGBHalf, 24, FilterMode.Trilinear, true, samples);
            depth = Target(prefix + "Depth", width, height, RenderTextureFormat.Depth, 24, FilterMode.Point, false, 1);
            tile = Target(prefix + "Tile", width / Spec.BlurTile, height / Spec.BlurTile, RenderTextureFormat.RFloat, 0, FilterMode.Point, false, 1);
            dof = Target(prefix + "Dof", width / blurDivide, height / blurDivide, RenderTextureFormat.ARGBHalf, 0, FilterMode.Bilinear, false, 1);
        }

        static RenderTexture Target(string name, int width, int height, RenderTextureFormat format, int depthBits, FilterMode filter, bool mips, int samples)
        {
            var descriptor = new RenderTextureDescriptor(width, height, format, depthBits)
            {
                msaaSamples = samples,
                useMipMap = mips,
                autoGenerateMips = mips,
                sRGB = false,
            };
            var texture = new RenderTexture(descriptor)
            {
                filterMode = filter,
                wrapMode = TextureWrapMode.Clamp,
                anisoLevel = 0,
            };
            return Save(texture, RenderTexturesFolder + "/" + name + ".renderTexture");
        }

        static Shared MakeShared()
        {
            var shared = new Shared
            {
                StateA = Target("RT-VRCam-StateA", Spec.StateWidth, 1, RenderTextureFormat.ARGBFloat, 0, FilterMode.Point, false, 1),
                StateB = Target("RT-VRCam-StateB", Spec.StateWidth, 1, RenderTextureFormat.ARGBFloat, 0, FilterMode.Point, false, 1),
            };
            // This frame and the previous one, small: color and distance.
            // Their third level has one texel per block of the other two.
            int smallHeight = Spec.PrevWidth * Spec.FlowHeight / Spec.FlowWidth;
            shared.Now = Target("RT-VRCam-Now", Spec.PrevWidth, smallHeight, RenderTextureFormat.ARGBHalf, 0, FilterMode.Trilinear, true, 1);
            shared.Prev = Target("RT-VRCam-Prev", Spec.PrevWidth, smallHeight, RenderTextureFormat.ARGBHalf, 0, FilterMode.Trilinear, true, 1);
            // One texel per block, read as it is: a displacement must not blend with its neighbour's.
            shared.Flow = Target("RT-VRCam-Flow", Spec.FlowWidth, Spec.FlowHeight, RenderTextureFormat.ARGBHalf, 0, FilterMode.Point, false, 1);
            shared.Path = Target("RT-VRCam-Path", Spec.FlowWidth, Spec.FlowHeight, RenderTextureFormat.ARGBHalf, 0, FilterMode.Point, false, 1);
            WholeBlocks("The live view", Spec.ViewSize.x, Spec.ViewSize.y);
            LensTargets("RT-VRCam-View-", Spec.ViewSize.x, Spec.ViewSize.y, Spec.ViewSamples, Spec.ViewBlurDivide, out shared.Scene, out shared.Depth, out shared.Tile, out shared.Dof);
            return shared;
        }

        static SensorSet MakeSensor(int number, Shared shared)
        {
            int width = Spec.Sensors[number - 1].x;
            int height = Spec.Sensors[number - 1].y;
            WholeBlocks("The sensor " + number, width, height);
            string prefix = "RT-VRCam-S" + number + "-";
            var set = new SensorSet
            {
                Number = number,
                Width = width,
                Height = height,
                // 32 bits per channel: the sum of frames loses no precision.
                Accum = Target(prefix + "Accum", width, height, RenderTextureFormat.ARGBFloat, 0, FilterMode.Point, false, 1),
                // The capture, in the 16 bits per channel that go out to the
                // companion app: half the memory of 32-bit floats and the same
                // data. The page reading takes each texel by its index, so the
                // filter only affects what is shown.
                Raw = Target(prefix + "Raw", width, height, RenderTextureFormat.ARGB64, 0, FilterMode.Bilinear, false, 1),
            };
            LensTargets(prefix, width, height, Spec.ShotSamples, Spec.ShotBlurDivide, out set.Scene, out set.Depth, out set.Tile, out set.Dof);

            var pipeline = new Material(AssetDatabase.LoadAssetAtPath<Shader>(Spec.Shaders + "/VRCamPipeline.shader"));
            BindTargets(pipeline, set, shared);
            pipeline.SetTexture("_VRCamBlurTile", shared.Tile);
            pipeline.SetTexture("_VRCamShotScene", set.Scene);
            pipeline.SetTexture("_VRCamShotDepth", set.Depth);
            pipeline.SetTexture("_VRCamShotDof", set.Dof);
            pipeline.SetTexture("_VRCamShotTile", set.Tile);
            pipeline.SetTexture("_VRCamAccum", set.Accum);
            pipeline.SetTexture("_VRCamStateB", shared.StateB);
            pipeline.SetTexture("_VRCamNow", shared.Now);
            pipeline.SetTexture("_VRCamPrev", shared.Prev);
            pipeline.SetTexture("_VRCamFlow", shared.Flow);
            pipeline.SetTexture("_VRCamPath", shared.Path);
            pipeline.SetFloat("_Zoom", Spec.DefaultZoom);
            set.Pipeline = Save(pipeline, MaterialsFolder + "/MAT-VRCam-Pipeline-S" + number + ".mat");

            var lcd = new Material(AssetDatabase.LoadAssetAtPath<Shader>(Spec.Shaders + "/VRCamLCD.shader"));
            BindTargets(lcd, set, shared);
            BindLayout(lcd);
            set.Lcd = Save(lcd, MaterialsFolder + "/MAT-VRCam-LCD-S" + number + ".mat");
            return set;
        }

        // ---- Materials -----------------------------------------------------
        sealed class Mats
        {
            public Material LcdStandby, Body, Stylus;
        }

        // The texts of the screen (tools/dev/make-labels.py draws them) and
        // its icons (tools/dev/make-icons.py): one channel with the distance
        // to the edge of the letters or of the lines, read as it is.
        static Texture2D Distances(string path)
        {
            var importer = AssetImporter.GetAtPath(path) as TextureImporter;
            Reimport(importer, path, () =>
            {
                importer.textureType = TextureImporterType.SingleChannel;
                importer.textureShape = TextureImporterShape.Texture2D;
                var settings = new TextureImporterSettings();
                importer.ReadTextureSettings(settings);
                settings.singleChannelComponent = TextureImporterSingleChannelComponent.Alpha;
                settings.alphaSource = TextureImporterAlphaSource.FromGrayScale;
                settings.sRGBTexture = false;
                settings.mipmapEnabled = false;
                settings.wrapMode = TextureWrapMode.Clamp;
                settings.filterMode = FilterMode.Bilinear;
                settings.npotScale = TextureImporterNPOTScale.None;
                importer.SetTextureSettings(settings);
                importer.textureCompression = TextureImporterCompression.Uncompressed;
                importer.maxTextureSize = 1024;
            });
            return ModelTexture(path);
        }

        // An icon of the expression menu (tools/dev/make-icons.py draws them
        // too), as VRChat takes them: up to 256 pixels and compressed.
        internal static Texture2D MenuIcon(string name)
        {
            string path = Spec.MenuIcon(name);
            var importer = AssetImporter.GetAtPath(path) as TextureImporter;
            Reimport(importer, path, () =>
            {
                importer.textureType = TextureImporterType.Default;
                importer.textureShape = TextureImporterShape.Texture2D;
                var settings = new TextureImporterSettings();
                importer.ReadTextureSettings(settings);
                settings.sRGBTexture = true;
                settings.alphaSource = TextureImporterAlphaSource.FromInput;
                settings.alphaIsTransparency = true;
                settings.mipmapEnabled = true;
                settings.wrapMode = TextureWrapMode.Clamp;
                settings.filterMode = FilterMode.Bilinear;
                settings.npotScale = TextureImporterNPOTScale.None;
                importer.SetTextureSettings(settings);
                importer.textureCompression = TextureImporterCompression.Compressed;
                importer.maxTextureSize = Spec.MenuIconSize;
            });
            return ModelTexture(path);
        }

        // Where each part of the screen is, in millimeters (see VRCamSpec),
        // its texts and its icons.
        static void BindLayout(Material material)
        {
            material.SetTexture("_VRCamLabels", Distances(Spec.Labels));
            material.SetTexture("_VRCamIcons", Distances(Spec.Icons));
            material.SetVector("_VRCamScreen", new Vector4(Spec.ScreenW, Spec.ScreenH, Spec.PanelW, Spec.ImageW));
            material.SetVector("_VRCamPanel", new Vector4(Spec.ButtonX, Spec.SliderX, Spec.SliderY0, Spec.SliderY1));
            material.SetFloat("_VRCamCorner", Spec.ScreenCorner);
        }

        // What the processing and the screen share: the live view, the held
        // capture of the sensor, the state and the two sizes.
        static void BindTargets(Material material, SensorSet set, Shared shared)
        {
            material.SetTexture("_VRCamScene", shared.Scene);
            material.SetTexture("_VRCamDepth", shared.Depth);
            material.SetTexture("_VRCamDof", shared.Dof);
            material.SetTexture("_VRCamRaw", set.Raw);
            material.SetTexture("_VRCamStateA", shared.StateA);
            material.SetVector("_VRCamSensor", new Vector4(set.Width, set.Height, 1f / set.Width, 1f / set.Height));
            material.SetVector("_VRCamImage", new Vector4(Spec.ViewSize.x, Spec.ViewSize.y, 1f / Spec.ViewSize.x, 1f / Spec.ViewSize.y));
            material.SetFloat("_SceneNear", Spec.SceneNear);
            material.SetFloat("_SceneFar", Spec.SceneFar);
        }

        static Mats MakeMaterials()
        {
            // Standby screen, without processing textures: it is the one the others see,
            // so their computers reserve no memory for textures that are never drawn.
            var standby = new Material(AssetDatabase.LoadAssetAtPath<Shader>(Spec.Shaders + "/VRCamLCD.shader"));

            BindLayout(standby);

            // The body takes its look from the textures of the model.
            var body = new Material(Shader.Find("Standard"));
            body.SetTexture("_MainTex", ModelTexture(Spec.PhoneBaseColor));
            body.SetTexture("_BumpMap", ModelTexture(Spec.PhoneNormal));
            body.EnableKeyword("_NORMALMAP");
            body.SetTexture("_MetallicGlossMap", ModelTexture(Spec.PhoneMask));
            body.EnableKeyword("_METALLICGLOSSMAP");
            body.SetFloat("_GlossMapScale", 1f);
            body.SetFloat("_SmoothnessTextureChannel", 0f);

            // The pen has flat colors: a texture of one pixel per color.
            var stylus = new Material(Shader.Find("Standard"));
            var palette = Import<Texture2D>(TexturesFolder + "/TEX-VRCam-Palette.png", VRCamMeshes.PaletteTexture().EncodeToPNG());
            var importer = (TextureImporter)AssetImporter.GetAtPath(TexturesFolder + "/TEX-VRCam-Palette.png");
            importer.filterMode = FilterMode.Point;
            importer.mipmapEnabled = false;
            importer.textureCompression = TextureImporterCompression.Uncompressed;
            importer.npotScale = TextureImporterNPOTScale.None;
            importer.wrapMode = TextureWrapMode.Clamp;
            importer.SaveAndReimport();
            stylus.SetTexture("_MainTex", palette);
            stylus.SetFloat("_Glossiness", 0.45f);
            stylus.SetFloat("_Metallic", 0f);

            return new Mats
            {
                LcdStandby = Save(standby, MaterialsFolder + "/MAT-VRCam-LCD-Standby.mat"),
                Body = Save(body, MaterialsFolder + "/MAT-VRCam-Body.mat"),
                Stylus = Save(stylus, MaterialsFolder + "/MAT-VRCam-Stylus.mat"),
            };
        }

        // ---- Model of the phone ----------------------------------------------
        // How the model and its textures are imported. The settings are saved
        // in their .meta files, which travel with the package, so nothing has
        // to watch the imports of the project where the prop is installed.
        static void Reimport(AssetImporter importer, string path, System.Action change)
        {
            if (importer == null)
            {
                throw new FileNotFoundException("A file of the prop is missing.", path);
            }
            string before = EditorJsonUtility.ToJson(importer);
            change();
            if (EditorJsonUtility.ToJson(importer) != before)
            {
                importer.SaveAndReimport();
            }
        }

        static void ImportModel()
        {
            var model = AssetImporter.GetAtPath(Spec.PhoneModel) as ModelImporter;
            Reimport(model, Spec.PhoneModel, () =>
            {
                model.globalScale = 1f;
                model.useFileScale = true;
                // The model was reshaped after it was made: its own normals no longer fit.
                model.importNormals = ModelImporterNormals.Calculate;
                model.normalCalculationMode = ModelImporterNormalCalculationMode.AreaAndAngleWeighted;
                model.normalSmoothingSource = ModelImporterNormalSmoothingSource.FromAngle;
                model.normalSmoothingAngle = 40f;
                model.importTangents = ModelImporterTangents.CalculateMikk;
                model.importBlendShapes = false;
                model.importCameras = false;
                model.importLights = false;
                model.importVisibility = false;
                model.importAnimation = false;
                model.animationType = ModelImporterAnimationType.None;
                model.materialImportMode = ModelImporterMaterialImportMode.None;
                model.meshCompression = ModelImporterMeshCompression.Off;
                model.isReadable = true;
            });
            foreach (string path in new[] { Spec.PhoneBaseColor, Spec.PhoneNormal, Spec.PhoneMask })
            {
                bool normal = path == Spec.PhoneNormal;
                bool mask = path == Spec.PhoneMask;
                var texture = AssetImporter.GetAtPath(path) as TextureImporter;
                Reimport(texture, path, () =>
                {
                    texture.textureType = normal ? TextureImporterType.NormalMap : TextureImporterType.Default;
                    texture.sRGBTexture = !normal && !mask;
                    // The mask carries the smoothness in its alpha.
                    texture.alphaSource = mask ? TextureImporterAlphaSource.FromInput : TextureImporterAlphaSource.None;
                    texture.alphaIsTransparency = false;
                    texture.mipmapEnabled = true;
                    // VRChat's SDK does not upload an avatar with a texture that
                    // has mipmaps and does not stream them.
                    texture.streamingMipmaps = true;
                    texture.maxTextureSize = 1024;
                    texture.textureCompression = TextureImporterCompression.Compressed;
                    texture.wrapMode = TextureWrapMode.Clamp;
                    texture.filterMode = FilterMode.Trilinear;
                    texture.anisoLevel = 4;
                });
            }
        }

        static Texture2D ModelTexture(string path)
        {
            var texture = AssetDatabase.LoadAssetAtPath<Texture2D>(path);
            if (texture == null)
            {
                throw new FileNotFoundException("A texture of the prop is missing.", path);
            }
            return texture;
        }

        // ---- Hierarchy -----------------------------------------------------
        static GameObject Child(GameObject parent, string name, Vector3 position = default(Vector3))
        {
            var child = new GameObject(name);
            child.transform.SetParent(parent.transform, false);
            child.transform.localPosition = position;
            return child;
        }

        static GameObject MeshObject(GameObject parent, string name, Mesh mesh, Material material, Vector3 position)
        {
            var go = Child(parent, name, position);
            go.AddComponent<MeshFilter>().sharedMesh = mesh;
            var renderer = go.AddComponent<MeshRenderer>();
            renderer.sharedMaterial = material;
            renderer.lightProbeUsage = UnityEngine.Rendering.LightProbeUsage.BlendProbes;
            return go;
        }

        // Orthographic camera that draws a single pass of the processing shader.
        // The shader knows which pass to draw from the camera's far plane.
        static Camera ProcessCamera(GameObject parent, string name, float code, float order, RenderTexture target)
        {
            var camera = Child(parent, name).AddComponent<Camera>();
            camera.orthographic = true;
            camera.orthographicSize = 0.01f;
            camera.nearClipPlane = Spec.ProcessNear;
            camera.farClipPlane = code;
            camera.cullingMask = 1 << Spec.LayerPlayerLocal;
            camera.clearFlags = CameraClearFlags.Nothing;
            camera.depth = order;
            camera.allowHDR = false;
            camera.allowMSAA = false;
            camera.useOcclusionCulling = false;
            camera.stereoTargetEye = StereoTargetEyeMask.None;
            camera.targetTexture = target;
            return camera;
        }

        static Camera SceneCamera(GameObject parent, string name, float order, RenderTexture target, bool color)
        {
            var camera = Child(parent, name).AddComponent<Camera>();
            camera.fieldOfView = Spec.FieldOfView(Spec.DefaultZoom);
            camera.nearClipPlane = Spec.SceneNear;
            camera.farClipPlane = Spec.SceneFar;
            // Everything but the interface and the headless body of whoever carries the
            // prop; that person gets into the photo through the layer of the mirrors.
            camera.cullingMask = ~((1 << Spec.LayerUI) | (1 << Spec.LayerPlayerLocal) | (1 << Spec.LayerUiMenu) | (1 << Spec.LayerInternalUI) | (1 << Spec.LayerHardwareObjects));
            camera.clearFlags = color ? CameraClearFlags.Skybox : CameraClearFlags.SolidColor;
            camera.backgroundColor = Color.black;
            camera.depth = order;
            camera.allowHDR = color;
            camera.allowMSAA = color;
            // These two draw the whole scene: in a world that was baked for
            // it, they leave out what a wall hides, as the eyes of the user do.
            camera.useOcclusionCulling = true;
            camera.stereoTargetEye = StereoTargetEyeMask.None;
            camera.targetTexture = target;
            return camera;
        }

        // The one source of sound. It plays nothing by itself: the sound layer
        // of the animator gives it each sound, with its volume, and plays it.
        static void Sound(GameObject parent, string name, AudioClip clip, float range)
        {
            var source = Child(parent, name).AddComponent<AudioSource>();
            source.clip = clip;
            source.playOnAwake = false;
            source.loop = false;
            source.volume = 1f;
            source.spatialBlend = 1f;
            source.dopplerLevel = 0f;
            source.rolloffMode = AudioRolloffMode.Linear;
            source.minDistance = 0.1f;
            source.maxDistance = range;
        }

        static void Preview(GameObject anchor, Mesh mesh, params Material[] materials)
        {
            // Only to place the prop in the hand inside the editor; it is not uploaded.
            var preview = MeshObject(anchor, "Preview", mesh, materials[0], Vector3.zero);
            preview.GetComponent<MeshRenderer>().sharedMaterials = materials;
            preview.tag = "EditorOnly";
        }

        // ---- Touch ---------------------------------------------------------
        // Everything that touches is local: it exists only for whoever carries
        // the prop, and local contacts do not count toward the performance rank
        // (https://creators.vrchat.com/avatars/avatar-dynamics/contacts/).
        static void Contact(ContactBase contact, float radius, string tag = Spec.StylusTag)
        {
            contact.shapeType = ContactBase.ShapeType.Sphere;
            contact.radius = radius;
            contact.localOnly = true;
            contact.collisionTags = new List<string> { tag };
        }

        static VRCContactReceiver Receiver(GameObject parent, string name, Vector3 position, float radius, ContactReceiver.ReceiverType type, string tag = Spec.StylusTag)
        {
            var receiver = Child(parent, name, position).AddComponent<VRCContactReceiver>();
            Contact(receiver, radius, tag);
            receiver.allowSelf = true;
            receiver.allowOthers = false;
            receiver.receiverType = type;
            receiver.parameter = Spec.T(name);
            return receiver;
        }

        // A control of the screen: a column behind the glass, along the lens
        // axis (see Spec, "Touch").
        static void Column(GameObject touch, string name, Vector2 mm, float radius)
        {
            var receiver = Receiver(touch, name, Spec.ScreenPoint(mm, Spec.ColumnMiddle(radius)), radius, ContactReceiver.ReceiverType.Constant);
            receiver.shapeType = ContactBase.ShapeType.Capsule;
            receiver.height = Spec.ColumnHeight(radius);
            // A capsule lies along its local Y: this lays it along the lens axis.
            receiver.rotation = Quaternion.Euler(90f, 0f, 0f);
        }

        // The controls of the screen. The pen only reaches one when it touches
        // the glass, never two at once, and it stays in it however deep the
        // finger sinks into the phone.
        static void Touch(GameObject local)
        {
            var touch = Child(local, "Touch");
            Level(touch);
            for (int row = 0; row < Spec.Buttons; row++)
            {
                Column(touch, "B" + row, Spec.ButtonCentre(row), Spec.ButtonRadius);
            }
            for (int row = 0; row < Spec.TileRows; row++)
            {
                for (int column = 0; column < Spec.TileCols; column++)
                {
                    Column(touch, "Q" + Spec.TileIndex(column, row), Spec.TileCentre(column, row), Spec.TileRadius);
                }
            }

            // How deep the tip is (see Spec.DepthAt): a capsule far behind
            // the middle of the screen, laid along its long side.
            var middleOfScreen = new Vector2(Spec.ScreenW, Spec.ScreenH) * 0.5f;
            var depth = Receiver(touch, "Depth", Spec.ScreenPoint(middleOfScreen, Spec.DepthCentre), Spec.DepthRadius, ContactReceiver.ReceiverType.Proximity);
            depth.shapeType = ContactBase.ShapeType.Capsule;
            depth.height = Spec.DepthHeight;
            depth.rotation = Quaternion.Euler(0f, 0f, 90f);

            // Slider. A capsule along the track (its axis is the local Y) says
            // that the pen is on it; two large spheres, one beyond each end, say
            // where by their distance to the tip.
            float middle = (Spec.SliderY0 + Spec.SliderY1) * 0.5f;
            var gate = Receiver(touch, "Gate", Spec.ScreenPoint(new Vector2(Spec.SliderX, middle), Spec.GateSink), Spec.GateRadius, ContactReceiver.ReceiverType.Constant);
            gate.shapeType = ContactBase.ShapeType.Capsule;
            gate.height = Spec.SliderLength + 2f * Spec.GateRadius;
            float reach = Spec.SlideReach * 1000f;
            Receiver(touch, "SlideR", Spec.ScreenPoint(new Vector2(Spec.SliderX, Spec.SliderY1 + reach), Spec.SlideSink), Spec.SlideRadius, ContactReceiver.ReceiverType.Proximity);
            Receiver(touch, "SlideL", Spec.ScreenPoint(new Vector2(Spec.SliderX, Spec.SliderY0 - reach), Spec.SlideSink), Spec.SlideRadius, ContactReceiver.ReceiverType.Proximity);

            // Where the tip is over the image, to choose the focus point: a
            // capsule beyond the edge of the image at the panel, along the
            // height of the screen, and one below the screen, along its width.
            float away = Spec.TapReach * 1000f;
            var tapX = Receiver(touch, "TapX", Spec.ScreenPoint(new Vector2(Spec.PanelW - away, Spec.ScreenH * 0.5f), Spec.TapSink), Spec.TapRadiusX, ContactReceiver.ReceiverType.Proximity);
            tapX.shapeType = ContactBase.ShapeType.Capsule;
            tapX.height = Spec.TapHeightX;
            var tapY = Receiver(touch, "TapY", Spec.ScreenPoint(new Vector2(Spec.PanelW + Spec.ImageW * 0.5f, -away), Spec.TapSink), Spec.TapRadiusY, ContactReceiver.ReceiverType.Proximity);
            tapY.shapeType = ContactBase.ShapeType.Capsule;
            tapY.height = Spec.TapHeightY;
            tapY.rotation = Quaternion.Euler(0f, 0f, 90f);
        }

        // An object that looks at `source` with its +Z and keeps its +Y as
        // close to the top of the world as that allows.
        static void Aim(GameObject target, Transform source)
        {
            var constraint = target.AddComponent<VRCAimConstraint>();
            constraint.Sources.Add(new VRCConstraintSource(source, 1f, Vector3.zero, Vector3.zero));
            constraint.AimAxis = Vector3.forward;
            constraint.UpAxis = Vector3.up;
            constraint.WorldUp = VRCConstraintBase.WorldUpType.SceneUp;
            constraint.RotationAtRest = Vector3.zero;
            constraint.RotationOffset = Vector3.zero;
            constraint.GlobalWeight = 1f;
            constraint.IsActive = true;
            constraint.Locked = true;
        }

        // Which side of the phone is up in the world, for the animator (see
        // Spec.Level).
        static void Level(GameObject touch)
        {
            var fore = Child(touch, "Fore", Vector3.forward * Spec.LevelArm);
            var horizon = Child(touch, "Horizon");
            Aim(horizon, fore.transform);
            var across = Child(horizon, "Side", Vector3.right * Spec.LevelArm);
            var level = Child(touch, "Level");
            Aim(level, across.transform);
            var sender = Child(level, "Up", Vector3.up * Spec.LevelArm).AddComponent<VRCContactSender>();
            Contact(sender, Spec.LevelTip, Spec.LevelTag);

            for (int side = 0; side < Spec.LevelSides.Length; side++)
            {
                var receiver = Receiver(touch, Spec.LevelSides[side], Spec.LevelDirections[side] * Spec.LevelOut, Spec.LevelRadius, ContactReceiver.ReceiverType.Constant, Spec.LevelTag);
                // A capsule lies along its local Y: this lays it along the lens axis.
                receiver.shapeType = ContactBase.ShapeType.Capsule;
                receiver.height = Spec.LevelHeight;
                receiver.rotation = Quaternion.Euler(90f, 0f, 0f);
            }
        }

        // A constraint that leaves its object on its parent while its weight is 0.
        static VRCParentConstraint Follow(GameObject target, Transform source)
        {
            var constraint = target.AddComponent<VRCParentConstraint>();
            constraint.Sources.Add(new VRCConstraintSource(source, 1f, Vector3.zero, Vector3.zero));
            constraint.PositionAtRest = Vector3.zero;
            constraint.RotationAtRest = Vector3.zero;
            constraint.GlobalWeight = 0f;
            constraint.IsActive = true;
            constraint.Locked = true;
            return constraint;
        }

        // Where the pen goes on one index finger. The origin is the tip of
        // the finger and +Z the way it points; the installer places it there.
        static GameObject Stylus(GameObject root, string name, Mesh mesh, Material material)
        {
            var stylus = Child(root, name);
            Preview(stylus, mesh, material);
            return stylus;
        }

        // The pen: one for the two hands. It sits on the left index, for a
        // camera held in the right hand, and for a left-handed user the
        // animator gives weight to its constraint, which takes it to the
        // right index.
        static void Pen(GameObject left, GameObject right, Mesh mesh, Material material)
        {
            var pen = MeshObject(left, "Pen", mesh, material, Vector3.zero);
            var sender = pen.AddComponent<VRCContactSender>();
            Contact(sender, Spec.StylusTip);
            sender.position = new Vector3(0f, 0f, Spec.PenTip);
            Follow(pen, right.transform);
            // The animator shows it only while the screen can be touched.
            pen.SetActive(false);
        }

        // VRCFury takes the first bone of the list that the avatar has, so an
        // avatar without finger bones carries the pen on the hand.
        static void LinkToFinger(GameObject stylus, params HumanBodyBones[] bones)
        {
            var link = FuryComponents.CreateArmatureLink(stylus);
            foreach (var bone in bones)
            {
                link.LinkTo(bone);
            }
            link.SetRecursive(false);
            link.SetAlign(false);
        }

        public static GameObject Build()
        {
            RemoveObsolete();
            ImportModel();
            var shared = MakeShared();
            var sensors = new SensorSet[Spec.Sensors.Length];
            for (int number = 1; number <= sensors.Length; number++)
            {
                sensors[number - 1] = MakeSensor(number, shared);
            }
            var first = sensors[Spec.DefaultSensor - 1];
            var mats = MakeMaterials();

            // The body and the screen, as two parts of one mesh.
            var bodyMesh = Save(VRCamMeshes.Phone(), MeshesFolder + "/GEO-VRCam-Body.asset");
            var stylusMesh = Save(VRCamMeshes.Stylus(), MeshesFolder + "/GEO-VRCam-Stylus.asset");
            var pipelineMesh = Save(VRCamMeshes.Pipeline(), MeshesFolder + "/GEO-VRCam-Pipeline.asset");

            var beep = Import<AudioClip>(AudioFolder + "/SND-VRCam-Beep.wav", VRCamAudio.Beep());
            var shutter = Import<AudioClip>(AudioFolder + "/SND-VRCam-Shutter.wav", VRCamAudio.Shutter());
            var tick = Import<AudioClip>(AudioFolder + "/SND-VRCam-Tick.wav", VRCamAudio.Tick());

            var parameters = VRCamExpressions.Parameters();
            var menus = new Dictionary<VRCamLanguage, VRCExpressionsMenu>();
            // The parameters again, with the language of the screen: each menu
            // brings it set to its own language.
            var parametersOf = new Dictionary<VRCamLanguage, VRCExpressionParameters>();
            foreach (var language in VRCamLanguages.All)
            {
                menus[language] = VRCamExpressions.MainMenu(language);
                parametersOf[language] = VRCamExpressions.Parameters(language);
            }
            EnsureFolder(AnimatorFolder);
            var sounds = new VRCamAnimator.Sounds { Shutter = shutter, Tick = tick, Beep = beep };
            AnimatorController controller = VRCamAnimator.Build(AnimatorFolder + "/VRCam FX.controller", sensors, sounds);

            // ---- Objects ----
            var root = new GameObject("VRCam");
            var anchorR = Child(root, Spec.AnchorR);
            var anchorL = Child(root, Spec.AnchorL);
            // The left hand holds the same end of the phone as the right one,
            // so there the phone is turned half a turn around the lens axis.
            anchorL.transform.localRotation = Quaternion.Euler(0f, 0f, 180f);
            Preview(anchorR, bodyMesh, mats.Body, mats.LcdStandby);
            Preview(anchorL, bodyMesh, mats.Body, mats.LcdStandby);

            // Where a real phone says the camera is (see Spec, "Phone mode").
            // Off until the animator turns it on, for whoever carries the prop.
            var stage = Child(root, Spec.Stage);
            Follow(stage, root.transform);
            var phone = stage;
            foreach (string part in Spec.PhonePose.Substring(Spec.Stage.Length + 1).Split('/'))
            {
                phone = Child(phone, part);
            }
            stage.SetActive(false);

            // The mount is where the phone sits in the hand that holds it. In
            // left-handed mode it jumps to the other hand; with weight 0 it
            // stays in place. In phone mode it follows the real phone.
            var mount = Child(anchorR, "Mount");
            var mountHold = Follow(mount, anchorL.transform);
            mountHold.Sources.Add(new VRCConstraintSource(phone.transform, 0f, Vector3.zero, Vector3.zero));
            // Says where that hand is, to take a phone that was let go.
            var handSender = Child(mount, "Hand", Spec.HandCentre).AddComponent<VRCContactSender>();
            Contact(handSender, Spec.HandRadius, Spec.HandTag);

            var rig = Child(mount, "Rig");
            // The body and, with the second material, the screen: one for
            // everybody. As it is here the screen is on standby, which is how
            // the others see it; for whoever carries the prop the animator
            // swaps that material for the one of the active sensor, as it
            // does with the processing one. The part of the screen carries
            // the lamp of the self-timer too, on the back of the phone.
            MeshObject(rig, "Body", bodyMesh, mats.Body, Vector3.zero).GetComponent<MeshRenderer>().sharedMaterials = new[] { mats.Body, mats.LcdStandby };

            // The phone sits on its mount (weight 0) or follows it as it was
            // taken (weight 1). The animator freezes this constraint to leave
            // the phone fixed in the world, and when it stops being frozen the
            // constraint takes its offset again, so the phone stays as it is
            // in the hand that takes it (see Spec, "Holding").
            Follow(rig, mount.transform).RebakeOffsetsWhenUnfrozen = true;

            Sound(rig, "Sound", shutter, 5f);

            // Everything that follows exists only for whoever carries the prop.
            var local = Child(rig, "Local");
            var cameras = Child(local, "Cameras", Spec.LensFront);
            ProcessCamera(cameras, "CAM-StateA", Spec.CodeStateA, -60, shared.StateA);
            ProcessCamera(cameras, "CAM-StateB", Spec.CodeStateB, -59, shared.StateB);
            // What moves while the shutter is open. Once the scene camera
            // has drawn, the small copy of the frame before is put aside and
            // the one of this frame is made; then the search runs, before
            // the exposure adds the frame.
            ProcessCamera(cameras, "CAM-Prev", Spec.CodePrev, -56.8f, shared.Prev);
            ProcessCamera(cameras, "CAM-Now", Spec.CodeNow, -56.6f, shared.Now);
            ProcessCamera(cameras, "CAM-Flow", Spec.CodeFlow, -55.6f, shared.Flow);
            ProcessCamera(cameras, "CAM-Path", Spec.CodePath, -55.3f, shared.Path);
            // The live view: the world, small, in every frame.
            var view = Child(cameras, "View");
            SceneCamera(view, "CAM-Depth", -58f, shared.Depth, false);
            SceneCamera(view, "CAM-Scene", -57.6f, shared.Scene, true);
            // How far the defocus blur has to look, before it does.
            ProcessCamera(view, "CAM-Tile", Spec.CodeTile, -56.4f, shared.Tile);
            ProcessCamera(view, "CAM-Dof", Spec.CodeDof, -56.2f, shared.Dof);
            foreach (var set in sensors)
            {
                // One group per sensor size; only the chosen one stays active.
                var group = Child(cameras, "S" + set.Number);
                // The capture: the world at the size of the sensor, and what
                // the lens and the shutter make of it. Off until the shutter
                // opens (see the exposure layer of the animator).
                var shot = Child(group, "Shot");
                SceneCamera(shot, "CAM-Depth", -57.4f, set.Depth, false);
                SceneCamera(shot, "CAM-Scene", -57.2f, set.Scene, true);
                ProcessCamera(shot, "CAM-Tile", Spec.CodeShotTile, -56f, set.Tile);
                ProcessCamera(shot, "CAM-Dof", Spec.CodeShotDof, -55.8f, set.Dof);
                ProcessCamera(shot, "CAM-Accum", Spec.CodeAccum, -55, set.Accum);
                shot.SetActive(false);
                // Holds the capture when the shutter closes, whenever that is.
                ProcessCamera(group, "CAM-Raw", Spec.CodeRaw, -54, set.Raw);
                group.SetActive(set.Number == Spec.DefaultSensor);
            }
            // Draws on the VRChat window, on top of everything, only when asked.
            var output = ProcessCamera(cameras, "CAM-Output", Spec.CodeOutput, 100, null);
            output.clearFlags = CameraClearFlags.SolidColor;
            output.backgroundColor = Color.black;
            output.gameObject.SetActive(false);

            var pipeline = MeshObject(local, "Pipeline", pipelineMesh, first.Pipeline, Spec.LensFront + new Vector3(0f, 0f, 0.005f));
            pipeline.layer = Spec.LayerPlayerLocal;
            var pipelineRenderer = pipeline.GetComponent<MeshRenderer>();
            pipelineRenderer.shadowCastingMode = UnityEngine.Rendering.ShadowCastingMode.Off;
            pipelineRenderer.receiveShadows = false;
            pipelineRenderer.lightProbeUsage = UnityEngine.Rendering.LightProbeUsage.Off;
            pipelineRenderer.reflectionProbeUsage = UnityEngine.Rendering.ReflectionProbeUsage.Off;

            Touch(local);
            // The hand is where it would hold the phone.
            Receiver(local, "Grab", Vector3.zero, Spec.GrabRadius, ContactReceiver.ReceiverType.Constant, Spec.HandTag).parameter = Spec.T("Hand");
            var stylusL = Stylus(root, Spec.StylusL, stylusMesh, mats.Stylus);
            var stylusR = Stylus(root, Spec.StylusR, stylusMesh, mats.Stylus);
            Pen(stylusL, stylusR, stylusMesh, mats.Stylus);

            // Off until the animator turns it on.
            local.SetActive(false);
            rig.SetActive(false);

            // ---- VRCFury: joins the controller, the parameters and the menu to the avatar ----
            var full = FuryComponents.CreateFullController(root);
            full.AddController(controller, VRCAvatarDescriptor.AnimLayerType.FX);
            full.AddParams(parameters);
            // The names stay as they are: the companion app uses them over OSC.
            full.AddGlobalParam("*");

            // One menu per language, each in a child of its own. Only the chosen
            // child reaches the avatar (see VRCamLanguages.Mark); the choice is
            // changed from Tools > VRCam > Install….
            foreach (var language in VRCamLanguages.All)
            {
                var holder = Child(root, VRCamLanguages.MenuObject(language));
                var entry = FuryComponents.CreateFullController(holder);
                // The menu of the prop comes inside a menu of one entry, the
                // one the avatar gets, so that the entry has its icon: the
                // folder VRCFury makes from a prefix has none.
                entry.AddMenu(VRCamExpressions.EntryMenu(language, menus[language]));
                // VRCFury checks a menu against the parameters merged so far.
                // Repeating them here makes the menu independent of the order in
                // which the components are read; equal parameters are merged.
                // The language of the screen only comes from here.
                entry.AddParams(parametersOf[language]);
                entry.AddGlobalParam("*");
                VRCamLanguages.Mark(holder, language == VRCamLanguages.Default);
            }

            var linkR = FuryComponents.CreateArmatureLink(anchorR);
            linkR.LinkTo(HumanBodyBones.RightHand);
            linkR.SetRecursive(false);
            linkR.SetAlign(false);
            var linkL = FuryComponents.CreateArmatureLink(anchorL);
            linkL.LinkTo(HumanBodyBones.LeftHand);
            linkL.SetRecursive(false);
            linkL.SetAlign(false);
            LinkToFinger(stylusL, HumanBodyBones.LeftIndexDistal, HumanBodyBones.LeftIndexIntermediate, HumanBodyBones.LeftIndexProximal, HumanBodyBones.LeftHand);
            LinkToFinger(stylusR, HumanBodyBones.RightIndexDistal, HumanBodyBones.RightIndexIntermediate, HumanBodyBones.RightIndexProximal, HumanBodyBones.RightHand);

            EnsureFolder(Path.GetDirectoryName(Spec.PrefabPath).Replace('\\', '/'));
            var prefab = PrefabUtility.SaveAsPrefabAsset(root, Spec.PrefabPath);
            Object.DestroyImmediate(root);
            AssetDatabase.SaveAssets();
            AssetDatabase.Refresh();
            Debug.Log("VRCam: prefab generated at " + Spec.PrefabPath + " with " + sensors.Length + " sensor sizes and " + VRCamLanguages.All.Length + " menu languages.");
            return prefab;
        }
    }
}
