using System;
using System.Collections.Generic;
using System.Linq;
using UnityEditor;
using UnityEditor.Animations;
using UnityEngine;
using VRC.SDK3.Avatars.Components;
using VRC.SDK3.Dynamics.Constraint.Components;
using VRC.SDKBase;

namespace VRCam.EditorTools
{
    // FX controller of the prop. Layers:
    //   Inputs   carries each parameter to a material value and computes the trigger
    //   Power    turns the prop on; the processing part only for whoever wears it
    //   Phone    phone mode: a real phone takes the place of the prop (three more layers turn it)
    //   Hand     right or left hand, or the real phone
    //   Selfie   turns the cameras that look at the world towards whoever holds the phone
    //   Focus    ends the follow focus when the way of focusing changes
    //   Grip     1 while the trigger of the hand that holds the phone is being read
    //   Grab     takes the phone and lets it go with the grip of the controller
    //   Timer    says whether the self-timer is on, for the others
    //   Trigger  half-press, focus locked, self-timer and shot
    //   Exposure opens the shutter and keeps the cameras of the capture on while it is open
    //   Output   camera that draws into the VRChat window
    //   Sound    plays the shutter, the tick and the beep on the one source of sound
    //   Sensor   sensor size: activates one set of cameras and their materials
    //   Stylus   shows the pen on the index finger of the free hand
    //   Touch    buttons, slider, quick menu and focus point of the screen, touched with the pen from the front
    //   Level    which side of the phone is up in the world: the way the slider grows
    //   Slider   carries the place of the pen on the slider to the chosen value
    internal static class VRCamAnimator
    {
        const float Frame = 1f / 60f;
        const string One = Spec.Prefix + "One";
        const string Trig = Spec.Prefix + "Trig";
        const string Grip = Spec.Prefix + "Grip";
        // 1 when the slider grows towards the bottom of the body (see LevelLayer).
        const string Flip = Spec.Prefix + "Flip";
        // 1 while a real phone moves the camera (see PhoneLayer).
        const string PhoneOn = Spec.Prefix + "PhoneOn";
        // Written by the clips of the touch layers only so that they have a length.
        const string TickTouch = Spec.Prefix + "TickTouch";
        const string TickSlider = Spec.Prefix + "TickSlider";
        const string TickGrab = Spec.Prefix + "TickGrab";
        // What sounds, written by the clips of the trigger layer and read by
        // the sound layer: 1 while each sound is asked for.
        const string SndShutter = Spec.Prefix + "SndShutter";
        const string SndTick = Spec.Prefix + "SndTick";
        const string SndBeep = Spec.Prefix + "SndBeep";
        // One over the seconds the cameras of the capture stay on once the
        // shot is over (see Spec.Window): the speed of that state.
        const string ExpSpeed = Spec.Prefix + "ExpSpeed";

        // The sounds of the prop and how loud each one is.
        internal sealed class Sounds
        {
            public AudioClip Shutter, Tick, Beep;
        }

        const float VolumeShutter = 0.55f;
        const float VolumeTick = 0.4f;
        const float VolumeBeep = 0.35f;

        static AnimatorController controller;
        static VRCamBuilder.SensorSet[] sensors;
        static Sounds sounds;

        // ---- Curves ------------------------------------------------------
        struct Curve
        {
            public EditorCurveBinding Binding;
            public float Value;
        }

        static Curve MatAt(string path, string property, float value)
        {
            return new Curve { Binding = EditorCurveBinding.FloatCurve(path, typeof(MeshRenderer), "material." + property), Value = value };
        }

        static Curve Mat(string property, float value)
        {
            return MatAt(Spec.Pipeline, property, value);
        }

        // The rotation of the object at `path`.
        static Curve[] Turned(string path, Quaternion rotation)
        {
            var values = new[] { rotation.x, rotation.y, rotation.z, rotation.w };
            var names = new[] { "x", "y", "z", "w" };
            return Enumerable.Range(0, 4)
                .Select(i => new Curve { Binding = EditorCurveBinding.FloatCurve(path, typeof(Transform), "m_LocalRotation." + names[i]), Value = values[i] })
                .ToArray();
        }

        // The place of the object at `path`.
        static Curve[] Placed(string path, Vector3 position)
        {
            var names = new[] { "x", "y", "z" };
            return Enumerable.Range(0, 3)
                .Select(i => new Curve { Binding = EditorCurveBinding.FloatCurve(path, typeof(Transform), "m_LocalPosition." + names[i]), Value = position[i] })
                .ToArray();
        }

        // The cameras, upright or turned half a turn around the lens axis.
        static Curve[] Roll(bool turned)
        {
            return Turned(Spec.Cameras, turned ? new Quaternion(0f, 0f, 1f, 0f) : Quaternion.identity);
        }

        static Curve Active(string path, bool on)
        {
            return new Curve { Binding = EditorCurveBinding.FloatCurve(path, typeof(GameObject), "m_IsActive"), Value = on ? 1f : 0f };
        }

        // Animator parameter written by an animation.
        static Curve Aap(string parameter, float value)
        {
            return new Curve { Binding = EditorCurveBinding.FloatCurve(string.Empty, typeof(Animator), parameter), Value = value };
        }

        static Curve Fov(string path, float degrees)
        {
            return new Curve { Binding = EditorCurveBinding.FloatCurve(path, typeof(Camera), "field of view"), Value = degrees };
        }

        // What the mount follows: nothing (it stays in the right hand), the
        // left hand or the real phone.
        static Curve[] MountOn(float left, float phone)
        {
            Func<string, float, Curve> value = (property, v) => new Curve { Binding = EditorCurveBinding.FloatCurve(Spec.Mount, typeof(VRCParentConstraint), property), Value = v };
            return new[]
            {
                value("GlobalWeight", Mathf.Max(left, phone)),
                value("Sources.source" + Spec.MountHand + ".Weight", 1f - phone),
                value("Sources.source" + Spec.MountPhone + ".Weight", phone),
            };
        }

        // The pen on the left index (0) or taken to the right one (1).
        static Curve PenWeight(float value)
        {
            return new Curve { Binding = EditorCurveBinding.FloatCurve(Spec.Pen, typeof(VRCParentConstraint), "GlobalWeight"), Value = value };
        }

        // A value of the constraint that holds the phone to its mount.
        static Curve Hold(string property, float value)
        {
            return new Curve { Binding = EditorCurveBinding.FloatCurve(Spec.Rig, typeof(VRCParentConstraint), property), Value = value };
        }

        static AnimationClip Clip(string name, float length, params Curve[] curves)
        {
            var clip = new AnimationClip { name = name, frameRate = 60f };
            foreach (var c in curves)
            {
                AnimationUtility.SetEditorCurve(clip, c.Binding, AnimationCurve.Constant(0f, length, c.Value));
            }
            AssetDatabase.AddObjectToAsset(clip, controller);
            return clip;
        }

        // A value that is 1 at each of `starts`, for `length` seconds, and 0
        // the rest of the time, along a clip of `total` seconds.
        static void Pulse(AnimationClip clip, EditorCurveBinding binding, float total, float length, IEnumerable<float> starts)
        {
            var keys = new List<Keyframe>();
            foreach (float start in starts)
            {
                keys.Add(new Keyframe(start, 1f));
                keys.Add(new Keyframe(Mathf.Min(start + length, total - Frame), 0f));
            }
            if (keys.Count == 0 || keys[0].time > 0f)
            {
                keys.Insert(0, new Keyframe(0f, 0f));
            }
            keys.Add(new Keyframe(total, 0f));
            var curve = new AnimationCurve(keys.ToArray());
            for (int i = 0; i < curve.length; i++)
            {
                AnimationUtility.SetKeyLeftTangentMode(curve, i, AnimationUtility.TangentMode.Constant);
                AnimationUtility.SetKeyRightTangentMode(curve, i, AnimationUtility.TangentMode.Constant);
            }
            AnimationUtility.SetEditorCurve(clip, binding, curve);
        }

        // Keeps `material` in a slot of the object for as long as the animation lasts.
        static void Swap(AnimationClip clip, string path, Material material, int slot = 0)
        {
            var binding = EditorCurveBinding.PPtrCurve(path, typeof(MeshRenderer), "m_Materials.Array.data[" + slot + "]");
            var keys = new[]
            {
                new ObjectReferenceKeyframe { time = 0f, value = material },
                new ObjectReferenceKeyframe { time = clip.length, value = material },
            };
            AnimationUtility.SetObjectReferenceCurve(clip, binding, keys);
        }

        // ---- Blend trees -------------------------------------------------
        static BlendTree Tree(string name, string parameter, params KeyValuePair<float, Motion>[] children)
        {
            var tree = new BlendTree
            {
                name = name,
                blendType = BlendTreeType.Simple1D,
                blendParameter = parameter,
                useAutomaticThresholds = false,
                hideFlags = HideFlags.HideInHierarchy,
            };
            tree.children = children.Select(c => new ChildMotion { motion = c.Value, threshold = c.Key, timeScale = 1f }).ToArray();
            AssetDatabase.AddObjectToAsset(tree, controller);
            return tree;
        }

        static KeyValuePair<float, Motion> At(float threshold, Motion motion)
        {
            return new KeyValuePair<float, Motion>(threshold, motion);
        }

        // Renderers that receive a value: the processing and the screen, which
        // is also the one the others see.
        static readonly string[] ToPipeline = { Spec.Pipeline };
        static readonly string[] ToLcd = { Spec.Lcd };
        static readonly string[] ToBoth = { Spec.Pipeline, Spec.Lcd };

        // Tree that copies a parameter (0 to `max`) to a material value.
        static BlendTree Copy(string parameter, string property, float max, float scale, string[] paths = null)
        {
            paths = paths ?? ToPipeline;
            return Tree(
                parameter + " > " + property,
                Spec.P(parameter),
                At(0f, Clip(property + " 0", Frame, paths.Select(p => MatAt(p, property, 0f)).ToArray())),
                At(max, Clip(property + " " + max, Frame, paths.Select(p => MatAt(p, property, max * scale)).ToArray())));
        }

        // ---- Parameters, layers, states ----------------------------------
        static void Float(string name, float value = 0f)
        {
            controller.AddParameter(new AnimatorControllerParameter { name = name, type = AnimatorControllerParameterType.Float, defaultFloat = value });
        }

        static void Int(string name)
        {
            controller.AddParameter(new AnimatorControllerParameter { name = name, type = AnimatorControllerParameterType.Int, defaultInt = 0 });
        }

        static void Bool(string name)
        {
            controller.AddParameter(new AnimatorControllerParameter { name = name, type = AnimatorControllerParameterType.Bool, defaultBool = false });
        }

