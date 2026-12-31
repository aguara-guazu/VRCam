// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.
//
// Nitro Cam: readout pages that the companion app captures.
//
// This file and companion/src/protocol.rs describe the same thing. A change in
// one requires the same change in the other and a new version number. The
// exception is a new value at the end of the list of floats whose zero means
// "as before": whoever does not know it reads the same as always, so the
// number stays. That is how the turn of the shot (float 27) was added.
//
// A page fills the whole output surface, with a margin of 16 pixels:
//   rows 0..4   header: 64 pixels = 192 bytes, the same row 4 times
//   rows 4..8   calibration ramp
//   rows 8..    data: one tile of the sensor, one pixel per pixel
// Each tile travels in three pages: high bytes of the color, low bytes and
// depth.

#ifndef VRCAM_PROTOCOL_INCLUDED
#define VRCAM_PROTOCOL_INCLUDED

#include "VRCamCommon.cginc"

#define VRCAM_PROTOCOL_VERSION 1u
#define VRCAM_MARGIN 16
#define VRCAM_HEADER_ROWS 4
#define VRCAM_TOP_ROWS 8
#define VRCAM_HEADER_PIXELS 64
#define VRCAM_MIN_PAGE_WIDTH 256
#define VRCAM_MAX_PAGES 99
#define VRCAM_FLOAT_COUNT 38

// 1 if the target stores sRGB (the usual case when drawing on screen).
float _OutSRGB;

struct VRCamPage
{
    int valid;      // 1 if the surface is large enough for the format
    int capW;
    int capH;
    uint kind;      // 0 standby, 1 color high, 2 color low, 3 depth
    uint page;
    uint pageCount;
    uint tilesX;
    uint tilesY;
    uint tile;
    int tileX;
    int tileY;
    int tileW;
    int tileH;
};

VRCamPage VRCamLayout(int page, int pageW, int pageH)
{
    VRCamPage p;
    p.capW = pageW - 2 * VRCAM_MARGIN;
    p.capH = pageH - 2 * VRCAM_MARGIN - VRCAM_TOP_ROWS;
    p.valid = (p.capW >= VRCAM_MIN_PAGE_WIDTH && p.capH >= 1) ? 1 : 0;
    // Without a sign from here on: none of these numbers can be negative, and
    // a division of integers costs less without one.
    uint sw = (uint)_VRCamSensor.x;
    uint sh = (uint)_VRCamSensor.y;
    uint capW = (uint)max(p.capW, 1);
    uint capH = (uint)max(p.capH, 1);
    uint tilesX = (sw + capW - 1u) / capW;
    uint tilesY = (sh + capH - 1u) / capH;
    uint count = tilesX * tilesY * 3u;
    if (count > (uint)VRCAM_MAX_PAGES)
    {
        p.valid = 0;
    }
    p.tilesX = tilesX;
    p.tilesY = tilesY;
    p.pageCount = count;
    p.kind = 0u;
    p.page = 0u;
    p.tile = 0u;
    p.tileX = 0;
    p.tileY = 0;
    p.tileW = 0;
    p.tileH = 0;
    if (p.valid == 1 && page >= 1 && (uint)max(page, 1) <= count)
    {
        uint index = (uint)page - 1u;
        uint t = index / 3u;
        p.page = (uint)page;
        p.kind = 1u + index % 3u;
        p.tile = t;
        p.tileX = (int)((t % tilesX) * capW);
        p.tileY = (int)((t / tilesX) * capH);
        p.tileW = min((int)capW, (int)sw - p.tileX);
        p.tileH = min((int)capH, (int)sh - p.tileY);
    }
    return p;
}

uint VRCamHeaderFloat(int f, float4 expo, sampler2D_float stateTex);

