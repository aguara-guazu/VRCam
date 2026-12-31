// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.
//
// Nitro Cam: definitions shared by the processing shader and the screen shader.
//
// The prop cannot use scripts, so all the camera logic lives here: a state
// texture that feeds back into itself frame by frame stores the focus, the
// resolved exposure and the shutter state machine.

#ifndef VRCAM_COMMON_INCLUDED
#define VRCAM_COMMON_INCLUDED

#include "UnityCG.cginc"
#include "VRCamNominal.cginc"

// ---- Processing cameras -------------------------------------------------
// Each pass is drawn only in "its" orthographic camera, which is recognized by
// the far plane. The values must match VRCamBuilder.cs.
#define VRCAM_CODE_STATE_A 0.011
#define VRCAM_CODE_STATE_B 0.012
#define VRCAM_CODE_DOF     0.013
#define VRCAM_CODE_ACCUM   0.014
#define VRCAM_CODE_RAW     0.015
#define VRCAM_CODE_OUTPUT  0.016
#define VRCAM_CODE_TILE    0.021
#define VRCAM_CODE_SHOT_TILE 0.022
#define VRCAM_CODE_SHOT_DOF  0.023

// ---- Camera constants ---------------------------------------------------
#define VRCAM_SENSOR_WIDTH_MM 36.0
#define VRCAM_MIN_FOCUS 0.25      // minimum focus distance, in meters
#define VRCAM_DEPTH_NEAR 0.25     // distance that is worth 0 in the depth map
#define VRCAM_AF_TIME 0.22        // seconds the focus motor takes (AF-S)
#define VRCAM_MAX_COC 40.0        // maximum defocus blur radius, in pixels of the sensor
// The defocus blur gathers along a spiral that opens out to VRCAM_MAX_COC,
// and stops before as soon as nothing around is blurred enough to reach the
// pixel (see the passes BLUR_TILE and DOF of VRCamPipeline.shader). For
// that the image is cut into blocks and each one keeps the largest blur
// inside it; a blur of VRCAM_MAX_COC reaches VRCAM_BLUR_REACH blocks away,
// so the two of them multiplied must not be less than it. The first one
// must match VRCamSpec.cs.
#define VRCAM_BLUR_TILE 20        // pixels of the image to each side of a block
#define VRCAM_BLUR_REACH 2        // blocks, to each side
#define VRCAM_DOF_TAPS 84.0       // samples of the whole spiral
#define VRCAM_REVIEW_TIME 1.5     // seconds the screen shows the photo just taken

// ---- Textures -----------------------------------------------------------
// The world is drawn at two sizes (see VRCamSpec.cs, "Live view and
// capture"): small in every frame, for the screen, the focus and the light
// meter, and at the size of the sensor only while the shutter is open. Both
// make the same four textures, and the same code works on either: a pass
// of the capture defines VRCAM_SHOT before it includes this file, and the
// names below are then the ones of the capture. VRCAM_PIXEL is how many
// pixels of these textures a pixel of the sensor takes: what is measured in
// pixels of the sensor is multiplied by it.
#if defined(VRCAM_SHOT)
#define _VRCamScene _VRCamShotScene
#define _VRCamDepth _VRCamShotDepth
#define _VRCamDof _VRCamShotDof
#define _VRCamBlurTile _VRCamShotTile
#define _VRCamImage _VRCamSensor
#define VRCAM_PIXEL 1.0
#else
#define VRCAM_PIXEL (_VRCamImage.x * _VRCamSensor.z)
#endif
sampler2D _VRCamScene;            // scene in linear HDR, with mipmaps
sampler2D_float _VRCamDepth;      // depth of the scene
sampler2D _VRCamDof;              // defocus blur (the capture, at half resolution); a = blend
sampler2D_float _VRCamBlurTile;   // per block of the image: the largest defocus blur inside it, in its pixels
sampler2D_float _VRCamAccum;      // sum of the exposure's frames; a = depth
Texture2D<float4> _VRCamRaw;      // held capture, 16 bits per channel; a = encoded depth, its last value the sky
SamplerState sampler_VRCamRaw;
sampler2D_float _VRCamStateA;     // current state
sampler2D_float _VRCamStateB;     // state of the previous frame
float4 _VRCamSensor;              // of the sensor and of its capture: width, height, 1/width, 1/height
#if !defined(VRCAM_SHOT)
float4 _VRCamImage;               // the same four, of the four textures at the top
#endif
float _SceneNear;
float _SceneFar;