        static AnimatorStateMachine Layer(string name)
        {
            var machine = new AnimatorStateMachine { name = name, hideFlags = HideFlags.HideInHierarchy };
            AssetDatabase.AddObjectToAsset(machine, controller);
            controller.AddLayer(new AnimatorControllerLayer { name = name, defaultWeight = 1f, stateMachine = machine });
            return machine;
        }

        static AnimatorState State(AnimatorStateMachine machine, string name, Motion motion, int column, int row)
        {
            var state = machine.AddState(name, new Vector3(260f * column, 70f * row));
            state.motion = motion;
            state.writeDefaultValues = true;
            return state;
        }

        struct Cond
        {
            public AnimatorConditionMode Mode;
            public float Threshold;
            public string Parameter;
        }

        static Cond Gt(string parameter, float value) { return new Cond { Mode = AnimatorConditionMode.Greater, Threshold = value, Parameter = parameter }; }
        static Cond Lt(string parameter, float value) { return new Cond { Mode = AnimatorConditionMode.Less, Threshold = value, Parameter = parameter }; }
        static Cond Eq(string parameter, int value) { return new Cond { Mode = AnimatorConditionMode.Equals, Threshold = value, Parameter = parameter }; }
        static Cond Ne(string parameter, int value) { return new Cond { Mode = AnimatorConditionMode.NotEqual, Threshold = value, Parameter = parameter }; }
        static Cond If(string parameter) { return new Cond { Mode = AnimatorConditionMode.If, Threshold = 0f, Parameter = parameter }; }
        static Cond IfNot(string parameter) { return new Cond { Mode = AnimatorConditionMode.IfNot, Threshold = 0f, Parameter = parameter }; }

        // Immediate transition from any state of the layer.
        static void FromAny(AnimatorStateMachine machine, AnimatorState to, params Cond[] conditions)
        {
            var transition = machine.AddAnyStateTransition(to);
            transition.hasExitTime = false;
            transition.exitTime = 0f;
            transition.hasFixedDuration = true;
            transition.duration = 0f;
            transition.offset = 0f;
            transition.canTransitionToSelf = false;
            foreach (var c in conditions)
            {
                transition.AddCondition(c.Mode, c.Threshold, c.Parameter);
            }
        }

        // Immediate transition when all the conditions are met.
        static void Go(AnimatorState from, AnimatorState to, params Cond[] conditions)
        {
            var transition = from.AddTransition(to);
            transition.hasExitTime = false;
            transition.exitTime = 0f;
            transition.hasFixedDuration = true;
            transition.duration = 0f;
            transition.offset = 0f;
            transition.canTransitionToSelf = false;
            foreach (var c in conditions)
            {
                transition.AddCondition(c.Mode, c.Threshold, c.Parameter);
            }
        }

        // Transition when the state's animation ends.
        static void After(AnimatorState from, AnimatorState to)
        {
            var transition = from.AddTransition(to);
            transition.hasExitTime = true;
            transition.exitTime = 1f;
            transition.hasFixedDuration = true;
            transition.duration = 0f;
            transition.offset = 0f;
            transition.canTransitionToSelf = false;
        }

        // Transition when the state's animation ends, if the conditions are met.
        static void AfterIf(AnimatorState from, AnimatorState to, params Cond[] conditions)
        {
            var transition = from.AddTransition(to);
            transition.hasExitTime = true;
            transition.exitTime = 1f;
            transition.hasFixedDuration = true;
            transition.duration = 0f;
            transition.offset = 0f;
            transition.canTransitionToSelf = false;
            foreach (var c in conditions)
            {
                transition.AddCondition(c.Mode, c.Threshold, c.Parameter);
            }
        }

        // The parameter is an integer value (they are all floats in the controller).
        static Cond[] Is(string parameter, int value)
        {
            return new[] { Gt(parameter, value - 0.5f), Lt(parameter, value + 0.5f) };
        }

        struct Drive
        {
            public string Name;
            public VRC_AvatarParameterDriver.ChangeType Type;
            public float Value;
            // Only for a copy: the parameter read and the two ranges.
            public string Source;
            public float SourceMin, SourceMax, DestMin, DestMax;
        }

        static Drive Set(string name, float value) { return new Drive { Name = Spec.P(name), Type = VRC_AvatarParameterDriver.ChangeType.Set, Value = value }; }
        static Drive Add(string name, float value) { return new Drive { Name = Spec.P(name), Type = VRC_AvatarParameterDriver.ChangeType.Add, Value = value }; }

        // Writes in `name` the value of `source`, taken from one range to another
        // (https://creators.vrchat.com/avatars/state-behaviors/).
        static Drive CopyRange(string source, string name, float sourceMin, float sourceMax, float destMin, float destMax)
        {
            return new Drive
            {
                Name = Spec.P(name),
                Type = VRC_AvatarParameterDriver.ChangeType.Copy,
                Source = source,
                SourceMin = sourceMin,
                SourceMax = sourceMax,
                DestMin = destMin,
                DestMax = destMax,
            };
        }

        // Plays a sound on the source of the prop on entering the state, and
        // stops it on leaving
        // (https://creators.vrchat.com/avatars/state-behaviors/). Each state
        // has one sound, so nothing is left to chance.
        static void Play(AnimatorState state, AudioClip clip, float volume)
        {
            var play = state.AddStateMachineBehaviour<VRCAnimatorPlayAudio>();
            play.SourcePath = Spec.Sound;
            play.PlaybackOrder = VRC_AnimatorPlayAudio.Order.Roundabout;
            play.Clips = new[] { clip };
            play.ClipsApplySettings = VRC_AnimatorPlayAudio.ApplySettings.AlwaysApply;
            play.Volume = new Vector2(volume, volume);
            play.VolumeApplySettings = VRC_AnimatorPlayAudio.ApplySettings.AlwaysApply;
            play.Pitch = Vector2.one;
            play.PitchApplySettings = VRC_AnimatorPlayAudio.ApplySettings.AlwaysApply;
            play.Loop = false;
            play.LoopApplySettings = VRC_AnimatorPlayAudio.ApplySettings.AlwaysApply;
            play.DelayInSeconds = 0f;
            play.StopOnEnter = true;
            play.PlayOnEnter = true;
            play.StopOnExit = true;
            play.PlayOnExit = false;
        }

        // Changes parameters on entering the state, only on the client of whoever wears the prop.
        static void Drivers(AnimatorState state, params Drive[] drives)
        {
            var driver = state.AddStateMachineBehaviour<VRCAvatarParameterDriver>();
            driver.localOnly = true;
            driver.parameters = drives
                .Select(d => new VRC_AvatarParameterDriver.Parameter
                {
                    type = d.Type,
                    name = d.Name,
                    value = d.Value,
                    source = d.Source ?? string.Empty,
                    convertRange = d.Source != null,
                    sourceMin = d.SourceMin,
                    sourceMax = d.SourceMax,
                    destMin = d.DestMin,
                    destMax = d.DestMax,
                })
                .ToList();
        }

        // ---- Controller ---------------------------------------------------
        public static AnimatorController Build(string path, VRCamBuilder.SensorSet[] sensorSets, Sounds clips)
        {
            sensors = sensorSets;
            sounds = clips;
            controller = AssetDatabase.LoadAssetAtPath<AnimatorController>(path);
            if (controller == null)
            {
                controller = AnimatorController.CreateAnimatorControllerAtPath(path);
            }
            foreach (var sub in AssetDatabase.LoadAllAssetsAtPath(path))
            {
                if (sub != null && sub != controller)
                {
                    UnityEngine.Object.DestroyImmediate(sub, true);
                }
            }
            controller.layers = new AnimatorControllerLayer[0];
            controller.parameters = new AnimatorControllerParameter[0];

            Parameters();
            Inputs();
            Power();
            PhoneLayer();
            PhoneTurn("PhYaw", Spec.PhoneYaw, 1);
            PhoneTurn("PhPitch", Spec.PhonePitch, 0);
            PhoneTurn("PhRoll", Spec.PhonePose, 2);
            Hand();
            SelfieLayer();
            FocusLayer();
            GripLayer();
            GrabLayer();
            TimerLayer();
            Trigger();
            Exposure();
            Output();
            Sound();
            Sensor();
            StylusLayer();
            TouchLayer();
            LevelLayer();
            SliderLayer();

            EditorUtility.SetDirty(controller);
            return controller;
        }

        static void Parameters()
        {
            Float(One, 1f);
            foreach (var p in VRCamExpressions.All)
            {
                Float(Spec.P(p.Name), p.Default);
            }
            Float(Spec.P(VRCamExpressions.Language));
            Float(Trig);
            Float(Grip);
            Float(Flip);
            Float(PhoneOn);
            Float(TickTouch);
            Float(TickSlider);
            Float(TickGrab);
            Float(SndShutter);
            Float(SndTick);
            Float(SndBeep);
            Float(ExpSpeed, 1f);
            // Written by the contacts of the screen.
            foreach (string contact in TouchContacts())
            {
                Float(contact);
            }
            Float(Spec.T("Depth"));
            Float(Spec.T("Hand"));
            foreach (string side in Spec.LevelSides)
            {
                Float(Spec.T(side));
            }
            // Parameters that VRChat sets (https://creators.vrchat.com/avatars/animator-parameters/).
            Bool("IsLocal");
            Int("GestureLeft");
            Int("GestureRight");
            Float("GestureLeftWeight");
            Float("GestureRightWeight");
        }

