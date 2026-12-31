// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.
//
// Nitro Cam: what moves while the shutter is open.
//
// An exposure is the sum of the frames the game draws while the shutter is
// open. Whatever moves is at a different place in each of them, so the plain
// sum shows it as separate copies, one per frame. A real camera sees it all
// the way in between and records a trail. The game never draws those places
// in between, so each frame is added already spread along the way everything
// came since the frame before (VRCamExposed), and the frames, one after the
// other, make one continuous trail.
//
// Where each point of the image came from has two sources:
//
//   The camera   What stays still in the world moves on the image only
//                because the camera does. The state keeps where the camera
//                was in the frame before, and the depth says how far each
//                point is, so this is exact and known for every pixel.
//   The search   What moves by itself (an avatar, a car) is looked for in
//                the frame before, block by block, on a small copy of the
//                image with its depth. Only the blocks that the camera does
//                not explain are searched.
//
// Four small textures, shared by every sensor size, hold this:
//
//   Now        this frame, small: color and depth
//   Previous   the same of the frame before
//   Flow       for each block that moves by itself, where it was
//   Path       for each block, what passes over it during the frame
//
// A block says how far something moved; which pixels are that something is
// decided for each pixel by its depth, so a trail has the outline of what
// leaves it and not the outline of the blocks. Where the search finds nothing
// sure the frame is added as the game drew it.
//
// It needs VRCamCommon.cginc.

#ifndef VRCAM_MOTION_INCLUDED
#define VRCAM_MOTION_INCLUDED

// Far planes of the cameras of these steps and sizes of their textures: they
// must match VRCamSpec.cs.
#define VRCAM_CODE_PREV    0.017
#define VRCAM_CODE_FLOW    0.018
#define VRCAM_CODE_PATH    0.019
#define VRCAM_CODE_NOW     0.02
#define VRCAM_PREV_W 384.0
#define VRCAM_FLOW_W 96.0
#define VRCAM_FLOW_H 64.0

// The search looks this many steps of two texels to each side of where the
// block would be if it did not move: an eighth of the width of the image in
// one frame.
#define VRCAM_FLOW_REACH 24
#define VRCAM_PATH_REACH 13       // blocks, the same distance and one more
#define VRCAM_FLOW_CAP 0.75       // the most the color or the depth of one texel can say against a match
#define VRCAM_FLOW_DEPTH 4.0      // what a doubling of the distance weighs
#define VRCAM_FLOW_LAYER 0.12     // two distances this far apart (in doublings) are two different things: someone 20 cm in front of a wall, seen from 2 m
#define VRCAM_FLOW_SAME 0.2       // a color or a distance that differs less than this is the same: the light on a thing changes a little as it moves
#define VRCAM_FLOW_MATCH 0.5      // per texel: above this, two blocks are not the same thing
#define VRCAM_FLOW_CLEAR 1.0      // a block moves by itself only if the camera explains it this much worse: one whole texel
#define VRCAM_FLOW_APART 1.2      // and only if it is more than a texel away from where the camera leaves it (squared)
#define VRCAM_FLOW_FAR 0.03       // per step, across and up counted apart: among equal matches, the one that moved the least

#define VRCAM_TRAIL_MIN 0.75      // sensor pixels: shorter than this, the frame is added as it is
#define VRCAM_TRAIL_TAPS 16       // most points read along a trail

sampler2D_float _VRCamNow;        // this frame, small, with mipmaps: rgb linear HDR, a one over the distance (1/m)
sampler2D_float _VRCamPrev;       // the same of the frame before
sampler2D_float _VRCamFlow;       // per block: rg how far the thing moved (blocks, now minus before), b 1 if the thing is on this block now and 2 if it was before, a its distance (m)
sampler2D_float _VRCamPath;       // per block: rg displacement of what passes over it (blocks), b 1 if something does, a the distance of that thing (m)
float _Trail;

