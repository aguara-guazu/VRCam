// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;

namespace VRCam.EditorTools
{
    // Puts the prop on an avatar and chooses the language of its menu. It is
    // what the Tools > Nitro Cam > Install… window does; it lives apart from the
    // window so that it can also be called from a script.
    //
    // This assembly does not depend on VRCFury, so that the window can open and
    // say what is missing in a project that does not have it.
    public static class VRCamInstaller
    {
        const string AnchorR = "Anchor-R";
        const string AnchorL = "Anchor-L";
        const string StylusL = "Stylus-L";
        const string StylusR = "Stylus-R";

        // Where the phone sits in a hand. The phone is held by one end, which
        // rests on the palm: its long side leaves the palm and its screen faces
        // back, toward the wrist. The distances are in palms (from the wrist to
        // the knuckle of the middle finger), so that they follow the size of
        // the hand; the half width of the phone is VRCamSpec.BodySize.x / 2.
        const float PhoneHalfWidth = 0.105f;
        const float GripOffPalm = 0.34f;        // from the wrist to the end of the phone, away from the palm
        const float GripAlongFingers = 0.76f;   // from the wrist to the plane of the phone, toward the knuckles
        const float GripTowardThumb = -0.08f;
        // A hand without finger bones: its palm, as a part of the forearm.
        const float PalmOfForearm = 0.36f;
        const string FallbackPrefabPath = "Assets/VRCam/Prefabs/VRCam.prefab";

        public static bool HasVrcSdk
        {
            get
            {
#if VRCAM_HAS_VRCSDK
                return true;
#else
                return false;
#endif
            }
        }

        public static bool HasVrcFury
        {
            get
            {
#if VRCAM_HAS_VRCFURY
                return true;
#else
                return false;
#endif
            }
        }

        // The prefab is looked for from this file's own place (Editor/Installer,
        // two folders below the root of Nitro Cam), so that the Nitro Cam folder can be
        // moved inside the project.
        public static string PrefabPath
        {
            get
            {
                foreach (string guid in AssetDatabase.FindAssets("VRCamInstaller t:MonoScript"))
                {
                    string path = AssetDatabase.GUIDToAssetPath(guid).Replace('\\', '/');
                    if (!path.EndsWith("/Editor/Installer/VRCamInstaller.cs", StringComparison.Ordinal))
                    {
                        continue;
                    }
                    string root = path.Substring(0, path.Length - "/Editor/Installer/VRCamInstaller.cs".Length);
                    return root + "/Prefabs/VRCam.prefab";
                }
                return FallbackPrefabPath;
            }
        }

        public static GameObject LoadPrefab()
        {
            return AssetDatabase.LoadAssetAtPath<GameObject>(PrefabPath);
        }

        // The avatars of the open scenes: the objects with a VRChat avatar
        // descriptor, also the ones that are turned off.
        public static List<GameObject> Avatars()
        {
            var found = new List<GameObject>();
#if VRCAM_HAS_VRCSDK
            foreach (var descriptor in UnityEngine.Object.FindObjectsOfType<VRC.SDK3.Avatars.Components.VRCAvatarDescriptor>(true))
            {
                if (!EditorUtility.IsPersistent(descriptor))
                {
                    found.Add(descriptor.gameObject);
                }
            }
#endif
            return found.OrderBy(avatar => avatar.name, StringComparer.OrdinalIgnoreCase).ToList();
        }

        static bool IsProp(Transform candidate)
        {
            return candidate.Find(AnchorR) != null && VRCamLanguages.All.All(language => candidate.Find(VRCamLanguages.MenuObject(language)) != null);
        }

        // The prop that is already on the avatar, or null. It is recognized by
        // its children, so it is also found if it was renamed or unpacked.
        public static GameObject FindInstalled(GameObject avatar)
        {
            if (avatar == null)
            {
                return null;
            }
            foreach (var each in avatar.GetComponentsInChildren<Transform>(true))
            {
                if (each != avatar.transform && IsProp(each))
                {
                    return each.gameObject;
                }
            }
            return null;
        }

        // The language of the menu of a prop, or null if its menus are not as
        // this installer leaves them (none chosen, or more than one).
        public static VRCamLanguage? Language(GameObject prop)
        {
            if (prop == null)
            {
                return null;
            }
            VRCamLanguage? chosen = null;
            foreach (var language in VRCamLanguages.All)
            {
                var holder = prop.transform.Find(VRCamLanguages.MenuObject(language));
                if (holder == null)
                {
                    return null;
                }
                if (holder.CompareTag("EditorOnly"))
                {
                    continue;
                }
                if (chosen != null)
                {
                    return null;
                }
                chosen = language;
            }
            return chosen;
        }