        static void Inputs()
        {
            var motions = new List<Motion>
            {
                // The screen also receives what the slider can move, to draw its mark.
                Copy("Shutter", "_Shutter", 1f, 1f, ToBoth),
                Copy("Aperture", "_Aperture", 1f, 1f, ToBoth),
                Copy("ISO", "_ISO", 1f, 1f, ToBoth),
                Copy("EVComp", "_EVComp", 1f, 1f, ToBoth),
                Copy("Focus", "_Focus", 1f, 1f, ToBoth),
                Copy("SceneEV", "_SceneEV", 1f, 1f, ToBoth),
                Copy("Mode", "_Mode", 3f, 1f),
                Copy("AFMode", "_AFMode", 2f, 1f),
                // The focus area is the middle of the image (1) unless the
                // very centre is asked for (0).
                Tree(
                    "AFSpot > _AFArea",
                    Spec.P("AFSpot"),
                    At(0f, Clip("_AFArea middle", Frame, Mat("_AFArea", 1f))),
                    At(1f, Clip("_AFArea centre", Frame, Mat("_AFArea", 0f)))),
                // The point of the image that was touched, and whether the
                // camera follows what was there.
                Copy("AFX", "_AFX", 1f, 1f),
                Copy("AFY", "_AFY", 1f, 1f),
                Copy("Follow", "_Follow", 1f, 1f),
                // The screen shows a selfie as a mirror does.
                Copy("Selfie", "_Selfie", 1f, 1f, ToBoth),
                Copy("Peaking", "_Peaking", 1f, 1f),
                Copy("AutoISO", "_AutoISO", 1f, 1f),
                // The screen is drawn turned for the left hand, also the one the others see.
                Copy("Left", "_Left", 1f, 1f, ToBoth),
                // The screen receives these too, to say on their tiles whether they are on.
                Copy("TurnLock", "_TurnLock", 1f, 1f, ToBoth),
                Copy("Link", "_Link", 1f, 1f),
                Copy("VRCOut", "_VRCOut", 1f, 1f, ToBoth),
                // The page travels divided by 100 because VRChat limits floats to -1..1.
                Copy("Page", "_Page", 1f, 100f),

                // What the screen shows.
                Copy("UiTouch", "_UiTouch", 1f, 1f, ToLcd),
                Copy("UiSlider", "_UiSlider", 1f, 1f, ToLcd),
                Copy("UiShutter", "_UiShutter", 1f, 1f, ToLcd),
                Copy("UiModeBtn", "_UiModeBtn", 1f, 1f, ToLcd),
                Copy("UiQuick", "_UiQuick", 1f, 1f, ToLcd),
                Copy("UiInfo", "_UiInfo", 1f, 1f, ToLcd),
                Copy("UiFrame", "_UiFrame", 1f, 1f, ToLcd),
                Copy("UiGrid", "_UiGrid", 1f, 1f, ToLcd),
                Copy("UiMenu", "_UiMenu", Spec.MenuPages, 1f, ToLcd),
                Copy("UiDisp", "_UiDisp", Spec.DispLevels - 1, 1f, ToLcd),
                Copy("UiTarget", "_UiTarget", Spec.SliderTargets.Length - 1, 1f, ToLcd),
                Copy("UiPress", "_UiPress", Spec.PressTap, 1f, ToLcd),
                Copy(VRCamExpressions.Language, "_Lang", 1f, 1f, ToLcd),
                Copy("Silent", "_Silent", 1f, 1f, ToLcd),
                Copy("GripHold", "_GripHold", 1f, 1f, ToLcd),
                Copy("Monitor", "_Monitor", 1f, 1f, ToLcd),
                Copy("Sensor", "_SensorPick", Spec.Sensors.Length, 1f, ToLcd),
                Copy("Timer", "_Timer", Spec.TimerSeconds.Length, 1f, ToLcd),
                Copy("TimerLeft", "_TimerLeft", Spec.TimerSeconds.Max(), 1f, ToLcd),
                Copy("Tripod", "_Tripod", 1f, 1f, ToLcd),
                Copy("GripFree", "_GripFree", 1f, 1f, ToLcd),
            };

            // Holding. While the phone is loose its constraint keeps it fixed in
            // the world (https://creators.vrchat.com/common-components/constraints/).
            motions.Add(Tree(
                "Loose > freeze",
                Spec.P("Loose"),
                At(0f, Clip("Hold follow", Frame, Hold("FreezeToWorld", 0f))),
                At(1f, Clip("Hold fixed", Frame, Hold("FreezeToWorld", 1f)))));
            // With weight 0 the phone sits on its mount, at the standard grip.
            // With weight 1 it follows the mount with the offset its constraint
            // took when it stopped being frozen (it always takes it again
            // then, see VRCamBuilder), so it stays in the hand as it was taken.
            motions.Add(Tree(
                "Taken > weight",
                Spec.P("Taken"),
                At(0f, Clip("Grip standard", Frame, Hold("GlobalWeight", 0f))),
                At(1f, Clip("Grip as taken", Frame, Hold("GlobalWeight", 1f)))));

            // Where a real phone says the camera is: one object per axis. The
            // same clips tell the shader, which sends it back to the app next
            // to where the camera was in that frame (see VRCamPhone.cginc).
            foreach (var axis in new[]
            {
                new { Name = "PhX", Path = Spec.PhoneX, Along = Vector3.right },
                new { Name = "PhY", Path = Spec.PhoneY, Along = Vector3.up },
                new { Name = "PhZ", Path = Spec.PhoneZ, Along = Vector3.forward },
            })
            {
                Func<float, Motion> end = value => Clip(
                    axis.Name + " " + value,
                    Frame,
                    Placed(axis.Path, axis.Along * Spec.PhoneRange * value).Concat(new[] { Mat("_" + axis.Name, value) }).ToArray());
                motions.Add(Tree(axis.Name + " > place", Spec.P(axis.Name), At(-1f, end(-1f)), At(1f, end(1f))));
            }

            // How long the cameras of the capture stay on after a shot, as the
            // speed of the state that waits for it (see Spec.Window and the
            // exposure layer). In P and A, one time for all; in S and M, by
            // the time of the control. Between two times of the control the
            // tree blends their speeds, and each is the one of the next
            // slower time, so the wait is never shorter than the exposure.
            var windowAuto = Clip("Window auto", Frame, Aap(ExpSpeed, 1f / Spec.WindowAuto));
            var windowByTime = Tree(
                "Shutter > window",
                Spec.P("Shutter"),
                Enumerable.Range(0, Spec.ShutterSteps + 1)
                    .Select(index => At(index / (float)Spec.ShutterSteps, Clip("Window " + index, Frame, Aap(ExpSpeed, 1f / Spec.Window(index)))))
                    .ToArray());
            motions.Add(Tree(
                "Mode > window",
                Spec.P("Mode"),
                At(0f, windowAuto),
                At(1f, windowAuto),
                At(2f, windowByTime),
                At(3f, windowByTime)));

            // Zoom: besides the value for the shader, it moves the field of view of the
            // cameras that look at the world: the ones of the live view and of every
            // sensor. The curve is not linear, which is why it has several points.
            const int steps = 32;
            var zoom = new KeyValuePair<float, Motion>[steps + 1];
            for (int i = 0; i <= steps; i++)
            {
                float z = i / (float)steps;
                float fov = Spec.FieldOfView(z);
                var curves = new List<Curve> { Mat("_Zoom", z), MatAt(Spec.Lcd, "_Zoom", z) };
                curves.AddRange(Spec.LookingPaths().Select(path => Fov(path, fov)));
                zoom[i] = At(z, Clip("Zoom " + i, Frame, curves.ToArray()));
            }
            motions.Add(Tree("Zoom", Spec.P("Zoom"), zoom));

            // Analog trigger of the hand that holds the camera. The screen
            // draws it around its shutter button.
            var trig0 = Clip("Trig 0", Frame, Aap(Trig, 0f), MatAt(Spec.Lcd, "_TrigPull", 0f));
            var trig1 = Clip("Trig 1", Frame, Aap(Trig, 1f), MatAt(Spec.Lcd, "_TrigPull", 1f));
            motions.Add(Tree(
                "Trigger hand",
                Spec.P("Left"),
                At(0f, Tree("Right trigger", "GestureRightWeight", At(0f, trig0), At(1f, trig1))),
                At(1f, Tree("Left trigger", "GestureLeftWeight", At(0f, trig0), At(1f, trig1)))));

            var root = new BlendTree { name = "Inputs", blendType = BlendTreeType.Direct, hideFlags = HideFlags.HideInHierarchy };
            root.children = motions.Select(m => new ChildMotion { motion = m, directBlendParameter = One, timeScale = 1f }).ToArray();
            AssetDatabase.AddObjectToAsset(root, controller);

            State(Layer("VRCam Inputs"), "Inputs", root, 1, 0);
        }

        static void Power()
        {
            var machine = Layer("VRCam Power");
            var off = State(machine, "Off", Clip("Power off", Frame, Active(Spec.Rig, false), Active(Spec.Local, false), Active(Spec.Stage, false)), 1, 0);
            var local = State(machine, "On (local)", Clip("Power on local", Frame, Active(Spec.Rig, true), Active(Spec.Local, true), Active(Spec.Stage, true)), 0, 2);
            var remote = State(machine, "On (remote)", Clip("Power on remote", Frame, Active(Spec.Rig, true), Active(Spec.Local, false), Active(Spec.Stage, false)), 2, 2);
            string on = Spec.P("On");
            Go(off, local, Gt(on, 0.5f), If("IsLocal"));
            Go(off, remote, Gt(on, 0.5f), IfNot("IsLocal"));
            Go(local, off, Lt(on, 0.5f));
            Go(remote, off, Lt(on, 0.5f));
        }

        // Phone mode: a real phone, tracked by its app, takes the place of the
        // prop (see docs/phone-link.md). The stage stops following the avatar
        // and stays fixed in the world, the mount follows the phone inside it
        // (see Hand) and the window of the game shows the image and the data
        // the companion app needs (`_Phone`, see VRCamPhone.cginc).
        //
        // Only for whoever carries the prop, and only while the companion app
        // is there: without it nothing would move the camera.
        static void PhoneLayer()
        {
            string on = Spec.P("On");
            string phone = Spec.P("Phone");
            string link = Spec.P("Link");
            var freeze = EditorCurveBinding.FloatCurve(Spec.Stage, typeof(VRCParentConstraint), "FreezeToWorld");
            Func<string, float, AnimationClip> clip = (name, value) => Clip(name, Frame, new Curve { Binding = freeze, Value = value }, Mat("_Phone", value), Aap(PhoneOn, value));
            var machine = Layer("VRCam Phone");
            var hand = State(machine, "In the hand", clip("Phone off", 0f), 1, 0);
            var real = State(machine, "Real phone", clip("Phone on", 1f), 1, 2);
            Go(hand, real, If("IsLocal"), Gt(on, 0.5f), Gt(phone, 0.5f), Gt(link, 0.5f));
            Go(real, hand, Lt(on, 0.5f));
            Go(real, hand, Lt(phone, 0.5f));
            Go(real, hand, Lt(link, 0.5f));
        }

        // One of the three turns of the real phone. The parameter, 0 to 1, is
        // the moment of a clip that goes from -180 to 180 degrees at an even
        // pace. A blend of two clips would not do: what is halfway between
        // two rotations is not halfway for the parameter.
        static void PhoneTurn(string name, string path, int axis)
        {
            var clip = new AnimationClip { name = name + " turn", frameRate = 60f };
            var names = new[] { "x", "y", "z" };
            for (int i = 0; i < 3; i++)
            {
                var curve = i == axis ? AnimationCurve.Linear(0f, -180f, 1f, 180f) : AnimationCurve.Constant(0f, 1f, 0f);
                AnimationUtility.SetEditorCurve(clip, EditorCurveBinding.FloatCurve(path, typeof(Transform), "localEulerAnglesRaw." + names[i]), curve);
            }
            AnimationUtility.SetEditorCurve(clip, Mat("_" + name, 0f).Binding, AnimationCurve.Linear(0f, 0f, 1f, 1f));
            AssetDatabase.AddObjectToAsset(clip, controller);
            var state = State(Layer("VRCam Phone " + name.Substring(2).ToLowerInvariant()), "Turn", clip, 1, 0);
            state.timeParameterActive = true;
            state.timeParameter = Spec.P(name);
        }

