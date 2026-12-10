// VRCam: screen of the prop, the whole front of the phone.
//
// Shows the live image with the simulated exposure, the photo just taken,
// the settings data and the touch panel: buttons, slider and quick menu.
// What the camera does comes from the state texture; what the panel shows
// (which parts are on, what is being pressed) comes from the animator.
//
// The layout is fixed to the body: the panel is at the free end and the
// hand covers the other one. A left-handed user holds the phone turned half a
// turn, so for that hand everything is drawn turned and the panel stays at
// the free end.
//
// The phone can also be held standing up or upside down. The controls stay
// where they are, because that is where the pen touches them, but every
// label turns in place to be read upright, and the exposure data moves to
// the edges of the image that are then its top and its bottom. Which way is
// up comes from the state texture (ST_TURN).
//
// The texts come from a texture (VRCamLabels.cginc says where each one is),
// in the language of `_Lang`, and the icons from another (VRCamIcons.cginc).
// How much is shown over the image is `_UiDisp`:
// the usual data, the detailed view (histogram, level, grid), the clean image
// and nothing at all.
//
// The look: a dark panel with round keys, each with a mark and its name; one
// color, amber, for whatever is on, is being touched or is what the slider
// moves, and green for what the camera confirms; the data over the image on
// shades that fade into it, and the quick menu on frosted glass, each tile
// with its icon, its value where it has one and its name. The icons are one
// family, the same the expression menu uses. A selfie is shown as a mirror
// shows it.
Shader "VRCam/LCD"
{
    Properties
    {
        _VRCamScene ("Scene", 2D) = "black" {}
        _VRCamDepth ("Depth", 2D) = "black" {}
        _VRCamDof ("Defocus blur", 2D) = "black" {}
        _VRCamRaw ("Capture", 2D) = "black" {}
        _VRCamStateA ("State", 2D) = "black" {}
        _VRCamLabels ("Texts", 2D) = "black" {}
        _VRCamIcons ("Icons", 2D) = "black" {}
        _VRCamSensor ("Sensor (width, height, 1/width, 1/height)", Vector) = (2160, 1440, 0.000462963, 0.000694444)
        _VRCamImage ("Live view (width, height, 1/width, 1/height)", Vector) = (1080, 720, 0.000925926, 0.001388889)
        _SceneNear ("Scene near plane", Float) = 0.05
        _SceneFar ("Scene far plane", Float) = 1999.5
        _Brightness ("Brightness", Range(0, 2)) = 1

        // Millimeters; they must match VRCamSpec.cs, which writes them.
        _VRCamScreen ("Screen (width, height, panel width, image width)", Vector) = (204, 88, 46, 132)
        _VRCamPanel ("Panel (buttons x, slider x, slider from, slider to)", Vector) = (11.5, 34.5, 15, 73)
        _VRCamCorner ("Radius of the corners of the screen", Float) = 9.5

        _Lang ("Language of the screen (0 English, 1 Spanish)", Float) = 0
        _Left ("Left-handed mode", Float) = 0
        _Flip ("The slider grows towards the bottom of the body", Float) = 0
        _UiTouch ("Touch panel", Float) = 1
        _UiSlider ("Slider", Float) = 1
        _UiShutter ("Shutter button", Float) = 1
        _UiModeBtn ("Mode button", Float) = 1
        _UiQuick ("Quick menu", Float) = 1
        _UiInfo ("Exposure data", Float) = 1
        _UiFrame ("Focus frame", Float) = 1
        _UiGrid ("Grid", Float) = 0
        _UiDisp ("Shown (0 data, 1 detailed, 2 clean image, 3 nothing)", Float) = 1
        _UiMenu ("Quick menu (0 closed, 1 camera, 2 phone, 3 screen)", Float) = 0
        _UiTarget ("What the slider moves", Float) = 0
        _UiPress ("Control being pressed", Float) = 0
        _TurnLock ("Orientation locked", Float) = 0
        _GripHold ("Held with the grip", Float) = 1
        _GripFree ("Taken as it is", Float) = 1
        _GripOn ("The trigger of the hand is being read", Float) = 0
        _TrigPull ("How far the trigger is pulled", Range(0, 1)) = 0
        _Monitor ("Monitor on the desktop", Float) = 0
        _VRCOut ("Image in the VRChat camera", Float) = 0
        _SensorPick ("Sensor chosen (0 automatic)", Float) = 0
        _SceneEV ("Light of the scene", Range(0, 1)) = 0.6667
        _Silent ("Silent", Float) = 0
        _Timer ("Self-timer (0 off, 1 to 5 a time)", Float) = 0
        _TimerLeft ("Seconds left of the self-timer", Float) = 0
        _Tripod ("Left fixed in the air", Float) = 0
        _Zoom ("Zoom", Range(0, 1)) = 0.4511
        _Shutter ("Exposure time", Range(0, 1)) = 0.6667
        _Aperture ("Aperture", Range(0, 1)) = 0.375
        _ISO ("ISO", Range(0, 1)) = 0.0909
        _EVComp ("Exposure compensation", Range(0, 1)) = 0.5
        _Focus ("Manual focus", Range(0, 1)) = 0.5
        _Selfie ("The camera looks out of the screen", Float) = 0
        _Lamp ("Lamp of the self-timer, lit", Float) = 0
    }

    SubShader
    {
        Tags { "Queue" = "Geometry" "RenderType" = "Opaque" "VRCFallback" = "Unlit" }

        Pass
        {
            CGPROGRAM
            #pragma target 4.5
            #pragma vertex vert
            #pragma fragment frag
            #include "VRCamCommon.cginc"
            #include "VRCamLabels.cginc"
            #include "VRCamIcons.cginc"

            sampler2D _VRCamLabels;
            sampler2D _VRCamIcons;
            float _Brightness;
            float4 _VRCamScreen;
            float4 _VRCamPanel;
            float _VRCamCorner;
            float _Lang, _Left, _Flip, _UiTouch, _UiSlider, _UiShutter, _UiModeBtn, _UiQuick, _UiInfo, _UiFrame, _UiGrid;
            float _UiDisp, _UiMenu, _UiTarget, _UiPress, _Silent;
            float _Timer, _TimerLeft, _Tripod, _GripFree, _GripOn, _TrigPull;
            float _TurnLock, _GripHold, _Monitor, _VRCOut, _SensorPick, _SceneEV;
            float _Zoom, _Shutter, _Aperture, _ISO, _EVComp, _Focus, _Selfie;
            float _Lamp;

            #define TEXT_MAX 8
            static const uint P10[6] = { 1u, 10u, 100u, 1000u, 10000u, 100000u };
            // Seconds of each choice of the self-timer; they must match VRCamSpec.cs.
            static const float TIMER_SECONDS[6] = { 0.0, 3.0, 5.0, 10.0, 20.0, 30.0 };
            // The icon of each thing the slider moves, in the order of `_UiTarget`.
            static const int TARGET_ICON[7] = { I_ZOOM, I_SHUTTER, I_APERTURE, I_FILM, I_EXPOSURE, I_DISTANCE, I_LIGHT };
            // The buttons of the panel, the pages of the quick menu and what
            // `_UiPress` says on the first tile and while the slider is held;
            // they must match VRCamSpec.cs.
            #define BUTTONS 5
            #define MENU_PAGES 3
            #define PRESS_TILE 6
            #define PRESS_SLIDER 21
            // From here on the trigger shoots; it must match VRCamSpec.cs.
            #define TRIG_FULL 0.75

            // The colors of the screen: a few, each with one job.
            static const float3 INK = float3(0.94, 0.94, 0.95);         // texts and marks
            static const float3 MUTED = float3(0.5, 0.5, 0.53);         // what says less: names, units
            static const float3 FAINT = float3(0.2, 0.2, 0.22);         // tracks and scales
            static const float3 EDGE = float3(0.13, 0.13, 0.145);       // the outline of a key or a tile
            static const float3 SURFACE = float3(0.05, 0.05, 0.057);    // a key or a tile
            static const float3 PANEL = float3(0.011, 0.011, 0.013);    // the panel under them
            static const float3 ACCENT = float3(1.0, 0.62, 0.02);       // on, touched, chosen
            static const float3 ON_ACCENT = float3(0.03, 0.02, 0.0);    // what is written on it
            static const float3 GREEN = float3(0.1, 0.85, 0.16);        // confirmed by the camera
            static const float3 RED = float3(0.85, 0.1, 0.06);          // the shutter is open
            // The lamp of the self-timer: the orange of the band of the pen
            // (VRCamMeshes.Palette), 255, 140, 13, as a linear color.
            static const float3 LAMP = float3(1.0, 0.2622507, 0.0040247);

            // The language in use; `frag` sets it before any text is drawn.
            static int Language = 0;

            struct v2f
            {
                float4 pos : SV_POSITION;
                float2 uv : TEXCOORD0;
                float3 world : TEXCOORD1;
                UNITY_VERTEX_OUTPUT_STEREO
            };

            // In VR VRChat draws both eyes in one pass (single-pass instanced
            // stereo): the instance says which eye each copy is for. Without
            // these lines the screen is drawn in the left eye only.
            v2f vert(appdata_base v)
            {
                v2f o;
                UNITY_SETUP_INSTANCE_ID(v);
                UNITY_INITIALIZE_OUTPUT(v2f, o);
                UNITY_INITIALIZE_VERTEX_OUTPUT_STEREO(o);
                o.pos = UnityObjectToClipPos(v.vertex);
                o.uv = v.texcoord.xy;
                o.world = mul(unity_ObjectToWorld, v.vertex).xyz;
                // The lamp of the self-timer is part of this mesh, on the
                // back of the phone: its vertices carry a texture coordinate
                // outside the screen. While it is off, nothing of it is drawn.
                if (v.texcoord.x > 1.5 && _Lamp < 0.5)
                {
                    o.pos = float4(-2.0, -2.0, 0.5, 1.0);
                }
                return o;
            }

            // ---- Texts ----
            // Ink of one cell of the texture of texts. `local` is in pixels of
            // the texture, from the bottom left of the text; `mm` is how many
            // millimeters one of those pixels takes and `aa` the size of a
            // pixel of whoever looks.
            float CellInk(float3 cell, float2 local, float mm, float aa)
            {
                float2 at = (cell.xy + float2(VRCAM_LABELS_PAD + local.x, local.y)) / VRCAM_LABELS_SIZE;
                float d = (tex2Dlod(_VRCamLabels, float4(at, 0, 0)).a - 0.5) * 2.0 * VRCAM_LABELS_SPREAD * mm;
                return saturate(0.5 + d / aa);
            }

            float3 LabelCell(int label)
            {
                return VRCAM_CELL[C_COUNT + Language * L_COUNT + label];
            }

            // Width of a label whose capital letters are `cap` millimeters high.
            float LabelWidth(int label, float cap)
            {
                return (LabelCell(label).z - 2.0 * VRCAM_LABELS_PAD) * cap / VRCAM_LABELS_CAP;
            }

            // A label in the language in use. `anchor` is at the middle of the
            // height of its capital letters: where it starts (`align` 0), its
            // centre (0.5) or where it ends (1). A label wider than `fit` is
            // drawn smaller, so that none is ever cut.
            float Label(float2 q, float2 anchor, float cap, float fit, float align, int label, float aa)
            {
                float3 cell = LabelCell(label);
                float advance = max(cell.z - 2.0 * VRCAM_LABELS_PAD, 1.0);
                float mm = min(cap / VRCAM_LABELS_CAP, fit / advance);
                float2 local = (q - anchor) / mm + float2(advance * align, VRCAM_LABELS_BASE + VRCAM_LABELS_CAP * 0.5);
                float ink = 0.0;
                if (local.x > -VRCAM_LABELS_PAD && local.x < advance + VRCAM_LABELS_PAD && local.y > 0.0 && local.y < VRCAM_LABELS_ROW)
                {
                    ink = CellInk(cell, local, mm, aa);
                }
                return ink;
            }

            // Whether a label says anything: the second line of a name that has only one is empty.
            bool LabelEmpty(int label)
            {
                return LabelCell(label).z < 2.0 * VRCAM_LABELS_PAD + 0.5;
            }

            float DigitsWidth(int g[TEXT_MAX], int count, float cap)
            {
                float total = 0.0;
                for (int k = 0; k < TEXT_MAX; k++)
                {
                    if (k < count)
                    {
                        total += VRCAM_CELL[g[k]].z - 2.0 * VRCAM_LABELS_PAD;
                    }
                }
                return total * cap / VRCAM_LABELS_CAP;
            }

            // Characters in a row, anchored like a label.
            float Digits(float2 q, float2 anchor, float cap, float align, int g[TEXT_MAX], int count, float aa)
            {
                float mm = cap / VRCAM_LABELS_CAP;
                float total = DigitsWidth(g, count, cap) / mm;
                float2 local = (q - anchor) / mm + float2(total * align, VRCAM_LABELS_BASE + VRCAM_LABELS_CAP * 0.5);
                float ink = 0.0;
                if (local.x >= 0.0 && local.x < total && local.y > 0.0 && local.y < VRCAM_LABELS_ROW)
                {
                    float cursor = 0.0;
                    float3 cell = VRCAM_CELL[C_SPACE];
                    float inside = 0.0;
                    for (int k = 0; k < TEXT_MAX; k++)
                    {
                        if (k < count)
                        {
                            float3 c = VRCAM_CELL[g[k]];
                            float advance = c.z - 2.0 * VRCAM_LABELS_PAD;
                            if (local.x >= cursor && local.x < cursor + advance)
                            {
                                cell = c;
                                inside = local.x - cursor;
                            }
                            cursor += advance;
                        }
                    }
                    ink = CellInk(cell, float2(inside, local.y), mm, aa);
                }
                return ink;
            }

            // A number and, after it, a smaller label with its unit (none with `unit` below 0).
            float Valued(float2 q, float2 anchor, float cap, float align, int g[TEXT_MAX], int count, int unit, float aa)
            {
                float unitCap = cap * 0.74;
                float number = DigitsWidth(g, count, cap);
                float gap = unit >= 0 ? cap * 0.3 : 0.0;
                float tail = unit >= 0 ? LabelWidth(max(unit, 0), unitCap) : 0.0;
                float x0 = anchor.x - (number + gap + tail) * align;
                float ink = Digits(q, float2(x0, anchor.y), cap, 0.0, g, count, aa);
                if (unit >= 0)
                {
                    ink = max(ink, Label(q, float2(x0 + number + gap, anchor.y - (cap - unitCap) * 0.5), unitCap, 1000.0, 0.0, unit, aa));
                }
                return ink;
            }

            void Clear(out int g[TEXT_MAX], out int count)
            {
                for (int k = 0; k < TEXT_MAX; k++)
                {
                    g[k] = C_SPACE;
                }
                count = 0;
            }

            void Put(inout int g[TEXT_MAX], inout int count, int glyph)
            {
                if (count < TEXT_MAX)
                {
                    g[count] = glyph;
                    count++;
                }
            }

            // The digits are taken with whole numbers: with `fmod` on floats a
            // digit can come out one short (14 gave 13, and f/5.6 read 5.5).
            void PutWhole(inout int g[TEXT_MAX], inout int count, uint v)
            {
                int digits = v > 99999u ? 6 : v > 9999u ? 5 : v > 999u ? 4 : v > 99u ? 3 : v > 9u ? 2 : 1;
                // Always the six places, skipping the ones the number does
                // not have: the compiler unrolls a loop of a fixed length.
                for (int d = 5; d >= 0; d--)
                {
                    if (d < digits)
                    {
                        Put(g, count, (int)((v / P10[d]) % 10u));
                    }
                }
            }

            void PutInt(inout int g[TEXT_MAX], inout int count, float value)
            {
                PutWhole(g, count, (uint)floor(max(value, 0.0) + 0.5));
            }

            // One decimal place: 2.5, 0.8.
            void PutTenths(inout int g[TEXT_MAX], inout int count, float value)
            {
                uint tenths = (uint)floor(max(value, 0.0) * 10.0 + 0.5);
                PutWhole(g, count, tenths / 10u);
                Put(g, count, C_DOT);
                Put(g, count, (int)(tenths % 10u));
            }

            // ---- The settings, as text ----
            void PutTime(inout int g[TEXT_MAX], inout int count, float index)
            {
                float t = VRCAM_SHUTTER_NOMINAL[(int)clamp(index, 0.0, 54.0)];
                if (t < 0.0)
                {
                    Put(g, count, C_1);
                    Put(g, count, C_SLASH);
                    PutInt(g, count, -t);
                }
                else
                {
                    if (abs(t - round(t)) < 0.01) PutInt(g, count, t);
                    else PutTenths(g, count, t);
                    Put(g, count, C_SEC);
                }
            }

            void PutAperture(inout int g[TEXT_MAX], inout int count, float index)
            {
                float number = VRCAM_FNUMBER_NOMINAL[(int)clamp(index, 0.0, 30.0)];
                Put(g, count, C_F);
                Put(g, count, C_SLASH);
                if (number < 9.95) PutTenths(g, count, number);
                else PutInt(g, count, number);
            }

            void PutSigned(inout int g[TEXT_MAX], inout int count, float value)
            {
                Put(g, count, value < -0.01 ? C_MINUS : C_PLUS);
                PutTenths(g, count, abs(value));
            }

            // The value of what the slider can move (`target`, as in
            // VRCamSpec.SliderTargets), as the camera is using it, and its unit.
            void TargetValue(int target, float4 focusS, float4 live, float4 in2, out int g[TEXT_MAX], out int count, out int unit)
            {
                Clear(g, count);
                unit = -1;
                if (target == 0)
                {
                    PutInt(g, count, in2.g);
                    unit = L_MM;
                }
                else if (target == 1)
                {
                    PutTime(g, count, live.r);
                }
                else if (target == 2)
                {
                    PutAperture(g, count, live.g);
                }
                else if (target == 3)
                {
                    PutInt(g, count, VRCAM_ISO_NOMINAL[(int)clamp(live.b, 0.0, 33.0)]);
                }
                else if (target == 4)
                {
                    PutSigned(g, count, in2.r);
                }
                else if (target == 6)
                {
                    // The light the scene is taken to have.
                    PutTenths(g, count, VRCamSceneEV(_SceneEV));
                    unit = L_EV;
                }
                else if (focusS.r > 99.9)
                {
                    Put(g, count, C_INF);
                }
                else
                {
                    PutTenths(g, count, focusS.r);
                    unit = L_M;
                }
            }

            // ---- Shapes, in millimeters ----
            // Distance to the edge of a rectangle with round corners; negative inside.
            float RoundBox(float2 p, float2 center, float2 halfSize, float radius)
            {
                float2 d = abs(p - center) - halfSize + radius;
                return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - radius;
            }

            float Fill(float distance, float aa)
            {
                return saturate(0.5 - distance / aa);
            }

            // A line of `width` just inside the edge.
            float Stroke(float distance, float width, float aa)
            {
                return saturate(0.5 - (abs(distance + width * 0.5) - width * 0.5) / aa);
            }

            // ---- Icons ----
            // Ink of an icon of the texture of icons, `size` millimeters across
            // and centered on `center`. `weight` thickens its lines by that many
            // millimeters at each side: the small ones need it to weigh what the
            // text beside them weighs.
            float Icon(float2 q, float2 center, float size, int icon, float weight, float aa)
            {
                float2 at = (q - center) / size;
                // The cell keeps a margin around the icon, for its distances.
                float reach = (0.5 * VRCAM_ICONS_CELL - 0.5) / VRCAM_ICONS_GRID;
                float ink = 0.0;
                if (abs(at.x) < reach && abs(at.y) < reach)
                {
                    float2 cell = VRCamCell(icon, VRCAM_ICONS_COLUMNS);
                    // The first row of the texture is at its top.
                    float2 pixel = (cell + 0.5) * VRCAM_ICONS_CELL + float2(at.x, -at.y) * VRCAM_ICONS_GRID;
                    float2 uv = float2(pixel.x, VRCAM_ICONS_SIZE.y - pixel.y) / VRCAM_ICONS_SIZE;
                    float mm = size / VRCAM_ICONS_GRID;
                    float d = (tex2Dlod(_VRCamIcons, float4(uv, 0, 0)).a - 0.5) * 2.0 * VRCAM_ICONS_SPREAD * mm + weight;
                    ink = saturate(0.5 + d / aa);
                }
                return ink;
            }

            // One character, centered on `center`.
            float Glyph(float2 q, float2 center, float cap, int glyph, float aa)
            {
                int one[TEXT_MAX];
                int count = 0;
                Clear(one, count);
                Put(one, count, glyph);
                return Digits(q, center, cap, 0.5, one, count, aa);
            }

            // The image behind a sheet of frosted glass: for what is drawn over it.
            float3 Frost(float2 at, float gain)
            {
                float level = max(log2(_VRCamImage.x / 40.0), 0.0);
                return saturate(tex2Dlod(_VRCamScene, float4(at, 0, level)).rgb * gain);
            }

            float4 frag(v2f i) : SV_Target
            {
                float W = _VRCamScreen.x;
                float H = _VRCamScreen.y;
                float panelW = _VRCamScreen.z;
                float imageW = _VRCamScreen.w;
                Language = (int)clamp(round(_Lang), 0.0, VRCAM_LANGUAGES - 1.0);

                // `body`: millimeters from the corner at the free end. `p`: the
                // same point as the user sees it, from the bottom left.
                float2 body = i.uv * _VRCamScreen.xy;
                // The glass follows the round corners of the phone.
                clip(-RoundBox(body, _VRCamScreen.xy * 0.5, _VRCamScreen.xy * 0.5, _VRCamCorner));
                bool left = _Left > 0.5;
                float2 p = left ? _VRCamScreen.xy - body : body;
                // `lp`: the layout, with x from the free end for either hand.
                float2 lp = float2(body.x, p.y);
                float aa = max(fwidth(body.x), 0.02);
                // Where the up of the world points on the screen, for the level:
                // from how the place in the world changes across the screen, so
                // that it does not depend on how the mesh of the screen was made.
                float3 wx = ddx(i.world);
                float3 wy = ddy(i.world);
                float2 ux = ddx(i.uv);
                float2 uy = ddy(i.uv);
                float det = ux.x * uy.y - ux.y * uy.x;
                float2 worldUp = float2(0.0, 0.0);
                if (abs(det) > 1.0e-12)
                {
                    float3 alongU = (wx * uy.y - wy * ux.y) / det;
                    float3 alongV = (wy * ux.x - wx * uy.x) / det;
                    worldUp = float2(alongU.y / max(length(alongU), 1.0e-9), alongV.y / max(length(alongV), 1.0e-9));
                }
                // Where a point of the layout is for the user.
                #define AT(x, y) float2(left ? W - (x) : (x), (y))

                float4 focusS = VRCamState(_VRCamStateA, ST_FOCUS);
                int g[TEXT_MAX];
                int count = 0;
                int unit = -1;
                Clear(g, count);

                // The vertices that are the lamp of the self-timer, on the
                // back of the phone: its light and nothing of the screen.
                if (i.uv.x > 1.5)
                {
                    return float4(LAMP, 1.0);
                }

                // Without state there is no camera running (for example, on the avatar
                // seen by another person): screen on standby.
                if (!(focusS.r > 0.0 && focusS.r < 1.0e6))
                {
                    // The mark of the phone and, under it, its name.
                    float logo = max(
                        Icon(p, float2(W, H) * 0.5 + float2(0.0, 6.5), 17.0, I_MARK, 0.0, aa),
                        Label(p, float2(W, H) * 0.5 - float2(0.0, 8.5), 7.0, W, 0.5, L_VRCAM, aa));
                    return float4(lerp(float3(0.01, 0.01, 0.012), float3(0.25, 0.25, 0.27), logo), 1.0);
                }

                float4 expo = VRCamState(_VRCamStateA, ST_EXPO);
                float4 live = VRCamState(_VRCamStateA, ST_LIVE);
                float4 misc = VRCamState(_VRCamStateA, ST_MISC);
                float4 in1 = VRCamState(_VRCamStateA, ST_IN1);
                float4 in2 = VRCamState(_VRCamStateA, ST_IN2);
                float4 in3 = VRCamState(_VRCamStateA, ST_IN3);
                float4 pose1 = VRCamState(_VRCamStateA, ST_POSE1);
                float4 track = VRCamState(_VRCamStateA, ST_TRACK);
                float4 track2 = VRCamState(_VRCamStateA, ST_TRACK2);
                bool exposing = expo.r > 0.5 && expo.r < 1.5;
                bool review = expo.r > 1.5 && VRCAM_NOW - pose1.a < VRCAM_REVIEW_TIME;
                bool halfDown = in3.r > 0.5;
                bool selfie = _Selfie > 0.5;
                bool following = track.a > 0.5;
                uint flags = (uint)in2.a;
                float gain = VRCamGain(in2.b, live.r, live.g, live.b);

                // What is shown: 0 the data, 1 the detailed view, 2 the clean
                // image, 3 nothing (not even the panel).
                int shown = (int)round(_UiDisp);
                bool panelOn = _UiTouch > 0.5 && shown < 3;
                bool data = shown < 2;
                bool detail = shown == 1;
                bool menuOpen = panelOn && _UiQuick > 0.5 && _UiMenu > 0.5;
                // The quick menu has three pages on the same tiles: the camera,
                // the phone and the screen.
                int page = (int)clamp(round(_UiMenu), 1.0, MENU_PAGES);
                int press = (int)round(_UiPress);
                int target = (int)round(_UiTarget);
                int timer = (int)clamp(round(_Timer), 0.0, 5.0);
                int modeGlyph = in1.r < 0.5 ? C_P : in1.r < 1.5 ? C_A : in1.r < 2.5 ? C_S : C_M;
                int afLabel = in1.g > 1.5 ? L_MF : in1.g > 0.5 ? L_AFC : L_AFS;

                // Which way is up for whoever looks at the screen, and that
                // direction on it.
                int turn = VRCamTurn(_VRCamStateA);
                bool tall = turn == 1 || turn == 3;
                float2 upDir = turn == 1 ? float2(-1.0, 0.0) : turn == 2 ? float2(0.0, -1.0) : turn == 3 ? float2(1.0, 0.0) : float2(0.0, 1.0);
                // A point, turned around the center of a label so that the
                // label is read upright.
                #define UP(point, center) ((center) + VRCamUpright((point) - (center), turn))

                float3 color = float3(0.004, 0.004, 0.005);
                float ink = 0.0;
                float dimInk = 0.0;
                float accentInk = 0.0;
                float greenInk = 0.0;

                // ---- Image: 3:2, at the full height, next to the panel ----
                float2 uv = float2((lp.x - panelW) / imageW, p.y / H);
                if (left)
                {
                    uv.x = 1.0 - uv.x;
                }
                if (uv.x >= 0.0 && uv.x <= 1.0)
                {
                    // The same point in millimeters: `im` on the image as it
                    // is on the screen, `v` on the image seen upright, both
                    // from the bottom left.
                    float2 imageSize = float2(imageW, H);
                    float2 im = uv * imageSize;
                    float2 viewSize = tall ? float2(H, imageW) : imageSize;
                    float2 v = viewSize * 0.5 + VRCamUpright(im - imageSize * 0.5, turn);

                    // What the camera sees at this point of the screen: a
                    // selfie is shown as a mirror shows it, so that the hand
                    // that moves to the right moves to the right.
                    float2 cam = selfie ? float2(1.0 - uv.x, uv.y) : uv;
                    // The photo just taken is shown upright however the phone
                    // is held now: whole, with a band at each side when it was
                    // taken standing up and the phone is lying down, or the
                    // other way round. And as it was taken, not mirrored.
                    float2 at = cam;
                    if (review)
                    {
                        int shotTurn = (int)clamp(round(VRCamState(_VRCamStateA, ST_TURN).g), 0.0, 3.0);
                        at = VRCamFitUV(v / viewSize, viewSize.x / viewSize.y, shotTurn);
                    }
                    color = float3(0.0, 0.0, 0.0);
                    if (at.x >= 0.0)
                    {
                        color = VRCamView(at, _VRCamStateA);
                    }

                    bool viewing = !exposing && !review;
                    bool over = data && !menuOpen;
                    if (viewing && !menuOpen)
                    {
                        // Peaking: sharp edges in red.
                        if (in1.a > 0.5)
                        {
                            // As wide as with a sensor of 2160 pixels, whatever the size of the live view.
                            float2 dx = float2(1.5 / 2160.0, 0.0);
                            float2 dy = float2(0.0, 1.5 / 1440.0);
                            float3 gx = tex2Dlod(_VRCamScene, float4(cam + dx, 0, 0)).rgb - tex2Dlod(_VRCamScene, float4(cam - dx, 0, 0)).rgb;
                            float3 gy = tex2Dlod(_VRCamScene, float4(cam + dy, 0, 0)).rgb - tex2Dlod(_VRCamScene, float4(cam - dy, 0, 0)).rgb;
                            float edge = (length(gx) + length(gy)) * gain;
                            // Sharp is what is sharp in the capture: the blur, in pixels of the sensor.
                            float coc = VRCamCoC(VRCamSceneDepth(cam), focusS.r, in2.g, VRCamFNumber(live.g)) / VRCAM_PIXEL;
                            float peak = smoothstep(0.06, 0.2, edge) * (1.0 - smoothstep(0.8, 1.8, coc));
                            color = lerp(color, float3(1.0, 0.03, 0.02), peak);
                        }
                        // Grid of thirds; the detailed view always has it.
                        if (over && (_UiGrid > 0.5 || detail))
                        {
                            float2 third = abs(frac(uv * 3.0 + 0.5) - 0.5) / 3.0 * imageSize;
                            float2 inner = step(0.17, uv) * step(uv, 0.83);
                            float lines = max(Fill(third.x - 0.09, aa) * inner.x, Fill(third.y - 0.09, aa) * inner.y);
                            color = lerp(color, INK, lines * 0.3);
                        }
                        // Level: a line that stays with the horizon, green
                        // when the phone is straight. Not with the lens
                        // pointing up or down, where there is no horizon.
                        if (over && detail)
                        {
                            float2 upImage = left ? -worldUp : worldUp;
                            float across = length(upImage);
                            if (across > VRCAM_TURN_FLAT)
                            {
                                float2 u = upImage / across;
                                float2 d = im - imageSize * 0.5;
                                float along = abs(dot(d, float2(u.y, -u.x)));
                                float bar = Fill(abs(dot(d, u)) - 0.2, aa) * step(7.0, along) * step(along, 24.0);
                                // One degree from either side of the screen.
                                bool straight = min(abs(u.x), abs(u.y)) < 0.0175;
                                color = lerp(color, straight ? GREEN : INK, bar * 0.9);
                            }
                        }
                        // Focus frame, where the camera measures: the middle
                        // of the image, its very centre or, with the follow
                        // focus, on what it follows. White, amber while it
                        // focuses or looks for what it lost, green once the
                        // focus is there. In the clean views it shows only
                        // while it follows or the trigger is half pressed.
                        if (_UiFrame > 0.5 && in1.g < 1.5 && (data || halfDown || following))
                        {
                            bool wide = in1.b > 0.5 && !following;
                            float2 center = imageSize * 0.5;
                            float2 halfSize = wide ? float2(25.0, 17.5) : float2(5.2, 5.2);
                            float arm = wide ? 6.0 : 2.3;
                            bool focusing = focusS.a >= 0.0;
                            float3 tone = misc.b > 0.5 ? GREEN : focusing ? ACCENT : INK;
                            if (following)
                            {
                                float2 seenAt = saturate(track2.rg);
                                center = float2(selfie ? 1.0 - seenAt.x : seenAt.x, seenAt.y) * imageSize;
                                halfSize = float2(6.2, 6.2);
                                arm = 2.6;
                                tone = track2.a > 0.5 ? GREEN : ACCENT;
                            }
                            if (focusing)
                            {
                                halfSize *= 1.0 + 0.3 * (1.0 - smoothstep(0.0, 1.0, (VRCAM_NOW - focusS.a) / VRCAM_AF_TIME));
                            }
                            float edge = RoundBox(im, center, halfSize, 1.6);
                            float2 d = abs(im - center);
                            float corners = step(halfSize.x - arm, d.x) * step(halfSize.y - arm, d.y);
                            color = lerp(color, float3(0.0, 0.0, 0.0), Stroke(edge - 0.3, 1.1, aa) * corners * 0.35);
                            color = lerp(color, tone, Stroke(edge, 0.5, aa) * corners);
                            if (following)
                            {
                                // What is followed has a dot on it.
                                color = lerp(color, tone, Fill(length(im - center) - 0.55, aa));
                            }
                        }
                    }

                    if (menuOpen)
                    {
                        // ---- Quick menu: 5 x 3 tiles on frosted glass ----
                        color = viewing ? Frost(cam, gain) * 0.3 + 0.006 : color * 0.16;
                        float2 q = im;
                        float2 cell = float2(imageW / 5.0, H / 3.0);
                        int column = (int)clamp(floor(q.x / cell.x), 0.0, 4.0);
                        int row = (int)clamp(floor((H - q.y) / cell.y), 0.0, 2.0);
                        int tile = row * 5 + column;
                        float2 center = float2((column + 0.5) * cell.x, H - (row + 0.5) * cell.y);
                        // The tile stays where the pen touches it; its text turns.
                        float2 ql = UP(q, center);
                        // What the tile says: its icon, its name in one or two
                        // lines and, on some, a value (a label or a number).
                        int name = L_MORE;
                        int second = -1;
                        int valueLabel = -1;
                        int tileIcon = I_MENU;
                        bool number = false;
                        bool on = false;
                        bool used = true;
                        bool turnsPage = false;
                        if (page == 1)
                        {
                            // ---- First page: the camera ----
                            if (tile == 0) { name = L_AFMODE; second = L_AFMODE2; valueLabel = afLabel; tileIcon = I_FOCUS; }
                            else if (tile == 1) { name = L_AFAREA; second = L_AFAREA2; valueLabel = in1.b > 0.5 ? L_CENTER : L_SPOT; tileIcon = I_SPOT; }
                            else if (tile == 2) { name = L_PEAKING; on = in1.a > 0.5; tileIcon = I_PEAKING; }
                            else if (tile == 3) { name = L_AUTOISO; on = (flags & 4u) != 0u; tileIcon = I_AUTO_ISO; }
                            else if (tile == 4)
                            {
                                // Self-timer: each press goes to the next time.
                                name = L_TIMER;
                                on = timer > 0;
                                valueLabel = on ? L_T1 + timer - 1 : L_OFF;
                                tileIcon = I_TIMER;
                            }
                            else if (tile <= 11)
                            {
                                // What the slider moves, with its value.
                                int moved = tile - 5;
                                name = L_ZOOM + moved;
                                if (moved == 6) { name = L_LIGHTA; second = L_LIGHTA2; }
                                on = target == moved;
                                TargetValue(moved, focusS, live, in2, g, count, unit);
                                number = true;
                                tileIcon = TARGET_ICON[moved];
                            }
                            else if (tile == 12) { name = L_SELFIE; on = selfie; tileIcon = I_SELFIE; }
                            else if (tile == 13) { name = L_GRID; on = _UiGrid > 0.5; tileIcon = I_GRID; }
                            else { turnsPage = true; }
                        }
                        else if (page == 2)
                        {
                            // ---- Second page: the phone ----
                            if (tile == 0) { name = L_TRIPOD; on = _Tripod > 0.5; tileIcon = I_TRIPOD; }
                            else if (tile == 1) { name = L_GRIPHOLD; second = L_GRIPHOLD2; on = _GripHold > 0.5; tileIcon = I_GRIP_HOLD; }
                            else if (tile == 2) { name = L_FREE; second = L_FREE2; on = _GripFree > 0.5; tileIcon = I_GRIP_FREE; }
                            else if (tile == 3) { name = L_LOCK; second = L_LOCK2; on = _TurnLock > 0.5; tileIcon = I_TURN_LOCK; }
                            else if (tile == 4) { name = L_LEFT; second = L_LEFT2; on = left; tileIcon = I_LEFT_HAND; }
                            else if (tile == 5) { name = L_SILENT; on = _Silent > 0.5; tileIcon = I_SILENT; }
                            else if (tile == 6)
                            {
                                // Sensor: each press goes to the next size. The
                                // value is the size in use, in megapixels.
                                float rows = _VRCamSensor.y;
                                valueLabel = L_MP1 + (rows < 1260.0 ? 0 : rows < 1620.0 ? 1 : rows < 1980.0 ? 2 : rows < 2360.0 ? 3 : 4);
                                on = _SensorPick > 0.5;
                                name = on ? L_SENSOR : L_AUTO;
                                tileIcon = I_SENSOR;
                            }
                            else if (tile == 7)
                            {
                                // Exposure mode: each press goes to the next one.
                                name = L_EXPMODE; second = L_EXPMODE2;
                                tileIcon = I_PASM;
                            }
                            else if (tile == 8) { name = L_MONITOR; second = L_MONITOR2; on = _Monitor > 0.5; tileIcon = I_MONITOR; }
                            else if (tile == 9) { name = L_VRCOUT; second = L_VRCOUT2; on = _VRCOut > 0.5; tileIcon = I_VRC_CAMERA; }
                            else if (tile == 14) { turnsPage = true; }
                            else { used = false; }
                        }
                        else
                        {
                            // ---- Third page: the screen ----
                            if (tile == 0) { name = L_DATA; second = L_DATA2; on = _UiInfo > 0.5; tileIcon = I_DATA; }
                            else if (tile == 1) { name = L_FRAME; second = L_FRAME2; on = _UiFrame > 0.5; tileIcon = I_FRAME; }
                            else if (tile == 2) { name = L_SLIDER; on = _UiSlider > 0.5; tileIcon = I_SLIDER; }
                            else if (tile == 3) { name = L_SHUTBTN; second = L_SHUTBTN2; on = _UiShutter > 0.5; tileIcon = I_SHUTTER_BUTTON; }
                            else if (tile == 4) { name = L_MODEBTN; second = L_MODEBTN2; on = _UiModeBtn > 0.5; tileIcon = I_MODE_BUTTON; }
                            // These two are on while they can be seen at all.
                            else if (tile == 5) { name = L_QUICK; second = L_QUICK2; on = true; tileIcon = I_MENU; }
                            else if (tile == 6) { name = L_TOUCH; second = L_TOUCH2; on = true; tileIcon = I_TOUCH; }
                            else if (tile == 7) { name = L_LANG; valueLabel = L_LANGNAME; tileIcon = I_LANGUAGE; }
                            else if (tile == 8) { name = L_POWER; tileIcon = I_POWER; }
                            else if (tile == 14) { name = L_BACK; turnsPage = true; }
                            else { used = false; }
                        }

                        if (used)
                        {
                            bool pressed = press == tile + PRESS_TILE;
                            bool valued = number || valueLabel >= 0;
                            bool twoLines = second >= 0 && !LabelEmpty(max(second, 0));
                            float fit = min(cell.x, cell.y) - 6.5;
                            float edge = RoundBox(q, center, cell * 0.5 - 1.3, 4.4);
                            float3 back = on ? ACCENT : SURFACE;
                            color = lerp(color, pressed ? lerp(back, INK, 0.35) : back, Fill(edge, aa) * (on ? 0.96 : 0.8));
                            color = lerp(color, on ? ACCENT : EDGE, Stroke(edge, 0.24, aa) * 0.9);
                            float text = 0.0;
                            float soft = 0.0;
                            float chosen = 0.0;
                            if (turnsPage)
                            {
                                // Where the next page is, and which one this is.
                                text = Label(ql, center - float2(0.0, 2.4), 2.7, fit, 0.5, name, aa);
                                for (int k = 0; k < MENU_PAGES; k++)
                                {
                                    float2 dotAt = center + float2((k - (MENU_PAGES - 1) * 0.5) * 3.2, 4.6);
                                    float mark = Fill(length(ql - dotAt) - 0.8, aa);
                                    color = lerp(color, k + 1 == page ? ACCENT : float3(0.3, 0.3, 0.33), mark);
                                }
                            }
                            else if (tileIcon == I_PASM)
                            {
                                // The exposure mode: the four there are, as on
                                // the dial of a camera, and the one in use lit
                                // in the color of the mode key.
                                float letterP = Glyph(ql, center + float2(-3.1, 7.0), 3.5, C_P, aa);
                                float letterA = Glyph(ql, center + float2(3.1, 7.0), 3.5, C_A, aa);
                                float letterS = Glyph(ql, center + float2(-3.1, 1.9), 3.5, C_S, aa);
                                float letterM = Glyph(ql, center + float2(3.1, 1.9), 3.5, C_M, aa);
                                chosen = modeGlyph == C_P ? letterP : modeGlyph == C_A ? letterA : modeGlyph == C_S ? letterS : letterM;
                                soft = saturate(letterP + letterA + letterS + letterM - chosen);
                                soft = max(soft, Label(ql, center - float2(0.0, twoLines ? 4.4 : 6.2), 2.1, fit, 0.5, name, aa));
                                if (twoLines) soft = max(soft, Label(ql, center - float2(0.0, 8.0), 2.1, fit, 0.5, max(second, 0), aa));
                            }
                            else if (valued)
                            {
                                // What the tile is about is its value: a small
                                // icon, the value, large, and the name under them.
                                float2 valueAt = center + float2(0.0, twoLines ? 0.45 : -1.25);
                                soft = Icon(ql, center + float2(0.0, twoLines ? 6.8 : 5.1), 5.8, tileIcon, 0.04, aa);
                                if (number) text = Valued(ql, valueAt, 3.6, 0.5, g, count, unit, aa);
                                else text = Label(ql, valueAt, 3.6, fit, 0.5, max(valueLabel, 0), aa);
                                soft = max(soft, Label(ql, center - float2(0.0, twoLines ? 4.8 : 6.7), 2.1, fit, 0.5, name, aa));
                                if (twoLines) soft = max(soft, Label(ql, center - float2(0.0, 8.4), 2.1, fit, 0.5, max(second, 0), aa));
                            }
                            else
                            {
                                // What turns something on or off: its icon,
                                // large, and the name under it.
                                text = Icon(ql, center + float2(0.0, twoLines ? 4.4 : 2.55), 8.6, tileIcon, 0.0, aa);
                                text = max(text, Label(ql, center - float2(0.0, twoLines ? 3.45 : 5.6), 2.5, fit, 0.5, name, aa));
                                if (twoLines) text = max(text, Label(ql, center - float2(0.0, 7.45), 2.5, fit, 0.5, max(second, 0), aa));
                            }
                            color = lerp(color, on ? ON_ACCENT : INK, text);
                            color = lerp(color, on ? float3(0.22, 0.13, 0.0) : float3(0.6, 0.6, 0.64), soft);
                            color = lerp(color, on ? ON_ACCENT : ACCENT, chosen);
                        }
                    }
                    else if (data && _UiInfo > 0.5)
                    {
                        // ---- Data ----
                        // At the top and at the bottom of the image as it is
                        // seen, each over a shade that fades into the image.
                        // Standing up it is narrower, so what is below takes
                        // two lines.
                        float topH = detail ? 27.0 : 16.0;
                        float lowH = tall ? 27.0 : 16.0;
                        float fromTop = saturate((viewSize.y - v.y) / topH);
                        float fromLow = saturate(v.y / lowH);
                        float shade = max(pow(1.0 - fromTop, 1.4), pow(1.0 - fromLow, 1.7));
                        color = lerp(color, float3(0.0, 0.0, 0.0), shade * 0.66);

                        // During the shot and while the photo is shown, the
                        // settings are the ones of that photo.
                        bool manual = in1.r > 2.5;
                        float kShow = live.r;
                        float jShow = live.g;
                        float mShow = live.b;
                        float evShow = manual ? in3.a : in2.r;
                        if (!viewing)
                        {
                            float4 shot = VRCamState(_VRCamStateA, ST_SHOT);
                            kShow = clamp(round(15.0 - 3.0 * log2(max(shot.r, 1.0e-5))), 0.0, 54.0);
                            jShow = clamp(round(6.0 * log2(max(shot.g, 1.0))), 0.0, 30.0);
                            mShow = clamp(round(3.0 + 3.0 * log2(max(shot.b, 1.0) / 100.0)), 0.0, 33.0);
                            evShow = VRCamState(_VRCamStateA, ST_SHOT2).b;
                        }
                        evShow = clamp(evShow, -3.0, 3.0);

                        if (v.y > viewSize.y - topH)
                        {
                            // Top: mode, focus, what is armed; the lens at the right.
                            float y = viewSize.y - 5.8;
                            float2 chipAt = float2(8.0, y);
                            color = lerp(color, ACCENT, Fill(RoundBox(v, chipAt, float2(4.4, 3.4), 1.7), aa));
                            Clear(g, count);
                            Put(g, count, modeGlyph);
                            color = lerp(color, ON_ACCENT, Digits(v, chipAt, 3.6, 0.5, g, count, aa));

                            float x = 15.4;
                            if (review)
                            {
                                // The photo just taken: a play mark.
                                accentInk += Icon(v, float2(x + 1.7, y), 4.8, I_PLAY, 0.05, aa);
                                x += 6.0;
                            }
                            ink += Label(v, float2(x, y), 2.9, 100.0, 0.0, afLabel, aa);
                            x += LabelWidth(afLabel, 2.9) + 2.4;
                            // Focus confirmed.
                            greenInk += Fill(length(v - float2(x, y)) - 1.05, aa) * step(0.5, misc.b);
                            x += 3.6;
                            if (following)
                            {
                                // Follow focus: green while what it follows is in sight.
                                float w = LabelWidth(L_TRACK, 2.1);
                                float mark = max(Stroke(RoundBox(v, float2(x + w * 0.5 + 1.5, y), float2(w * 0.5 + 1.5, 2.6), 1.3), 0.35, aa), Label(v, float2(x + 1.5, y), 2.1, 100.0, 0.0, L_TRACK, aa));
                                if (track2.a > 0.5) greenInk += mark; else accentInk += mark;
                                x += w + 5.8;
                            }
                            if (timer > 0)
                            {
                                // Self-timer armed: a clock and its seconds.
                                accentInk += Icon(v, float2(x + 1.9, y + 0.35), 4.8, I_TIMER, 0.05, aa);
                                x += 5.0;
                                accentInk += Label(v, float2(x, y), 2.9, 100.0, 0.0, L_T1 + timer - 1, aa);
                                x += LabelWidth(L_T1 + timer - 1, 2.9) + 3.0;
                            }
                            if ((flags & 1u) != 0u)
                            {
                                // RAW while the companion app is connected.
                                float w = LabelWidth(L_RAW, 2.1);
                                accentInk += Stroke(RoundBox(v, float2(x + w * 0.5 + 1.5, y), float2(w * 0.5 + 1.5, 2.6), 1.3), 0.35, aa);
                                accentInk += Label(v, float2(x + 1.5, y), 2.1, 100.0, 0.0, L_RAW, aa);
                                x += w + 5.8;
                            }
                            if (_TurnLock > 0.5)
                            {
                                // Padlock while the image does not turn with the phone.
                                accentInk += Icon(v, float2(x + 2.0, y), 4.8, I_LOCK, 0.05, aa);
                                x += 6.0;
                            }
                            if (selfie)
                            {
                                // A selfie: head and shoulders.
                                accentInk += Icon(v, float2(x + 2.0, y), 4.8, I_SELFIE, 0.05, aa);
                            }

                            // Focal length and, where there is room, the focus distance.
                            float right = viewSize.x - 4.6;
                            Clear(g, count);
                            PutInt(g, count, in2.g);
                            ink += Valued(v, float2(right, y), 2.9, 1.0, g, count, L_MM, aa);
                            if (!tall)
                            {
                                TargetValue(5, focusS, live, in2, g, count, unit);
                                dimInk += Valued(v, float2(right - 21.0, y), 2.9, 1.0, g, count, unit, aa);
                            }

                            if (detail)
                            {
                                // Second line of the detailed view: sensor,
                                // light of the scene and, standing up, the focus distance.
                                float y2 = viewSize.y - 12.6;
                                float rows = _VRCamSensor.y;
                                int size = L_MP1 + (rows < 1260.0 ? 0 : rows < 1620.0 ? 1 : rows < 1980.0 ? 2 : rows < 2360.0 ? 3 : 4);
                                dimInk += Label(v, float2(4.6, y2), 2.3, 100.0, 0.0, size, aa);
                                TargetValue(6, focusS, live, in2, g, count, unit);
                                dimInk += Valued(v, float2(4.6 + LabelWidth(size, 2.3) + 4.0, y2), 2.3, 0.0, g, count, unit, aa);
                                if (tall)
                                {
                                    TargetValue(5, focusS, live, in2, g, count, unit);
                                    dimInk += Valued(v, float2(right, y2), 2.3, 1.0, g, count, unit, aa);
                                }
                            }
                        }
                        else if (v.y < lowH)
                        {
                            // Bottom: time, aperture, ISO and the exposure
                            // scale. The one the slider moves is in amber,
                            // with a line under it.
                            float cap = tall ? 3.7 : 4.1;
                            float y = tall ? 15.6 : 6.4;
                            float shade2;
                            float width;
                            float lineY = y - cap * 0.5 - 1.9;

                            Clear(g, count);
                            PutTime(g, count, kShow);
                            shade2 = Digits(v, float2(4.6, y), cap, 0.0, g, count, aa);
                            width = DigitsWidth(g, count, cap);
                            if (target == 1) accentInk += max(shade2, Fill(RoundBox(v, float2(4.6 + width * 0.5, lineY), float2(width * 0.5, 0.3), 0.3), aa)); else ink += shade2;

                            float apertureAt = tall ? 32.5 : 35.0;
                            Clear(g, count);
                            PutAperture(g, count, jShow);
                            shade2 = Digits(v, float2(apertureAt, y), cap, 0.0, g, count, aa);
                            width = DigitsWidth(g, count, cap);
                            if (target == 2) accentInk += max(shade2, Fill(RoundBox(v, float2(apertureAt + width * 0.5, lineY), float2(width * 0.5, 0.3), 0.3), aa)); else ink += shade2;

                            float isoAt = tall ? 58.0 : 62.5;
                            dimInk += Label(v, float2(isoAt, y - (cap - 2.5) * 0.5), 2.5, 100.0, 0.0, L_ISO, aa);
                            float isoValueAt = isoAt + LabelWidth(L_ISO, 2.5) + 1.3;
                            Clear(g, count);
                            PutInt(g, count, VRCAM_ISO_NOMINAL[(int)mShow]);
                            shade2 = Digits(v, float2(isoValueAt, y), cap, 0.0, g, count, aa);
                            width = DigitsWidth(g, count, cap);
                            if (target == 3) accentInk += max(shade2, Fill(RoundBox(v, float2(isoValueAt + width * 0.5, lineY), float2(width * 0.5, 0.3), 0.3), aa)); else ink += shade2;

                            // Compensation or, in manual, the light meter
                            // reading: scale from -3 to +3 EV with its mark.
                            float2 scaleAt = tall ? float2(4.6, 5.0) : float2(94.0, 5.7);
                            float scaleW = tall ? 44.0 : 22.0;
                            float2 s = float2((v.x - scaleAt.x) / scaleW, v.y - scaleAt.y);
                            if (s.x > -0.05 && s.x < 1.05 && s.y > -2.6 && s.y < 3.2)
                            {
                                float ev = s.x * 6.0 - 3.0;
                                float whole = abs(ev - round(ev)) / 6.0 * scaleW;
                                float thirds = abs(ev * 3.0 - round(ev * 3.0)) / 18.0 * scaleW;
                                float reach = abs(round(ev)) < 0.5 ? -2.3 : -1.5;
                                float inside = step(-3.02, ev) * step(ev, 3.02);
                                ink += Fill(whole - 0.17, aa) * step(reach, s.y) * step(s.y, 0.0) * inside;
                                dimInk += Fill(thirds - 0.11, aa) * step(-0.7, s.y) * step(s.y, 0.0) * inside;
                                // The mark: a triangle that points down at the value.
                                float2 d = float2(v.x - (scaleAt.x + (evShow + 3.0) / 6.0 * scaleW), s.y - 0.6);
                                accentInk += Fill(max(abs(d.x) - d.y * 0.62, d.y - 2.2), aa) * step(0.0, d.y);
                            }
                            Clear(g, count);
                            PutSigned(g, count, evShow);
                            shade2 = Digits(v, tall ? float2(52.5, 5.6) : float2(viewSize.x - 4.6, 6.4), 3.1, tall ? 0.0 : 1.0, g, count, aa);
                            if (target == 4) accentInk += shade2; else ink += shade2;
                        }
                        else if (detail && viewing)
                        {
                            // Histogram of the image as it is exposed, on a
                            // card over the bottom data: dark at the left,
                            // bright at the right.
                            float2 size = float2(31.0, 13.0);
                            float2 origin = float2(viewSize.x - size.x - 4.6, lowH + 2.0);
                            float2 h = (v - origin) / size;
                            float card = RoundBox(v, origin + size * 0.5, size * 0.5 + 1.2, 1.8);
                            color = lerp(color, float3(0.0, 0.0, 0.0), Fill(card, aa) * 0.5);
                            color = lerp(color, INK, Stroke(card, 0.22, aa) * 0.35);
                            if (h.x > 0.0 && h.x < 1.0 && h.y > 0.0 && h.y < 1.0)
                            {
                                const float bins = 24.0;
                                float bin = floor(h.x * bins);
                                float level = max(log2(_VRCamImage.x / 36.0), 0.0);
                                float found = 0.0;
                                for (int sy = 0; sy < 6; sy++)
                                {
                                    for (int sx = 0; sx < 9; sx++)
                                    {
                                        float2 spot = (float2(sx, sy) + 0.5) / float2(9.0, 6.0);
                                        float light = saturate(dot(tex2Dlod(_VRCamScene, float4(spot, 0, level)).rgb, float3(0.2126, 0.7152, 0.0722)) * gain);
                                        found += abs(min(floor(pow(light, 1.0 / 2.2) * bins), bins - 1.0) - bin) < 0.5 ? 1.0 : 0.0;
                                    }
                                }
                                // Each column a little apart from the next.
                                float column = step(0.12, frac(h.x * bins));
                                color = lerp(color, INK, step(h.y, min(sqrt(found / 54.0) * 1.6, 1.0)) * column * 0.85);
                            }
                        }
                    }

                    // Self-timer: the seconds that are left, large.
                    if (_TimerLeft > 0.5)
                    {
                        float seconds = floor(_TimerLeft + 0.5);
                        if (timer > 0)
                        {
                            seconds = min(seconds, TIMER_SECONDS[timer]);
                        }
                        Clear(g, count);
                        PutInt(g, count, seconds);
                        color = lerp(color, float3(0.0, 0.0, 0.0), Fill(length(v - viewSize * 0.5) - 17.0, aa) * 0.4);
                        accentInk += Digits(v, viewSize * 0.5, 17.0, 0.5, g, count, aa);
                    }

                    // A long exposure: how much of it has gone by. A short one
                    // is only the blink of the shutter.
                    if (exposing)
                    {
                        float asked = VRCamState(_VRCamStateA, ST_SHOT).r;
                        if (asked > 0.4)
                        {
                            float2 middle = viewSize * 0.5;
                            ink += Label(v, middle + float2(0.0, 3.4), 4.0, viewSize.x - 12.0, 0.5, L_EXPOSING, aa);
                            float trackBar = Fill(RoundBox(v, middle - float2(0.0, 4.6), float2(25.0, 0.8), 0.8), aa);
                            float gone = saturate((VRCAM_NOW - expo.g) / asked);
                            dimInk += trackBar;
                            accentInk += trackBar * step(v.x, middle.x - 25.0 + 50.0 * gone);
                        }
                    }
                }
                else if (lp.x < panelW && panelOn)
                {
                    // ---- Touch panel ----
                    color = PANEL;
                    // A hairline where the panel meets the image.
                    color = lerp(color, EDGE, Fill(abs(lp.x - (panelW - 0.15)) - 0.12, aa) * 0.7);
                    float buttonX = _VRCamPanel.x;
                    if (lp.x < buttonX * 2.0)
                    {
                        // Buttons, from the top: what is shown, quick menu,
                        // mode, selfie, shutter.
                        float cellH = H / BUTTONS;
                        int button = (int)clamp(floor((H - lp.y) / cellH), 0.0, BUTTONS - 1.0);
                        float2 center = float2(buttonX, H - (button + 0.5) * cellH);
                        bool pressed = press == button + 1;
                        // The button stays in place; what it shows turns. `b`
                        // is the point from the middle of the button, upright.
                        float2 middle = AT(center.x, center.y);
                        float2 b = UP(p, middle) - middle;
                        float r = length(b);
                        if (button == BUTTONS - 1)
                        {
                            if (_UiShutter > 0.5)
                            {
                                // The shutter, as on a phone: a ring and a disc
                                // that gives way under the pen or the trigger.
                                color = lerp(color, INK, Stroke(r - 7.5, 0.85, aa));
                                color = lerp(color, pressed ? ACCENT : exposing ? RED : INK, Fill(r - (pressed ? 5.3 : halfDown ? 5.7 : 6.1), aa));
                                // Around it, the trigger of the hand: the arc
                                // is there while the camera reads it and fills
                                // as it is pulled, green from where it shoots.
                                if (_GripOn > 0.5)
                                {
                                    float pull = saturate(_TrigPull);
                                    float arc = Stroke(r - 8.7, 0.6, aa);
                                    float around = frac(atan2(b.x, b.y) / 6.2831853 + 1.0);
                                    color = lerp(color, float3(0.3, 0.3, 0.32), arc);
                                    color = lerp(color, pull >= TRIG_FULL ? GREEN : ACCENT, arc * step(around, pull));
                                }
                            }
                        }
                        else if (button == 0 || button == 3 || (button == 1 && _UiQuick > 0.5) || (button == 2 && _UiModeBtn > 0.5))
                        {
                            // A round key: a mark and, under it, its name. It
                            // is lit while the pen is on it and while what it
                            // turns on is on.
                            bool lit = pressed || (button == 1 && _UiMenu > 0.5) || (button == 3 && selfie);
                            color = lerp(color, lit ? ACCENT : SURFACE, Fill(r - 7.3, aa));
                            color = lerp(color, lit ? ACCENT : EDGE, Stroke(r - 7.3, 0.24, aa));
                            float mark = 0.0;
                            int caption = L_VIEW;
                            float3 markColor = lit ? ON_ACCENT : INK;
                            if (button == 2)
                            {
                                // The exposure mode in use; each press goes to the next one.
                                Clear(g, count);
                                Put(g, count, modeGlyph);
                                mark = Digits(b, float2(0.0, 1.5), 4.4, 0.5, g, count, aa);
                                markColor = lit ? ON_ACCENT : ACCENT;
                                caption = L_MODE;
                            }
                            else
                            {
                                // What is shown (the image with its data, with
                                // all of it, or alone), the quick menu and the
                                // selfie.
                                int keyIcon = shown == 0 ? I_VIEW_DATA : shown == 1 ? I_VIEW_DETAIL : I_VIEW_CLEAN;
                                if (button == 1) { keyIcon = I_MENU; caption = L_MENU; }
                                if (button == 3) { keyIcon = I_SELFIE; caption = L_FLIP; }
                                mark = Icon(b, float2(0.0, 1.5), 6.8, keyIcon, 0.0, aa);
                            }
                            color = lerp(color, markColor, mark);
                            color = lerp(color, lit ? ON_ACCENT : MUTED, Label(b, float2(0.0, -4.3), 1.45, 11.5, 0.5, caption, aa));
                        }
                    }
                    else if (_UiSlider > 0.5)
                    {
                        // ---- Slider: the name of what it moves, the track and the value ----
                        float sliderX = _VRCamPanel.y;
                        float from = _VRCamPanel.z;
                        float to = _VRCamPanel.w;
                        float value = saturate(target == 0 ? _Zoom : target == 1 ? _Shutter : target == 2 ? _Aperture : target == 3 ? _ISO : target == 4 ? _EVComp : target == 5 ? _Focus : _SceneEV);
                        // While the pen is on the track the knob says so, as on a phone.
                        bool sliding = press == PRESS_SLIDER;
                        // The end where the value is highest is the one the
                        // animator reads it from: the top of the body or, with
                        // `_Flip`, its bottom (see "VRCam Level").
                        bool downwards = (_Flip > 0.5) != left;
                        float knobY = lerp(from, to, downwards ? 1.0 - value : value);
                        float along = clamp(lp.y, from, to);
                        float trackLine = Fill(length(lp - float2(sliderX, along)) - 0.9, aa);
                        bool covered = downwards ? lp.y >= knobY : lp.y <= knobY;
                        // Marks beside the track, one every tenth of it.
                        float step10 = (to - from) / 10.0;
                        float mark = abs(lp.y - from - round((lp.y - from) / step10) * step10);
                        float marks = Fill(mark - 0.12, aa) * step(from - 0.2, lp.y) * step(lp.y, to + 0.2) * step(abs(abs(lp.x - sliderX) - 4.1), 0.9);
                        color = lerp(color, FAINT, marks);
                        color = lerp(color, covered ? ACCENT : FAINT, trackLine);
                        float knob = length(lp - float2(sliderX, knobY));
                        color = lerp(color, PANEL, Fill(knob - (sliding ? 5.1 : 4.2), aa));
                        color = lerp(color, sliding ? ACCENT : INK, Fill(knob - (sliding ? 4.3 : 3.4), aa));

                        // The name goes above the track and the value below it,
                        // as the user sees them: at its ends with the phone
                        // lying down, at its sides with the phone standing up.
                        float2 trackMiddle = AT(sliderX, H * 0.5);
                        float apart = tall ? 7.6 : H * 0.5 - 5.6;
                        float2 nameAt = trackMiddle + upDir * apart;
                        float2 valueAt = trackMiddle - upDir * apart;
                        float room = tall ? 13.0 : 19.0;
                        dimInk += Label(UP(p, nameAt), nameAt, 2.2, room, 0.5, L_ZOOM + target, aa);
                        // The value the camera is using, which in the automatic
                        // modes is not always the one asked for.
                        TargetValue(target, focusS, live, in2, g, count, unit);
                        accentInk += Valued(UP(p, valueAt), valueAt, tall ? 2.2 : 2.9, 0.5, g, count, unit, aa);
                    }
                }
                else if (lp.x < panelW && _UiTouch > 0.5)
                {
                    // Everything hidden: a faint mark where the first button is,
                    // the one that brings the rest back.
                    float2 center = float2(_VRCamPanel.x, H - H / (2.0 * BUTTONS));
                    float r = length(lp - center);
                    color = lerp(color, press == 1 ? ACCENT : float3(0.16, 0.16, 0.17), Stroke(r - 3.2, 0.6, aa));
                }

                // What says less is the same white, let through less: over a
                // bright image a grey would be lost.
                color = lerp(color, INK, saturate(dimInk) * 0.7);
                color = lerp(color, INK, saturate(ink));
                color = lerp(color, ACCENT, saturate(accentInk));
                color = lerp(color, GREEN, saturate(greenInk));
                return float4(color * _Brightness, 1.0);
            }
            ENDCG
        }
    }
}
