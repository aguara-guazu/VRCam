using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using UnityEditor;
using UnityEditor.Animations;
using UnityEditor.SceneManagement;
using UnityEngine;
using VRC.SDK3.Avatars.Components;
using VRC.SDK3.Avatars.ScriptableObjects;

namespace VRCam.ReleaseCheck
{
    // Checks the Unity package the buyer gets, in a project that never had
    // Nitro Cam: check-package.sh copies this file there, imports the package and
    // runs Check. It is not part of the package.
    //
    // It has to compile before the package is in the project, so whatever
    // belongs to Nitro Cam is reached by name.
    public static class VRCamReleaseCheck
    {
        const string Root = "Assets/VRCam";
        const string Work = "Assets/_ReleaseCheck";
        static int failures;

        static void Say(bool ok, string what)
        {
            Debug.Log("VRCAM-RELEASE: " + (ok ? "ok    " : "WRONG ") + what);
            if (!ok)
            {
                failures++;
            }
        }

        static void Note(string what)
        {
            Debug.Log("VRCAM-RELEASE: " + what);
        }

        static string Variable(string name)
        {
            string value = Environment.GetEnvironmentVariable(name);
            if (string.IsNullOrEmpty(value))
            {
                throw new Exception("The environment variable " + name + " is not set.");
            }
            return value;
        }

        static Type FindType(string name)
        {
            foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
            {
                var type = assembly.GetType(name);
                if (type != null)
                {
                    return type;
                }
            }
            return null;
        }

        // ---- First run: the import ------------------------------------------
        // AssetDatabase.ImportPackage does not import when it is called: Unity
        // does it later, and an editor that quits right after the call imports
        // nothing (https://issuetracker.unity3d.com/issues/assetdatabase-dot-importpackage-does-not-run-via-command-line-when-quit-flag-is-added).
        // So this run is started without -quit and ends itself when the
        // package is in the project. The scripts of the package reload the
        // domain, which drops whatever was waiting: what is pending is kept in
        // the session and picked up again after each reload.
        const string Pending = "VRCamReleaseCheck.Importing";
        const string Started = "VRCamReleaseCheck.Started";
        const float ImportTimeout = 300f;

        public static void Import()
        {
            try
            {
                string package = Variable("VRCAM_PACKAGE");
                if (AssetDatabase.IsValidFolder(Root))
                {
                    throw new Exception(Root + " is already in the project: the import has to start without it.");
                }
                SessionState.SetBool(Pending, true);
                SessionState.SetFloat(Started, (float)EditorApplication.timeSinceStartup);
                Wait();
                AssetDatabase.ImportPackage(package, false);
            }
            catch (Exception problem)
            {
                EndImport(false, "the import could not start: " + problem);
            }
        }

        [InitializeOnLoadMethod]
        static void Wait()
        {
            if (!SessionState.GetBool(Pending, false))
            {
                return;
            }
            AssetDatabase.importPackageFailed += (name, error) => EndImport(false, "Unity could not import " + name + ": " + error);
            AssetDatabase.importPackageCancelled += name => EndImport(false, "the import of " + name + " was cancelled");
            EditorApplication.update += Watch;
        }

        static void Watch()
        {
            if (!SessionState.GetBool(Pending, false))
            {
                return;
            }
            float waited = (float)EditorApplication.timeSinceStartup - SessionState.GetFloat(Started, 0f);
            if (File.Exists(Root + "/Prefabs/VRCam.prefab") && !EditorApplication.isCompiling && !EditorApplication.isUpdating)
            {
                EndImport(true, "imported " + Environment.GetEnvironmentVariable("VRCAM_PACKAGE") + " in " + waited.ToString("0") + " s");
            }
            else if (waited > ImportTimeout)
            {
                EndImport(false, "the package was not in the project after " + ImportTimeout + " s");
            }
        }

        static void EndImport(bool ok, string what)
        {
            SessionState.SetBool(Pending, false);
            EditorApplication.update -= Watch;
            Note((ok ? "ok    " : "WRONG ") + what);
            EditorApplication.Exit(ok ? 0 : 1);
        }

        // ---- Second run: what the import left -------------------------------
        public static void Check()
        {
            try
            {
                Manifest();
                Type installer = Scripts();
                if (installer != null)
                {
                    Prefab(installer);
                    Shaders();
                    Type languages = FindType("VRCam.EditorTools.VRCamLanguage");
                    Say(languages != null && languages.IsEnum, "the menu languages are in the package");
                    if (languages != null)
                    {
                        foreach (object language in Enum.GetValues(languages))
                        {
                            Install(installer, language);
                        }
                    }
                }
            }
            catch (Exception problem)
            {
                Say(false, "the check stopped: " + problem);
            }
            Note(failures + " failures");
            EditorApplication.Exit(failures == 0 ? 0 : 1);
        }