        static void Hand()
        {
            string leftHanded = Spec.P("Left");
            var machine = Layer("VRCam Hand");
            // The left hand holds the phone turned half a turn (see Anchor-L), so
            // the cameras turn back: the photo comes out upright in both hands.
            // In phone mode they stay as the hand needs them, because the
            // screen does too: the companion app turns the whole phone back.
            foreach (bool phone in new[] { false, true })
            {
                foreach (bool left in new[] { false, true })
                {
                    string name = (phone ? "Real phone, " : string.Empty) + (left ? "left hand" : "right hand");
                    var state = State(machine, name, Clip("Hand: " + name, Frame, MountOn(left ? 1f : 0f, phone ? 1f : 0f).Concat(Roll(left)).ToArray()), left ? 2 : 0, phone ? 2 : 0);
                    FromAny(
                        machine,
                        state,
                        left ? Gt(leftHanded, 0.5f) : Lt(leftHanded, 0.5f),
                        phone ? Gt(PhoneOn, 0.5f) : Lt(PhoneOn, 0.5f));
                }
            }
        }

        // A selfie: the cameras that look at the world, the ones of the live
        // view and of each sensor, turn half a turn around their up and look
        // out of the screen. The
        // processing cameras stay as they are; the shader is told (`_Selfie`)
        // and works out the rest: where that camera is, which way its image
        // is up and the mirror image the screen shows.
        static void SelfieLayer()
        {
            string selfie = Spec.P("Selfie");
            var machine = Layer("VRCam Selfie");
            Func<bool, Curve[]> look = back => Spec.LookingPaths()
                .SelectMany(path => Turned(path, back ? new Quaternion(0f, 1f, 0f, 0f) : Quaternion.identity))
                .ToArray();
            var lens = State(machine, "Out of the lens", Clip("Selfie off", Frame, look(false)), 1, 0);
            var screen = State(machine, "Out of the screen", Clip("Selfie on", Frame, look(true)), 1, 2);
            Go(lens, screen, Gt(selfie, 0.5f));
            Go(screen, lens, Lt(selfie, 0.5f));
        }

        // Follow focus (`Follow`) starts with a touch on the image and ends
        // with the next one (see TouchLayer). It also ends here, whoever
        // changes it, when the way of focusing changes: the focus mode, the
        // focus area, the camera turned round for a selfie or back, and the
        // camera turned off. There is one state for each combination, and
        // entering any of them ends it.
        static void FocusLayer()
        {
            string on = Spec.P("On");
            var machine = Layer("VRCam Focus");
            var frame = Clip("Focus frame", Frame, Aap(TickGrab, 0f));
            var off = State(machine, "Off", frame, 1, 0);
            Drivers(off, Set("Follow", 0f));
            FromAny(machine, off, Lt(on, 0.5f));
            for (int mode = 0; mode < 3; mode++)
            {
                foreach (bool spot in new[] { false, true })
                {
                    foreach (bool selfie in new[] { false, true })
                    {
                        string name = "AF mode " + mode + (spot ? ", centre" : ", middle") + (selfie ? ", selfie" : string.Empty);
                        var state = State(machine, name, frame, mode, 2 + (spot ? 2 : 0) + (selfie ? 1 : 0));
                        Drivers(state, Set("Follow", 0f));
                        var when = new List<Cond> { Gt(on, 0.5f) };
                        when.AddRange(Is(Spec.P("AFMode"), mode));
                        when.Add(spot ? Gt(Spec.P("AFSpot"), 0.5f) : Lt(Spec.P("AFSpot"), 0.5f));
                        when.Add(selfie ? Gt(Spec.P("Selfie"), 0.5f) : Lt(Spec.P("Selfie"), 0.5f));
                        FromAny(machine, state, when.ToArray());
                    }
                }
            }
        }

        // `Grip` is 1 while the trigger of the hand that holds the phone is
        // being read; the trigger layer does nothing without it. VRChat gives
        // no trigger button: it gives the gesture of the hand and its weight
        // (see Spec, "Trigger").
        //
        //  - Fist: the weight is how far the trigger is pulled. Half a pull
        //    focuses and a full one shoots.
        //  - Rock N Roll and Thumbs Up also have the index on the trigger,
        //    but nothing says that their weight follows it; in the editor's
        //    emulator it is always 1. Coming from a gesture with the index
        //    off the trigger, or from the open hand to Rock N Roll, the
        //    gesture itself is the press, so it is read at once: a weight
        //    fixed at 1 shoots, and one that follows the trigger works as in
        //    Fist. Coming from Fist (the thumb was lifted, or the grip let
        //    go) nothing was pressed: the layer waits and reads the trigger
        //    only once the weight has been seen low, which a fixed weight
        //    never is. So no reading of the weight shoots by itself.
        //
        // A phone that was let go is not in the hand: its trigger does nothing.
        // Neither does it while a real phone takes its place.
        static void GripLayer()
        {
            string leftHanded = Spec.P("Left");
            string loose = Spec.P("Loose");
            var machine = Layer("VRCam Grip");
            var grip0 = Clip("Grip 0", Frame, Aap(Grip, 0f), MatAt(Spec.Lcd, "_GripOn", 0f));
            var grip1 = Clip("Grip 1", Frame, Aap(Grip, 1f), MatAt(Spec.Lcd, "_GripOn", 1f));
            var open = State(machine, "Open", grip0, 1, 0);
            var off = State(machine, "Index off the trigger", grip0, 3, 0);
            var fist = State(machine, "Fist", grip1, 1, 2);
            var pulled = State(machine, "Trigger in another gesture", grip1, 3, 2);
            var dwell = State(machine, "Gesture changed", Clip("Grip dwell", Spec.TrigDwell, Aap(Grip, 0f), MatAt(Spec.Lcd, "_GripOn", 0f)), 5, 2);
            var waiting = State(machine, "Waiting for the trigger", grip0, 5, 4);
            var others = new[] { off, fist, pulled, dwell, waiting };

            // Order matters: the first transition that is satisfied wins.
            foreach (var state in others)
            {
                Go(state, open, Gt(loose, 0.5f));
                Go(state, open, Gt(PhoneOn, 0.5f));
            }
            // The gesture counts only with the prop in the hand.
            Action<AnimatorState, AnimatorState, Cond, Cond> inHand = (from, to, whichHand, whichGesture) =>
                Go(from, to, whichHand, whichGesture, Lt(loose, 0.5f), Lt(PhoneOn, 0.5f));
            foreach (bool left in new[] { false, true })
            {
                var hand = left ? Gt(leftHanded, 0.5f) : Lt(leftHanded, 0.5f);
                string gesture = left ? "GestureLeft" : "GestureRight";
                string weight = left ? "GestureLeftWeight" : "GestureRightWeight";
                foreach (var state in others)
                {
                    Go(state, open, hand, Eq(gesture, Spec.GestureNeutral));
                }
                foreach (int lifted in Spec.TriggerOffGestures)
                {
                    foreach (var state in new[] { open, fist, pulled, dwell, waiting })
                    {
                        inHand(state, off, hand, Eq(gesture, lifted));
                    }
                }
                foreach (var state in new[] { open, off, pulled, dwell, waiting })
                {
                    inHand(state, fist, hand, Eq(gesture, Spec.GestureFist));
                }
                foreach (int pressed in new[] { Spec.GestureRockNRoll, Spec.GestureThumbsUp })
                {
                    Go(off, pulled, hand, Eq(gesture, pressed));
                    Go(fist, dwell, hand, Eq(gesture, pressed));
                }
                inHand(open, pulled, hand, Eq(gesture, Spec.GestureRockNRoll));
                inHand(open, dwell, hand, Eq(gesture, Spec.GestureThumbsUp));
                Go(waiting, pulled, hand, Lt(weight, Spec.TrigHalfRelease));
            }
            After(dwell, waiting);
        }

        // Takes the phone and lets it go. It starts in the hand, as a prop that
        // is simply attached; from the first time the grip of the controller
        // is closed, opening it leaves the phone where it is, and closing it
        // with the hand on the phone takes it again. The menu can leave it
        // fixed too ("Tripod"), and then only the menu brings it back.
        //
        // A phone that was let go is taken as it is: in any direction, even
        // crooked, and it stays like that in the hand (`Taken`, see Spec.GrabTake).
        // It goes back to the standard grip when it is turned on, when the
        // menu brings it back and with "Free grip" turned off.
        //
        // Only the client of whoever carries the prop decides: it writes
        // `Loose` and `Taken`, which are synced, and everybody's constraint
        // follows them.
        //
        // In phone mode the prop sits on its mount, and the mount follows the
        // real phone: nothing can be taken or let go. The others keep seeing
        // the prop in the hand.
        static void GrabLayer()
        {
            string on = Spec.P("On");
            string tripod = Spec.P("Tripod");
            string gripHold = Spec.P("GripHold");
            string leftHanded = Spec.P("Left");
            string near = Spec.T("Hand");
            string gripFree = Spec.P("GripFree");
            string taken = Spec.P("Taken");
            var machine = Layer("VRCam Grab");
            var frame = Clip("Grab frame", Frame, Aap(TickGrab, 0f));
            var off = State(machine, "Off", frame, 1, 0);
            var inHand = State(machine, "In the hand", frame, 1, 2);
            var held = State(machine, "Held", frame, 1, 4);
            var letting = State(machine, "Letting go", Clip("Grab letting go", Spec.GrabRelease, Aap(TickGrab, 0f)), 3, 4);
            var loose = State(machine, "Loose", frame, 3, 6);
            var fixedState = State(machine, "Tripod", frame, 5, 2);
            // Still frozen, with the weight of the constraint already at 1.
            var taking = State(machine, "Taking it as it is", Clip("Grab taking", Spec.GrabTake, Aap(TickGrab, 0f)), 3, 8);
            var snap = State(machine, "Back to the standard grip", frame, 1, 6);
            var real = State(machine, "Real phone", frame, 5, 4);

            Drivers(off, Set("Loose", 0f), Set("Tripod", 0f), Set("Taken", 0f));
            Drivers(inHand, Set("Loose", 0f), Set("Taken", 0f));
            Drivers(held, Set("Loose", 0f));
            Drivers(loose, Set("Loose", 1f));
            Drivers(fixedState, Set("Loose", 1f));
            Drivers(taking, Set("Taken", 1f));
            Drivers(snap, Set("Taken", 0f));
            Drivers(real, Set("Loose", 0f), Set("Tripod", 0f), Set("Taken", 0f));

            Go(off, inHand, Gt(on, 0.5f));
            foreach (var state in new[] { inHand, held, letting, loose, fixedState, taking, snap, real })
            {
                Go(state, off, Lt(on, 0.5f));
            }
            foreach (var state in new[] { inHand, held, letting, loose, fixedState, taking, snap })
            {
                Go(state, real, Gt(PhoneOn, 0.5f));
            }
            Go(real, inHand, Lt(PhoneOn, 0.5f));
            foreach (var state in new[] { inHand, held, letting, loose, taking, snap })
            {
                Go(state, fixedState, Gt(tripod, 0.5f));
            }
            Go(fixedState, inHand, Lt(tripod, 0.5f));
            Go(held, inHand, Lt(gripHold, 0.5f));
            Go(loose, inHand, Lt(gripHold, 0.5f));
            Go(held, snap, Lt(gripFree, 0.5f), Gt(taken, 0.5f));
            After(taking, held);
            After(snap, held);

            foreach (bool left in new[] { false, true })
            {
                var hand = left ? Gt(leftHanded, 0.5f) : Lt(leftHanded, 0.5f);
                string gesture = left ? "GestureLeft" : "GestureRight";
                foreach (int closed in Spec.GripGestures)
                {
                    Go(inHand, held, Gt(gripHold, 0.5f), hand, Eq(gesture, closed));
                    Go(letting, held, hand, Eq(gesture, closed));
                    Go(loose, taking, Gt(near, 0.5f), hand, Eq(gesture, closed), Gt(gripFree, 0.5f));
                    Go(loose, snap, Gt(near, 0.5f), hand, Eq(gesture, closed), Lt(gripFree, 0.5f));
                }
                Go(held, letting, new[] { hand }.Concat(Spec.GripGestures.Select(closed => Ne(gesture, closed))).ToArray());
            }
            After(letting, loose);
        }