// Clock of the prop. The two global values exist only for the editor
// tests, where time does not run; in VRChat they are zero and change nothing.
float _VRCamTimeOffset;
float _VRCamTestDt;
#define VRCAM_NOW (_Time.y + _VRCamTimeOffset)
#define VRCAM_DT (_VRCamTestDt > 0.0 ? _VRCamTestDt : unity_DeltaTime.x)

// ---- State texture: one texel per record --------------------------------
#define VRCAM_STATE_W 32
#define ST_FOCUS 0   // r focus distance (m), g AF start, b AF target, a start time (-1: no AF in progress)
#define ST_EXPO  1   // r phase (0 idle, 1 exposing, 2 held), g start time, b frames since it opened, a capture number
#define ST_SHOT  2   // of the shot: r time (s), g f-number, b ISO, a gain
#define ST_LIVE  3   // live: r time index, g aperture index, b ISO index, a metered EV
#define ST_POSE1 4   // rgb position, a time of the hold
#define ST_POSE2 5   // rgb forward, a focal length of the shot (mm)
#define ST_POSE3 6   // rgb up, a focus distance of the shot (m)
#define ST_MISC  7   // r full pull already taken, g previous half-press, b focus locked, a actual duration (s)
#define ST_IN1   8   // r exposure mode, g AF mode, b AF area, a peaking
#define ST_IN2   9   // r compensation (EV), g current focal length (mm), b scene EV, a flags (1 link, 2 left-handed, 4 auto ISO)
#define ST_IN3   10  // r half-press, g shot, b requested page, a light meter (EV)
#define ST_SHOT2 11  // of the shot: r noise S, g noise O, b compensation (EV); a width of the sensor in use
#define ST_TURN  12  // quarter turns (0 to 3) that leave upright: r the screen, g the photo of the shot, b the image now; a frames the exposure summed
#define ST_CAM1  13  // the camera that looks at the world, this frame: rgb its right, a where it is (x)
#define ST_CAM2  14  // rgb its up, a where it is (y)
#define ST_CAM3  15  // rgb its forward, a where it is (z)
#define ST_OLD1  16  // the same three, of the frame before
#define ST_OLD2  17
#define ST_OLD3  18
#define ST_TRACK 19  // follow focus: rgb the point of the world that is followed, a 1 while it is
#define ST_TRACK2 20 // r, g where that point is on the image now, b its distance (m), a 1 if it is in sight
// What moves little by little on the screen, as in the app for phones:
#define ST_UI1   21  // r quarter turns of the signs; g the ones of what is laid out upright, b how much of it is seen; a how much of the settings
#define ST_UI2   22  // r where the dial is, in notches, g which one it is; b how far the settings are scrolled (dp); a how much of the photo is seen
#define ST_UI3   23  // r where the dial of the light is, g how much the shutter gives way, b seconds left of the self-timer, a since when

float4 VRCamState(sampler2D_float tex, int slot)
{
    return tex2Dlod(tex, float4((slot + 0.5) / VRCAM_STATE_W, 0.5, 0, 0));
}

// ---- Where the camera is --------------------------------------------------
// The camera that looks at the world, as the state keeps it: for a selfie it
// is the one that looks out of the screen.
// The place of the nth cell of a square `side` cells across: its column and
// its row. Without dividing integers, which the graphics card does slowly.
float2 VRCamCell(int n, float side)
{
    float row = floor((n + 0.5) / side);
    return float2(n - row * side, row);
}

struct VRCamPose
{
    float3 right;
    float3 up;
    float3 forward;
    float3 position;
};

