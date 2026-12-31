// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.
//
// Nitro Cam: image processing of the prop.
//
// A single quad with this material does all the work. Each pass is drawn
// only in the camera that corresponds to it (see VRCamCommon.cginc) and
// generates no pixels in the others:
//
//   State         resolves focus, exposure and shutter; feeds back into itself
//   Copy          stores the state for the next frame
//   Blur blocks   the largest defocus blur in each block of the image
//   Defocus blur  depth of field at half resolution
//   Motion        where everything came from since the previous frame (see VRCamMotion.cginc)
//   Exposure      sums frames while the shutter is open
//   Development   holds the capture with its noise and its depth
//   Output        data page or image for the VRChat window
//   VRC camera    the same, inside the VRChat camera
//
// The world is drawn at two sizes (see VRCamSpec.cs, "Live view and
// capture"). The blur blocks and the defocus blur exist once for each: for
// the live view, in every frame, and for the capture, while the shutter is
// open. The exposure and the development work on the capture. A pass of the
// capture defines VRCAM_SHOT before the code they all share.
Shader "VRCam/Pipeline"
{
    Properties
    {
        [Header(Textures)]
        _VRCamScene ("Scene", 2D) = "black" {}
        _VRCamDepth ("Depth", 2D) = "black" {}
        _VRCamDof ("Defocus blur", 2D) = "black" {}
        _VRCamBlurTile ("Largest blur in each block", 2D) = "black" {}
        _VRCamShotScene ("Capture: scene", 2D) = "black" {}
        _VRCamShotDepth ("Capture: depth", 2D) = "black" {}
        _VRCamShotDof ("Capture: defocus blur", 2D) = "black" {}
        _VRCamShotTile ("Capture: largest blur in each block", 2D) = "black" {}
        _VRCamAccum ("Accumulated", 2D) = "black" {}
        _VRCamRaw ("Capture", 2D) = "black" {}
        _VRCamStateA ("State A", 2D) = "black" {}
        _VRCamStateB ("State B", 2D) = "black" {}
        _VRCamNow ("This frame, small", 2D) = "black" {}
        _VRCamPrev ("Previous frame, small", 2D) = "black" {}
        _VRCamFlow ("Flow", 2D) = "black" {}
        _VRCamPath ("Path", 2D) = "black" {}
        _VRCamSensor ("Sensor (width, height, 1/width, 1/height)", Vector) = (2160, 1440, 0.000462963, 0.000694444)
        _VRCamImage ("Live view (width, height, 1/width, 1/height)", Vector) = (1080, 720, 0.000925926, 0.001388889)
        _SceneNear ("Scene near plane", Float) = 0.05
        _SceneFar ("Scene far plane", Float) = 1999.5
        [Header(Exposures)]
        _Trail ("Trail of what moves (0 copies as the game draws them, 1 trail)", Range(0, 1)) = 1
        [Header(Controls driven by the animator)]
        _Shutter ("Exposure time", Range(0, 1)) = 0.6667
        _Aperture ("Aperture", Range(0, 1)) = 0.375
        _ISO ("ISO", Range(0, 1)) = 0.0909
        _EVComp ("Compensation", Range(0, 1)) = 0.5
        _Zoom ("Zoom", Range(0, 1)) = 0.4511
        _Focus ("Manual focus", Range(0, 1)) = 0.5
        _SceneEV ("Scene EV", Range(0, 1)) = 0.6667
        _Mode ("Mode (0 P, 1 A, 2 S, 3 M)", Float) = 1
        _AFMode ("AF mode (0 AF-S, 1 AF-C, 2 MF)", Float) = 0
        _AFArea ("AF area (0 the very centre, 1 the middle of the image)", Float) = 1
        _AFX ("Touched point, across the screen", Range(0, 1)) = 0.5
        _AFY ("Touched point, up the screen", Range(0, 1)) = 0.5
        _Follow ("Follow focus on what was touched", Float) = 0
        _Selfie ("The camera looks out of the screen", Float) = 0
        _Peaking ("Peaking", Float) = 0
        _AutoISO ("Auto ISO", Float) = 1
        _Left ("Left-handed mode", Float) = 0
        _TurnLock ("Orientation locked", Float) = 0
        _Link ("App connected", Float) = 0
        _Page ("Requested page", Float) = 0
        _Half ("Trigger half-pressed", Float) = 0
        _Full ("Trigger fully pressed", Float) = 0
        _ShotOn ("The cameras of the capture are drawing", Float) = 0
        _VRCOut ("Image in the VRChat camera", Float) = 0
        _Phone ("A real phone moves the camera", Float) = 0
        _PhX ("Real phone: across", Range(-1, 1)) = 0
        _PhY ("Real phone: up", Range(-1, 1)) = 0
        _PhZ ("Real phone: along", Range(-1, 1)) = 0
        _PhYaw ("Real phone: yaw", Range(0, 1)) = 0.5
        _PhPitch ("Real phone: pitch", Range(0, 1)) = 0.5
        _PhRoll ("Real phone: roll", Range(0, 1)) = 0.5
        [Header(Screen)]
        _Quarter ("Quarter turns of the signs of the screen", Float) = 1
        _UiOpen ("Open on the screen", Float) = 0
        _UiScroll ("How far the settings are scrolled", Range(0, 1)) = 0
        _TimerLeft ("Seconds left of the self-timer", Float) = 0
        _OutSRGB ("The target stores sRGB", Float) = 1
    }

    SubShader
    {
        Tags { "Queue" = "Overlay+1000" "RenderType" = "Overlay" "IgnoreProjector" = "True" "DisableBatching" = "True" "VRCFallback" = "Hidden" }
        ZTest Always
        ZWrite Off
        Cull Off

        CGINCLUDE
        #pragma target 4.5
        ENDCG

        // ---- State ------------------------------------------------------
        Pass
        {
            Name "STATE"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                return VRCamFullscreen(v,VRCamIsPass(VRCAM_CODE_STATE_A));
            }

            // Mean luminance of the scene, with more weight at the center.
            float MeterScene()
            {
                // Always the same part of the image, whatever its size.
                float lod = max(log2(_VRCamImage.x / 33.75), 0.0);
                float3 sum = tex2Dlod(_VRCamScene, float4(0.5, 0.5, 0, lod)).rgb * 4.0;
                for (int i = 0; i < 4; i++)
                {
                    float2 d = float2(i < 2 ? -1.0 : 1.0, (i == 0 || i == 2) ? -1.0 : 1.0);
                    sum += tex2Dlod(_VRCamScene, float4(0.5 + d * 0.15, 0, lod)).rgb * 2.0;
                    sum += tex2Dlod(_VRCamScene, float4(0.5 + d * 0.32, 0, lod)).rgb;
                }
                return dot(sum / 16.0, float3(0.2126, 0.7152, 0.0722));
            }

            // The nearest thing around a point of the image, `extent` of its
            // height across.
            float NearestAround(float2 middle, float extent)
            {
                float best = 1.0e5;
                for (int y = -2; y <= 2; y++)
                {
                    for (int x = -2; x <= 2; x++)
                    {
                        float2 uv = middle + float2(x, y) * extent * 0.5 * float2(_VRCamSensor.y * _VRCamSensor.z, 1.0);
                        float z = VRCamSceneDepth(uv);
                        if (!VRCamIsSky(z))
                        {
                            best = min(best, z);
                        }
                    }
                }
                return best;
            }

            // What takes up the middle of the image: of the distances read
            // over it, the one that most of the image agrees with, where a
            // reading counts the more the nearer it is to the centre. One
            // thing in the middle wins over the background around it, and
            // over something small that crosses in front.
            float MeasureMiddle()
            {
                float z[25];
                float w[25];
                for (int n = 0; n < 25; n++)
                {
                    float2 d = VRCamCell(n, 5.0) - 2.0;
                    float2 uv = 0.5 + d * 0.11 * float2(_VRCamSensor.y * _VRCamSensor.z, 1.0);
                    z[n] = VRCamSceneDepth(uv);
                    w[n] = VRCamIsSky(z[n]) ? 0.0 : exp(-0.45 * dot(d, d));
                }
                float best = 1.0e5;
                float most = 0.0;
                for (int i = 0; i < 25; i++)
                {
                    float agreed = 0.0;
                    for (int k = 0; k < 25; k++)
                    {
                        agreed += abs(log2(z[k] / z[i])) < 0.2 ? w[k] : 0.0;
                    }
                    // Among equals, the nearest.
                    agreed *= w[i] > 0.0 ? 1.0 : 0.0;
                    if (agreed > most * 1.001 || (agreed > most * 0.999 && z[i] < best))
                    {
                        most = agreed;
                        best = z[i];
                    }
                }
                return best;
            }

            // The focus area: the middle of the image or, with the point, its
            // very centre.
            float MeasureFocus(float wide)
            {
                return wide > 0.5 ? MeasureMiddle() : NearestAround(float2(0.5, 0.5), 0.012);
            }

            // The middle of what is about `expected` meters away around the
            // point `at` of the image, `extent` of its height to each side:
            // what is about as far away is the thing that is followed.
            // Returns how much of it there is.
            float SubjectAround(float2 at, float expected, float extent, out float2 middle, out float metres)
            {
                float tolerance = max(0.25, expected * 0.12);
                float2 place = 0.0;
                float depth = 0.0;
                float total = 0.0;
                for (int y = -3; y <= 3; y++)
                {
                    for (int x = -3; x <= 3; x++)
                    {
                        float2 d = float2(x, y) / 3.0;
                        float2 uv = at + d * extent * float2(_VRCamSensor.y * _VRCamSensor.z, 1.0);
                        if (uv.x > 0.0 && uv.x < 1.0 && uv.y > 0.0 && uv.y < 1.0)
                        {
                            float z = VRCamSceneDepth(uv);
                            float w = abs(z - expected) < tolerance ? exp(-2.0 * dot(d, d)) : 0.0;
                            place += uv * w;
                            depth += z * w;
                            total += w;
                        }
                    }
                }
                middle = place / max(total, 1.0e-6);
                metres = depth / max(total, 1.0e-6);
                return total;
            }

            // Follow focus. The thing that is followed was at `at` of the
            // image, `expected` meters away. It is looked for around that
            // point by its distance, and the middle of what is found is where
            // it is now; if nothing is there, because it moved fast, further
            // around. Returns how much of it was found (0: nothing) and
            // leaves the place and the distance.
            float FollowSubject(float2 at, float expected, out float2 found, out float metres)
            {
                float2 middle;
                float seen = SubjectAround(at, expected, 0.05, middle, metres);
                found = lerp(at, middle, 0.7);
                if (seen <= 0.05)
                {
                    seen = SubjectAround(at, expected, 0.2, middle, metres);
                    found = middle;
                }
                if (seen <= 0.05)
                {
                    found = at;
                    metres = expected;
                    seen = 0.0;
                }
                return seen;
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                int slot = (int)floor(i.uv.x * VRCAM_STATE_W);
                float now = VRCAM_NOW;
                float dt = VRCAM_DT;

                float4 pFocus = VRCamState(_VRCamStateB, ST_FOCUS);
                float4 pExpo = VRCamState(_VRCamStateB, ST_EXPO);
                float4 shot = VRCamState(_VRCamStateB, ST_SHOT);
                float4 pLive = VRCamState(_VRCamStateB, ST_LIVE);
                float4 pose1 = VRCamState(_VRCamStateB, ST_POSE1);
                float4 pose2 = VRCamState(_VRCamStateB, ST_POSE2);
                float4 pose3 = VRCamState(_VRCamStateB, ST_POSE3);
                float4 pMisc = VRCamState(_VRCamStateB, ST_MISC);
                float4 shot2 = VRCamState(_VRCamStateB, ST_SHOT2);
                float4 pTurn = VRCamState(_VRCamStateB, ST_TURN);
                float4 pTrack = VRCamState(_VRCamStateB, ST_TRACK);

                // The first frame (or a texture with garbage) starts from scratch.
                bool fresh = !(pFocus.r > 0.0 && pFocus.r < 1.0e6);
                if (fresh)
                {
                    pFocus = float4(2.0, 2.0, 2.0, -1.0);
                    pExpo = 0.0;
                    shot = 0.0;
                    pose1 = 0.0;
                    pose2 = 0.0;
                    pose3 = 0.0;
                    pMisc = 0.0;
                    shot2 = 0.0;
                    pTurn = 0.0;
                    pTrack = 0.0;
                }

                // ---- Where the camera is ----
                // The camera that looks at the world is this one or, for a
                // selfie, this one turned half a turn around its up: its
                // right and its forward are the opposite ones. The frame
                // before is kept too: the depth this pass reads is still the
                // one of that frame, and the trail of an exposure is the way
                // from there to here.
                float selfie = step(0.5, _Selfie);
                float side = selfie > 0.5 ? -1.0 : 1.0;
                VRCamPose cam;
                cam.right = unity_CameraToWorld._m00_m10_m20 * side;
                cam.up = unity_CameraToWorld._m01_m11_m21;
                cam.forward = unity_CameraToWorld._m02_m12_m22 * side;
                cam.position = _WorldSpaceCameraPos;
                VRCamPose old = VRCamReadPose(_VRCamStateB, ST_CAM1);
                if (fresh || !(dot(old.forward, old.forward) > 0.5))
                {
                    old = cam;
                }

                // ---- Which way is up ----
                // The top of the world as the image has it: x to its right, y
                // to its top. A position is left only when the phone is clearly
                // in another one, and with the lens pointing up or down the
                // last one stays.
                float turn = clamp(round(pTurn.r), 0.0, 3.0);
                float turnShot = clamp(round(pTurn.g), 0.0, 3.0);
                float2 top = float2(unity_CameraToWorld._m10, unity_CameraToWorld._m11);
                // With the orientation locked from the menu it stays as it is.
                if (_TurnLock < 0.5 && dot(top, top) > VRCAM_TURN_FLAT * VRCAM_TURN_FLAT)
                {
                    float angle = degrees(atan2(-top.x, top.y));
                    float away = angle - turn * 90.0;
                    away -= 360.0 * round(away / 360.0);
                    if (abs(away) > VRCAM_TURN_ANGLE)
                    {
                        turn = fmod(round(angle / 90.0) + 4.0, 4.0);
                    }
                }

                // The image of a selfie needs the opposite turn (see VRCamCommon.cginc).
                float turnImage = selfie > 0.5 ? fmod(4.0 - turn, 4.0) : turn;

                float halfNow = step(0.5, _Half);
                float fullNow = step(0.5, _Full);
                float shotOn = step(0.5, _ShotOn);
                float mode = round(_Mode);
                float afMode = round(_AFMode);
                float afArea = round(_AFArea);
                float autoIso = step(0.5, _AutoISO);
                float focal = VRCamFocalMM(_Zoom);
                float sceneEV = VRCamSceneEV(_SceneEV);
                float evComp = VRCamEVComp(_EVComp);

                // ---- Light meter ----
                float metered = sceneEV + log2(max(MeterScene(), 1.0e-4) / 0.18);
                float evS = fresh ? metered : lerp(pLive.a, metered, 1.0 - exp(-dt / 0.25));

                // ---- Exposure, in thirds of a stop ----
                const float K_SLOW = 33.0; // 1/60 s
                float k = round(saturate(_Shutter) * 54.0);
                float j = 3.0 + round(saturate(_Aperture) * 24.0);
                float m = autoIso > 0.5 ? 3.0 : round(saturate(_ISO) * 33.0);
                float target3 = round(3.0 * (evS - evComp));
                if (mode < 0.5)
                {
                    // P: starts from f/4, opens if there is too little light and closes if there is too much.
                    j = 12.0;
                    k = target3 - j + 15.0 + (m - 3.0);
                    float open = clamp(K_SLOW - k, 0.0, j - 3.0);
                    j -= open;
                    k += open;
                    float close = clamp(k - 48.0, 0.0, 27.0 - j);
                    j += close;
                    k -= close;
                }
                else if (mode < 1.5)
                {
                    // A: the aperture decides, the time is computed.
                    k = target3 - j + 15.0 + (m - 3.0);
                }
                else if (mode < 2.5)
                {
                    // S: the time decides, the aperture is computed.
                    j = target3 - (k - 15.0) + (m - 3.0);
                    if (autoIso > 0.5)
                    {
                        float up = clamp(3.0 - j, 0.0, 24.0 - m);
                        m += up;
                        j += up;
                    }
                    j = clamp(j, 3.0, 27.0);
                }
                if (mode < 1.5 && autoIso > 0.5)
                {
                    // Raises the ISO before dropping below 1/60 s.
                    float up = clamp(K_SLOW - k, 0.0, 24.0 - m);
                    m += up;
                    k += up;
                }
                if (mode > 2.5 && autoIso > 0.5)
                {
                    m = clamp(j + (k - 15.0) + 3.0 - target3, 0.0, 30.0);
                }
                k = clamp(k, 0.0, 54.0);
                float meter = (target3 - VRCamExposure3(k, j, m)) / 3.0;

                // ---- Focus ----
                float focus = pFocus.r;
                float afStart = pFocus.g;
                float afTarget = pFocus.b;
                float afT0 = pFocus.a;
                float locked = pMisc.b;
                bool halfRise = halfNow > 0.5 && pMisc.g < 0.5;

                // ---- Follow focus ----
                // A touch on the image starts it (`_Follow`, see the touch
                // layer of the animator) at the point that was touched. From
                // then on the point belongs to the world: wherever the camera
                // turns it is known where the thing was, and it is looked for
                // around there. Manual focus has none.
                float follow = step(0.5, _Follow) * step(afMode, 1.5);
                float3 trackAt = pTrack.rgb;
                float tracking = pTrack.a;
                float2 trackUV = float2(0.5, 0.5);
                float trackZ = focus;
                float trackSeen = 0.0;
                if (follow > 0.5)
                {
                    float2 at;
                    float expected;
                    if (tracking < 0.5)
                    {
                        // The screen shows a selfie as a mirror does.
                        at = clamp(float2(selfie > 0.5 ? 1.0 - _AFX : _AFX, _AFY), 0.02, 0.98);
                        expected = min(NearestAround(at, 0.012), _SceneFar);
                    }
                    else
                    {
                        float3 was = VRCamImagePoint(old, trackAt, focal);
                        at = was.xy;
                        expected = was.z;
                    }
                    float2 found;
                    float metres;
                    trackSeen = FollowSubject(at, expected, found, metres) > 0.0 ? 1.0 : 0.0;
                    if (trackSeen > 0.5 || tracking < 0.5)
                    {
                        trackAt = VRCamWorldPoint(old, found, metres, focal);
                    }
                    tracking = 1.0;
                    float3 here = VRCamImagePoint(cam, trackAt, focal);
                    trackUV = here.xy;
                    trackZ = here.z;
                    if (!(here.z > 0.0 && here.x > 0.0 && here.x < 1.0 && here.y > 0.0 && here.y < 1.0))
                    {
                        trackSeen = 0.0;
                        trackZ = focus;
                    }
                }
                else
                {
                    tracking = 0.0;
                    trackAt = 0.0;
                }

                if (afMode > 1.5)
                {
                    // Manual: the control sweeps from the minimum distance to infinity.
                    float diopters = lerp(1.0 / VRCAM_MIN_FOCUS, 0.0, saturate(_Focus));
                    focus = 1.0 / max(diopters, 1.0e-4);
                    locked = 0.0;
                    afT0 = -1.0;
                }
                else
                {
                    // Automatic: the camera keeps what is in the focus area
                    // (or what it follows) sharp by itself, all the time.
                    float measured = clamp(follow > 0.5 ? trackZ : MeasureFocus(afArea), VRCAM_MIN_FOCUS, 1.0e4);
                    bool single = afMode < 0.5;
                    if (single && halfRise)
                    {
                        // Single: half a pull focuses once...
                        afStart = focus;
                        afTarget = measured;
                        afT0 = now;
                        locked = 0.0;
                    }
                    if (halfNow < 0.5)
                    {
                        locked = 0.0;
                        afT0 = -1.0;
                    }
                    if (single && afT0 >= 0.0)
                    {
                        float u = saturate((now - afT0) / VRCAM_AF_TIME);
                        float d = lerp(1.0 / afStart, 1.0 / (follow > 0.5 ? measured : afTarget), u * u * (3.0 - 2.0 * u));
                        focus = 1.0 / max(d, 1.0e-4);
                        if (u >= 1.0)
                        {
                            locked = 1.0;
                            afT0 = -1.0;
                        }
                    }
                    else if (single && halfNow > 0.5 && follow < 0.5)
                    {
                        // ...and the focus stays there until release.
                    }
                    else
                    {
                        // Live, in continuous mode with the trigger at
                        // half-press, and whenever something is followed.
                        float quick = (halfNow > 0.5 || follow > 0.5) ? 0.08 : 0.16;
                        float d = lerp(1.0 / focus, 1.0 / measured, 1.0 - exp(-dt / quick));
                        focus = 1.0 / max(d, 1.0e-4);
                        locked = (halfNow > 0.5 && abs(1.0 / focus - 1.0 / measured) < 0.02) ? 1.0 : 0.0;
                    }
                }

                // ---- Shutter ----
                // With another sensor size, the exposure in progress and the held
                // capture were left in the textures of the previous size: they are discarded.
                bool sensorChanged = !fresh && shot2.a > 0.5 && abs(shot2.a - _VRCamSensor.x) > 0.5;
                float phase = sensorChanged ? 0.0 : pExpo.r;
                float t0 = pExpo.g;
                float frames = pExpo.b;
                float id = pExpo.a;
                float actual = pMisc.a;
                // The world is drawn at the size of the sensor only by the
                // cameras of the capture, which the animator turns on for
                // the shot (`_ShotOn`). The shutter opens in a frame they
                // draw, and a pull that finds them off waits for them. They
                // can go off before a long exposure ends (see Spec.Window in
                // VRCamSpec.cs): the frames they drew are counted apart, and
                // the development divides by them, so the photo is as
                // bright with fewer frames in it.
                float summed = pTurn.a;
                float taken = (fullNow > 0.5 && (pMisc.r > 0.5 || shotOn > 0.5)) ? 1.0 : 0.0;
                bool fullRise = fullNow > 0.5 && pMisc.r < 0.5 && shotOn > 0.5;
                if (fullRise && !(phase > 0.5 && phase < 1.5))
                {
                    // It opens: the settings and the pose of this shot are fixed.
                    phase = 1.0;
                    t0 = now;
                    frames = 0.0;
                    summed = 1.0;
                    id += 1.0;
                    float iso = VRCamISO(m);
                    shot = float4(VRCamShutterTime(k), VRCamFNumber(j), iso, VRCamGain(sceneEV, k, j, m));
                    shot2 = float4(VRCamNoiseModel(iso), evComp, 0.0);
                    pose1.rgb = cam.position;
                    pose2 = float4(cam.forward, focal);
                    pose3 = float4(cam.up, focus);
                    turnShot = turnImage;
                }
                else if (phase > 0.5 && phase < 1.5)
                {
                    frames += 1.0;
                    if (now - t0 >= shot.r)
                    {
                        // It closes: the development of this same frame holds the capture.
                        phase = 2.0;
                        pose1.a = now;
                        actual = now - t0;
                    }
                    else
                    {
                        summed += shotOn;
                    }
                }

                // ---- What moves on the screen ----
                // As in the app for phones, and at its pace.
                float4 ui1 = VRCamState(_VRCamStateB, ST_UI1);
                float4 ui2 = VRCamState(_VRCamStateB, ST_UI2);
                float4 ui3 = VRCamState(_VRCamStateB, ST_UI3);
                float quarter = clamp(round(_Quarter), 0.0, 3.0);
                float open = round(_UiOpen);
                float knob = open > 0.5 && open < 6.5 ? open : 0.0;
                bool automatic = knob < 1.5 ? false : knob < 2.5 ? mode < 1.5 : knob < 3.5 ? (mode < 0.5 || abs(mode - 2.0) < 0.5) : knob < 4.5 ? autoIso > 0.5 : knob > 5.5 && afMode < 1.5;
                float dialAt = VRCamDialAt((int)knob, automatic, float4(k, j, m, focus), knob < 1.5 ? _Zoom : knob < 2.5 ? _Shutter : knob < 3.5 ? _Aperture : knob < 4.5 ? _ISO : knob < 5.5 ? _EVComp : _Focus);
                float lightAt = round(saturate(_SceneEV) * 36.0);
                float soon = 1.0 - exp(-dt / 0.05);
                if (fresh || !(ui1.r >= 0.0 && ui1.r < 4.0))
                {
                    ui1 = float4(quarter, quarter, 1.0, 0.0);
                    ui2 = float4(dialAt, knob, 0.0, 0.0);
                    ui3 = float4(lightAt, 0.0, 0.0, 0.0);
                }
                // The signs turn by the shortest way.
                float way = quarter - ui1.r;
                way -= 4.0 * round(way / 4.0);
                ui1.r = abs(way) < 0.01 ? quarter : frac((ui1.r + way * (1.0 - exp(-dt / 0.08))) / 4.0 + 1.0) * 4.0;
                // What is laid out upright goes, and comes back turned.
                if (abs(quarter - ui1.g) > 0.5)
                {
                    ui1.b -= dt / 0.09;
                    ui1.g = ui1.b <= 0.0 ? quarter : ui1.g;
                }
                else
                {
                    ui1.b += dt / 0.17;
                }
                ui1.b = saturate(ui1.b);
                ui1.a = saturate(ui1.a + (abs(open - 8.0) < 0.5 ? 1.0 : -1.0) * dt / 0.2);
                ui2.a = saturate(ui2.a + (abs(open - 9.0) < 0.5 ? 1.0 : -1.0) * dt / 0.2);
                // A dial opens where the camera is, and follows it.
                ui2.r = abs(ui2.g - knob) > 0.5 ? dialAt : lerp(ui2.r, dialAt, soon);
                ui2.g = knob;
                ui2.b = lerp(ui2.b, saturate(_UiScroll) * 1000.0, soon);
                ui3.r = lerp(ui3.r, lightAt, soon);
                ui3.g = saturate(ui3.g + (halfNow > 0.5 || fullNow > 0.5 ? 1.0 : -1.0) * dt / 0.09);
                float left = round(_TimerLeft);
                ui3.a = abs(left - ui3.b) > 0.5 ? now : ui3.a;
                ui3.b = left;

                if (slot == ST_UI1) return ui1;
                if (slot == ST_UI2) return ui2;
                if (slot == ST_UI3) return ui3;
                if (slot == ST_FOCUS) return float4(focus, afStart, afTarget, afT0);
                if (slot == ST_EXPO) return float4(phase, t0, frames, id);
                if (slot == ST_SHOT) return shot;
                if (slot == ST_LIVE) return float4(k, j, m, evS);
                if (slot == ST_POSE1) return pose1;
                if (slot == ST_POSE2) return pose2;
                if (slot == ST_POSE3) return pose3;
                if (slot == ST_MISC) return float4(taken, halfNow, locked, actual);
                if (slot == ST_IN1) return float4(mode, afMode, afArea, step(0.5, _Peaking));
                if (slot == ST_IN2) return float4(evComp, focal, sceneEV, step(0.5, _Link) + 2.0 * step(0.5, _Left) + 4.0 * autoIso);
                if (slot == ST_IN3) return float4(halfNow, fullNow, round(_Page), meter);
                if (slot == ST_SHOT2) return float4(shot2.rgb, _VRCamSensor.x);
                if (slot == ST_TURN) return float4(turn, turnShot, turnImage, summed);
                if (slot == ST_CAM1) return float4(cam.right, cam.position.x);
                if (slot == ST_CAM2) return float4(cam.up, cam.position.y);
                if (slot == ST_CAM3) return float4(cam.forward, cam.position.z);
                if (slot == ST_OLD1) return float4(old.right, old.position.x);
                if (slot == ST_OLD2) return float4(old.up, old.position.y);
                if (slot == ST_OLD3) return float4(old.forward, old.position.z);
                if (slot == ST_TRACK) return float4(trackAt, tracking);
                if (slot == ST_TRACK2) return float4(trackUV, trackZ, trackSeen);
                return 0.0;
            }
            ENDCG
        }

        // ---- State copy -------------------------------------------------
        Pass
        {
            Name "STATE_COPY"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                return VRCamFullscreen(v,VRCamIsPass(VRCAM_CODE_STATE_B));
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                return tex2Dlod(_VRCamStateA, float4(i.uv, 0, 0));
            }
            ENDCG
        }

        // ---- Blocks of the defocus blur ---------------------------------
        // The largest blur inside each block of the live view (see
        // VRCamPipeline.cginc).
        Pass
        {
            Name "BLUR_TILE"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                return VRCamFullscreen(v, VRCamIsPass(VRCAM_CODE_TILE));
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                return VRCamBlurBlock(i.uv);
            }
            ENDCG
        }

        // ---- Defocus blur -----------------------------------------------
        Pass
        {
            Name "DOF"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                return VRCamFullscreen(v, VRCamIsPass(VRCAM_CODE_DOF));
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                return VRCamDefocus(i.uv);
            }
            ENDCG
        }

        // ---- The same two, of the capture -------------------------------
        // Drawn by the cameras that are on only while the shutter is open.
        Pass
        {
            Name "SHOT_TILE"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #define VRCAM_SHOT
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                return VRCamFullscreen(v, VRCamIsPass(VRCAM_CODE_SHOT_TILE));
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                return VRCamBlurBlock(i.uv);
            }
            ENDCG
        }

        Pass
        {
            Name "SHOT_DOF"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #define VRCAM_SHOT
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                return VRCamFullscreen(v, VRCamIsPass(VRCAM_CODE_SHOT_DOF));
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                return VRCamDefocus(i.uv);
            }
            ENDCG
        }

        // ---- Motion -----------------------------------------------------
        // One pass for four cameras, each with its own small texture: with
        // the trail turned on the small copies of the frame are kept always,
        // so that the first frame of an exposure has a previous one, and the
        // search runs only while the shutter is open. With the trail off
        // nothing is drawn.
        Pass
        {
            Name "MOTION"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                bool keep = (VRCamIsPass(VRCAM_CODE_PREV) || VRCamIsPass(VRCAM_CODE_NOW)) && _Trail > 0.0;
                bool search = (VRCamIsPass(VRCAM_CODE_FLOW) || VRCamIsPass(VRCAM_CODE_PATH)) && VRCamTrail() > 0.0;
                return VRCamFullscreen(v, keep || search);
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                if (VRCamIsPass(VRCAM_CODE_PREV))
                {
                    return VRCamKeepPrev(i.uv);
                }
                if (VRCamIsPass(VRCAM_CODE_NOW))
                {
                    return VRCamKeepNow(i.uv);
                }
                if (VRCamIsPass(VRCAM_CODE_FLOW))
                {
                    return VRCamFindFlow(i.uv);
                }
                return VRCamFindPath(i.uv);
            }
            ENDCG
        }

        // ---- Exposure: first frame --------------------------------------
        Pass
        {
            Name "ACCUM_FIRST"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #define VRCAM_SHOT
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                float4 expo = VRCamState(_VRCamStateA, ST_EXPO);
                bool opening = expo.r > 0.5 && expo.r < 1.5 && expo.b < 0.5;
                return VRCamFullscreen(v,VRCamIsPass(VRCAM_CODE_ACCUM) && opening);
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                float z = VRCamSceneDepth(i.uv);
                return float4(VRCamExposed(i.uv, VRCamTrail(), 0.0), VRCamIsSky(z) ? -1.0 : z);
            }
            ENDCG
        }

        // ---- Exposure: following frames ---------------------------------
        Pass
        {
            Name "ACCUM_ADD"
            Blend One One, Zero One
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #define VRCAM_SHOT
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                float4 expo = VRCamState(_VRCamStateA, ST_EXPO);
                bool exposing = expo.r > 0.5 && expo.r < 1.5 && expo.b > 0.5;
                return VRCamFullscreen(v,VRCamIsPass(VRCAM_CODE_ACCUM) && exposing);
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                float frame = VRCamState(_VRCamStateA, ST_EXPO).b;
                return float4(VRCamExposed(i.uv, VRCamTrail(), frame), 0.0);
            }
            ENDCG
        }

        // ---- Development ------------------------------------------------
        Pass
        {
            Name "DEVELOP"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #define VRCAM_SHOT
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                float4 expo = VRCamState(_VRCamStateA, ST_EXPO);
                float4 pose1 = VRCamState(_VRCamStateA, ST_POSE1);
                // Only in the frame in which the shutter closes.
                bool closing = expo.r > 1.5 && pose1.a == VRCAM_NOW;
                return VRCamFullscreen(v,VRCamIsPass(VRCAM_CODE_RAW) && closing);
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                float4 expo = VRCamState(_VRCamStateA, ST_EXPO);
                float4 shot = VRCamState(_VRCamStateA, ST_SHOT);
                float4 acc = tex2Dlod(_VRCamAccum, float4(i.uv, 0, 0));
                // The mean of the frames that were summed (see the shutter in STATE).
                float summed = VRCamState(_VRCamStateA, ST_TURN).a;
                float3 x = saturate(acc.rgb / max(summed, 1.0) * shot.a);
                x = VRCamSensorNoise(x, floor(i.uv * _VRCamSensor.xy), expo.a * 7.13, shot.b);
                // Inverse depth: 0 at VRCAM_DEPTH_NEAR, 1 at infinity.
                float depth = saturate(1.0 - VRCAM_DEPTH_NEAR / max(acc.a, VRCAM_DEPTH_NEAR));
                // The capture is held in the 16 bits per channel that go out
                // (see VRCamPageBytes), rounded here so that it does not
                // depend on how each graphics card rounds what it stores. The
                // sky takes the last value of the depth, which nothing else
                // reaches: the far plane is well short of it.
                float4 held = round(saturate(float4(x, depth)) * 65535.0);
                if (acc.a < 0.0)
                {
                    held.a = 65535.0;
                }
                return held / 65535.0;
            }
            ENDCG
        }

        // ---- Output to the window ---------------------------------------
        Pass
        {
            Name "OUTPUT"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                return VRCamFullscreen(v,VRCamIsPass(VRCAM_CODE_OUTPUT));
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                return _Phone > 0.5 ? PhoneColor(i.uv) : OutputColor(i.uv);
            }
            ENDCG
        }

        // ---- Output inside the VRChat camera ----------------------------
        Pass
        {
            Name "VRC_CAMERA"
            Blend Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "VRCamPipeline.cginc"

            VRCamV2F vert(VRCamAppData v)
            {
                // Never inside the prop's own cameras: the image would feed back into itself.
                bool own = abs(_ProjectionParams.z - _SceneFar) < 0.01;
                bool vrcCamera = _VRChatCameraMode > 0.5 && _VRChatMirrorMode < 0.5 && unity_OrthoParams.w < 0.5 && !own;
                // Pages go out whenever they are requested; the image, only if it was enabled.
                bool wanted = round(_Page) >= 1.0 || _VRCOut > 0.5;
                return VRCamFullscreen(v,vrcCamera && wanted);
            }

            float4 frag(VRCamV2F i) : SV_Target
            {
                return OutputColor(i.uv);
            }
            ENDCG
        }
    }
}