        // `TimerOn` is synced: it tells the others that the next shot waits.
        static void TimerLayer()
        {
            string timer = Spec.P("Timer");
            var machine = Layer("VRCam Timer");
            var frame = Clip("Timer frame", Frame, Aap(TickGrab, 0f));
            var off = State(machine, "Off", frame, 1, 0);
            var on = State(machine, "On", frame, 1, 2);
            Drivers(off, Set("TimerOn", 0f));
            Drivers(on, Set("TimerOn", 1f));
            Go(off, on, Gt(timer, 0.5f));
            Go(on, off, Lt(timer, 0.5f));
        }

        // One second of the self-timer: the lamp of the back and a tick,
        // `beats` times. The lamp is part of the screen, lit by a value of
        // its material; the tick is asked of the sound layer.
        static AnimationClip CountClip(string name, int beats)
        {
            var clip = TriggerClip(name, 1f, false, false, false);
            var starts = Enumerable.Range(0, beats).Select(i => i / (float)beats).ToArray();
            float length = Mathf.Min(Spec.LampOn, 0.5f / beats);
            Pulse(clip, MatAt(Spec.Lcd, "_Lamp", 0f).Binding, 1f, length, starts);
            Pulse(clip, Aap(SndTick, 0f).Binding, 1f, length, starts);
            return clip;
        }

        // What a state of the trigger tells the shader (half a pull) and asks
        // of the sound layer. The full pull reaches the shader from the
        // exposure layer, which turns the cameras of the capture on with it.
        static AnimationClip TriggerClip(string name, float length, bool half, bool shutterSound, bool beep)
        {
            return Clip(
                name,
                length,
                Mat("_Half", half ? 1f : 0f),
                Aap(SndShutter, shutterSound ? 1f : 0f),
                Aap(SndBeep, beep ? 1f : 0f),
                Aap(SndTick, 0f));
        }

        // The trigger of the hand: half a pull focuses and a full one shoots. In
        // AF-S the camera focuses first; a full pull that arrives meanwhile is
        // kept and shoots as soon as the focus is there, so that a quick
        // press is not lost. A touch on the image (`Tap`, see TouchLayer)
        // focuses at once, as half a pull does, on what the camera then
        // follows or, when the touch ended the follow focus, on the focus area.
        //
        // The self-timer counts in states of one second. Whoever carries the
        // prop counts the seconds that are left (`TimerLeft`) and at the end
        // focuses and shoots; the others only know that it is counting
        // (`Count`) and blink and tick at the slow pace until it stops.
        static void Trigger()
        {
            string shoot = Spec.P("Shoot");
            string afMode = Spec.P("AFMode");
            string timer = Spec.P("Timer");
            string timerOn = Spec.P("TimerOn");
            string count = Spec.P("Count");
            string left = Spec.P("TimerLeft");
            string on = Spec.P("On");
            string tap = Spec.P("Tap");
            var machine = Layer("VRCam Trigger");

            var idle = State(machine, "Idle", TriggerClip("Trigger idle", Frame, false, false, false), 1, 0);
            var halfAf = State(machine, "Half (focusing)", TriggerClip("Trigger focusing", Spec.AfTime, true, false, false), 0, 2);
            var halfLocked = State(machine, "Half (locked)", TriggerClip("Trigger locked", Frame, true, false, true), 0, 4);
            var halfFree = State(machine, "Half (no lock)", TriggerClip("Trigger half", Frame, true, false, false), 1, 3);
            var shootAf = State(machine, "Menu shot (focusing)", TriggerClip("Trigger menu", Spec.AfTime, true, false, false), 2, 2);
            var full = State(machine, "Full", TriggerClip("Trigger full", Spec.FullTime, true, true, false), 1, 6);
            var fullHold = State(machine, "Full (held)", TriggerClip("Trigger held", Frame, true, true, false), 1, 8);
            var halfAfter = State(machine, "Half (after shot)", TriggerClip("Trigger after", Frame, true, false, false), 2, 5);
            var halfAsked = State(machine, "Half (focusing, shot asked)", TriggerClip("Trigger asked", Spec.AfTime, true, false, false), 0, 6);
            // Half a pull let go for a moment, so that the camera focuses again at a new point.
            var refocus = State(machine, "Half (new point)", TriggerClip("Trigger new point", 2f * Frame, false, false, false), 0, 0);
            // Focus from a touch on the image.
            var touchAf = State(machine, "Touch (focusing)", TriggerClip("Trigger touch", Spec.AfTime, true, false, false), 3, 2);
            var touchLocked = State(machine, "Touch (locked)", TriggerClip("Trigger touch locked", Spec.TouchAfHold, true, false, true), 3, 4);
            var touchFree = State(machine, "Touch (no lock)", TriggerClip("Trigger touch half", Spec.TouchAfHold, true, false, false), 3, 5);
            var touchAgain = State(machine, "Touch (again)", TriggerClip("Trigger touch again", 2f * Frame, false, false, false), 3, 0);

            // Self-timer.
            var starts = new AnimatorState[Spec.TimerSeconds.Length];
            for (int choice = 0; choice < starts.Length; choice++)
            {
                starts[choice] = State(machine, "Timer start (" + Spec.TimerSeconds[choice] + " s)", TriggerClip("Trigger timer start " + choice, Frame, false, false, false), 4, choice);
                // One more than the seconds: each second takes one on entering.
                Drivers(starts[choice], Set("Count", 1f), Set("TimerLeft", Spec.TimerSeconds[choice] + 1f), Set("Half", 0f), Set("AFLock", 0f));
            }
            var slow = new[]
            {
                State(machine, "Timer A", CountClip("Trigger timer A", 1), 5, 6),
                State(machine, "Timer B", CountClip("Trigger timer B", 1), 6, 6),
            };
            var fast = new[]
            {
                State(machine, "Timer fast A", CountClip("Trigger timer fast A", 3), 5, 8),
                State(machine, "Timer fast B", CountClip("Trigger timer fast B", 3), 6, 8),
            };
            var timerDone = State(machine, "Timer done", TriggerClip("Trigger timer done", Frame, false, false, false), 4, 8);
            var timerCancel = State(machine, "Timer cancelled", TriggerClip("Trigger timer cancelled", Frame, false, false, false), 7, 7);
            var timerOthers = State(machine, "Timer end (others)", TriggerClip("Trigger timer others", Spec.TouchShoot, false, false, false), 7, 9);

            // A touch that arrived while the trigger was busy is forgotten here.
            Drivers(idle, Set("Half", 0f), Set("Full", 0f), Set("AFLock", 0f), Set("Tap", 0f));
            Drivers(touchAf, Set("Half", 1f), Set("Tap", 0f));
            Drivers(touchLocked, Set("AFLock", 1f));
            Drivers(touchAgain, Set("Half", 0f), Set("AFLock", 0f));
            Drivers(refocus, Set("Half", 0f), Set("AFLock", 0f));
            Drivers(halfAf, Set("Half", 1f));
            Drivers(halfLocked, Set("AFLock", 1f));
            Drivers(halfFree, Set("Half", 1f));
            Drivers(shootAf, Set("Half", 1f));
            // `Full` opens the shutter: the exposure layer reads it.
            Drivers(full, Set("Full", 1f));
            // The shot of the self-timer raises `Shoot` for the others; it ends here.
            Drivers(fullHold, Set("Full", 0f), Set("Shoot", 0f));
            foreach (var tick in slow.Concat(fast))
            {
                Drivers(tick, Add("TimerLeft", -1f));
            }
            Drivers(timerDone, Set("Count", 0f), Set("TimerLeft", 0f), Set("Shoot", 1f));
            Drivers(timerCancel, Set("Count", 0f), Set("TimerLeft", 0f));

            // Order matters: the first transition that is satisfied wins.
            // For the others the count starts when `Count` arrives.
            foreach (var state in new[] { idle, halfAf, halfLocked, halfFree, halfAfter })
            {
                Go(state, slow[0], IfNot("IsLocal"), Gt(count, 0.5f));
            }
            for (int choice = 0; choice < starts.Length; choice++)
            {
                Go(idle, starts[choice], new[] { If("IsLocal"), Gt(shoot, 0.5f) }.Concat(Is(timer, choice + 1)).ToArray());
            }
            Go(idle, shootAf, Gt(shoot, 0.5f), Lt(timerOn, 0.5f));
            Go(idle, halfAf, Gt(Grip, 0.5f), Gt(Trig, Spec.TrigHalf), Lt(afMode, 0.5f));
            Go(idle, halfFree, Gt(Grip, 0.5f), Gt(Trig, Spec.TrigHalf), Gt(afMode, 0.5f));
            Go(idle, touchAf, Gt(tap, 0.5f), Lt(afMode, 1.5f));

            // AF-S: focuses first; only once focus is locked can it shoot. A
            // full pull meanwhile is kept.
            for (int choice = 0; choice < starts.Length; choice++)
            {
                Go(halfAf, starts[choice], new[] { If("IsLocal"), Gt(Grip, 0.5f), Gt(Trig, Spec.TrigFull) }.Concat(Is(timer, choice + 1)).ToArray());
            }
            Go(halfAf, halfAsked, Gt(Grip, 0.5f), Gt(Trig, Spec.TrigFull), Lt(timerOn, 0.5f));
            Go(halfAf, refocus, Gt(tap, 0.5f));
            Go(halfAf, idle, Lt(Grip, 0.5f));
            Go(halfAf, idle, Lt(Trig, Spec.TrigHalfRelease));
            After(halfAf, halfLocked);
            After(halfAsked, full);
            After(refocus, idle);

            // A touch on the image: the trigger and the shots of the menu
            // and of the screen take over from it, and another touch starts again.
            foreach (var touched in new[] { touchAf, touchLocked, touchFree })
            {
                Go(touched, idle, Gt(shoot, 0.5f));
                Go(touched, touchAgain, Gt(tap, 0.5f));
            }
            Go(touchAf, halfAf, Gt(Grip, 0.5f), Gt(Trig, Spec.TrigHalf), Lt(afMode, 0.5f));
            Go(touchAf, halfFree, Gt(Grip, 0.5f), Gt(Trig, Spec.TrigHalf), Gt(afMode, 0.5f));
            Go(touchLocked, halfLocked, Gt(Grip, 0.5f), Gt(Trig, Spec.TrigHalf));
            Go(touchFree, halfFree, Gt(Grip, 0.5f), Gt(Trig, Spec.TrigHalf));
            AfterIf(touchAf, touchFree, Gt(afMode, 0.5f));
            After(touchAf, touchLocked);
            After(touchLocked, idle);
            After(touchFree, idle);
            After(touchAgain, touchAf);
            Go(halfLocked, refocus, Gt(tap, 0.5f));
            Go(halfFree, refocus, Gt(tap, 0.5f));

            foreach (var half in new[] { halfLocked, halfFree, halfAfter })
            {
                for (int choice = 0; choice < starts.Length; choice++)
                {
                    Go(half, starts[choice], new[] { If("IsLocal"), Gt(Grip, 0.5f), Gt(Trig, Spec.TrigFull) }.Concat(Is(timer, choice + 1)).ToArray());
                }
                Go(half, full, Gt(Grip, 0.5f), Gt(Trig, Spec.TrigFull), Lt(timerOn, 0.5f));
                Go(half, idle, Lt(Grip, 0.5f));
                Go(half, idle, Lt(Trig, Spec.TrigHalfRelease));
            }

            After(shootAf, full);
            After(full, fullHold);
            Go(fullHold, halfAfter, Lt(Grip, 0.5f), Lt(shoot, 0.5f));
            Go(fullHold, halfAfter, Lt(Trig, Spec.TrigFullRelease), Lt(shoot, 0.5f));

            // The count. The last seconds go faster.
            float lastSeconds = Spec.TimerFast + 1.5f;
            foreach (var state in starts)
            {
                AfterIf(state, fast[0], Lt(left, lastSeconds));
                After(state, slow[0]);
            }
            foreach (var pace in new[] { slow, fast })
            {
                for (int turn = 0; turn < 2; turn++)
                {
                    var tick = pace[turn];
                    // The screen shutter stops it (it writes `Count`), and so
                    // do turning the self-timer off and turning the camera off.
                    Go(tick, timerCancel, If("IsLocal"), Lt(count, 0.5f));
                    Go(tick, timerCancel, If("IsLocal"), Lt(timer, 0.5f));
                    Go(tick, timerCancel, If("IsLocal"), Lt(on, 0.5f));
                    Go(tick, timerOthers, IfNot("IsLocal"), Lt(count, 0.5f));
                    AfterIf(tick, timerDone, If("IsLocal"), Lt(left, 1.5f));
                    AfterIf(tick, fast[1 - turn], If("IsLocal"), Lt(left, lastSeconds));
                    After(tick, slow[1 - turn]);
                }
            }
            // Focus and shot, as with the shot of the menu.
            After(timerDone, shootAf);
            After(timerCancel, idle);
            // The others wait a moment for `Shoot`: it comes with the end of the
            // count when there is a shot and does not when it was stopped.
            Go(timerOthers, shootAf, Gt(shoot, 0.5f));
            After(timerOthers, idle);
        }