// 32-bit word number `w` of the header (without the checksum).
uint VRCamHeaderWord(int w, VRCamPage p, sampler2D_float stateTex)
{
    float4 expo = VRCamState(stateTex, ST_EXPO);
    uint word = 0u;
    if (w < 8)
    {
        float4 in1 = VRCamState(stateTex, ST_IN1);
        float4 in2 = VRCamState(stateTex, ST_IN2);
        float4 misc = VRCamState(stateTex, ST_MISC);
        uint flagsIn = (uint)in2.a;
        uint flags = (misc.b > 0.5 ? 1u : 0u) | (flagsIn & 2u) | (flagsIn & 4u);
        if (w == 0) word = 0x4D435256u; // "VRCM"
        else if (w == 1) word = VRCAM_PROTOCOL_VERSION | (p.kind << 8) | (p.page << 16) | (p.pageCount << 24);
        else if (w == 2) word = p.tilesX | (p.tilesY << 8) | (p.tile << 16) | ((uint)expo.r << 24);
        else if (w == 3) word = (uint)_VRCamSensor.x | ((uint)_VRCamSensor.y << 16);
        else if (w == 4) word = (uint)p.tileX | ((uint)p.tileY << 16);
        else if (w == 5) word = (uint)p.tileW | ((uint)p.tileH << 16);
        else if (w == 6) word = (uint)expo.a;
        else word = (uint)in1.r | ((uint)in1.g << 8) | ((uint)in1.b << 16) | (flags << 24);
    }
    else if (w - 8 < VRCAM_FLOAT_COUNT)
    {
        word = VRCamHeaderFloat(w - 8, expo, stateTex);
    }
    return word;
}

// Bits of float number `f` of the header.
uint VRCamHeaderFloat(int f, float4 expo, sampler2D_float stateTex)
{
    float4 shot = VRCamState(stateTex, ST_SHOT);
    float4 shot2 = VRCamState(stateTex, ST_SHOT2);
    float4 pose1 = VRCamState(stateTex, ST_POSE1);
    float4 pose2 = VRCamState(stateTex, ST_POSE2);
    float4 pose3 = VRCamState(stateTex, ST_POSE3);
    float v = 0.0;
    if (f == 0) v = shot.r;                         // exposure time
    else if (f == 1) v = shot.g;                    // f-number
    else if (f == 2) v = shot.b;                    // ISO
    else if (f == 3) v = shot2.b;                   // compensation
    else if (f == 4) v = pose2.a;                   // focal length
    else if (f == 5) v = pose3.a;                   // focus distance
    else if (f == 6) v = VRCamState(stateTex, ST_IN2).b;   // scene EV
    else if (f == 7) v = shot.a;                    // gain
    else if (f == 8) v = shot2.r;                   // noise S
    else if (f == 9) v = shot2.g;                   // noise O
    else if (f == 10) v = VRCAM_DEPTH_NEAR;
    else if (f == 11) v = 0.0;                      // far = infinity
    else if (f == 12) v = pose1.x;                  // position
    else if (f == 13) v = pose1.y;
    else if (f == 14) v = pose1.z;
    else if (f == 15) v = pose2.x;                  // forward
    else if (f == 16) v = pose2.y;
    else if (f == 17) v = pose2.z;
    else if (f == 18) v = pose3.x;                  // up
    else if (f == 19) v = pose3.y;
    else if (f == 20) v = pose3.z;
    else if (f == 21) v = VRCamState(stateTex, ST_LIVE).a;  // metered EV
    else if (f == 22) v = pose1.a;                  // time of the hold
    else if (f == 23) v = VRCAM_SENSOR_WIDTH_MM;
    else if (f == 24) v = VRCamState(stateTex, ST_MISC).a;  // actual duration
    else if (f == 25) v = VRCamState(stateTex, ST_TURN).a;  // frames added
    else if (f == 26) v = VRCAM_NOW;                 // clock of the prop
    else if (f == 27) v = VRCamState(stateTex, ST_TURN).g;  // quarter turns that leave the shot upright
    // Negative zero is written as zero: the header and its checksum are
    // computed along different paths and have to give the same bytes.
    uint bits = asuint(v);
    return bits == 0x80000000u ? 0u : bits;
}