static const float2 VRCAM_FLOW_BLOCK = 1.0 / float2(VRCAM_FLOW_W, VRCAM_FLOW_H);
static const float2 VRCAM_SMALL_TEXEL = 0.25 / float2(VRCAM_FLOW_W, VRCAM_FLOW_H);

// How much of the way since the frame before this frame leaves as a trail:
// all of it in an exposure of several frames, which follow one another, and
// in one shorter than a frame the part of the frame the shutter was open.
float VRCamTrail()
{
    float4 expo = VRCamState(_VRCamStateA, ST_EXPO);
    float4 shot = VRCamState(_VRCamStateA, ST_SHOT);
    bool exposing = expo.r > 0.5 && expo.r < 1.5;
    return exposing ? saturate(_Trail) * saturate(shot.r / max(VRCAM_DT, 1.0e-4)) : 0.0;
}

// Level of the scene at which it is as small as the small copy.
float VRCamPrevLod()
{
    return log2(_VRCamImage.x / VRCAM_PREV_W);
}

// A fourth of the mean luminance of the scene (its last level).
float VRCamGrey()
{
    float3 mean = tex2Dlod(_VRCamScene, float4(0.5, 0.5, 0, 16)).rgb;
    return max(dot(mean, float3(0.2126, 0.7152, 0.0722)), 1.0e-5) * 0.25;
}

// A color as the search compares it: differences count in proportion, and
// what is much darker than the scene hardly counts.
float3 VRCamTone(float3 color, float grey)
{
    return log2(1.0 + max(color, 0.0) / grey);
}

// ---- Now and previous -------------------------------------------------------
// The small copy of this frame, drawn once the scene and its depth are there.
// It keeps one over the distance: a texel that falls on the edge of something
// against the sky then reads as that thing, a little farther, whatever part
// of the texel the sky takes. The distance itself would jump with that part.
float4 VRCamKeepNow(float2 uv)
{
    return float4(tex2Dlod(_VRCamScene, float4(uv, 0, VRCamPrevLod())).rgb, 1.0 / clamp(VRCamSceneDepth(uv), 0.01, 10000.0));
}

// The distance (m) a texel of the small copy has.
float VRCamSmallZ(float4 texel)
{
    return 1.0 / max(texel.a, 1.0e-4);
}

// Drawn just before: the copy still has the frame before.
float4 VRCamKeepPrev(float2 uv)
{
    return tex2Dlod(_VRCamNow, float4(uv, 0, 0));
}

// ---- The camera -------------------------------------------------------------
// Where the point at `uv`, `z` meters away, was on the image of the frame
// before if it did not move in the world.
float2 VRCamStill(float2 uv, float z, VRCamPose now, VRCamPose old, float focal)
{
    float3 at = VRCamImagePoint(old, VRCamWorldPoint(now, uv, z, focal), focal);
    // Behind the camera of that frame, or far off its image: nothing to say.
    return (at.z > 0.0 && all(abs(at.xy - 0.5) < 2.0)) ? at.xy : uv;
}

// ---- Flow -------------------------------------------------------------------
// A texel as the search compares it: its color in proportion and the
// doublings of its distance.
float4 VRCamCode(float4 texel, float grey)
{
    return float4(VRCamTone(texel.rgb, grey), -log2(max(texel.a, 1.0e-4)));
}

float VRCamUnlike(float4 a, float4 b)
{
    float4 d = abs(a - b);
    return min(max(d.r + d.g + d.b - VRCAM_FLOW_SAME, 0.0), VRCAM_FLOW_CAP)
        + min(max(d.a * VRCAM_FLOW_DEPTH - VRCAM_FLOW_SAME, 0.0), VRCAM_FLOW_CAP);
}