        // Leaves the prop on the avatar with its menu in `language`. If the
        // avatar already has it, the prop is not added twice and what was moved
        // by hand stays where it is: only the parts that are still where the
        // prefab has them (the pens, on an avatar that had an earlier version)
        // are placed.
        public static GameObject Install(GameObject avatar, VRCamLanguage language)
        {
            if (avatar == null)
            {
                throw new ArgumentNullException("avatar");
            }
            var prop = FindInstalled(avatar);
            if (prop == null)
            {
                var prefab = LoadPrefab();
                if (prefab == null)
                {
                    throw new FileNotFoundException("The Nitro Cam prefab was not found.", PrefabPath);
                }
                prop = (GameObject)PrefabUtility.InstantiatePrefab(prefab, avatar.transform);
                prop.name = "Nitro Cam";
                Undo.RegisterCreatedObjectUndo(prop, "Install Nitro Cam");
            }
            PlaceInHands(avatar, prop, false);
            SetLanguage(prop, language);
            return prop;
        }

        // ---- In the hands ---------------------------------------------------
        // A hand, in world space: where the wrist is, where the fingers point,
        // where the palm faces and where the thumb is.
        struct HandFrame
        {
            public Vector3 Wrist, Forward, Normal, Thumb;
            public float Palm;
        }

        static bool Hand(Animator animator, bool left, out HandFrame frame)
        {
            frame = new HandFrame();
            var hand = animator.GetBoneTransform(left ? HumanBodyBones.LeftHand : HumanBodyBones.RightHand);
            if (hand == null)
            {
                return false;
            }
            var middle = animator.GetBoneTransform(left ? HumanBodyBones.LeftMiddleProximal : HumanBodyBones.RightMiddleProximal);
            var index = animator.GetBoneTransform(left ? HumanBodyBones.LeftIndexProximal : HumanBodyBones.RightIndexProximal);
            var little = animator.GetBoneTransform(left ? HumanBodyBones.LeftLittleProximal : HumanBodyBones.RightLittleProximal);
            var forearm = animator.GetBoneTransform(left ? HumanBodyBones.LeftLowerArm : HumanBodyBones.RightLowerArm);

            Vector3 forward;
            float palm;
            if (middle != null && (middle.position - hand.position).magnitude > 1.0e-4f)
            {
                forward = middle.position - hand.position;
                palm = forward.magnitude;
            }
            else if (forearm != null && (hand.position - forearm.position).magnitude > 1.0e-4f)
            {
                forward = hand.position - forearm.position;
                palm = forward.magnitude * PalmOfForearm;
            }
            else
            {
                return false;
            }
            forward.Normalize();

            // The palm faces away from the back of the hand: the side is known
            // from the index and the little finger.
            Vector3 normal = Vector3.zero;
            if (index != null && little != null)
            {
                Vector3 across = little.position - index.position;
                normal = left ? Vector3.Cross(forward, across) : Vector3.Cross(across, forward);
            }
            normal = Vector3.ProjectOnPlane(normal, forward);
            if (normal.magnitude < 1.0e-5f)
            {
                // Without fingers: the palm of a resting arm faces the ground or,
                // if the arm hangs, the body.
                Vector3 up = animator.transform.up;
                normal = Vector3.ProjectOnPlane(-up, forward);
                if (normal.magnitude < 0.1f)
                {
                    normal = Vector3.ProjectOnPlane(Vector3.ProjectOnPlane(animator.transform.position - hand.position, up), forward);
                }
                if (normal.magnitude < 1.0e-5f)
                {
                    return false;
                }
            }
            normal.Normalize();

            frame.Wrist = hand.position;
            frame.Forward = forward;
            frame.Normal = normal;
            frame.Thumb = left ? Vector3.Cross(-normal, forward) : Vector3.Cross(forward, -normal);
            frame.Palm = palm;
            return true;
        }

        // The pose of the phone in a hand. The axes of the prop: +Z where the
        // lens looks (the way the fingers point), +X the end that is held (the
        // back of the hand) and +Y what is left. In the left hand +Y ends up
        // pointing down: the phone is held turned half a turn.
        static void PhonePose(HandFrame hand, float scale, out Vector3 position, out Quaternion rotation)
        {
            rotation = Quaternion.LookRotation(hand.Forward, Vector3.Cross(hand.Forward, -hand.Normal));
            position = hand.Wrist
                + hand.Normal * (GripOffPalm * hand.Palm + PhoneHalfWidth * scale)
                + hand.Forward * (GripAlongFingers * hand.Palm)
                + hand.Thumb * (GripTowardThumb * hand.Palm);
        }