        // The shutter and the cameras of the capture, only for whoever
        // carries the prop. The world is drawn at the size of the sensor
        // only while a photo is being taken (see Spec, "Live view and
        // capture"), so the full pull of the trigger reaches the shader
        // here, in the same clip that turns those cameras on: the frame in
        // which the shutter opens they are already drawing.
        //
        // `Full` comes from the trigger layer and lasts as long as its shot
        // (Spec.FullTime). When it ends the cameras stay on for as long as
        // the exposure can still last (`ExpSpeed`, see Spec.Window), and
        // another shot meanwhile starts again. The shader is told that they
        // are on (`_ShotOn`): it sums only the frames they drew.
        static void Exposure()
        {
            string full = Spec.P("Full");
            var machine = Layer("VRCam Exposure");
            Func<string, float, bool, bool, AnimationClip> clip = (name, length, pull, drawing) => Clip(
                name,
                length,
                new[] { Mat("_Full", pull ? 1f : 0f), Mat("_ShotOn", drawing ? 1f : 0f) }
                    .Concat(sensors.Select(set => Active(Spec.ShotGroup(set.Number), drawing)))
                    .ToArray());
            var closed = State(machine, "Closed", clip("Exposure closed", Frame, false, false), 1, 0);
            var shot = State(machine, "Shot", clip("Exposure shot", Frame, true, true), 1, 2);
            var open = State(machine, "Open", clip("Exposure open", 1f, false, true), 1, 4);
            open.speedParameterActive = true;
            open.speedParameter = ExpSpeed;
            Go(closed, shot, If("IsLocal"), Gt(full, 0.5f));
            Go(shot, open, Lt(full, 0.5f));
            Go(open, shot, Gt(full, 0.5f));
            After(open, closed);
        }

        static void Output()
        {
            string page = Spec.P("Page");
            string monitor = Spec.P("Monitor");
            var machine = Layer("VRCam Output");
            var off = State(machine, "Off", Clip("Output off", Frame, Active(Spec.CamOutput, false)), 1, 0);
            var on = State(machine, "On", Clip("Output on", Frame, Active(Spec.CamOutput, true)), 1, 2);
            Go(off, on, Gt(page, 0.005f));
            Go(off, on, Gt(monitor, 0.5f));
            Go(off, on, Gt(PhoneOn, 0.5f));
            Go(on, off, Lt(page, 0.005f), Lt(monitor, 0.5f), Lt(PhoneOn, 0.5f));
        }

        // The prop has one source of sound, and this layer plays on it what
        // the trigger layer asks for: the shutter and the tick of the
        // self-timer for everybody, and the beep of the focus only for
        // whoever carries the prop. A sound lasts while it is asked for, and
        // the shutter goes before the others. With the sound muted from the
        // menu nothing plays, and what was playing stops.
        static void Sound()
        {
            string silent = Spec.P("Silent");
            var machine = Layer("VRCam Sound");
            var frame = Clip("Sound frame", Frame, Aap(TickGrab, 0f));
            var quiet = State(machine, "Quiet", frame, 1, 0);
            var shutter = State(machine, "Shutter", frame, 0, 2);
            var tick = State(machine, "Tick", frame, 1, 2);
            var beep = State(machine, "Beep", frame, 2, 2);
            Play(shutter, sounds.Shutter, VolumeShutter);
            Play(tick, sounds.Tick, VolumeTick);
            Play(beep, sounds.Beep, VolumeBeep);
            var audible = Lt(silent, 0.5f);
            // Order matters: the first transition that is satisfied wins.
            foreach (var state in new[] { shutter, tick, beep })
            {
                Go(state, quiet, Gt(silent, 0.5f));
            }
            foreach (var state in new[] { quiet, tick, beep })
            {
                Go(state, shutter, audible, Gt(SndShutter, 0.5f));
            }
            Go(quiet, tick, audible, Gt(SndTick, 0.5f));
            Go(quiet, beep, audible, If("IsLocal"), Gt(SndBeep, 0.5f));
            Go(shutter, quiet, Lt(SndShutter, 0.5f));
            Go(tick, quiet, Lt(SndTick, 0.5f));
            Go(beep, quiet, Lt(SndBeep, 0.5f));
        }

        // Sensor size. The choice made in the menu decides (`Sensor`, 1 to N);
        // with the menu on automatic (0) the companion app decides
        // (`SensorAuto`) and, if it has not chosen either, the default size.
        //
        // Only for whoever carries the prop. For the others the layer stays
        // in its first state and the screen keeps the material of the prefab:
        // on standby and without processing textures, so their computers
        // reserve no memory for textures that are never drawn.
        static void Sensor()
        {
            string chosen = Spec.P("Sensor");
            string automatic = Spec.P("SensorAuto");
            const string local = "IsLocal";
            var machine = Layer("VRCam Sensor");
            var states = new AnimatorState[sensors.Length + 1];
            // The first one created is the layer's initial state.
            var standby = State(machine, "Standby (the others)", Clip("Sensor standby", Frame, Aap(TickGrab, 0f)), 1, 0);
            foreach (int number in Enumerable.Range(1, sensors.Length))
            {
                var set = sensors[number - 1];
                var clip = Clip(
                    "Sensor " + number,
                    Frame,
                    sensors.Select(other => Active(Spec.SensorGroup(other.Number), other.Number == number)).ToArray());
                Swap(clip, Spec.Pipeline, set.Pipeline);
                Swap(clip, Spec.Lcd, set.Lcd, Spec.LcdSlot);
                states[number] = State(machine, "Sensor " + number + " (" + Spec.SensorLabel(number) + ")", clip, number == Spec.DefaultSensor ? 0 : 2, number);
            }
            for (int number = 1; number <= sensors.Length; number++)
            {
                FromAny(machine, states[number], If(local), Gt(chosen, number - 0.5f), Lt(chosen, number + 0.5f));
                FromAny(machine, states[number], If(local), Lt(chosen, 0.5f), Gt(automatic, number - 0.5f), Lt(automatic, number + 0.5f));
            }
            FromAny(machine, states[Spec.DefaultSensor], If(local), Lt(chosen, 0.5f), Lt(automatic, 0.5f));
            FromAny(machine, standby, IfNot(local));
        }