uint VRCamHeaderByte(int index, VRCamPage p, sampler2D_float stateTex)
{
    // Bytes 188 and 189 are zero.
    uint value = 0u;
    if (index < 188)
    {
        uint at = (uint)max(index, 0);
        uint word = VRCamHeaderWord((int)(at / 4u), p, stateTex);
        value = (word >> (8u * (at % 4u))) & 255u;
    }
    else if (index >= 190)
    {
        // Checksum: sum of bytes 0..189, modulo 65536.
        uint sum = 0u;
        for (int w = 0; w < 47; w++)
        {
            uint word = VRCamHeaderWord(w, p, stateTex);
            sum += (word & 255u) + ((word >> 8) & 255u) + ((word >> 16) & 255u) + (word >> 24);
        }
        value = index == 190 ? (sum & 255u) : ((sum >> 8) & 255u);
    }
    return value;
}

// Texel of the held capture; `sy` counts from the top.
float4 VRCamRawTexel(int sx, int sy)
{
    // By index and not by coordinate: the value comes out exact with any filter.
    return _VRCamRaw.Load(int3(sx, (int)_VRCamSensor.y - 1 - sy, 0));
}

// Bytes (0 to 255) of the pixel of the page; `py` counts from the top.
float3 VRCamPageBytes(int px, int py, int pageW, int pageH, int page, sampler2D_float stateTex)
{
    VRCamPage p = VRCamLayout(page, pageW, pageH);
    int ix = px - VRCAM_MARGIN;
    int iy = py - VRCAM_MARGIN;
    if (p.valid == 0 || ix < 0 || iy < 0 || ix >= p.capW || iy >= pageH - 2 * VRCAM_MARGIN)
    {
        return float3(0.0, 0.0, 0.0);
    }
    if (iy < VRCAM_HEADER_ROWS)
    {
        if (ix >= VRCAM_HEADER_PIXELS)
        {
            return float3(0.0, 0.0, 0.0);
        }
        return float3(
            VRCamHeaderByte(ix * 3, p, stateTex),
            VRCamHeaderByte(ix * 3 + 1, p, stateTex),
            VRCamHeaderByte(ix * 3 + 2, p, stateTex));
    }
    if (iy < VRCAM_TOP_ROWS)
    {
        uint v = (uint)ix & 255u;
        return float3(v, 255u - v, ((uint)ix * 7u + 13u) & 255u);
    }
    int tx = ix;
    int ty = iy - VRCAM_TOP_ROWS;
    if (p.kind == 0u || tx >= p.tileW || ty >= p.tileH)
    {
        return float3(0.0, 0.0, 0.0);
    }
    float4 raw = VRCamRawTexel(p.tileX + tx, p.tileY + ty);
    if (p.kind == 3u)
    {
        // The last value of the depth marks the sky (see the DEVELOP pass).
        bool sky = raw.a > 65534.5 / 65535.0;
        uint d = sky ? 65535u : (uint)round(saturate(raw.a) * 65535.0);
        return float3(d >> 8, d & 255u, sky ? 255.0 : 0.0);
    }
    uint3 v16 = (uint3)round(saturate(raw.rgb) * 65535.0);
    return p.kind == 1u ? float3(v16 >> 8) : float3(v16 & 255u);
}

// Turns bytes into the color that, once stored, gives those bytes back.
float4 VRCamBytesToColor(float3 bytes)
{
    float3 c = bytes / 255.0;
    if (_OutSRGB > 0.5)
    {
        float3 lo = c / 12.92;
        float3 hi = pow((c + 0.055) / 1.055, 2.4);
        c = float3(c.r <= 0.04045 ? lo.r : hi.r, c.g <= 0.04045 ? lo.g : hi.g, c.b <= 0.04045 ? lo.b : hi.b);
    }
    return float4(c, 1.0);
}

#endif