        // The tip of a finger: the farthest point, the way the finger points, of
        // what the avatar has on its last bone. That counts what is skinned to
        // the bone and what hangs from it, so a nail or a claw is part of the
        // finger.
        static bool MeshTip(GameObject avatar, Transform bone, Vector3 direction, out Vector3 tip)
        {
            var points = new List<Vector3>();
            foreach (var renderer in avatar.GetComponentsInChildren<SkinnedMeshRenderer>(false))
            {
                var mesh = renderer.sharedMesh;
                int boneIndex = Array.IndexOf(renderer.bones, bone);
                if (mesh == null || !renderer.enabled || boneIndex < 0)
                {
                    continue;
                }
                Vector3[] vertices;
                BoneWeight[] weights;
                Matrix4x4[] bind;
                try
                {
                    vertices = mesh.vertices;
                    weights = mesh.boneWeights;
                    bind = mesh.bindposes;
                }
                catch (Exception)
                {
                    continue;
                }
                if (weights.Length != vertices.Length || boneIndex >= bind.Length)
                {
                    continue;
                }
                Matrix4x4 toWorld = bone.localToWorldMatrix * bind[boneIndex];
                for (int i = 0; i < vertices.Length; i++)
                {
                    var w = weights[i];
                    float weight =
                        (w.boneIndex0 == boneIndex ? w.weight0 : 0f) + (w.boneIndex1 == boneIndex ? w.weight1 : 0f) +
                        (w.boneIndex2 == boneIndex ? w.weight2 : 0f) + (w.boneIndex3 == boneIndex ? w.weight3 : 0f);
                    if (weight >= 0.5f)
                    {
                        points.Add(toWorld.MultiplyPoint3x4(vertices[i]));
                    }
                }
            }
            foreach (var filter in bone.GetComponentsInChildren<MeshFilter>(false))
            {
                var renderer = filter.GetComponent<MeshRenderer>();
                if (filter.sharedMesh == null || renderer == null || !renderer.enabled || filter.CompareTag("EditorOnly"))
                {
                    continue;
                }
                try
                {
                    foreach (var vertex in filter.sharedMesh.vertices)
                    {
                        points.Add(filter.transform.TransformPoint(vertex));
                    }
                }
                catch (Exception)
                {
                    continue;
                }
            }

            tip = Vector3.zero;
            float farthest = 0f;
            foreach (var point in points)
            {
                farthest = Mathf.Max(farthest, Vector3.Dot(point - bone.position, direction));
            }
            // Nothing beyond the joint, or something too far to be a finger.
            if (farthest < 1.0e-4f || farthest > 0.3f)
            {
                return false;
            }
            int count = 0;
            foreach (var point in points)
            {
                if (Vector3.Dot(point - bone.position, direction) > farthest - 0.002f)
                {
                    tip += point;
                    count++;
                }
            }
            tip /= count;
            return true;
        }

        // The pose of the pen: its origin at the tip of the index finger and
        // its +Z the way the finger points.
        static bool StylusPose(GameObject avatar, Animator animator, bool left, out Vector3 position, out Quaternion rotation)
        {
            position = Vector3.zero;
            rotation = Quaternion.identity;
            HandFrame hand;
            if (!Hand(animator, left, out hand))
            {
                return false;
            }
            Transform last = null;
            foreach (var bone in left
                ? new[] { HumanBodyBones.LeftIndexDistal, HumanBodyBones.LeftIndexIntermediate, HumanBodyBones.LeftIndexProximal }
                : new[] { HumanBodyBones.RightIndexDistal, HumanBodyBones.RightIndexIntermediate, HumanBodyBones.RightIndexProximal })
            {
                last = animator.GetBoneTransform(bone);
                if (last != null)
                {
                    break;
                }
            }
            if (last == null || last.parent == null)
            {
                // No finger bones: where the tip of a pointing index finger would be.
                position = hand.Wrist + hand.Forward * (hand.Palm * 1.9f) + hand.Thumb * (hand.Palm * 0.3f);
                rotation = Quaternion.LookRotation(hand.Forward, -hand.Normal);
                return true;
            }

            // The last bone points the way its end does, if the avatar has one;
            // otherwise, the way the bone before it does.
            Vector3 along = last.position - last.parent.position;
            float length = along.magnitude;
            Transform end = null;
            foreach (Transform child in last)
            {
                if (child.GetComponent<Renderer>() == null && (end == null || (child.position - last.position).sqrMagnitude > (end.position - last.position).sqrMagnitude))
                {
                    end = child;
                }
            }
            Vector3 direction = end != null && (end.position - last.position).magnitude > 1.0e-4f ? end.position - last.position : along;
            if (direction.magnitude < 1.0e-5f)
            {
                direction = hand.Forward;
            }
            direction.Normalize();

            if (!MeshTip(avatar, last, direction, out position))
            {
                position = end != null ? end.position : last.position + direction * (length * 0.8f);
            }
            Vector3 up = Vector3.ProjectOnPlane(-hand.Normal, direction);
            rotation = Quaternion.LookRotation(direction, up.magnitude > 1.0e-4f ? up : Vector3.up);
            return true;
        }