        // ---- Touch --------------------------------------------------------
        static IEnumerable<string> TouchContacts()
        {
            for (int row = 0; row < Spec.Buttons; row++)
            {
                yield return Spec.T("B" + row);
            }
            for (int tile = 0; tile < Spec.Tiles; tile++)
            {
                yield return Spec.T("Q" + tile);
            }
            yield return Spec.T("Gate");
        }

        // The pen goes on the index finger of the hand that does not hold the
        // camera: it sits on the left one, and its constraint takes it to the
        // right one. The contacts of the screen exist only while it is shown.
        static void StylusLayer()
        {
            string on = Spec.P("On");
            string touch = Spec.P("UiTouch");
            string leftHanded = Spec.P("Left");
            var machine = Layer("VRCam Stylus");
            var hidden = State(machine, "Hidden", Clip("Stylus hidden", Frame, Active(Spec.Pen, false), PenWeight(0f), Active(Spec.Touch, false)), 1, 0);
            var inLeft = State(machine, "Left index", Clip("Stylus left", Frame, Active(Spec.Pen, true), PenWeight(0f), Active(Spec.Touch, true)), 0, 2);
            var inRight = State(machine, "Right index", Clip("Stylus right", Frame, Active(Spec.Pen, true), PenWeight(1f), Active(Spec.Touch, true)), 2, 2);
            Go(hidden, inLeft, Gt(on, 0.5f), Gt(touch, 0.5f), Lt(leftHanded, 0.5f));
            Go(hidden, inRight, Gt(on, 0.5f), Gt(touch, 0.5f), Gt(leftHanded, 0.5f));
            foreach (var shown in new[] { inLeft, inRight })
            {
                Go(shown, hidden, Lt(on, 0.5f));
                Go(shown, hidden, Lt(touch, 0.5f));
            }
            Go(inLeft, inRight, Gt(leftHanded, 0.5f));
            Go(inRight, inLeft, Lt(leftHanded, 0.5f));
        }

        // Buttons and quick menu. A control is known by its place as the user
        // sees it; the contacts are fixed to the body, and a left-handed user
        // holds the phone turned half a turn, so each control is read from the
        // contact at the opposite place: button k from 4 - k, tile i from 14 - i.
        //
        // A press writes its values on entering its state, shows for a moment
        // and then waits until the pen leaves the screen, so that holding the
        // pen down does not repeat it.
        //
        // A finger goes through the phone, so a control is pressed only from
        // `Armed`: the tip was well in front of the glass and out of every
        // control (see Spec.DepthAt). With the tip behind the glass the layer
        // is in `Idle`, which arms again only when the tip is back in front.
        // So a finger that goes right through presses once, not again on its
        // way out, and one that comes from behind the phone or through its
        // side presses nothing. After a press it is enough to take the tip
        // out of the glass by its front, so that quick taps all count.
        sealed class TouchBuilder
        {
            public AnimatorStateMachine Machine;
            public AnimatorState Idle, Armed, Wait;
            public AnimationClip Hold;
            int count;

            public AnimatorState Add(string name, int press, string contactRight, string contactLeft, IEnumerable<Cond> when, AnimationClip clip, AnimatorState then, params Drive[] drives)
            {
                var state = State(Machine, name, clip ?? Hold, 1 + count % 4, 2 + count / 4);
                count++;
                Drivers(state, new[] { Set("UiPress", press) }.Concat(drives).ToArray());
                string touch = Spec.P("UiTouch");
                string leftHanded = Spec.P("Left");
                Go(Armed, state, new[] { Gt(touch, 0.5f), Lt(leftHanded, 0.5f), Gt(contactRight, 0.5f) }.Concat(when).ToArray());
                Go(Armed, state, new[] { Gt(touch, 0.5f), Gt(leftHanded, 0.5f), Gt(contactLeft, 0.5f) }.Concat(when).ToArray());
                After(state, then ?? Wait);
                return state;
            }

            public void Button(string name, int button, IEnumerable<Cond> when, AnimationClip clip, AnimatorState then, params Drive[] drives)
            {
                Add(name, Spec.PressButton(button), Spec.T("B" + button), Spec.T("B" + (Spec.Buttons - 1 - button)), when, clip, then, drives);
            }

            public void Tile(string name, int tile, IEnumerable<Cond> when, params Drive[] drives)
            {
                Add(name, Spec.PressTile(tile), Spec.T("Q" + tile), Spec.T("Q" + (Spec.Tiles - 1 - tile)), when, null, null, drives);
            }

            // A tile that turns `parameter` on and off.
            public void Toggle(string name, int tile, string parameter, IEnumerable<Cond> when)
            {
                Tile(name + " on", tile, when.Concat(new[] { Lt(Spec.P(parameter), 0.5f) }), Set(parameter, 1f));
                Tile(name + " off", tile, when.Concat(new[] { Gt(Spec.P(parameter), 0.5f) }), Set(parameter, 0f));
            }
        }

        static void TouchLayer()
        {
            string disp = Spec.P("UiDisp");
            string menu = Spec.P("UiMenu");
            string count = Spec.P("Count");
            string depth = Spec.T("Depth");
            var machine = Layer("VRCam Touch");
            var frame = Clip("Touch frame", Frame, Aap(TickTouch, 0f));
            var b = new TouchBuilder
            {
                Machine = machine,
                Idle = State(machine, "Idle", frame, 0, 0),
                Armed = State(machine, "Armed", frame, 2, 0),
                Wait = State(machine, "Wait for release", frame, 5, 0),
                Hold = Clip("Touch hold", Spec.TouchHold, Aap(TickTouch, 0f)),
            };
            Drivers(b.Idle, Set("UiPress", 0f));
            Drivers(b.Armed, Set("UiPress", 0f));
            var released = TouchContacts().Select(contact => Lt(contact, 0.5f)).ToArray();
            // After a press: out by the front of the glass, the next touch
            // counts at once, so quick taps are not lost; out any other way
            // (through the back, or sideways inside the phone), it does not.
            var outByTheFront = released.Concat(new[] { Lt(depth, Spec.DepthFront) }).ToArray();
            Go(b.Wait, b.Armed, outByTheFront);
            Go(b.Wait, b.Idle, released);
            // Well in front of the glass and touching nothing: the next touch counts.
            Go(b.Idle, b.Armed, released.Concat(new[] { Lt(depth, Spec.DepthFar) }).ToArray());

            // With the screen cleared only the first button answers: it brings the rest back.
            var panel = new[] { Lt(disp, Spec.DispLevels - 1.5f) };

            // What is shown (Spec.DispLevels): each press goes to the next view.
            for (int value = 0; value < Spec.DispLevels; value++)
            {
                int next = (value + 1) % Spec.DispLevels;
                b.Button("Display " + next, Spec.ButtonDisp, Is(disp, value), null, null, Set("UiDisp", next), Set("UiMenu", 0f));
            }

            // The menu button opens the quick menu on its first page and closes
            // it from either one.
            var quick = panel.Concat(new[] { Gt(Spec.P("UiQuick"), 0.5f) }).ToArray();
            b.Button("Menu open", Spec.ButtonMenu, quick.Concat(new[] { Lt(menu, 0.5f) }), null, null, Set("UiMenu", 1f));
            b.Button("Menu close", Spec.ButtonMenu, quick.Concat(new[] { Gt(menu, 0.5f) }), null, null, Set("UiMenu", 0f));

            var modeButton = panel.Concat(new[] { Gt(Spec.P("UiModeBtn"), 0.5f) }).ToArray();
            for (int value = 0; value < 4; value++)
            {
                b.Button("Mode " + ((value + 1) % 4), Spec.ButtonMode, modeButton.Concat(Is(Spec.P("Mode"), value)), null, null, Set("Mode", (value + 1) % 4));
            }

            // Selfie: the camera looks out of the screen, and back out of the lens.
            b.Button("Selfie on", Spec.ButtonSelfie, panel.Concat(new[] { Lt(Spec.P("Selfie"), 0.5f) }), null, null, Set("Selfie", 1f));
            b.Button("Selfie off", Spec.ButtonSelfie, panel.Concat(new[] { Gt(Spec.P("Selfie"), 0.5f) }), null, null, Set("Selfie", 0f));

            // Shutter: the same shot as the one of the menu. The trigger layer does the rest.
            var shot = State(machine, "Shot (release)", frame, 5, 2);
            Drivers(shot, Set("Shoot", 0f));
            Go(shot, b.Armed, outByTheFront);
            Go(shot, b.Idle, released);
            b.Button(
                "Shot",
                Spec.ButtonShutter,
                panel.Concat(new[] { Gt(Spec.P("UiShutter"), 0.5f), Lt(count, 0.5f) }),
                Clip("Touch shot", Spec.TouchShoot, Aap(TickTouch, 0f)),
                shot,
                Set("Shoot", 1f));
            // While the self-timer counts, the same button stops it.
            b.Button("Timer stop", Spec.ButtonShutter, panel.Concat(new[] { Gt(Spec.P("UiShutter"), 0.5f), Gt(count, 0.5f) }), null, null, Set("Count", 0f));

            // The slider is a control like the others: while this press lasts,
            // the slider layer carries the place of the pen to the chosen value.
            b.Add("Slide", Spec.PressSlider, Spec.T("Gate"), Spec.T("Gate"), panel.Concat(new[] { Gt(Spec.P("UiSlider"), 0.5f) }), null, null);

            // Quick menu, over the image while it is open: three pages that
            // between them have every setting of the menu of VRChat.
            // Page 1: the camera.
            var tiles = quick.Concat(Is(menu, 1)).ToArray();
            for (int value = 0; value < 3; value++)
            {
                b.Tile("AF mode " + ((value + 1) % 3), Spec.TileAfMode, tiles.Concat(Is(Spec.P("AFMode"), value)), Set("AFMode", (value + 1) % 3));
            }
            b.Toggle("AF at the very centre", Spec.TileAfArea, "AFSpot", tiles);
            b.Toggle("Peaking", Spec.TilePeaking, "Peaking", tiles);
            b.Toggle("Auto ISO", Spec.TileAutoIso, "AutoISO", tiles);
            for (int value = 0; value <= Spec.TimerSeconds.Length; value++)
            {
                int next = (value + 1) % (Spec.TimerSeconds.Length + 1);
                b.Tile("Self-timer " + next, Spec.TileTimer, tiles.Concat(Is(Spec.P("Timer"), value)), Set("Timer", next));
            }
            for (int target = 0; target < Spec.TargetTiles; target++)
            {
                b.Tile("Slider moves " + Spec.SliderTargets[target], Spec.TileTarget + target, tiles, Set("UiTarget", target));
            }
            b.Toggle("Selfie tile", Spec.TileSelfie, "Selfie", tiles);
            b.Toggle("Grid", Spec.TileGrid, "UiGrid", tiles);
            b.Tile("Page 2", Spec.TilePage, tiles, Set("UiMenu", 2f));

            // Page 2: the phone.
            var phone = quick.Concat(Is(menu, 2)).ToArray();
            b.Toggle("Tripod", Spec.TileTripod, "Tripod", phone);
            b.Toggle("Hold with the grip", Spec.TileGrip, "GripHold", phone);
            b.Toggle("Free grip", Spec.TileFree, "GripFree", phone);
            b.Toggle("Lock orientation", Spec.TileLock, "TurnLock", phone);
            b.Toggle("Left-handed", Spec.TileLeft, "Left", phone);
            b.Toggle("Silent", Spec.TileSilent, "Silent", phone);
            for (int value = 0; value <= Spec.Sensors.Length; value++)
            {
                int next = (value + 1) % (Spec.Sensors.Length + 1);
                b.Tile("Sensor " + next, Spec.TileSensor, phone.Concat(Is(Spec.P("Sensor"), value)), Set("Sensor", next));
            }
            for (int value = 0; value < 4; value++)
            {
                b.Tile("Exposure mode " + ((value + 1) % 4), Spec.TileExpMode, phone.Concat(Is(Spec.P("Mode"), value)), Set("Mode", (value + 1) % 4));
            }
            b.Toggle("Monitor", Spec.TileMonitor, "Monitor", phone);
            b.Toggle("Image in VRChat camera", Spec.TileVrcOut, "VRCOut", phone);
            b.Tile("Page 3", Spec.TilePage, phone, Set("UiMenu", 3f));

            // Page 3: the screen. Two of its tiles hide what they are part of,
            // the quick menu and the whole touch panel, and the camera can be
            // turned off: the menu of VRChat brings each of them back.
            var screen = quick.Concat(Is(menu, 3)).ToArray();
            b.Toggle("Exposure data", Spec.TileInfo, "UiInfo", screen);
            b.Toggle("Focus frame", Spec.TileFrame, "UiFrame", screen);
            b.Toggle("Slider shown", Spec.TileSlider, "UiSlider", screen);
            b.Toggle("Shutter button shown", Spec.TileShutter, "UiShutter", screen);
            b.Toggle("Mode button shown", Spec.TileModeBtn, "UiModeBtn", screen);
            b.Tile("Quick menu hidden", Spec.TileQuick, screen, Set("UiQuick", 0f), Set("UiMenu", 0f));
            b.Tile("Touch panel off", Spec.TileTouch, screen, Set("UiTouch", 0f), Set("UiMenu", 0f));
            b.Toggle("Screen in Spanish", Spec.TileLang, VRCamExpressions.Language, screen);
            b.Tile("Power off", Spec.TilePower, screen, Set("UiMenu", 0f), Set("On", 0f));
            b.Tile("Page 1", Spec.TilePage, screen, Set("UiMenu", 1f));

            // The image itself, with the quick menu closed. Touching it starts
            // the follow focus on what is there: the place comes from the two
            // capsules of Spec ("TapX", "TapY"), read like the slider; for
            // the left hand, which holds the phone turned half a turn, the
            // image is the other way round on the body. Touching it again
            // ends the follow focus, and the camera focuses by itself again.
            // Either way the trigger layer focuses at once (`Tap`). The tip
            // has to lift before another touch counts.
            string tapX = Spec.T("TapX");
            string tapY = Spec.T("TapY");
            string follow = Spec.P("Follow");
            var lifted = State(machine, "Wait for the tip to lift", frame, 5, 4);
            Go(lifted, b.Armed, Lt(depth, Spec.DepthLift));
            Go(lifted, b.Idle, Gt(depth, Spec.DepthBehind));
            var overTheImage = panel.Concat(new[]
            {
                Gt(Spec.P("UiTouch"), 0.5f),
                Lt(menu, 0.5f),
                Lt(Spec.P("AFMode"), 1.5f),
                Gt(depth, Spec.DepthTap),
                Gt(tapX, Spec.TapMargin),
                Lt(tapX, Spec.TapNearX - Spec.TapMargin),
                Gt(tapY, Spec.TapMargin),
                Lt(tapY, Spec.TapNearY - Spec.TapMargin),
            }).ToArray();
            foreach (bool left in new[] { false, true })
            {
                var point = State(machine, left ? "Follow focus (left hand)" : "Follow focus", b.Hold, left ? 7 : 6, 4);
                Drivers(
                    point,
                    Set("UiPress", Spec.PressTap),
                    CopyRange(tapX, "AFX", 0f, Spec.TapNearX, left ? 0f : 1f, left ? 1f : 0f),
                    CopyRange(tapY, "AFY", 0f, Spec.TapNearY, left ? 0f : 1f, left ? 1f : 0f),
                    Set("Follow", 1f),
                    Set("Tap", 1f));
                Go(b.Armed, point, overTheImage.Concat(new[]
                {
                    Lt(follow, 0.5f),
                    left ? Gt(Spec.P("Left"), 0.5f) : Lt(Spec.P("Left"), 0.5f),
                }).ToArray());
                After(point, lifted);
            }
            var ends = State(machine, "Follow focus ends", b.Hold, 8, 4);
            Drivers(ends, Set("UiPress", Spec.PressTap), Set("Follow", 0f), Set("Tap", 1f));
            Go(b.Armed, ends, overTheImage.Concat(new[] { Gt(follow, 0.5f) }).ToArray());
            After(ends, lifted);

            // Asked last, after every control: the tip went behind the glass
            // without pressing anything, so what it touches from there does
            // not count.
            Go(b.Armed, b.Idle, Gt(depth, Spec.DepthBehind));
        }