// The same for a block that has something that moves, `mover` doublings away.
// Only the texels that are that thing are compared. What is behind it is not
// the same in both frames, because the thing moved in front of it: there it
// only counts that the thing was not on that texel either, which is what
// keeps its outline in place. What is in front of it says nothing, in the
// block or in the place it is compared with: whatever is nearer there hides
// whether the thing was on that texel. Counted against the match, the edge
// of a thing beside something nearer would slide along itself as far as that
// nearer thing ends.
float VRCamUnlikeOn(float4 a, float4 b, float mover)
{
    float side = a.a - mover;
    float outline = abs(b.a - mover) < VRCAM_FLOW_LAYER ? VRCAM_FLOW_CAP : 0.0;
    return side > VRCAM_FLOW_LAYER ? outline : (side < -VRCAM_FLOW_LAYER ? 0.0 : VRCamUnlike(a, b));
}

// The small copy of this frame or of the one before.
float4 VRCamSmall(bool thisFrame, float2 uv, float lod)
{
    float4 texel;
    [branch] if (thisFrame)
    {
        texel = tex2Dlod(_VRCamNow, float4(uv, 0, lod));
    }
    else
    {
        texel = tex2Dlod(_VRCamPrev, float4(uv, 0, lod));
    }
    return texel;
}