VRCamPose VRCamReadPose(sampler2D_float tex, int first)
{
    float4 a = VRCamState(tex, first);
    float4 b = VRCamState(tex, first + 1);
    float4 c = VRCamState(tex, first + 2);
    VRCamPose pose;
    pose.right = a.rgb;
    pose.up = b.rgb;
    pose.forward = c.rgb;
    pose.position = float3(a.a, b.a, c.a);
    return pose;
}

// The point of the world seen at `uv` of the image, `z` meters away along
// the lens axis, with a lens of `focal` millimeters.
float3 VRCamWorldPoint(VRCamPose pose, float2 uv, float z, float focal)
{
    float2 across = (uv - 0.5) * float2(36.0, 24.0) / focal;
    return pose.position + (pose.right * across.x + pose.up * across.y + pose.forward) * z;
}

// Where a point of the world is on the image (xy) and how far along the lens
// axis (z, negative behind the camera).
float3 VRCamImagePoint(VRCamPose pose, float3 world, float focal)
{
    float3 d = world - pose.position;
    float z = dot(d, pose.forward);
    float2 across = float2(dot(d, pose.right), dot(d, pose.up)) / max(abs(z), 1.0e-4);
    return float3(0.5 + across * focal / float2(36.0, 24.0), z);
}

// ---- Which way is up ----------------------------------------------------
// The phone is used lying down or standing up. A turn is counted in quarters,
// clockwise as the image is looked at: 0 with the image upright, 1 when the
// top of the world is at its left (the image has to be turned a quarter
// clockwise to be seen upright), 2 upside down, 3 when the top is at its right.
//
// The screen and the image share their turn while the camera looks out of the
// lens. For a selfie it looks out of the screen, its right is the left of the
// phone, and its image needs the opposite turn.
#define VRCAM_TURN_ANGLE 55.0     // degrees away from a position before leaving it
#define VRCAM_TURN_FLAT 0.42      // with the lens within 25 degrees of the vertical nothing changes

int VRCamTurn(sampler2D_float stateTex)
{
    return (int)clamp(round(VRCamState(stateTex, ST_TURN).r), 0.0, 3.0);
}

// A displacement on the image, as whoever sees it upright reads it: x to
// their right, y up.
float2 VRCamUpright(float2 d, int turn)
{
    return turn == 1 ? float2(d.y, -d.x) : turn == 2 ? -d : turn == 3 ? float2(-d.y, d.x) : d;
}

// Point of the image (0 to 1) that is at `v` of the view once it is upright.
float2 VRCamTurnedUV(float2 v, int turn)
{
    return turn == 1 ? float2(1.0 - v.y, v.x) : turn == 2 ? 1.0 - v : turn == 3 ? float2(v.y, 1.0 - v.x) : v;
}

// ---- Exposure -----------------------------------------------------------
// Everything is resolved in indices of one third of a stop (those of VRCamNominal.cginc).
float VRCamShutterTime(float k) { return exp2((15.0 - k) / 3.0); }
float VRCamFNumber(float j) { return exp2(j / 6.0); }
float VRCamISO(float m) { return 100.0 * exp2((m - 3.0) / 3.0); }

// EV at ISO 100 of the settings, in thirds.
float VRCamExposure3(float k, float j, float m) { return j + (k - 15.0) - (m - 3.0); }

// The game scene has no physical luminance: `sceneEV` tells which EV a
// middle gray (0.18) is equivalent to. With the settings at that EV the gain is 1.
float VRCamGain(float sceneEV, float k, float j, float m) { return exp2(sceneEV - VRCamExposure3(k, j, m) / 3.0); }

float VRCamSceneEV(float v) { return lerp(4.0, 16.0, saturate(v)); }
float VRCamEVComp(float v) { return round((saturate(v) - 0.5) * 18.0) / 3.0; }
float VRCamFocalMM(float zoom) { return 16.0 * pow(12.5, saturate(zoom)); }

// Variance of the sensor noise: S * signal + O (DNG's NoiseProfile model).
float2 VRCamNoiseModel(float iso)
{
    float g = iso / 100.0;
    return float2(3.0e-6 * g, 4.0e-9 * g * g);
}