        // A part counts as untouched while it is where the prefab has it.
        static bool Untouched(Transform part)
        {
            var source = PrefabUtility.GetCorrespondingObjectFromSource(part);
            Vector3 position = source != null ? source.localPosition : Vector3.zero;
            Quaternion rotation = source != null ? source.localRotation : part.localRotation;
            return (part.localPosition - position).magnitude < 1.0e-5f && Quaternion.Angle(part.localRotation, rotation) < 0.01f;
        }

        static bool Put(Transform part, bool all, Vector3 position, Quaternion rotation)
        {
            if (part == null || (!all && !Untouched(part)))
            {
                return false;
            }
            Undo.RecordObject(part, "Place Nitro Cam");
            part.SetPositionAndRotation(position, rotation);
            if (PrefabUtility.IsPartOfPrefabInstance(part))
            {
                PrefabUtility.RecordPrefabInstancePropertyModifications(part);
            }
            EditorUtility.SetDirty(part);
            return true;
        }

        // Puts the phone in each hand and a pen at the tip of each index finger,
        // from the bones of the avatar. It is a starting point: Anchor-R,
        // Anchor-L, Stylus-L and Stylus-R can be moved afterwards. With `all`
        // false, what was already moved stays where it is. Returns how many
        // parts it placed.
        public static int PlaceInHands(GameObject avatar, GameObject prop, bool all)
        {
            if (avatar == null || prop == null)
            {
                return 0;
            }
            var animator = avatar.GetComponent<Animator>();
            if (animator == null || animator.avatar == null || !animator.isHuman)
            {
                return 0;
            }
            int placed = 0;
            float scale = Mathf.Abs(prop.transform.lossyScale.x);
            foreach (bool left in new[] { false, true })
            {
                HandFrame hand;
                Vector3 position;
                Quaternion rotation;
                if (Hand(animator, left, out hand))
                {
                    PhonePose(hand, scale, out position, out rotation);
                    placed += Put(prop.transform.Find(left ? AnchorL : AnchorR), all, position, rotation) ? 1 : 0;
                }
                if (StylusPose(avatar, animator, left, out position, out rotation))
                {
                    placed += Put(prop.transform.Find(left ? StylusL : StylusR), all, position, rotation) ? 1 : 0;
                }
            }
            if (placed > 0 && !Application.isPlaying && prop.scene.IsValid())
            {
                EditorSceneManager.MarkSceneDirty(prop.scene);
            }
            return placed;
        }

        // Chooses which of the three menus reaches the avatar.
        public static void SetLanguage(GameObject prop, VRCamLanguage language)
        {
            if (prop == null)
            {
                throw new ArgumentNullException("prop");
            }
            var holders = new List<GameObject>();
            foreach (var each in VRCamLanguages.All)
            {
                var holder = prop.transform.Find(VRCamLanguages.MenuObject(each));
                if (holder == null)
                {
                    throw new InvalidOperationException("This Nitro Cam has no menu for " + VRCamLanguages.NativeName(each) + " (" + VRCamLanguages.MenuObject(each) + " is missing).");
                }
                holders.Add(holder.gameObject);
            }
            Undo.RecordObjects(holders.ToArray(), "Nitro Cam menu language");
            for (int i = 0; i < holders.Count; i++)
            {
                VRCamLanguages.Mark(holders[i], VRCamLanguages.All[i] == language);
                if (PrefabUtility.IsPartOfPrefabInstance(holders[i]))
                {
                    PrefabUtility.RecordPrefabInstancePropertyModifications(holders[i]);
                }
                EditorUtility.SetDirty(holders[i]);
            }
            if (!Application.isPlaying && prop.scene.IsValid())
            {
                EditorSceneManager.MarkSceneDirty(prop.scene);
            }
        }
    }
}
