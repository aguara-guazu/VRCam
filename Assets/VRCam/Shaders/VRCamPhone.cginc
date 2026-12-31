// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.
//
// Nitro Cam: what the window of the game carries while a real phone moves the camera.
//
// This file and companion/src/phone/strip.rs describe the same thing (see
// docs/phone-link.md). A change in one requires the same change in the other
// and a new version number.
//
//   rows 16..20   the strip: 64 pixels = 192 bytes = 48 words, from pixel 80,
//                 the same row 4 times. The header of a page takes pixels
//                 16..80 of the same rows, so both fit at once.
//   row 24..      the image, 3:2, not turned
//
// Everything in the strip belongs to the same frame: where the head was, what
// the parameters said and where they left the camera.

#ifndef VRCAM_PHONE_INCLUDED
#define VRCAM_PHONE_INCLUDED

#include "VRCamCommon.cginc"

#define VRCAM_PHONE_VERSION 1u
#define VRCAM_PHONE_X 80
#define VRCAM_PHONE_PIXELS 64
#define VRCAM_PHONE_WORDS 48
#define VRCAM_PHONE_IMAGE_Y 24

// 1 while a real phone moves the camera, and what its parameters say in this
// frame (see PhoneLayer and Inputs in VRCamAnimator.cs).
float _Phone;
float _PhX, _PhY, _PhZ, _PhYaw, _PhPitch, _PhRoll;

// Set by VRChat (https://creators.vrchat.com/worlds/udon/vrc-graphics/vrchat-shader-globals).
float3 _VRChatScreenCameraPos;
float4 _VRChatScreenCameraRot;
uint _VRChatTimeUTCUnixSeconds;
uint _VRChatTimeEncoded2;

// Where the image goes in a window of that size: x, y, width, height. Whole
// blocks of 6 by 4 pixels, from an even place, as the video needs them; never
// larger than the live view, which has nothing else to show.
int4 VRCamPhoneImage(int w, int h)
{
    uint tall = min((uint)max(h - VRCAM_PHONE_IMAGE_Y, 0), (uint)_VRCamImage.y) / 4u;
    int blocks = (int)min((uint)w / 6u, tall);
    int width = blocks * 6;
    return int4((int)((uint)(w - width) / 4u) * 2, VRCAM_PHONE_IMAGE_Y, width, blocks * 4);
}

// The three bytes (0 to 255) of a pixel of the strip.
float3 VRCamPhoneBytes(int column, int w, int h, int page, bool selfie, sampler2D_float stateTex)
{
    float4 focus = VRCamState(stateTex, ST_FOCUS);
    float4 expo = VRCamState(stateTex, ST_EXPO);
    float4 live = VRCamState(stateTex, ST_LIVE);
    float4 pose1 = VRCamState(stateTex, ST_POSE1);
    float4 misc = VRCamState(stateTex, ST_MISC);
    float4 in1 = VRCamState(stateTex, ST_IN1);
    float4 in2 = VRCamState(stateTex, ST_IN2);
    float4 in3 = VRCamState(stateTex, ST_IN3);
    float4 track = VRCamState(stateTex, ST_TRACK);
    float4 track2 = VRCamState(stateTex, ST_TRACK2);
    VRCamPose cam = VRCamReadPose(stateTex, ST_CAM1);

    // The state keeps the camera that looks at the world; the strip, the one
    // of the lens, also during a selfie.
    float3 right = selfie ? -cam.right : cam.right;
    uint flagsIn = (uint)in2.a;
    bool exposing = expo.r > 0.5 && expo.r < 1.5;
    bool holding = expo.r > 1.5;
    bool review = holding && VRCAM_NOW - pose1.a < VRCAM_REVIEW_TIME;
    uint flags = (misc.b > 0.5 ? 1u : 0u)
        | (flagsIn & 2u)
        | (flagsIn & 4u)
        | (selfie ? 8u : 0u)
        | (exposing ? 16u : 0u)
        | (holding ? 32u : 0u)
        | (track.a > 0.5 ? 64u : 0u)
        | (track2.a > 0.5 ? 128u : 0u)
        | (in3.r > 0.5 ? 256u : 0u)
        | ((flagsIn & 1u) << 9)
        | (review ? 1024u : 0u);
    uint4 image = page >= 1 ? uint4(0u, 0u, 0u, 0u) : (uint4)VRCamPhoneImage(w, h);
    uint2 followed = (uint2)round(saturate(track2.rg) * 65535.0);

    uint words[VRCAM_PHONE_WORDS];
    words[0] = 0x50435256u; // "VRCP"
    words[1] = VRCAM_PHONE_VERSION | (flags << 8) | ((uint)in1.r << 24) | ((uint)in1.g << 28);
    words[2] = _VRChatTimeUTCUnixSeconds;
    words[3] = (_VRChatTimeEncoded2 & 1023u) | (((uint)expo.a & 65535u) << 16);
    words[4] = asuint(_VRChatScreenCameraPos.x);
    words[5] = asuint(_VRChatScreenCameraPos.y);
    words[6] = asuint(_VRChatScreenCameraPos.z);
    words[7] = asuint(_VRChatScreenCameraRot.x);
    words[8] = asuint(_VRChatScreenCameraRot.y);
    words[9] = asuint(_VRChatScreenCameraRot.z);
    words[10] = asuint(_VRChatScreenCameraRot.w);
    words[11] = asuint(right.x);
    words[12] = asuint(right.y);
    words[13] = asuint(right.z);
    words[14] = asuint(cam.up.x);
    words[15] = asuint(cam.up.y);
    words[16] = asuint(cam.up.z);
    words[17] = asuint(cam.position.x);
    words[18] = asuint(cam.position.y);
    words[19] = asuint(cam.position.z);
    words[20] = asuint(length(unity_ObjectToWorld._m00_m10_m20));
    words[21] = asuint(_PhX);
    words[22] = asuint(_PhY);
    words[23] = asuint(_PhZ);
    words[24] = asuint(_PhYaw);
    words[25] = asuint(_PhPitch);
    words[26] = asuint(_PhRoll);
    words[27] = image.x | (image.y << 16);
    words[28] = image.z | (image.w << 16);
    words[29] = asuint(in2.g);
    words[30] = asuint(focus.r);
    words[31] = (uint)live.r | ((uint)live.g << 8) | ((uint)live.b << 16) | ((uint)max(page, 0) << 24);
    words[32] = asuint(in3.a);
    words[33] = asuint(in2.r);
    words[34] = followed.x | (followed.y << 16);
    uint sum = 0u;
    [unroll]
    for (int z = 35; z < VRCAM_PHONE_WORDS; z++)
    {
        words[z] = 0u;
    }
    [unroll]
    for (int n = 0; n < VRCAM_PHONE_WORDS - 1; n++)
    {
        sum += (words[n] & 255u) + ((words[n] >> 8) & 255u) + ((words[n] >> 16) & 255u) + (words[n] >> 24);
    }
    words[VRCAM_PHONE_WORDS - 1] = sum;

    uint first = (uint)column * 3u;
    uint3 at = uint3(first, first + 1u, first + 2u);
    uint3 word = uint3(words[at.x / 4u], words[at.y / 4u], words[at.z / 4u]);
    return float3((word >> (8u * (at % 4u))) & 255u);
}

#endif