// ---- The screen, as the app for phones has it ----------------------------
// Where the camera is on the dial `knob` (`_UiOpen`, see VRCamLCD.shader), in
// notches: `value` is the one of its control and `live` what is in use (time,
// aperture and ISO in thirds of a stop, distance in meters), which is what the
// dial shows when the camera decides it.
float VRCamDialAt(int knob, bool automatic, float4 live, float value)
{
    float at = saturate(value);
    if (knob == 1) at *= 60.0;
    else if (knob == 2) at = automatic ? live.r : round(at * 54.0);
    else if (knob == 3) at = automatic ? live.g - 3.0 : round(at * 24.0);
    else if (knob == 4) at = automatic ? live.b : round(at * 33.0);
    else if (knob == 5) at = round(at * 18.0);
    else if (knob == 6) at = automatic ? saturate(1.0 - 0.25 / max(live.a, 0.25)) * 100.0 : at * 100.0;
    else at = 0.0;
    return at;
}

// Lying down with the end of the lens at the left, the button that shoots is
// at the right; who asked for it at the left has the two ends the other way round.
bool VRCamSwapped(float asked, float signs)
{
    return asked > 0.5 && abs(signs - 1.0) < 0.5;
}

// ---- Depth --------------------------------------------------------------
float VRCamEyeDepth(float raw)
{
#if defined(UNITY_REVERSED_Z)
    raw = 1.0 - raw;
#endif
    return _SceneNear * _SceneFar / (_SceneFar - raw * (_SceneFar - _SceneNear));
}

// Distance along the optical axis, in meters. Where there is no geometry it gives _SceneFar.
//
// The texture is read with tex2Dlod and not with SAMPLE_DEPTH_TEXTURE_LOD:
// with single-pass instanced stereo, which is how VRChat draws in VR, Unity
// redefines that macro to read a texture array, one slice per eye, and this
// one is a plain texture of the prop: the shader would not compile.
float VRCamSceneDepth(float2 uv)
{
    return VRCamEyeDepth(tex2Dlod(_VRCamDepth, float4(uv, 0, 0)).r);
}

bool VRCamIsSky(float eyeDepth) { return eyeDepth > _SceneFar * 0.98; }

// Radius of the circle of confusion (thin lens), in pixels of the image at
// hand: the live view shows the blur the capture will have, at its own size.
float VRCamCoC(float z, float focus, float focalMM, float fNumber)
{
    float f = focalMM * 0.001;
    float s = max(focus, f * 2.0);
    float diameter = f * f * abs(z - s) / (fNumber * max(z, 0.01) * (s - f));
    return min(0.5 * diameter / (VRCAM_SENSOR_WIDTH_MM * 0.001) * _VRCamImage.x, VRCAM_MAX_COC * VRCAM_PIXEL);
}

// Image formed by the lens: sharp scene blended with the defocus blur.
float3 VRCamFinal(float2 uv)
{
    float3 sharp = tex2Dlod(_VRCamScene, float4(uv, 0, 0)).rgb;
    float4 dof = tex2Dlod(_VRCamDof, float4(uv, 0, 0));
    return lerp(sharp, dof.rgb, saturate(dof.a));
}

// ---- Noise --------------------------------------------------------------
float VRCamHash(float3 p)
{
    p = frac(p * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return frac((p.x + p.y) * p.z);
}

float VRCamGauss(float3 p)
{
    return (VRCamHash(p) + VRCamHash(p + 17.13) + VRCamHash(p + 43.71) + VRCamHash(p + 71.37) - 2.0) * 1.7320508;
}

// Sensor signal (0 to 1) with the noise of that ISO.
float3 VRCamSensorNoise(float3 x, float2 pixel, float seed, float iso)
{
    float2 model = VRCamNoiseModel(iso);
    float3 sigma = sqrt(model.x * x + model.y);
    float3 n = float3(VRCamGauss(float3(pixel, seed)), VRCamGauss(float3(pixel, seed + 3.7)), VRCamGauss(float3(pixel, seed + 9.1)));
    return saturate(x + sigma * n);
}

// ---- Full-screen passes -------------------------------------------------
// The instance and the eye travel with every vertex: in VR VRChat draws both
// eyes in one pass (single-pass instanced stereo), and a shader that leaves
// them out is drawn in the left eye only.
struct VRCamAppData
{
    float4 vertex : POSITION;
    float2 uv : TEXCOORD0;
    UNITY_VERTEX_INPUT_INSTANCE_ID
};

struct VRCamV2F
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
    UNITY_VERTEX_OUTPUT_STEREO
};

