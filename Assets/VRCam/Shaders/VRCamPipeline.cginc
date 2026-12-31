// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.
//
// Nitro Cam: what the passes of VRCamPipeline.shader share.
//
// Each pass includes this file. A pass of the capture defines VRCAM_SHOT
// first, and the textures this code reads are then the ones of the capture
// instead of the ones of the live view (see VRCamCommon.cginc).
#ifndef VRCAM_PIPELINE_INCLUDED
#define VRCAM_PIPELINE_INCLUDED

#include "VRCamCommon.cginc"
#include "VRCamProtocol.cginc"
#include "VRCamPhone.cginc"
#include "VRCamMotion.cginc"

float _Shutter, _Aperture, _ISO, _EVComp, _Zoom, _Focus, _SceneEV;
float _Quarter, _UiOpen, _UiScroll, _TimerLeft;
float _Mode, _AFMode, _AFArea, _AFX, _AFY, _Peaking, _AutoISO, _Left, _Link, _Page, _Half, _Full, _VRCOut, _TurnLock;
float _Follow, _Selfie;
// 1 while the cameras of the capture draw (see the exposure layer of the animator).
float _ShotOn;
float _VRChatCameraMode, _VRChatMirrorMode;

// Image to display, fitted into the target without distortion. With
// the phone standing up it is shown turned, so that it is seen upright.
float3 FitView(float2 uv, sampler2D_float stateTex)
{
    float2 at = VRCamFitUV(uv, _ScreenParams.x / _ScreenParams.y, VRCamViewTurn(stateTex));
    float3 view = float3(0.0, 0.0, 0.0);
    if (at.x >= 0.0)
    {
        view = VRCamView(at, stateTex);
    }
    return view;
}

// What goes out: the requested page or, with no request, the image.
float4 OutputColor(float2 uv)
{
    int page = (int)round(_Page);
    float4 color;
    if (page >= 1)
    {
        int w = (int)_ScreenParams.x;
        int h = (int)_ScreenParams.y;
        int px = (int)floor(uv.x * _ScreenParams.x);
        int py = (int)floor((1.0 - uv.y) * _ScreenParams.y);
        color = VRCamBytesToColor(VRCamPageBytes(px, py, w, h, page, _VRCamStateA));
    }
    else
    {
        color = float4(FitView(uv, _VRCamStateA), 1.0);
    }
    return color;
}

// What goes out while a real phone moves the camera: the strip of data, always,
// and the image as the phone has it, not turned. A requested page takes the
// place of the image (see VRCamPhone.cginc).
float4 PhoneColor(float2 uv)
{
    int w = (int)_ScreenParams.x;
    int h = (int)_ScreenParams.y;
    int px = (int)floor(uv.x * _ScreenParams.x);
    int py = (int)floor((1.0 - uv.y) * _ScreenParams.y);
    int page = (int)round(_Page);
    int column = px - VRCAM_PHONE_X;
    int row = py - VRCAM_MARGIN;
    float4 color = float4(0.0, 0.0, 0.0, 1.0);
    if (column >= 0 && column < VRCAM_PHONE_PIXELS && row >= 0 && row < VRCAM_HEADER_ROWS)
    {
        color = VRCamBytesToColor(VRCamPhoneBytes(column, w, h, page, _Selfie > 0.5, _VRCamStateA));
    }
    else if (page >= 1)
    {
        color = OutputColor(uv);
    }
    else
    {
        int4 image = VRCamPhoneImage(w, h);
        float2 at = (float2(px, py) - image.xy + 0.5) / max(image.zw, 1);
        if (all(at > 0.0) && all(at < 1.0))
        {
            color.rgb = VRCamView(float2(at.x, 1.0 - at.y), _VRCamStateA);
        }
    }
    return color;
}