        // The slider is fixed to the body, and it has to grow upwards, or to
        // the right with the phone standing up, however the phone is held.
        // That depends on which side of the phone is up in the world, which
        // the contacts of Spec.Level say: with its top or its free end up the
        // slider grows towards the top of the body (`Flip` 0), and with its
        // bottom or the end of the hand up, towards the bottom (`Flip` 1).
        //
        // Until a side is read the hand decides, as a phone lying down asks:
        // the right hand holds it with its top up and the left one, turned
        // half a turn, with its bottom up. With the orientation locked from
        // the menu what was read stays, as it does for the image.
        static void LevelLayer()
        {
            string leftHanded = Spec.P("Left");
            var unlocked = Lt(Spec.P("TurnLock"), 0.5f);
            var machine = Layer("VRCam Level");
            var plain = Clip("Level plain", Frame, Aap(Flip, 0f), MatAt(Spec.Lcd, "_Flip", 0f));
            var flipped = Clip("Level flipped", Frame, Aap(Flip, 1f), MatAt(Spec.Lcd, "_Flip", 1f));
            var handRight = State(machine, "Right hand", plain, 0, 0);
            var handLeft = State(machine, "Left hand", flipped, 0, 2);
            var readPlain = State(machine, "Top or free end up", plain, 2, 0);
            var readFlipped = State(machine, "Bottom or hand end up", flipped, 2, 2);
            Go(handRight, handLeft, Gt(leftHanded, 0.5f));
            Go(handLeft, handRight, Lt(leftHanded, 0.5f));
            for (int side = 0; side < Spec.LevelSides.Length; side++)
            {
                bool flips = Spec.LevelFlips(side);
                var over = Gt(Spec.T(Spec.LevelSides[side]), 0.5f);
                foreach (var from in new[] { handRight, handLeft, flips ? readPlain : readFlipped })
                {
                    Go(from, flips ? readFlipped : readPlain, unlocked, over);
                }
            }
        }

        // While the pen is on the track, the chosen value follows it. A
        // parameter is only written on entering a state, so two states take
        // turns, one per frame, and each one copies the place of the pen.
        //
        // The place is the proximity to the spheres beyond the ends of the track
        // (see VRCamSpec): the half where the value is high is read from the
        // sphere beyond the low end, which reads zero at the high end and past
        // it, and the other half from the other sphere. What is read is always
        // inside the range that is converted, so the value stays in 0..1. The
        // high end is the top of the body or, with `Flip`, its bottom.
        static void SliderLayer()
        {
            string gate = Spec.T("Gate");
            var machine = Layer("VRCam Slider");
            var frame = Clip("Slider frame", Frame, Aap(TickSlider, 0f));
            var idle = State(machine, "Idle", frame, 0, 0);
            // The touch layer says when the slider is being pressed: it knows
            // whether the slider is shown and whether the pen came from the front.
            var shown = new[] { Gt(gate, 0.5f) }.Concat(Is(Spec.P("UiPress"), Spec.PressSlider)).ToArray();
            for (int target = 0; target < Spec.SliderTargets.Length; target++)
            {
                foreach (bool flip in new[] { false, true })
                {
                    string name = Spec.SliderTargets[target] + (flip ? " (flipped)" : string.Empty);
                    string high = Spec.T(flip ? "SlideL" : "SlideR");   // beyond the end where the value is 1
                    string low = Spec.T(flip ? "SlideR" : "SlideL");
                    var upper = CopyRange(low, Spec.SliderTargets[target], 0f, Spec.SlideNear, 1f, 0f);
                    var lower = CopyRange(high, Spec.SliderTargets[target], 0f, Spec.SlideNear, 0f, 1f);
                    // The two halves overlap a little, so that the exact middle
                    // belongs to one of them; the upper one is asked first.
                    var inUpper = Lt(low, Spec.SlideMiddle + 0.001f);
                    var inLower = Gt(low, Spec.SlideMiddle);
                    int column = flip ? 5 : 1;
                    // Two states per half, A and B, to take turns.
                    var upperStates = new[] { State(machine, name + " upper A", frame, column, 1 + target), State(machine, name + " upper B", frame, column + 1, 1 + target) };
                    var lowerStates = new[] { State(machine, name + " lower A", frame, column + 2, 1 + target), State(machine, name + " lower B", frame, column + 3, 1 + target) };
                    var entry = shown.Concat(Is(Spec.P("UiTarget"), target)).Concat(new[] { flip ? Gt(Flip, 0.5f) : Lt(Flip, 0.5f) }).ToArray();
                    Go(idle, upperStates[0], entry.Concat(new[] { inUpper }).ToArray());
                    Go(idle, lowerStates[0], entry.Concat(new[] { inLower }).ToArray());
                    for (int turn = 0; turn < 2; turn++)
                    {
                        Drivers(upperStates[turn], upper);
                        Drivers(lowerStates[turn], lower);
                        foreach (var state in new[] { upperStates[turn], lowerStates[turn] })
                        {
                            Go(state, idle, Lt(gate, 0.5f));
                            Go(state, upperStates[1 - turn], Gt(gate, 0.5f), inUpper);
                            Go(state, lowerStates[1 - turn], Gt(gate, 0.5f), inLower);
                        }
                    }
                }
            }
        }
    }
}