        // Every file is where the package says, with the identifier it had in
        // the project it comes from, and nothing else came along.
        static void Manifest()
        {
            var expected = new Dictionary<string, string>();
            var files = new List<string>();
            foreach (string line in File.ReadAllLines(Variable("VRCAM_MANIFEST")))
            {
                var parts = line.Split('\t');
                if (parts.Length != 3)
                {
                    continue;
                }
                expected[parts[2]] = parts[0];
                if (parts[1] == "file")
                {
                    files.Add(parts[2]);
                }
            }
            var moved = expected.Where(each => AssetDatabase.AssetPathToGUID(each.Key) != each.Value).Select(each => each.Key).ToList();
            Say(moved.Count == 0 && expected.Count > 0, expected.Count + " entries of the package are in place with their identifiers" + First(moved));

            var unreadable = files.Where(path => AssetDatabase.LoadMainAssetAtPath(path) == null).ToList();
            Say(unreadable.Count == 0, files.Count + " files were imported by Unity" + First(unreadable));

            var found = new HashSet<string>(AssetDatabase.FindAssets("", new[] { Root }).Select(AssetDatabase.GUIDToAssetPath)) { Root };
            var extra = found.Where(path => !expected.ContainsKey(path)).ToList();
            var missing = expected.Keys.Where(path => !found.Contains(path)).ToList();
            Say(extra.Count == 0 && missing.Count == 0, "the folder holds what the package lists and nothing else" + First(extra.Concat(missing).ToList()));
        }

        static string First(List<string> wrong)
        {
            return wrong.Count == 0 ? "" : " (" + wrong.Count + " wrong: " + string.Join(", ", wrong.Take(5)) + ")";
        }

        // The installation window is there, the generator is not.
        static Type Scripts()
        {
            Type installer = FindType("VRCam.EditorTools.VRCamInstaller");
            Say(installer != null, "the installer compiled");
            Say(FindType("VRCam.EditorTools.VRCamBuilder") == null, "the generator of the prefab is not in the project");

            var menus = TypeCache.GetMethodsWithAttribute<MenuItem>()
                .SelectMany(method => method.GetCustomAttributes<MenuItem>())
                .Select(item => item.menuItem)
                .Where(path => path.StartsWith("Tools/Nitro Cam", StringComparison.Ordinal))
                .Distinct()
                .OrderBy(path => path, StringComparer.Ordinal)
                .ToList();
            Say(menus.Count == 1 && menus[0] == "Tools/Nitro Cam/Install…", "the only menu of Nitro Cam is the installation window: " + string.Join(" | ", menus));

            if (installer != null)
            {
                bool sdk = (bool)installer.GetProperty("HasVrcSdk").GetValue(null);
                bool fury = (bool)installer.GetProperty("HasVrcFury").GetValue(null);
                Say(sdk && fury, "the installer sees the VRChat SDK (" + sdk + ") and VRCFury (" + fury + ")");
            }
            return installer;
        }

        // A reference that points to something that is not there: Unity keeps
        // the identifier and shows "Missing".
        static List<string> Broken(UnityEngine.Object target)
        {
            var broken = new List<string>();
            if (target == null)
            {
                return broken;
            }
            var property = new SerializedObject(target).GetIterator();
            while (property.Next(true))
            {
                if (property.propertyType == SerializedPropertyType.ObjectReference &&
                    property.objectReferenceValue == null && property.objectReferenceInstanceIDValue != 0)
                {
                    broken.Add(target.name + " (" + target.GetType().Name + ")." + property.propertyPath);
                }
            }
            return broken;
        }

        static void Prefab(Type installer)
        {
            var prefab = (GameObject)installer.GetMethod("LoadPrefab").Invoke(null, null);
            Say(prefab != null, "the installer finds the prefab at " + installer.GetProperty("PrefabPath").GetValue(null));
            if (prefab == null)
            {
                return;
            }
            var parts = prefab.GetComponentsInChildren<Transform>(true);
            int lost = parts.Sum(part => GameObjectUtility.GetMonoBehavioursWithMissingScriptCount(part.gameObject));
            Say(lost == 0, "no component of the prefab lost its script (" + parts.Length + " objects, " + lost + " lost)");

            var broken = new List<string>();
            foreach (var component in prefab.GetComponentsInChildren<Component>(true))
            {
                broken.AddRange(Broken(component));
            }
            Say(broken.Count == 0, "no reference of the prefab is missing" + First(broken));

            broken.Clear();
            int assets = 0;
            foreach (string guid in AssetDatabase.FindAssets("", new[] { Root }))
            {
                string path = AssetDatabase.GUIDToAssetPath(guid);
                if (AssetDatabase.IsValidFolder(path) || path.EndsWith(".prefab", StringComparison.Ordinal))
                {
                    continue;
                }
                foreach (var each in AssetDatabase.LoadAllAssetsAtPath(path))
                {
                    broken.AddRange(Broken(each).Select(where => path + ": " + where));
                }
                assets++;
            }
            Say(broken.Count == 0, "no reference of the other " + assets + " files is missing" + First(broken));

            var wrong = new List<string>();
            foreach (var renderer in prefab.GetComponentsInChildren<Renderer>(true))
            {
                foreach (var material in renderer.sharedMaterials)
                {
                    if (material == null || material.shader == null || material.shader.name == "Hidden/InternalErrorShader")
                    {
                        wrong.Add(renderer.name);
                    }
                }
                var filter = renderer.GetComponent<MeshFilter>();
                if (renderer is MeshRenderer && (filter == null || filter.sharedMesh == null))
                {
                    wrong.Add(renderer.name + " (mesh)");
                }
            }
            Say(wrong.Count == 0, "every renderer of the prefab has its mesh, its materials and their shaders" + First(wrong));
        }