bool VRCamIsPass(float code)
{
    return unity_OrthoParams.w > 0.5 && abs(_ProjectionParams.z - code) < 0.0004;
}

// Covers the whole target if `draw` is true; otherwise it draws nothing.
// `uv` ends up with the origin at the bottom left on any target.
VRCamV2F VRCamFullscreen(VRCamAppData v, bool draw)
{
    VRCamV2F o;
    UNITY_SETUP_INSTANCE_ID(v);
    UNITY_INITIALIZE_OUTPUT(VRCamV2F, o);
    UNITY_INITIALIZE_VERTEX_OUTPUT_STEREO(o);
    float2 ndc = v.uv * 2.0 - 1.0;
    o.pos = draw ? float4(ndc.x, ndc.y * _ProjectionParams.x, 0.5, 1.0) : float4(-2.0, -2.0, 0.5, 1.0);
    o.uv = v.uv;
    return o;
}

// Developed view to display: the photo just taken or the live image with
// the exposure and the noise of the current settings. Returns linear color.
float3 VRCamView(float2 uv, sampler2D_float stateTex)
{
    float4 expo = VRCamState(stateTex, ST_EXPO);
    float4 pose1 = VRCamState(stateTex, ST_POSE1);
    // During the exposure the viewfinder goes dark, as in an SLR.
    float3 view = float3(0.0, 0.0, 0.0);
    if (expo.r > 1.5 && VRCAM_NOW - pose1.a < VRCAM_REVIEW_TIME)
    {
        view = _VRCamRaw.SampleLevel(sampler_VRCamRaw, uv, 0).rgb;
    }
    else if (!(expo.r > 0.5 && expo.r < 1.5))
    {
        float4 live = VRCamState(stateTex, ST_LIVE);
        float sceneEV = VRCamState(stateTex, ST_IN2).b;
        float3 x = saturate(VRCamFinal(uv) * VRCamGain(sceneEV, live.r, live.g, live.b));
        view = VRCamSensorNoise(x, floor(uv * _VRCamImage.xy), frac(VRCAM_NOW) * 61.0, VRCamISO(live.b));
    }
    return view;
}

// Point of the image (0 to 1) seen at `n` (0 to 1) of a view `viewAspect`
// times as wide as it is high, when the image is shown whole, without
// distortion and turned `turn` quarters so that it is upright. Where the view
// shows a band beside the image, x is negative.
float2 VRCamFitUV(float2 n, float viewAspect, int turn)
{
    float shape = _VRCamSensor.x / _VRCamSensor.y;
    if (turn == 1 || turn == 3)
    {
        shape = 1.0 / shape;
    }
    float2 scale = viewAspect > shape ? float2(viewAspect / shape, 1.0) : float2(1.0, shape / viewAspect);
    float2 v = (n - 0.5) * scale + 0.5;
    bool inside = all(v >= 0.0) && all(v <= 1.0);
    return inside ? VRCamTurnedUV(v, turn) : float2(-1.0, -1.0);
}

// The turn of what VRCamView shows: the one of the shot while the photo just
// taken is on display, the one of the image now otherwise.
int VRCamViewTurn(sampler2D_float stateTex)
{
    float4 expo = VRCamState(stateTex, ST_EXPO);
    float4 pose1 = VRCamState(stateTex, ST_POSE1);
    float4 turn = VRCamState(stateTex, ST_TURN);
    bool review = expo.r > 1.5 && VRCAM_NOW - pose1.a < VRCAM_REVIEW_TIME;
    return (int)clamp(round(review ? turn.g : turn.b), 0.0, 3.0);
}

#endif