// A block is searched only if the camera does not explain it. Each of its
// sixteen texels is compared with what the frame before had where the camera
// says it was:
//   the same        nothing to say
//   nearer now      something arrived here: it moves
//   farther now     something left and uncovered what is behind, which does not move
//   another color   nothing to say either
// Only the distance says that something moved. A color that changes where
// nothing arrived and nothing left is a screen that plays, a light that
// blinks or a material that changes: a search would find its like somewhere
// and take the whole of what is at that distance along. What moves in front
// of something as far as itself is therefore not followed, and is added as
// the game draws it.
// A block where something arrived is looked for in the frame before: where
// it came from. So is the back edge of what moves, where part is as it was
// and the rest uncovers what was behind, as far as what stays. A block that
// something only left is where that thing was: it is looked for in this
// frame, where it went. Both are needed: the blocks where the thing is now
// reach back to where its front was, and the blocks where it was reach
// forward to where its back is now.
float4 VRCamFindFlow(float2 uv)
{
    float2 centre = (floor(uv / VRCAM_FLOW_BLOCK) + 0.5) * VRCAM_FLOW_BLOCK;
    float grey = VRCamGrey();
    float focal = VRCamState(_VRCamStateA, ST_IN2).g;
    VRCamPose now = VRCamReadPose(_VRCamStateA, ST_CAM1);
    VRCamPose old = VRCamReadPose(_VRCamStateA, ST_OLD1);
    float middle = VRCamSmallZ(tex2Dlod(_VRCamNow, float4(centre, 0, 2)));
    float2 still = centre - VRCamStill(centre, middle, now, old, focal);

    float4 seen[16];
    float4 was[16];
    float arrived = 0.0;
    float gone = 0.0;
    float same = 0.0;
    float arrivedZ = 1.0e9;
    float goneZ = 1.0e9;
    float sameZ = 1.0e9;
    for (int t = 0; t < 16; t++)
    {
        float2 o = (VRCamCell(t, 4.0) - 1.5) * VRCAM_SMALL_TEXEL;
        float4 a = tex2Dlod(_VRCamNow, float4(centre + o, 0, 0));
        float4 b = tex2Dlod(_VRCamPrev, float4(centre + o - still, 0, 0));
        float4 codeA = VRCamCode(a, grey);
        float4 codeB = VRCamCode(b, grey);
        seen[t] = codeA;
        was[t] = codeB;
        float ratio = codeA.a - codeB.a;
        float zA = exp2(codeA.a);
        float zB = exp2(codeB.a);
        if (ratio < -VRCAM_FLOW_LAYER)
        {
            arrived += 1.0;
            arrivedZ = min(arrivedZ, zA);
        }
        else if (ratio > VRCAM_FLOW_LAYER)
        {
            gone += 1.0;
            goneZ = min(goneZ, zB);
        }
        else
        {
            same += 1.0;
            sameZ = min(sameZ, zA);
        }
    }
    bool moved = arrived > 0.5;
    float moverZ = arrivedZ;
    if (!moved && gone > 0.5 && same > 0.5 && abs(log2(sameZ / goneZ)) < VRCAM_FLOW_LAYER * 1.5)
    {
        moved = true;
        moverZ = min(sameZ, goneZ);
    }
    bool left = !moved && gone > 0.5;
    if (left)
    {
        moverZ = goneZ;
    }
    if (!moved && !left)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    // How badly the camera alone explains the block.
    float mover = log2(max(moverZ, 0.01));
    float unlike = 0.0;
    for (int u = 0; u < 16; u++)
    {
        unlike += left ? VRCamUnlikeOn(was[u], seen[u], mover) : VRCamUnlikeOn(seen[u], was[u], mover);
    }

    // Every place it can have come from (or gone to), two texels apart, at
    // half the size. On something of one color many places match as well: of
    // those, the one that moved the least, and the path keeps the block that
    // moved the most.
    float2 stillT = still / VRCAM_SMALL_TEXEL;
    float2 mine = left ? centre - still : centre;
    float4 coarse[4];
    for (int q = 0; q < 4; q++)
    {
        float2 o = (VRCamCell(q, 2.0) - 0.5) * 2.0 * VRCAM_SMALL_TEXEL;
        coarse[q] = VRCamCode(VRCamSmall(!left, mine + o, 1.0), grey);
    }
    float best = 1.0e9;
    float2 found = stillT;
    [loop] for (int y = -VRCAM_FLOW_REACH; y <= VRCAM_FLOW_REACH; y++)
    {
        [loop] for (int x = -VRCAM_FLOW_REACH; x <= VRCAM_FLOW_REACH; x++)
        {
            float2 d = stillT + 2.0 * float2(x, y);
            // Where it was in the frame before, or where it is in this one.
            float2 from = left ? mine + d * VRCAM_SMALL_TEXEL : mine - d * VRCAM_SMALL_TEXEL;
            // What comes from outside the image has nothing to compare with.
            if (from.x > 0.0 && from.x < 1.0 && from.y > 0.0 && from.y < 1.0)
            {
                // Across and up are counted apart: an edge says how far it
                // moved across itself and nothing about along itself, and a
                // slide along it must cost the same however far it moved.
                float cost = VRCAM_FLOW_FAR * (abs(x) + abs(y));
                for (int k = 0; k < 4; k++)
                {
                    float2 o = (VRCamCell(k, 2.0) - 0.5) * 2.0 * VRCAM_SMALL_TEXEL;
                    cost += VRCamUnlikeOn(coarse[k], VRCamCode(VRCamSmall(left, from + o, 1.0), grey), mover);
                }
                if (cost < best)
                {
                    best = cost;
                    found = d;
                }
            }
        }
    }

    // Then texel by texel around the best one, at full size.
    float2 base = found;
    float around[9];
    int pick = 4;
    best = 1.0e9;
    for (int n = 0; n < 9; n++)
    {
        float2 d = base + VRCamCell(n, 3.0) - 1.0;
        float2 from = left ? mine + d * VRCAM_SMALL_TEXEL : mine - d * VRCAM_SMALL_TEXEL;
        float cost = 0.5 * VRCAM_FLOW_FAR * dot(abs(d - stillT), 1.0);
        for (int k = 0; k < 16; k++)
        {
            float2 o = (VRCamCell(k, 4.0) - 1.5) * VRCAM_SMALL_TEXEL;
            float4 mineK = left ? was[k] : seen[k];
            cost += VRCamUnlikeOn(mineK, VRCamCode(VRCamSmall(left, from + o, 0.0), grey), mover);
        }
        around[n] = cost;
        if (cost < best)
        {
            best = cost;
            found = d;
            pick = n;
        }
    }
    // Something that moved is no longer where it came from, and was not yet
    // where it went. Whatever only appears (a light that comes on, a thing
    // that is switched on) finds its like somewhere else just as well, but
    // its like was there before and still is: nothing came from it. So the
    // place of the match is compared with itself in the other frame, where
    // the camera leaves it.
    float2 place = left ? mine + found * VRCAM_SMALL_TEXEL : mine - found * VRCAM_SMALL_TEXEL;
    float2 held = left ? -still : still;
    float stayed = 0.0;
    for (int m = 0; m < 16; m++)
    {
        float2 o = (VRCamCell(m, 4.0) - 1.5) * VRCAM_SMALL_TEXEL;
        stayed += VRCamUnlikeOn(VRCamCode(VRCamSmall(left, place + o, 0.0), grey), VRCamCode(VRCamSmall(!left, place + o + held, 0.0), grey), mover);
    }

    // And between texels, where the match is best along each side.
    if (pick == 4)
    {
        float bendX = around[3] + around[5] - 2.0 * around[4];
        float bendY = around[1] + around[7] - 2.0 * around[4];
        if (bendX > 1.0e-4)
        {
            found.x += clamp(0.5 * (around[3] - around[5]) / bendX, -0.5, 0.5);
        }
        if (bendY > 1.0e-4)
        {
            found.y += clamp(0.5 * (around[1] - around[7]) / bendY, -0.5, 0.5);
        }
    }

    // It counts only if it clearly is the same thing, somewhere else than
    // where the camera alone would have left it.
    // An edge that falls between two texels never matches itself exactly,
    // so a little better than the camera, or a little way off, says nothing.
    float2 apart = found - stillT;
    bool known = dot(apart, apart) > VRCAM_FLOW_APART && best < VRCAM_FLOW_MATCH * 16.0 && best < 0.7 * unlike && unlike - best > VRCAM_FLOW_CLEAR
        && best < 0.7 * stayed && stayed - best > VRCAM_FLOW_CLEAR;
    return known ? float4(found * 0.25, left ? 2.0 : 1.0, moverZ) : float4(0.0, 0.0, 0.0, 0.0);
}