        // Every pass of every shader, in the stereo modes VRChat builds: a
        // missing include shows up here and not when the file is imported.
        static void Shaders()
        {
            var modes = new[] { new string[0], new[] { "STEREO_INSTANCING_ON" }, new[] { "UNITY_SINGLE_PASS_STEREO" }, new[] { "STEREO_MULTIVIEW_ON" } };
            var stages = new[] { UnityEditor.Rendering.ShaderType.Vertex, UnityEditor.Rendering.ShaderType.Fragment };
            int shaders = 0;
            foreach (string guid in AssetDatabase.FindAssets("t:Shader", new[] { Root }))
            {
                var shader = AssetDatabase.LoadAssetAtPath<Shader>(AssetDatabase.GUIDToAssetPath(guid));
                var data = ShaderUtil.GetShaderData(shader);
                int compiled = 0;
                var said = new List<string>();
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
                                    said.Add("pass " + p + " " + stage + " [" + string.Join(",", mode) + "]: " + (result.Messages.Length > 0 ? result.Messages[0].message : "no message"));
                                }
                            }
                        }
                    }
                }
                shaders++;
                Say(compiled > 0 && said.Count == 0 && !ShaderUtil.ShaderHasError(shader), shader.name + " compiles: " + compiled + " variants" + First(said));
            }
            Say(shaders >= 2, shaders + " shaders in the package");
        }

        // ---- The installation, as the window does it ------------------------
        // A humanoid in T-pose with the finger bones the installer reads.
        static GameObject MakeAvatar()
        {
            var root = new GameObject("TestAvatar");
            var bones = new Dictionary<string, Transform>();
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
                bone(side + " Middle Proximal", side + "Hand", new Vector3(0.78f * x, 1.4f, 0f));
                bone(side + " Index Proximal", side + "Hand", new Vector3(0.78f * x, 1.4f, 0.025f));
                bone(side + " Index Intermediate", side + " Index Proximal", new Vector3(0.82f * x, 1.4f, 0.025f));
                bone(side + " Index Distal", side + " Index Intermediate", new Vector3(0.845f * x, 1.4f, 0.025f));
                bone(side + " Little Proximal", side + "Hand", new Vector3(0.77f * x, 1.4f, -0.03f));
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
            if (!AssetDatabase.IsValidFolder(Work))
            {
                AssetDatabase.CreateFolder("Assets", "_ReleaseCheck");
            }
            AssetDatabase.DeleteAsset(Work + "/TestAvatar.asset");
            AssetDatabase.CreateAsset(avatar, Work + "/TestAvatar.asset");
            root.AddComponent<Animator>().avatar = avatar;
            root.AddComponent<VRCAvatarDescriptor>().ViewPosition = new Vector3(0f, 1.6f, 0.1f);
            return root;
        }

        static void Install(Type installer, object language)
        {
            string name = language.ToString();
            EditorSceneManager.NewScene(NewSceneSetup.DefaultGameObjects, NewSceneMode.Single);
            var avatar = MakeAvatar();
            var animator = avatar.GetComponent<Animator>();

            var prop = (GameObject)installer.GetMethod("Install").Invoke(null, new[] { avatar, language });
            var found = (GameObject)installer.GetMethod("FindInstalled").Invoke(null, new object[] { avatar });
            object chosen = installer.GetMethod("Language").Invoke(null, new object[] { prop });
            Say(prop != null && found == prop && Equals(chosen, language), name + ": the installer puts the camera on the avatar with that menu language");
            if (prop == null)
            {
                return;
            }

            float rightHand = Distance(prop, "Anchor-R", animator.GetBoneTransform(HumanBodyBones.RightHand));
            float leftHand = Distance(prop, "Anchor-L", animator.GetBoneTransform(HumanBodyBones.LeftHand));
            float rightPen = Distance(prop, "Stylus-R", animator.GetBoneTransform(HumanBodyBones.RightIndexDistal));
            float leftPen = Distance(prop, "Stylus-L", animator.GetBoneTransform(HumanBodyBones.LeftIndexDistal));
            Say(
                rightHand < 0.25f && leftHand < 0.25f && rightPen < 0.1f && leftPen < 0.1f,
                name + ": the phone is at each hand (" + Millimeters(rightHand) + " and " + Millimeters(leftHand) + " mm from the wrists) and a pen at each index finger (" +
                Millimeters(rightPen) + " and " + Millimeters(leftPen) + " mm from the last joint)");

            // The avatar, built the way VRChat's tools do before an upload.
            var clone = UnityEngine.Object.Instantiate(avatar);
            clone.name = avatar.name + "(Clone)";
            Type callbacks = FindType("VRC.SDKBase.Editor.BuildPipeline.VRCBuildPipelineCallbacks");
            bool built = callbacks != null && (bool)callbacks.GetMethod("OnPreprocessAvatar").Invoke(null, new object[] { clone });
            Say(built, name + ": the avatar is processed as on an upload");
            if (!built)
            {
                return;
            }
            var descriptor = clone.GetComponent<VRCAvatarDescriptor>();
            var entries = descriptor.expressionsMenu != null ? descriptor.expressionsMenu.controls.Where(control => control.name == "Nitro Cam").ToList() : new List<VRCExpressionsMenu.Control>();
            Say(
                entries.Count == 1 && entries[0].subMenu != null && entries[0].subMenu.controls.Count > 0,
                name + ": the expression menu has one Nitro Cam entry" + (entries.Count == 1 && entries[0].subMenu != null ? ": " + string.Join(" | ", entries[0].subMenu.controls.Select(control => control.name)) : ""));

            var parameters = descriptor.expressionParameters != null
                ? descriptor.expressionParameters.parameters.Where(parameter => parameter.name.StartsWith("VRCam/", StringComparison.Ordinal)).ToList()
                : new List<VRCExpressionParameters.Parameter>();
            int synced = parameters.Where(parameter => parameter.networkSynced).Sum(parameter => VRCExpressionParameters.TypeCost(parameter.valueType));
            Say(parameters.Count > 0 && synced == 10, name + ": " + parameters.Count + " VRCam/ parameters, " + synced + " synced bits (the guide says 10)");
            Say(entries.Count == 1 && HasToggle(entries[0].subMenu, "VRCam/Credits"), name + ": the menu has the switch of the credits, which the license asks to keep");

            AnimatorController fx = null;
            foreach (var layer in descriptor.baseAnimationLayers)
            {
                if (layer.type == VRCAvatarDescriptor.AnimLayerType.FX)
                {
                    fx = layer.animatorController as AnimatorController;
                }
            }
            int layers = fx != null ? fx.layers.Count(layer => layer.name.Contains("VRCam")) : 0;
            Say(layers > 0, name + ": the FX controller of the avatar carries " + layers + " layers of Nitro Cam");

            // The object of the chosen menu stays, empty; those of the other two
            // languages and the samples of the editor must be gone.
            string kept = (string)FindType("VRCam.EditorTools.VRCamLanguages").GetMethod("MenuObject").Invoke(null, new[] { language });
            var all = clone.GetComponentsInChildren<Transform>(true);
            int lost = all.Sum(part => GameObjectUtility.GetMonoBehavioursWithMissingScriptCount(part.gameObject));
            var leftovers = all
                .Where(part => part.name == "Preview" || part.CompareTag("EditorOnly") || (part.name.StartsWith("Menu-", StringComparison.Ordinal) && part.name != kept))
                .Select(part => part.name)
                .ToList();
            Say(lost == 0 && leftovers.Count == 0, name + ": the other two menus and the samples of the editor do not reach the uploaded avatar" + First(leftovers));
            UnityEngine.Object.DestroyImmediate(clone);
        }

        // Whether a switch for `parameter` is in the menu or in one of the menus it opens.
        static bool HasToggle(VRCExpressionsMenu menu, string parameter)
        {
            return menu != null && menu.controls.Any(control =>
                control.type == VRCExpressionsMenu.Control.ControlType.Toggle && control.parameter != null && control.parameter.name == parameter
                || control.type == VRCExpressionsMenu.Control.ControlType.SubMenu && HasToggle(control.subMenu, parameter));
        }

        static float Distance(GameObject prop, string part, Transform bone)
        {
            var found = prop.transform.Find(part);
            return found == null || bone == null ? float.MaxValue : (found.position - bone.position).magnitude;
        }

        static string Millimeters(float meters)
        {
            return meters == float.MaxValue ? "?" : (meters * 1000f).ToString("0");
        }
    }
}