// ---- Blocks of the defocus blur -------------------------------------------
// The largest blur inside each block of the image, in a small texture. The
// defocus blur reads the blocks a blur can reach it from to know how far it
// has to look, and most of the image needs no look at all.
float4 VRCamBlurBlock(float2 uv)
{
    // The blur grows with the distance to the plane in focus, to each side
    // of it: the largest of a block is the one of its nearest texel or the
    // one of its farthest.
    float2 first = (floor(uv * _VRCamImage.xy / VRCAM_BLUR_TILE) * VRCAM_BLUR_TILE + 0.5) * _VRCamImage.zw;
    float nearest = 1.0e9;
    float farthest = 0.0;
    [loop]
    for (int ty = 0; ty < VRCAM_BLUR_TILE; ty++)
    {
        [loop]
        for (int tx = 0; tx < VRCAM_BLUR_TILE; tx++)
        {
            float z = VRCamSceneDepth(first + float2(tx, ty) * _VRCamImage.zw);
            nearest = min(nearest, z);
            farthest = max(farthest, z);
        }
    }
    float focus = VRCamState(_VRCamStateA, ST_FOCUS).r;
    float focal = VRCamState(_VRCamStateA, ST_IN2).g;
    float fNumber = VRCamFNumber(VRCamState(_VRCamStateA, ST_LIVE).g);
    float largest = max(VRCamCoC(nearest, focus, focal, fNumber), VRCamCoC(farthest, focus, focal, fNumber));
    return float4(largest, 0.0, 0.0, 1.0);
}

// ---- Defocus blur -----------------------------------------------------------
// Defocus blur by spiral gathering: each sample contributes according to its
// own circle of confusion, so the background does not invade the subject.
// The spiral is laid out in pixels of the sensor, so the live view gathers
// the same samples as the capture, at its own size.
float4 VRCamDefocus(float2 at)
{
    float focus = VRCamState(_VRCamStateA, ST_FOCUS).r;
    float focal = VRCamState(_VRCamStateA, ST_IN2).g;
    float fNumber = VRCamFNumber(VRCamState(_VRCamStateA, ST_LIVE).g);
    const float GOLDEN = 2.39996323;
    float pixel = VRCAM_PIXEL;
    float pace = 9.0 * pixel;
#if defined(VRCAM_SHOT)
    const float LOD = 2.0;
#else
    float LOD = max(2.0 + log2(pixel), 0.0);
#endif

    float centerDepth = VRCamSceneDepth(at);
    float centerSize = VRCamCoC(centerDepth, focus, focal, fNumber);
    // A sample weighs only if its own blur comes as far as this pixel, and
    // nothing around is blurred more than the blocks a blur can reach it
    // from say: from there on the spiral would add nothing.
    float reach = 0.0;
    float2 block = VRCAM_BLUR_TILE * _VRCamImage.zw;
    for (int by = -VRCAM_BLUR_REACH; by <= VRCAM_BLUR_REACH; by++)
    {
        for (int bx = -VRCAM_BLUR_REACH; bx <= VRCAM_BLUR_REACH; bx++)
        {
            reach = max(reach, tex2Dlod(_VRCamBlurTile, float4(at + float2(bx, by) * block, 0, 0)).r);
        }
    }
    reach = min(reach + 0.51 * pixel, VRCAM_MAX_COC * pixel);
    float3 color = tex2Dlod(_VRCamScene, float4(at, 0, LOD)).rgb;
    float total = 1.0;
    float spread = 0.0;
    float radius = pace;
    float angle = VRCamHash(float3(at * _VRCamImage.xy, 1.0)) * 6.2831853;
    for (int n = 0; n < 96 && radius < reach; n++)
    {
        float2 uv = at + float2(cos(angle), sin(angle)) * _VRCamImage.zw * radius;
        float3 sampleColor = tex2Dlod(_VRCamScene, float4(uv, 0, LOD)).rgb;
        float sampleDepth = VRCamSceneDepth(uv);
        float sampleSize = VRCamCoC(sampleDepth, focus, focal, fNumber);
        if (sampleDepth > centerDepth)
        {
            sampleSize = clamp(sampleSize, 0.0, centerSize * 2.0);
        }
        float w = smoothstep(radius - 0.5 * pixel, radius + 0.5 * pixel, sampleSize);
        color += lerp(color / total, sampleColor, w);
        spread += w;
        total += 1.0;
        radius += pace * pixel / radius;
        angle += GOLDEN;
    }
    // Blend: how much the defocus blur weighs against the sharp image, by
    // the pixels of the image it is blended with. What bleeds in counts
    // against the samples of the whole spiral, wherever it stopped.
    float own = smoothstep(0.75, 3.0, centerSize);
    float bleed = saturate(4.0 * spread / (VRCAM_DOF_TAPS + 1.0));
    return float4(color / total, max(own, bleed));
}

#endif