// ---- Path -------------------------------------------------------------------
// A block that moved was, during the frame, at every place between where it
// was and where it is. Each block looks for the ones that passed over it. Of
// two things at different distances it keeps the nearer, which passes in
// front of the other (and of its shadow). Of the blocks of one thing, the
// ones that moved the most say how far it moved: on something of one color
// only its edges say it, and the rest of it says less or nothing. An edge can
// still be wrong along itself, each block its own way, so the path is the
// mean of those blocks.

// Whether the block `back` away from a block with this flow is on its way:
// the thing on that block came from `flow` before it, or the thing that was
// on it went to `flow` after it.
bool VRCamOnWay(float2 back, float4 flow, out float size)
{
    size = dot(flow.rg, flow.rg);
    float2 way = flow.b > 1.5 ? flow.rg : -flow.rg;
    float along = dot(back, way) / max(size, 1.0e-4);
    float2 aside = back - way * along;
    float margin = 0.75 / sqrt(max(size, 1.0e-4));
    return flow.b > 0.5 && size > 0.02 && along > -margin && along < 1.0 + margin && dot(aside, aside) < 0.72;
}

float4 VRCamFindPath(float2 uv)
{
    float2 here = floor(uv / VRCAM_FLOW_BLOCK);
    float longest = 0.0;
    float depth = 0.0;
    float nearest = 1.0e9;
    [loop] for (int y = -VRCAM_PATH_REACH; y <= VRCAM_PATH_REACH; y++)
    {
        [loop] for (int x = -VRCAM_PATH_REACH; x <= VRCAM_PATH_REACH; x++)
        {
            float2 other = here + float2(x, y);
            if (other.x >= 0.0 && other.x < VRCAM_FLOW_W && other.y >= 0.0 && other.y < VRCAM_FLOW_H)
            {
                float4 flow = tex2Dlod(_VRCamFlow, float4((other + 0.5) * VRCAM_FLOW_BLOCK, 0, 0));
                float size;
                if (VRCamOnWay(float2(-x, -y), flow, size))
                {
                    float code = log2(max(flow.a, 0.01));
                    bool nearer = code < nearest - VRCAM_FLOW_LAYER;
                    bool further = abs(code - nearest) <= VRCAM_FLOW_LAYER && size > longest;
                    if (nearer || further)
                    {
                        longest = size;
                        depth = flow.a;
                        nearest = nearer ? code : min(nearest, code);
                    }
                }
            }
        }
    }
    if (longest <= 0.0)
    {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    float2 sum = 0.0;
    float count = 0.0;
    [loop] for (int v = -VRCAM_PATH_REACH; v <= VRCAM_PATH_REACH; v++)
    {
        [loop] for (int u = -VRCAM_PATH_REACH; u <= VRCAM_PATH_REACH; u++)
        {
            float2 other = here + float2(u, v);
            if (other.x >= 0.0 && other.x < VRCAM_FLOW_W && other.y >= 0.0 && other.y < VRCAM_FLOW_H)
            {
                float4 flow = tex2Dlod(_VRCamFlow, float4((other + 0.5) * VRCAM_FLOW_BLOCK, 0, 0));
                float size;
                if (VRCamOnWay(float2(-u, -v), flow, size) && abs(log2(max(flow.a, 0.01)) - nearest) <= VRCAM_FLOW_LAYER && size >= 0.9 * longest)
                {
                    sum += flow.rg;
                    count += 1.0;
                }
            }
        }
    }
    return float4(sum / max(count, 1.0), 1.0, depth);
}

// ---- Exposure ---------------------------------------------------------------
// The image formed by the lens, a little soft: for what is spread along a trail.
float3 VRCamFinalSoft(float2 uv, float lod)
{
    float3 sharp = tex2Dlod(_VRCamScene, float4(uv, 0, lod)).rgb;
    float4 dof = tex2Dlod(_VRCamDof, float4(uv, 0, 0));
    return lerp(sharp, dof.rgb, saturate(dof.a));
}

// What this frame adds to the exposure at a point: what the point showed
// during the whole frame, not only at its end.
//
// A point that nothing passes over shows what it shows now, read along the
// way the camera moved. If something that moves by itself passed over it, the
// point is read along the way that thing came, and each reading says, by its
// depth, whether the thing was over the point at that moment; when it was
// not, the point showed what is its own.
//
// This frame does not show everything that was seen during it: the thing
// hides what is behind it now, and something in front can hide the thing.
// The small copy of the frame before saw both, less sharp, and is read then.
// `trail` is VRCamTrail(); `frame` changes the grain from one frame to the next.
float3 VRCamExposed(float2 uv, float trail, float frame)
{
    float3 here = VRCamFinal(uv);
    if (trail <= 0.0)
    {
        return here;
    }
    float focal = VRCamState(_VRCamStateA, ST_IN2).g;
    VRCamPose now = VRCamReadPose(_VRCamStateA, ST_CAM1);
    VRCamPose old = VRCamReadPose(_VRCamStateA, ST_OLD1);
    float z = VRCamSceneDepth(uv);
    float2 ownWhole = uv - VRCamStill(uv, z, now, old, focal);
    float2 own = ownWhole * trail;
    float ownPixels = length(own * _VRCamImage.xy);

    float4 path = tex2Dlod(_VRCamPath, float4(uv, 0, 0));
    float2 overWhole = path.rg * VRCAM_FLOW_BLOCK;
    float2 over = overWhole * trail;
    bool crossed = path.b > 0.5 && length(over * _VRCamImage.xy) >= VRCAM_TRAIL_MIN;
    float moverZ = max(path.a, 0.01);
    float mine = log2(max(z, 0.01) / moverZ);
    // This point is part of what moves, or it is in front of it and hides it.
    bool onIt = crossed && abs(mine) < VRCAM_FLOW_LAYER;
    if (crossed && mine <= -VRCAM_FLOW_LAYER)
    {
        crossed = false;
    }
    float2 way = crossed ? over : own;
    float pixels = length(way * _VRCamImage.xy);
    if (pixels < VRCAM_TRAIL_MIN)
    {
        return here;
    }

    float taps = clamp(ceil(max(pixels, ownPixels) / 4.0), 2.0, VRCAM_TRAIL_TAPS);
    float lod = clamp(log2(pixels / taps) - 1.0, 0.0, 3.0);
    float ownLod = clamp(log2(max(ownPixels, 1.0) / taps) - 1.0, 0.0, 3.0);
    float jitter = VRCamHash(float3(floor(uv * _VRCamImage.xy), frame + 0.37));
    float3 sum = 0.0;
    [loop] for (int n = 0; n < VRCAM_TRAIL_TAPS; n++)
    {
        if (n < taps)
        {
            float s = (n + jitter) / taps;
            float2 at = uv + way * s;
            float3 color = here;
            if (!crossed)
            {
                color = VRCamFinalSoft(saturate(at), lod);
            }
            else
            {
                bool inside = at.x > 0.0 && at.x < 1.0 && at.y > 0.0 && at.y < 1.0;
                float there = inside ? log2(max(VRCamSceneDepth(at), 0.01) / moverZ) : -100.0;
                bool covered = inside && abs(there) < VRCAM_FLOW_LAYER;
                if (covered)
                {
                    // The thing was over this point at that moment.
                    color = VRCamFinalSoft(at, lod);
                }
                else if (there <= -VRCAM_FLOW_LAYER)
                {
                    // Something nearer is there now. If it came the same way
                    // (the camera turns and takes everything along), it was
                    // over this point at that moment and the point showed it.
                    if (inside)
                    {
                        float2 its = (at - VRCamStill(at, moverZ * exp2(there), now, old, focal)) * trail;
                        if (length((its - way) * _VRCamImage.xy) * s < 3.0)
                        {
                            covered = true;
                            color = VRCamFinalSoft(at, lod);
                        }
                    }
                    // If not, it hides that part of the thing now (or the part
                    // is out of the image): the frame before saw it where it
                    // was then.
                    if (!covered)
                    {
                        float2 before = at - overWhole;
                        float4 was = tex2Dlod(_VRCamPrev, float4(saturate(before), 0, 0));
                        if (before.x > 0.0 && before.x < 1.0 && before.y > 0.0 && before.y < 1.0 && abs(log2(VRCamSmallZ(was) / moverZ)) < VRCAM_FLOW_LAYER)
                        {
                            covered = true;
                            color = was.rgb;
                        }
                    }
                }
                if (!covered)
                {
                    if (!onIt)
                    {
                        // It was not: the point showed its own, as the camera moved.
                        color = VRCamFinalSoft(saturate(uv + own * s), ownLod);
                    }
                    else
                    {
                        // The thing is on this point now and was not yet: the
                        // point showed what the thing hides now, which the
                        // frame before saw. If the thing was there too, the
                        // nearest guess is what is beside it now.
                        float4 behind = tex2Dlod(_VRCamPrev, float4(saturate(uv - ownWhole * (1.0 - s * trail)), 0, 0));
                        if (log2(VRCamSmallZ(behind) / moverZ) >= VRCAM_FLOW_LAYER)
                        {
                            color = behind.rgb;
                        }
                        else if (there >= VRCAM_FLOW_LAYER)
                        {
                            color = VRCamFinalSoft(at, lod);
                        }
                    }
                }
            }
            sum += color;
        }
    }
    return sum / taps;
}

#endif
