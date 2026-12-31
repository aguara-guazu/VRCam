// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.
//
// Nitro Cam: screen of the prop, the whole front of the phone.
//
// It is the screen of the app for phones (android/app/src/main/java/app/vrcam/
// phone/ui), drawn the same: the same places, the same measures, the same
// texts, the same colors. While a real phone moves the camera the two show the
// same thing at the same moment; without one, this is how the prop is used in
// the hand. When something changes in the app it has to change here too.
//
// The measures are the ones of the app, in dp. The screen is 360 dp across its
// short side, as the phones the app is drawn for, whatever the size of the
// prop: everything here is a part of the screen, so on a large avatar and on a
// small one it looks the same.
//
// As in the app, the camera is fixed to the body of the phone: the settings at
// the end of the lens, the image, its values and the button that shoots at the
// other end. `s` is a point of that screen seen standing up, with the end of
// the lens at the top: x to the right and y down. Only the signs turn to be
// read upright. What is read rather than touched in place (the dials, the
// settings, the photo) is laid out upright, by quarters of a turn clockwise.
//
// What the camera does comes from the state texture, and so does what moves
// little by little (ST_UI1 to ST_UI3); what is open comes from the animator.
//
// The texts come from a texture (VRCamLabels.cginc says where each one is),
// in the language of `_Lang`, and the icons from another (VRCamIcons.cginc).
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
        _VRCamScreen ("Screen (width, height)", Vector) = (204, 88, 0, 0)
        _VRCamCorner ("Radius of the corners of the screen", Float) = 9.5

        _Lang ("Language of the screen (0 English, 1 Spanish)", Float) = 0
        _Left ("Left-handed mode", Float) = 0
        _Phone ("A real phone moves the camera", Float) = 0
        _UiOpen ("Open (0 nothing, 1 to 7 a dial, 8 settings, 9 photo)", Float) = 0
        _UiSay ("What the app says over the image (0 nothing)", Float) = 0
        _UiMove ("To move without a headset (0 no, 1 its buttons, 2 the stick too)", Float) = 0
        _UiRead ("How much of the photo was read", Range(0, 1)) = 0
        _UiGrid ("Grid", Float) = 0
        _UiLevel ("Level", Float) = 1
        _UiTouch ("Touch panel", Float) = 1
        _UiLeft ("Lying down, the button that shoots at the left", Float) = 0
        _UiSteady ("Steady camera", Float) = 0
        _UiButtons ("The buttons of the phone shoot", Float) = 0
        _UiVibrate ("The phone vibrates", Float) = 0
        _UiKeep ("The phone keeps the photos", Float) = 0
        _Credits ("Who made it, on the screen", Float) = 0
        _TurnLock ("Orientation locked", Float) = 0
        _GripHold ("Held with the grip", Float) = 1
        _GripFree ("Taken as it is", Float) = 1
        _Tripod ("Left fixed in the air", Float) = 0
        _Monitor ("Monitor on the desktop", Float) = 0
        _VRCOut ("Image in the VRChat camera", Float) = 0
        _Silent ("Silent", Float) = 0
        _SensorPick ("Sensor chosen (0 automatic)", Float) = 0
        _NearPick ("What is near is hidden (0 no, 1 to 3 a distance)", Float) = 1
        _Timer ("Self-timer (0 off, 1 to 5 a time)", Float) = 0
        _TimerLeft ("Seconds left of the self-timer", Float) = 0
        _Zoom ("Zoom", Range(0, 1)) = 0.4511
        _Shutter ("Exposure time", Range(0, 1)) = 0.6667
        _Aperture ("Aperture", Range(0, 1)) = 0.375
        _ISO ("ISO", Range(0, 1)) = 0.0909
        _EVComp ("Exposure compensation", Range(0, 1)) = 0.5
        _Focus ("Manual focus", Range(0, 1)) = 0.5
        _SceneEV ("Light of the scene", Range(0, 1)) = 0.6667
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
            float _VRCamCorner;
            float _Lang, _Left, _Phone;
            float _UiOpen, _UiSay, _UiMove, _UiRead;
            float _UiGrid, _UiLevel, _UiTouch, _UiLeft, _UiSteady, _UiButtons, _UiVibrate, _UiKeep, _Credits;
            float _TurnLock, _GripHold, _GripFree, _Tripod, _Monitor, _VRCOut, _Silent, _SensorPick, _NearPick;
            float _Timer, _TimerLeft;
            float _Zoom, _Shutter, _Aperture, _ISO, _EVComp, _Focus, _SceneEV, _Selfie;
            float _Lamp;

            // ---- Measures of the app, in dp ----
            // They must match VRCamSpec.cs, where the touch layer has them.
            #define ACROSS 360.0         // the short side of the screen
            #define EDGE_LENS 24.0       // what the round corners take at the end of the lens, as the camera of the front does on a phone
            #define EDGE_HAND 10.0       // and at the other end
            #define EDGE_RAIL 4.0
            #define RAIL_SETTINGS 52.0
            #define RAIL_VALUES 64.0
            #define RAIL_SHUTTER 100.0
            #define IMAGE_LONG 540.0
            #define SETTINGS_WIDE 420.0  // lying down
            #define SETTINGS_HEAD 56.0
            #define PART 42.0            // a title in the settings
            #define ROW 48.0
            #define CHOICE_ROW 85.0      // a text with its options under it
            #define LIGHT_ROW 35.0
            #define DIAL 56.0

            // What is open, as `UiOpen` says it (VRCamSpec.cs), and the light
            // of the scene, whose dial is in the settings.
            #define K_ZOOM 1
            #define K_SHUTTER 2
            #define K_APERTURE 3
            #define K_ISO 4
            #define K_BIAS 5
            #define K_FOCUS 6
            #define K_MODE 7
            #define K_SETTINGS 8
            #define K_PHOTO 9
            #define K_LIGHT 10

            // Seconds of each choice of the self-timer; they must match VRCamSpec.cs.
            static const float TIMER_SECONDS[6] = { 0.0, 3.0, 5.0, 10.0, 20.0, 30.0 };

            // The colors of the app (`Ink`, in Style.kt), as it has them: sRGB.
            // Everything is mixed like that, as a phone does, and it is turned
            // into linear light at the end.
            #define RGB(r, g, b) (float3(r, g, b) / 255.0)
            static const float3 BACK = RGB(8, 8, 9);
            static const float3 PANEL = RGB(29, 32, 38);
            static const float3 WELL = RGB(16, 18, 21);
            static const float3 LINE = RGB(46, 51, 60);
            static const float3 TEXT = RGB(232, 234, 237);
            static const float3 MUTED = RGB(154, 160, 166);
            static const float3 FAINT = RGB(111, 117, 124);
            static const float3 ACCENT = RGB(242, 163, 58);
            static const float3 ON_ACCENT = RGB(26, 18, 6);
            static const float3 GOOD = RGB(63, 185, 80);
            static const float3 WARN = RGB(210, 153, 34);
            static const float3 WHITE = float3(1.0, 1.0, 1.0);
            // The lamp of the self-timer: the orange of the band of the pen
            // (VRCamMeshes.Palette), 255, 140, 13, as a linear color.
            static const float3 LAMP = float3(1.0, 0.2622507, 0.0040247);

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

            // ---- What is being drawn; `frag` sets it ----
            static float3 Color;      // of this point so far, in sRGB
            static float Pixel;       // size of a pixel of whoever looks, in dp
            static int Language;
            // The camera, from the state texture.
            static float Mode, AfMode, Meter, Distance;
            static float3 Live;       // time, aperture and ISO in use, in thirds of a stop
            static bool AutoIso;

            void Over(float3 ink, float much)
            {
                Color = lerp(Color, ink, saturate(much));
            }

            // ---- Shapes ----
            // Distance to the edge of a rectangle with round corners; negative inside.
            float RoundBox(float2 p, float2 center, float2 halfSize, float radius)
            {
                float2 d = abs(p - center) - halfSize + radius;
                return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - radius;
            }

            // Distance to a line from `a` to `b`, `width` wide and round at its ends.
            float Segment(float2 p, float2 a, float2 b, float width)
            {
                float2 along = b - a;
                float2 from = p - a;
                return length(from - along * saturate(dot(from, along) / max(dot(along, along), 1.0e-6))) - width * 0.5;
            }

            float Fill(float distance)
            {
                return saturate(0.5 - distance / Pixel);
            }

            // A line of `width` just inside the edge.
            float Stroke(float distance, float width)
            {
                return Fill(abs(distance + width * 0.5) - width * 0.5);
            }

            // `d`, a displacement on the screen, as it is read by who sees the
            // signs turned `quarters` clockwise.
            float2 Turned(float2 d, float quarters)
            {
                float sine, cosine;
                sincos(quarters * 1.5707963, sine, cosine);
                return float2(d.x * cosine + d.y * sine, d.y * cosine - d.x * sine);
            }

            // ---- Texts ----
            // Ink of a cell of the texture of texts, with letters of `size`:
            // `at` goes from where its line starts, x to the right and y down.
            float CellInk(float4 cell, float2 at, float size)
            {
                float texels = cell.w / size;
                float2 place = float2(at.x, -at.y) * texels;
                float margin = VRCAM_LABELS_PAD - 0.5;
                float ink = 0.0;
                if (place.x > -margin && place.x < cell.z + margin && place.y > -cell.w * VRCAM_LABELS_FALL - margin && place.y < cell.w * VRCAM_LABELS_RISE + margin)
                {
                    float d = (tex2Dlod(_VRCamLabels, float4((cell.xy + place) / VRCAM_LABELS_SIZE, 0, 0)).a - 0.5) * 2.0 * VRCAM_LABELS_PAD;
                    ink = Fill(-d / texels);
                }
                return ink;
            }

            // Where the letters stand in a line `high` high, from its middle.
            #define STAND(high) ((high) * 0.2917)

            // One line of a text. `anchor` is the middle of its height: where it
            // starts (`align` 0), its center (0.5) or where it ends (1).
            float Words(float2 p, float2 anchor, float size, float high, float align, int cell)
            {
                float4 c = VRCAM_CELL[cell];
                return CellInk(c, p - anchor - float2(-align * c.z * size / c.w, STAND(high)), size);
            }

            int LabelCell(int label)
            {
                return VRCAM_LABELS_FIRST + Language * L_COUNT + label;
            }

            float Width(int cell, float size)
            {
                return VRCAM_CELL[cell].z * size / VRCAM_CELL[cell].w;
            }

            // The styles of the app (`Type`, in Style.kt): size, height of the line and weight.
            #define TITLE 22.0, 28.0
            #define HEAD 16.0, 22.0
            #define BODY 15.0, 21.0
            #define SMALL 13.0, 18.0
            #define VALUE 16.0, 20.0
            #define LARGE 26.0, 30.0

            // A number, one character after another: five in each half, of six
            // bits. In an array, written wherever the count says, this shader
            // took the compiler four times longer.
            #define TEXT_MAX 10
            static uint2 Chars;
            static int Count;
            static const uint P10[6] = { 1u, 10u, 100u, 1000u, 10000u, 100000u };

            void Clear()
            {
                Chars = uint2(0u, 0u);
                Count = 0;
            }

            void Put(int character)
            {
                if (Count < TEXT_MAX)
                {
                    uint bits = (uint)character << (uint)((Count < 5 ? Count : Count - 5) * 6);
                    Chars |= Count < 5 ? uint2(bits, 0u) : uint2(0u, bits);
                    Count++;
                }
            }

            int Character(int k)
            {
                return (int)(((k < 5 ? Chars.x : Chars.y) >> (uint)((k < 5 ? k : k - 5) * 6)) & 63u);
            }

            // The digits are taken with whole numbers: with `fmod` on floats a
            // digit can come out one short (14 gave 13, and f/5.6 read 5.5).
            void PutWhole(uint v)
            {
                int digits = v > 99999u ? 6 : v > 9999u ? 5 : v > 999u ? 4 : v > 99u ? 3 : v > 9u ? 2 : 1;
                [loop]
                for (int d = digits - 1; d >= 0; d--)
                {
                    Put((int)((v / P10[d]) % 10u));
                }
            }

            void PutInt(float value)
            {
                PutWhole((uint)floor(max(value, 0.0) + 0.5));
            }

            // One decimal place: 2.5, 0.8.
            void PutTenths(float value)
            {
                uint tenths = (uint)floor(max(value, 0.0) * 10.0 + 0.5);
                PutWhole(tenths / 10u);
                Put(C_DOT);
                Put((int)(tenths % 10u));
            }

            float NumberWidth(float size, int weight)
            {
                float wide = 0.0;
                [loop]
                for (int k = 0; k < Count; k++)
                {
                    wide += Width(weight * C_COUNT + Character(k), size);
                }
                return wide;
            }

            // The number, as a line of text.
            float Number(float2 p, float2 anchor, float size, float high, float align, int weight)
            {
                float2 at = p - anchor + float2(align * NumberWidth(size, weight), -STAND(high));
                float4 cell = VRCAM_CELL[C_SPACE];
                float inside = -1.0;
                float cursor = 0.0;
                [loop]
                for (int k = 0; k < Count; k++)
                {
                    float4 c = VRCAM_CELL[weight * C_COUNT + Character(k)];
                    float wide = c.z * size / c.w;
                    if (at.x >= cursor && at.x < cursor + wide)
                    {
                        cell = c;
                        inside = at.x - cursor;
                    }
                    cursor += wide;
                }
                return inside >= 0.0 ? CellInk(cell, float2(inside, at.y), size) : 0.0;
            }

            // ---- Icons ----
            // Ink of an icon `size` across, centered; `d` goes from its center, as it is read.
            float Icon(float2 d, float size, int icon)
            {
                float2 at = d / size;
                // The cell keeps a margin around the icon, for its distances.
                float reach = (0.5 * VRCAM_ICONS_CELL - 0.5) / VRCAM_ICONS_GRID;
                float ink = 0.0;
                if (abs(at.x) < reach && abs(at.y) < reach)
                {
                    float2 cell = VRCamCell(icon, VRCAM_ICONS_COLUMNS);
                    // The first row of the texture is at its top.
                    float2 texel = (cell + 0.5) * VRCAM_ICONS_CELL + at * VRCAM_ICONS_GRID;
                    float2 uv = float2(texel.x, VRCAM_ICONS_SIZE.y - texel.y) / VRCAM_ICONS_SIZE;
                    ink = Fill(-(tex2Dlod(_VRCamIcons, float4(uv, 0, 0)).a - 0.5) * 2.0 * VRCAM_ICONS_SPREAD * size / VRCAM_ICONS_GRID);
                }
                return ink;
            }

            // ---- The settings of the camera, as the app has them (`Now`, in Knobs.kt) ----
            bool IsAuto(int knob)
            {
                return knob == K_SHUTTER ? Mode < 1.5 : knob == K_APERTURE ? (Mode < 0.5 || abs(Mode - 2.0) < 0.5) : knob == K_ISO ? AutoIso : knob == K_FOCUS ? AfMode < 1.5 : false;
            }

            // Everything is by hand: the camera only measures.
            bool Metered()
            {
                return Mode > 2.5 && !AutoIso;
            }

            // Where the camera is, in notches of its dial. It must match
            // VRCamDialAt, in VRCamCommon.cginc, which the dial follows.
            float At(int knob)
            {
                float4 now = float4(Live, Distance);
                return knob == K_LIGHT ? round(saturate(_SceneEV) * 36.0)
                    : VRCamDialAt(knob, IsAuto(knob), now, knob == K_ZOOM ? _Zoom : knob == K_SHUTTER ? _Shutter : knob == K_APERTURE ? _Aperture : knob == K_ISO ? _ISO : knob == K_BIAS ? _EVComp : _Focus);
            }

            void PutTime(float index)
            {
                float t = VRCAM_SHUTTER_NOMINAL[(int)clamp(index, 0.0, 54.0)];
                if (t < 0.0)
                {
                    Put(C_1);
                    Put(C_SLASH);
                    PutInt(-t);
                }
                else
                {
                    if (abs(t - round(t)) < 0.01) PutInt(t);
                    else PutTenths(t);
                    Put(C_SEC);
                }
            }

            void PutAperture(float index)
            {
                float number = VRCAM_FNUMBER_NOMINAL[(int)clamp(index, 0.0, 30.0)];
                if (number < 9.95) PutTenths(number);
                else PutInt(number);
            }

            void PutIso(float index)
            {
                PutInt(VRCAM_ISO_NOMINAL[(int)clamp(index, 0.0, 33.0)]);
            }

            // Stops, in thirds: +1.3.
            void PutStops(float ev)
            {
                float thirds = round(ev * 3.0);
                if (abs(thirds) < 0.5)
                {
                    Put(C_NONE);
                    Put(C_0);
                }
                else
                {
                    Put(thirds > 0.0 ? C_PLUS : C_MINUS);
                    PutTenths(abs(thirds) / 3.0);
                }
            }

            void PutDistance(float meters)
            {
                if (meters > 99.99)
                {
                    Put(C_INF);
                }
                else
                {
                    if (meters >= 10.0) PutInt(meters);
                    else PutTenths(meters);
                    Put(C_METERS);
                }
            }

            // The value of a dial, as the app writes it.
            void PutValue(int knob)
            {
                float at = At(knob);
                if (knob == K_ZOOM)
                {
                    PutInt(VRCamFocalMM(at / 60.0));
                    Put(C_MM);
                }
                else if (knob == K_SHUTTER)
                {
                    PutTime(at);
                }
                else if (knob == K_APERTURE)
                {
                    Put(C_F);
                    Put(C_SLASH);
                    PutAperture(at + 3.0);
                }
                else if (knob == K_ISO)
                {
                    Put(C_ISO);
                    PutIso(at);
                }
                else if (knob == K_BIAS)
                {
                    PutStops(Metered() ? Meter : (at - 9.0) / 3.0);
                }
                else if (knob == K_FOCUS)
                {
                    float open = 4.0 * (1.0 - at / 100.0);
                    PutDistance(IsAuto(knob) ? Distance : open < 0.01 ? 1000.0 : 1.0 / open);
                }
                else if (knob == K_LIGHT)
                {
                    PutTenths(4.0 + at / 3.0);
                    Put(C_EV);
                }
            }

            // ---- Pieces of the app ----
            // One of a few options: `box` is its left, its top and its width.
            void Option(float2 p, float3 box, int cell, bool on)
            {
                float2 center = float2(box.x + box.z * 0.5, box.y + 20.0);
                if (on)
                {
                    Over(ACCENT, Fill(RoundBox(p, center, float2(box.z * 0.5, 20.0), 8.0)));
                }
                Over(on ? ON_ACCENT : TEXT, Words(p, center, VALUE, 0.5, cell));
            }

            void Well(float2 p, float3 box)
            {
                Over(WELL, Fill(RoundBox(p, float2(box.x + box.z * 0.5, box.y + 23.0), float2(box.z * 0.5, 23.0), 10.0)));
            }

            // Options as wide as each other, that take the whole row.
            void Choice(float2 p, float x, float y, float wide, int count, int chosen, int firstCell)
            {
                Well(p, float3(x, y, wide));
                float each = (wide - 6.0) / count;
                int option = (int)clamp(floor((p.x - x - 3.0) / each), 0.0, count - 1.0);
                Option(p, float3(x + 3.0 + option * each, y + 3.0, each), firstCell + option, option == chosen);
            }

            void Switch(float2 p, float2 center, bool on)
            {
                float box = RoundBox(p, center, float2(21.0, 12.0), 12.0);
                if (on)
                {
                    Over(ACCENT, Fill(box));
                }
                else
                {
                    Over(FAINT, Stroke(box, 1.5));
                }
                Over(on ? ON_ACCENT : MUTED, Fill(length(p - center - float2(on ? 9.0 : -9.0, 0.0)) - 7.0));
            }

            // The marks of the dials that stop anywhere, in notches: each
            // millimeter of the lens, and each distance.
            static const float ZOOM_MM[11] = { 16, 20, 24, 28, 35, 50, 70, 85, 105, 135, 200 };
            static const float FOCUS_AT[11] = { 0.0, 16.6667, 37.5, 50.0, 64.2857, 75.0, 83.3333, 87.5, 93.75, 97.5, 100.0 };
            static const float FOCUS_M[11] = { 0.25, 0.3, 0.4, 0.5, 0.7, 1.0, 1.5, 2.0, 4.0, 10.0, 1000.0 };

            // The dial of a lens (`Dial`, in Dial.kt): `p` goes from its top
            // left, and `at` is the notch under the needle.
            void Dial(float2 p, float wide, int knob, float at)
            {
                const float floorY = DIAL - 2.0;
                float middle = wide * 0.5;
                float gap = knob == K_SHUTTER ? 16.0 : 13.0;
                float from = p.x - middle;
                bool stops = knob != K_ZOOM && knob != K_FOCUS;
                // The nearest written mark: where it is and what it says.
                float mark = 0.0;
                Clear();
                if (stops)
                {
                    float steps = knob == K_SHUTTER ? 54.0 : knob == K_APERTURE ? 24.0 : knob == K_ISO ? 33.0 : knob == K_BIAS ? 18.0 : 36.0;
                    float notch = clamp(round(at + from / gap), 0.0, steps);
                    float x = (notch - at) * gap;
                    bool written = fmod(notch + 0.5, 3.0) < 1.0;
                    if (abs(x) <= middle)
                    {
                        float line_ = Segment(float2(from, p.y), float2(x, floorY - (written ? 16.0 : 9.0)), float2(x, floorY), 1.5);
                        Over(written ? TEXT : MUTED, Fill(line_) * saturate(1.15 - abs(x) / middle));
                    }
                    mark = clamp(round((at + from / gap) / 3.0) * 3.0, 0.0, floor(steps / 3.0) * 3.0);
                    if (knob == K_SHUTTER) PutTime(mark);
                    else if (knob == K_APERTURE) PutAperture(mark + 3.0);
                    else if (knob == K_ISO) PutIso(mark);
                    else if (knob == K_BIAS) PutStops((mark - 9.0) / 3.0);
                    else PutInt(4.0 + mark / 3.0);
                }
                else
                {
                    float best = 1.0e6;
                    int which = 0;
                    [loop]
                    for (int k = 0; k < 11; k++)
                    {
                        float place = knob == K_ZOOM ? log(ZOOM_MM[k] / 16.0) / log(12.5) * 60.0 : FOCUS_AT[k];
                        float away = abs((place - at) * gap - from);
                        if (away < best)
                        {
                            best = away;
                            which = k;
                            mark = place;
                        }
                    }
                    float x = (mark - at) * gap;
                    if (abs(x) <= middle)
                    {
                        Over(TEXT, Fill(Segment(float2(from, p.y), float2(x, floorY - 16.0), float2(x, floorY), 1.5)) * saturate(1.15 - abs(x) / middle));
                    }
                    if (knob == K_ZOOM)
                    {
                        PutInt(ZOOM_MM[which]);
                    }
                    else if (which == 10)
                    {
                        Put(C_INF);
                    }
                    else if (which == 0)
                    {
                        Put(C_0);
                        Put(C_DOT);
                        Put(C_2);
                        Put(C_5);
                        Put(C_METERS);
                    }
                    else
                    {
                        // Only the first one and the meter say their unit.
                        float meters = FOCUS_M[which];
                        if (abs(meters - round(meters)) < 0.01) PutInt(meters);
                        else PutTenths(meters);
                        if (which == 5) Put(C_METERS);
                    }
                }
                float textAt = (mark - at) * gap;
                if (abs(textAt) <= middle)
                {
                    Over(TEXT, Number(float2(from, p.y), float2(textAt, floorY - 32.0), SMALL, 0.5, W_REGULAR) * saturate(1.15 - abs(textAt) / middle));
                }
                Over(ACCENT, Fill(Segment(float2(from, p.y), float2(0.0, floorY - 20.0), float2(0.0, floorY), 3.0)));
            }

            // The dial of what is open, at the foot of the image
            // (`KnobPanel`, in Knobs.kt). `p` is read upright, on an image of `size`.
            void KnobPanel(float2 p, float2 size, int knob, float at)
            {
                bool standing = size.x < size.y;
                bool dial = knob != K_MODE && !(knob == K_BIAS && Metered());
                int mode = (int)clamp(round(Mode), 0.0, 3.0);
                // Standing up, the name of a mode may take two lines.
                int firstLine = VRCAM_MODES_FIRST + Language * 8 + mode * 2;
                bool two = knob == K_MODE && standing && VRCAM_CELL[firstLine + 1].z > 0.0;
                float row = two ? 62.0 : ROW;
                float high = 28.0 + row + (dial ? 4.0 + DIAL : 0.0) + 6.0;
                float top = size.y - high;
                if (p.y < top)
                {
                    return;
                }
                float shade = saturate((p.y - top) / high) * 2.0;
                Over(BACK, shade < 1.0 ? shade * 0.82 : lerp(0.82, 0.92, shade - 1.0));
                float2 q = p - float2(20.0, top + 28.0);
                float wide = size.x - 40.0;
                float middle = row * 0.5;

                // What it is and, large, how much.
                int title = knob == K_FOCUS ? L_AFS_TITLE + (int)clamp(round(AfMode), 0.0, 2.0) : knob == K_MODE ? L_MODE : L_ZOOM + knob - 1;
                float name = knob == K_MODE ? (two ? 44.0 : 22.0) : 30.0;
                Over(MUTED, Words(q, float2(0.0, middle - name * 0.5), SMALL, 0.0, LabelCell(title)));
                float under = middle + 9.0;
                if (knob == K_MODE)
                {
                    if (two)
                    {
                        Over(TEXT, Words(q, float2(0.0, under - 11.0), HEAD, 0.0, firstLine));
                        Over(TEXT, Words(q, float2(0.0, under + 11.0), HEAD, 0.0, firstLine + 1));
                    }
                    else
                    {
                        Over(TEXT, Words(q, float2(0.0, under), HEAD, 0.0, LabelCell(L_MODE_P + mode)));
                    }
                }
                else
                {
                    Clear();
                    PutValue(knob);
                    Over(TEXT, Number(q, float2(0.0, under), LARGE, 0.0, W_STRONG));
                }

                // Its options, at the right.
                float y = middle - 23.0;
                if (knob == K_MODE)
                {
                    float x = wide - 198.0;
                    Well(q, float3(x, y, 198.0));
                    int option = (int)clamp(floor((q.x - x - 3.0) / 48.0), 0.0, 3.0);
                    Option(q, float3(x + 3.0 + option * 48.0, y + 3.0, 48.0), W_MEDIUM * C_COUNT + C_P + option, option == mode);
                }
                else if (knob == K_FOCUS)
                {
                    float3 w = float3(Width(LabelCell(L_AFS), 16.0), Width(LabelCell(L_AFC), 16.0), Width(LabelCell(L_MF), 16.0));
                    w = max(w + 24.0, 48.0);
                    float all = w.x + w.y + w.z + 6.0;
                    float x = wide - all;
                    Well(q, float3(x, y, all));
                    float in_ = q.x - x - 3.0;
                    int option = in_ < w.x ? 0 : in_ < w.x + w.y ? 1 : 2;
                    float before = option == 0 ? 0.0 : option == 1 ? w.x : w.x + w.y;
                    Option(q, float3(x + 3.0 + before, y + 3.0, w[option]), LabelCell(L_AFS + option), option == (int)round(AfMode));
                }
                else if (knob == K_SHUTTER || knob == K_APERTURE || knob == K_ISO)
                {
                    float w = max(Width(LabelCell(L_AUTO), 16.0) + 24.0, 48.0);
                    Well(q, float3(wide - w - 6.0, y, w + 6.0));
                    Option(q, float3(wide - w - 3.0, y + 3.0, w), LabelCell(L_AUTO), IsAuto(knob));
                }

                if (dial && q.y > row + 4.0)
                {
                    Dial(q - float2(0.0, row + 4.0), wide, knob, at);
                }
            }

            // What the app has to say (`Banner`, in Attention.kt).
            void Banner(float2 p, float2 size, int message)
            {
                int which = ((size.x > size.y ? VRCAM_LANGUAGES : 0) + Language) * M_COUNT + message - 1;
                float4 sheet = VRCAM_SHEET[which];
                int2 text = VRCAM_SHEET_TEXT[which];
                float2 q = p - float2((size.x - sheet.x) * 0.5, 12.0);
                float box = RoundBox(q, sheet.xy * 0.5, sheet.xy * 0.5, 12.0);
                if (box > 2.0)
                {
                    return;
                }
                Over(PANEL, Fill(box) * 0.92);
                Over(LINE, Stroke(box, 1.0));
                float titles = sheet.z * 22.0;
                float top = (sheet.y - titles - sheet.w * 18.0) * 0.5;
                float at = q.y - top;
                if (at < titles)
                {
                    int row = (int)clamp(floor(at / 22.0), 0.0, sheet.z - 1.0);
                    Over(TEXT, Words(q, float2(16.0, top + row * 22.0 + 11.0), HEAD, 0.0, text.x + row));
                }
                else if (sheet.w > 0.5)
                {
                    int row = (int)clamp(floor((at - titles) / 18.0), 0.0, sheet.w - 1.0);
                    Over(MUTED, Words(q, float2(16.0, top + titles + row * 18.0 + 9.0), SMALL, 0.0, text.x + (int)sheet.z + row));
                }
                if (text.y >= 0)
                {
                    Over(ACCENT, Words(q, float2(sheet.x - 20.0, sheet.y * 0.5), HEAD, 1.0, text.y));
                }
            }

            // To go farther than the room (`Stick`, in Overlays.kt).
            void Stick(float2 p, float2 size)
            {
                float2 center = float2(68.0, size.y - 68.0);
                float r = length(p - center);
                Over(BACK, Fill(r - 56.0) * 0.45);
                Over(WHITE, Fill(abs(r - 55.0) - 0.75) * 0.5);
                Over(WHITE, Fill(r - 22.0) * 0.85);
                float way = p.y < center.y ? 1.0 : -1.0;
                float2 lift = p - float2(160.0, center.y - 28.0 * way);
                Over(BACK, Fill(length(lift) - 24.0) * 0.45);
                float2 tip = float2(0.0, -3.5 * way);
                Over(WHITE, Fill(Segment(float2(abs(lift.x), lift.y), tip, tip + float2(7.0, 7.0 * way), 2.5)) * 0.85);
            }

            bool RowOn(int label)
            {
                float on = label == L_GRID ? _UiGrid
                    : label == L_LEVEL ? _UiLevel
                    : label == L_STEADY ? _UiSteady
                    : label == L_TOUCH ? _UiTouch
                    : label == L_SILENT ? _Silent
                    : label == L_MONITOR ? _Monitor
                    : label == L_BUTTONS ? _UiButtons
                    : label == L_LEFT ? _UiLeft
                    : label == L_VIBRATION ? _UiVibrate
                    : label == L_KEEP ? _UiKeep
                    : label == L_CREDITS ? _Credits
                    : label == L_TRIPOD ? _Tripod
                    : label == L_GRIPHOLD ? _GripHold
                    : label == L_GRIPFREE ? _GripFree
                    : label == L_TURNLOCK ? _TurnLock
                    : label == L_LEFTHAND ? _Left
                    : label == L_VRCOUT ? _VRCOut
                    : label == L_SPANISH ? _Lang
                    : 1.0;    // what is on can be seen
                return on > 0.5;
            }

            // The settings (`Preferences.kt`), read upright on the whole
            // screen: `quarters` is how much they are turned and `scroll` how
            // far they were scrolled. The rows must match VRCamSpec.cs, where
            // the touch layer has them.
            void Settings(float2 p, float2 size, int quarters, float seen, float scroll, float lightAt, bool peaking, bool spot)
            {
                bool standing = size.x < size.y;
                float left = quarters == 1 ? EDGE_LENS : 0.0;
                float top = quarters == 0 ? EDGE_LENS : 0.0;
                float sheet = standing ? size.x : SETTINGS_WIDE + left;
                // They come from the left.
                p.x += (1.0 - seen) * size.x / 3.0;
                if (p.x < 0.0 || p.x > sheet)
                {
                    Over(BACK, p.x < 0.0 ? 0.0 : 0.45);
                    return;
                }
                Color = PANEL;
                if (p.y < top + SETTINGS_HEAD)
                {
                    Over(TEXT, Words(p, float2(left + 24.0, top + 32.0), TITLE, 0.0, LabelCell(L_SETTINGS)));
                    Over(TEXT, Icon(p - float2(sheet - 32.0, top + 32.0), 22.0, I_CLOSE));
                    return;
                }
                float2 q = float2(p.x - left - 24.0, p.y - top - SETTINGS_HEAD + scroll);
                float wide = sheet - left - 48.0;
                bool phone = _Phone > 0.5;

                // Which row it is: a title, something that is on or off, or
                // something else.
                int part = -1;
                int row = -1;
                float y = q.y;
                float switches = phone ? 6.0 : 5.0;
                if (y < PART)
                {
                    part = L_PART_IMAGE;
                }
                else if (y < PART + 3.0 * ROW)
                {
                    y -= PART;
                    row = L_GRID + (int)floor(y / ROW);
                }
                else
                {
                    y -= PART + 3.0 * ROW;
                    if (y < PART)
                    {
                        part = L_PART_CAMERA;
                    }
                    else if (y < PART + switches * ROW)
                    {
                        y -= PART;
                        row = (phone ? L_STEADY : L_TOUCH) + (int)floor(y / ROW);
                    }
                    else
                    {
                        y -= PART + switches * ROW;
                        if (y < CHOICE_ROW)
                        {
                            Over(TEXT, Words(float2(q.x, y), float2(0.0, 20.5), BODY, 0.0, LabelCell(L_NEAR)));
                            Choice(float2(q.x, y), 0.0, 39.0, wide, 4, (int)round(_NearPick), LabelCell(L_NEAR0));
                        }
                        else if (y < 2.0 * CHOICE_ROW)
                        {
                            y -= CHOICE_ROW;
                            Over(TEXT, Words(float2(q.x, y), float2(0.0, 20.5), BODY, 0.0, LabelCell(L_SIZE)));
                            Well(float2(q.x, y), float3(0.0, 39.0, wide));
                            float each = (wide - 6.0) / 6.0;
                            int option = (int)clamp(floor((q.x - 3.0) / each), 0.0, 5.0);
                            Option(float2(q.x, y), float3(3.0 + option * each, 42.0, each), LabelCell(option == 0 ? L_AUTO : L_SIZE + option), option == (int)round(_SensorPick));
                        }
                        else if (y < 2.0 * CHOICE_ROW + LIGHT_ROW)
                        {
                            y -= 2.0 * CHOICE_ROW;
                            Over(TEXT, Words(float2(q.x, y), float2(0.0, 24.5), BODY, 0.0, LabelCell(L_LIGHT)));
                            Clear();
                            PutValue(K_LIGHT);
                            Over(MUTED, Number(float2(q.x, y), float2(wide, 24.0), VALUE, 1.0, W_MEDIUM));
                        }
                        else if (y < 2.0 * CHOICE_ROW + LIGHT_ROW + DIAL)
                        {
                            Dial(float2(q.x, y - 2.0 * CHOICE_ROW - LIGHT_ROW), wide, K_LIGHT, lightAt);
                        }
                        else
                        {
                            y -= 2.0 * CHOICE_ROW + LIGHT_ROW + DIAL;
                            if (y < PART)
                            {
                                part = L_PART_PHONE;
                            }
                            else
                            {
                                y -= PART;
                                int k = (int)floor(y / ROW);
                                // With a real phone, its own; otherwise, how the prop is held.
                                row = phone ? (k < 4 ? L_BUTTONS + k : k < 5 ? L_CREDITS : -1) : k < 5 ? L_TRIPOD + k : k == 5 ? L_LEFT : k < 9 ? L_VRCOUT + k - 6 : -1;
                            }
                        }
                    }
                }
                if (part >= 0)
                {
                    Over(ACCENT, Words(float2(q.x, y), float2(0.0, 29.0), SMALL, 0.0, LabelCell(part)));
                }
                if (row >= 0)
                {
                    float2 r = float2(q.x, y - floor(y / ROW) * ROW);
                    int line_ = VRCAM_ROWS_FIRST + (Language * L_COUNT + row) * 2;
                    if (standing && VRCAM_CELL[line_ + 1].z > 0.0)
                    {
                        Over(TEXT, Words(r, float2(0.0, 13.5), BODY, 0.0, line_));
                        Over(TEXT, Words(r, float2(0.0, 34.5), BODY, 0.0, line_ + 1));
                    }
                    else
                    {
                        Over(TEXT, Words(r, float2(0.0, 24.0), BODY, 0.0, LabelCell(row)));
                    }
                    Switch(r, float2(wide - 21.0, 24.0), row == L_PEAKING ? peaking : row == L_SPOT ? spot : RowOn(row));
                }
            }

            // The colors are mixed as the app mixes them, in sRGB. These are the
            // exact curves: the quick ones of Unity darken what is almost black.
            float3 ToSRGB(float3 c)
            {
                return float3(LinearToGammaSpaceExact(c.r), LinearToGammaSpaceExact(c.g), LinearToGammaSpaceExact(c.b));
            }

            float3 ToLinear(float3 c)
            {
                return float3(GammaToLinearSpaceExact(c.r), GammaToLinearSpaceExact(c.g), GammaToLinearSpaceExact(c.b));
            }

            // The capture that is held, at `v` of it as it is seen upright
            // (y up), over `step_` of it: a few of its points, because its
            // texture has no smaller versions.
            float3 Photo(float2 v, float2 step_, int turn)
            {
                float3 sum = 0.0;
                [loop]
                for (int k = 0; k < 16; k++)
                {
                    float2 at = v + ((VRCamCell(k, 4.0) + 0.5) / 4.0 - 0.5) * step_;
                    sum += _VRCamRaw.SampleLevel(sampler_VRCamRaw, VRCamTurnedUV(saturate(at), turn), 0).rgb;
                }
                return ToSRGB(sum / 16.0);
            }

            // The photo that was just taken, whole (`Viewer.kt`).
            void Viewer(float2 p, float2 size, int turn, float4 shot, float focal)
            {
                bool standing = size.x < size.y;
                Color = BACK;
                float2 whole = turn == 1 || turn == 3 ? _VRCamSensor.yx : _VRCamSensor.xy;
                float scale = min(size.x / whole.x, size.y / whole.y);
                float2 v = (p - size * 0.5) / (whole * scale) + 0.5;
                if (all(v > 0.0) && all(v < 1.0))
                {
                    Color = Photo(float2(v.x, 1.0 - v.y), Pixel / (whole * scale), turn);
                }
                Over(BACK, 0.8 * saturate(1.0 - p.y / 64.0));
                float2 about = float2(72.0, 23.0);
                if (standing)
                {
                    Over(BACK, 0.8 * saturate((p.y - size.y + 70.0) / 70.0));
                    about = float2(24.0, size.y - 44.0);
                }
                Over(TEXT, Icon(p - float2(36.0, 32.0), 22.0, I_BACK));
                if (_Phone > 0.5)
                {
                    Over(TEXT, Icon(p - float2(size.x - 36.0, 32.0), 22.0, I_SHARE));
                    Over(TEXT, Icon(p - float2(size.x - 96.0, 32.0), 22.0, I_SAVE));
                }
                if (abs(p.y - about.y - 9.0) < 24.0)
                {
                    float x = about.x;
                    float ink = 0.0;
                    [loop]
                    for (int k = 0; k < 4; k++)
                    {
                        Clear();
                        if (k == 0)
                        {
                            PutTime(round(15.0 - 3.0 * log2(max(shot.r, 1.0e-6))));
                            Put(C_SECONDS);
                        }
                        else if (k == 1)
                        {
                            Put(C_F);
                            Put(C_SLASH);
                            PutTenths(VRCAM_FNUMBER_NOMINAL[(int)clamp(round(6.0 * log2(max(shot.g, 1.0))), 0.0, 30.0)]);
                        }
                        else if (k == 2)
                        {
                            Put(C_ISO);
                            PutIso(round(3.0 * log2(max(shot.b, 1.0) / 100.0)) + 3.0);
                        }
                        else
                        {
                            PutInt(focal);
                            Put(C_MM);
                        }
                        Put(C_SPACE);
                        Put(C_SPACE);
                        ink += Number(p, float2(x, about.y), VALUE, 0.0, W_MEDIUM);
                        x += NumberWidth(16.0, W_MEDIUM);
                    }
                    Over(TEXT, ink);
                    Clear();
                    PutInt(whole.x);
                    Put(C_TIMES);
                    PutInt(whole.y);
                    Over(MUTED, Number(p, float2(about.x, about.y + 19.0), SMALL, 0.0, W_REGULAR));
                }
            }

            // How much the light of the image changes from one side of a point
            // to the other, as the app sees it: in sRGB.
            float Light(float2 uv, float gain)
            {
                return dot(ToSRGB(saturate(VRCamFinal(uv) * gain)), float3(0.2126, 0.7152, 0.0722));
            }

            float Edge(float2 uv, float2 reach, float gain)
            {
                return length(float2(
                    Light(uv + float2(reach.x, 0.0), gain) - Light(uv - float2(reach.x, 0.0), gain),
                    Light(uv + float2(0.0, reach.y), gain) - Light(uv - float2(0.0, reach.y), gain)));
            }

            float4 frag(v2f i) : SV_Target
            {
                // The vertices that are the lamp of the self-timer, on the
                // back of the phone: its light and nothing of the screen.
                if (i.uv.x > 1.5)
                {
                    return float4(LAMP, 1.0);
                }
                // The glass follows the round corners of the phone.
                float2 body = i.uv * _VRCamScreen.xy;
                clip(-RoundBox(body, _VRCamScreen.xy * 0.5, _VRCamScreen.xy * 0.5, _VRCamCorner));

                float scale = ACROSS / _VRCamScreen.y;
                float2 screen = float2(ACROSS, _VRCamScreen.x * scale);
                float2 s = body.yx * scale;
                Pixel = max(max(fwidth(s.x), fwidth(s.y)), 0.02);
                Language = (int)clamp(round(_Lang), 0.0, VRCAM_LANGUAGES - 1.0);
                bool leftHand = _Left > 0.5;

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
                    worldUp = float2(alongV.y / max(length(alongV), 1.0e-9), alongU.y / max(length(alongU), 1.0e-9));
                }

                // Without state there is no camera running (for example, on the avatar
                // seen by another person): screen on standby.
                float4 focusS = VRCamState(_VRCamStateA, ST_FOCUS);
                if (!(focusS.r > 0.0 && focusS.r < 1.0e6))
                {
                    // The mark of the phone and, under it, its name, for the
                    // hand that holds it lying down. And who made it, if asked.
                    float2 d = Turned(s - screen * 0.5, leftHand ? 3.0 : 1.0);
                    bool credits = _Credits > 0.5;
                    float2 m = d + float2(0.0, credits ? 52.0 : 0.0);
                    float logo = max(Icon(m + float2(0.0, 26.0), 70.0, I_MARK), Words(m, float2(0.0, 35.0), 40.0, 48.0, 0.5, LabelCell(L_VRCAM)));
                    float3 standby = lerp(float3(0.01, 0.01, 0.012), float3(0.25, 0.25, 0.27), logo);
                    if (credits)
                    {
                        float who = max(Words(d, float2(0.0, 40.0), 32.0, 40.0, 0.5, LabelCell(L_CREDITS_BY)), Words(d, float2(0.0, 84.0), 32.0, 40.0, 0.5, LabelCell(L_CREDITS_AT)));
                        standby = lerp(standby, float3(0.6, 0.6, 0.63), who);
                    }
                    return float4(standby, 1.0);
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
                float4 turns = VRCamState(_VRCamStateA, ST_TURN);
                float4 ui1 = VRCamState(_VRCamStateA, ST_UI1);
                float4 ui2 = VRCamState(_VRCamStateA, ST_UI2);
                float4 ui3 = VRCamState(_VRCamStateA, ST_UI3);
                Mode = in1.r;
                AfMode = in1.g;
                Meter = in3.a;
                Distance = focusS.r;
                Live = live.rgb;
                AutoIso = ((uint)in2.a & 4u) != 0u;
                bool phone = _Phone > 0.5;
                bool exposing = expo.r > 0.5 && expo.r < 1.5;
                // The photo just taken stays on the screen for a moment in
                // the hand, which covers the small one beside the button. The
                // app does not do it: there it is in sight.
                bool review = !phone && expo.r > 1.5 && VRCAM_NOW - pose1.a < VRCAM_REVIEW_TIME;
                bool held = expo.r > 1.5 || (exposing && expo.a > 1.5);
                int shotTurn = (int)clamp(round(turns.g), 0.0, 3.0);
                bool selfie = _Selfie > 0.5;
                float gain = VRCamGain(in2.b, live.r, live.g, live.b);

                int open = (int)round(_UiOpen);
                float sign_ = ui1.r;                                  // quarters the signs are turned
                int quarters = (int)clamp(round(ui1.g), 0.0, 3.0);    // and the ones of what is laid out upright
                float seen = saturate(ui1.b);
                bool swapped = VRCamSwapped(_UiLeft, sign_);

                // ---- Where each part is, from the end of the lens ----
                float head = EDGE_LENS + EDGE_RAIL;
                float foot = screen.y - EDGE_HAND - EDGE_RAIL;
                float settingsAt = swapped ? foot - RAIL_SETTINGS : head;
                float shutterAt = swapped ? head : foot - RAIL_SHUTTER;
                float valuesAt = swapped ? settingsAt - RAIL_VALUES : shutterAt - RAIL_VALUES;
                float imageAt = ((swapped ? head + RAIL_SHUTTER : head + RAIL_SETTINGS) + valuesAt - IMAGE_LONG) * 0.5;

                Color = BACK;
                float2 im = s - float2(0.0, imageAt);
                float2 imageSize = float2(ACROSS, IMAGE_LONG);
                if (im.y >= 0.0 && im.y <= IMAGE_LONG)
                {
                    // ---- The image ----
                    // `uv` as the camera has it: the left hand holds the phone
                    // turned half a turn, and the camera turns with it.
                    float2 uv = im.yx / imageSize.yx;
                    uv = leftHand ? 1.0 - uv : uv;
                    // What the camera sees at this point of the screen: a
                    // selfie is shown as a mirror shows it, so that the hand
                    // that moves to the right moves to the right.
                    float2 cam = selfie ? float2(1.0 - uv.x, uv.y) : uv;
                    float3 shown = 0.0;
                    if (review)
                    {
                        // Upright however the phone is held now: whole, with a
                        // band at each side when it was taken standing up and
                        // the phone is lying down, or the other way round.
                        // And as it was taken, not mirrored.
                        int turn = VRCamTurn(_VRCamStateA);
                        float2 viewSize = turn == 1 || turn == 3 ? imageSize : imageSize.yx;
                        float2 v = viewSize * 0.5 + VRCamUpright((uv - 0.5) * imageSize.yx, turn);
                        float2 at = VRCamFitUV(v / viewSize, viewSize.x / viewSize.y, shotTurn);
                        if (at.x >= 0.0)
                        {
                            shown = _VRCamRaw.SampleLevel(sampler_VRCamRaw, at, 0).rgb;
                        }
                    }
                    else if (!exposing)
                    {
                        shown = VRCamSensorNoise(saturate(VRCamFinal(cam) * gain), floor(cam * _VRCamImage.xy), frac(VRCAM_NOW) * 61.0, VRCamISO(live.b));
                    }
                    Color = ToSRGB(shown);

                    if (!exposing && !review)
                    {
                        // Peaking, as the app does it (`GAME_FRAGMENT`, in
                        // Portal.kt): sharp is what changes at once; out of
                        // focus it takes several pixels.
                        if (in1.a > 0.5)
                        {
                            const float2 texel = float2(1.0 / 1152.0, 1.0 / 768.0);
                            float close = Edge(cam, texel, gain);
                            float sharp = smoothstep(0.5, 0.75, close / max(Edge(cam, 3.0 * texel, gain), 0.001));
                            Over(float3(1.0, 0.16, 0.1), sharp * smoothstep(0.045, 0.11, close));
                        }
                        if (_UiGrid > 0.5)
                        {
                            float2 third = min(abs(im - imageSize / 3.0), abs(im - imageSize * 2.0 / 3.0));
                            Over(WHITE, max(Fill(third.x - 0.5), Fill(third.y - 0.5)) * 0.32);
                        }
                        // The app says one thing at a time.
                        if (_UiSay < 0.5)
                        {
                            float across = length(worldUp);
                            // Straight down there is no horizon.
                            if (_UiLevel > 0.5 && across > 0.35)
                            {
                                float2 up = worldUp / across;
                                float2 side = abs(up.x) > abs(up.y) ? float2(sign(up.x), 0.0) : float2(0.0, sign(up.y));
                                // Within 0.6 degrees it is straight, and it says so.
                                bool straight = dot(up, side) > 0.999945;
                                float2 d = im - imageSize * 0.5;
                                float2 bar = straight ? side : up;
                                float along = abs(dot(d, float2(bar.y, -bar.x)));
                                float along2 = abs(dot(d, float2(side.y, -side.x)));
                                float mark = max(
                                    Fill(abs(dot(d, bar)) - 0.75) * Fill(abs(along - 52.0) - 18.0),
                                    Fill(abs(dot(d, side)) - 0.75) * Fill(abs(along2 - 81.0) - 5.0));
                                Over(straight ? GOOD : WHITE, mark * (straight ? 1.0 : 0.75));
                            }
                            if (AfMode < 1.5)
                            {
                                // Where the camera focuses: green when it has it.
                                bool following = track.a > 0.5;
                                bool locked = misc.b > 0.5;
                                float2 at = following ? saturate(track2.rg) : float2(0.5, 0.5);
                                at.x = selfie ? 1.0 - at.x : at.x;
                                at = leftHand ? 1.0 - at : at;
                                float2 d = abs(im - at.yx * imageSize);
                                float half_ = locked ? 22.36 : 26.0;
                                float corners = min(
                                    Segment(d, float2(half_, half_), float2(half_ - 9.0, half_), 2.0),
                                    Segment(d, float2(half_, half_), float2(half_, half_ - 9.0), 2.0));
                                if (following)
                                {
                                    corners = min(corners, length(d) - 2.5);
                                }
                                bool found = following && track2.a > 0.5;
                                Over(locked ? GOOD : found ? ACCENT : WHITE, Fill(corners) * (locked || found ? 1.0 : 0.8));
                            }
                        }
                    }
                    // The curtain of the shutter: a blink when the photo is taken.
                    Over(BACK, exposing ? 1.0 : expo.r > 1.5 && !review ? 1.0 - (VRCAM_NOW - pose1.a) / 0.18 : 0.0);
                    // The seconds left for the self-timer.
                    if (_TimerLeft > 0.5)
                    {
                        int timer = (int)clamp(round(_Timer), 0.0, 5.0);
                        Clear();
                        PutInt(timer > 0 ? min(round(_TimerLeft), TIMER_SECONDS[timer]) : round(_TimerLeft));
                        float grown = lerp(1.35, 1.0, smoothstep(0.0, 0.35, VRCAM_NOW - ui3.a));
                        Over(WHITE, Number(Turned(im - imageSize * 0.5, sign_) / grown, float2(0.0, 0.0), 96.0, 96.0, 0.5, W_STRONG) * 0.92);
                    }

                    // What is read upright, over it.
                    float3 under = Color;
                    float2 size = quarters == 1 || quarters == 3 ? imageSize.yx : imageSize;
                    float2 p = size * 0.5 + Turned(im - imageSize * 0.5, quarters);
                    bool dial = open >= K_ZOOM && open <= K_MODE;
                    if (_UiMove > 1.5 && !dial)
                    {
                        Stick(p, size);
                    }
                    // Who made it, if that was asked and the app has nothing to say.
                    int said = _UiSay > 0.5 ? (int)clamp(round(_UiSay), 1.0, M_COUNT) : _Credits > 0.5 ? M_CREDITS : 0;
                    if (said > 0)
                    {
                        Banner(p, size, said);
                    }
                    if (dial)
                    {
                        KnobPanel(p, size, open, ui2.r);
                    }
                    Color = lerp(under, Color, seen);
                }
                else if (s.y >= settingsAt && s.y < settingsAt + RAIL_SETTINGS)
                {
                    // ---- Peaking, selfie, self-timer, mode and settings ----
                    int button = (int)clamp(floor((s.x + 5.0) / 74.0), 0.0, 4.0);
                    float2 d = Turned(s - float2(32.0 + 74.0 * button, settingsAt + 26.0), sign_);
                    int timer = (int)clamp(round(_Timer), 0.0, 5.0);
                    bool on = button == 0 ? in1.a > 0.5 : button == 1 ? selfie : button == 2 ? timer > 0 : button == 3 ? open == K_MODE : false;
                    float ink;
                    if (button == 3)
                    {
                        ink = Words(d, float2(0.0, 0.0), LARGE, 0.5, W_STRONG * C_COUNT + C_P + (int)clamp(round(Mode), 0.0, 3.0));
                    }
                    else if (button == 2 && timer > 0)
                    {
                        Clear();
                        PutInt(TIMER_SECONDS[timer]);
                        Put(C_SEC);
                        ink = Number(d, float2(0.0, 0.0), HEAD, 0.5, W_STRONG);
                    }
                    else
                    {
                        ink = Icon(d, 22.0, button == 0 ? I_PEAKING : button == 1 ? I_SELFIE : button == 2 ? I_TIMER_OFF : I_SETTINGS);
                    }
                    Over(on ? ACCENT : TEXT, ink);
                }
                else if (s.y >= valuesAt && s.y < valuesAt + RAIL_VALUES)
                {
                    // ---- What the photo will be taken with (`InfoLine`, in Knobs.kt) ----
                    static const int LINE_KNOBS[6] = { K_SHUTTER, K_APERTURE, K_ISO, K_BIAS, K_ZOOM, K_FOCUS };
                    // Only the ISO and the zoom may need more than 52.
                    float2 more = 52.0;
                    [loop]
                    for (int k = 0; k < 2; k++)
                    {
                        Clear();
                        PutValue(k == 0 ? K_ISO : K_ZOOM);
                        float wide = max(52.0, NumberWidth(13.0, W_REGULAR) + 6.0);
                        more = k == 0 ? float2(wide, more.y) : float2(more.x, wide);
                    }
                    float space = (ACROSS - 4.0 * 52.0 - more.x - more.y) / 7.0;
                    float x = space;
                    int which = 0;
                    float middle = 0.0;
                    [loop]
                    for (int n = 0; n < 6; n++)
                    {
                        float wide = n == 2 ? more.x : n == 4 ? more.y : 52.0;
                        if (n == 0 || s.x > x - space * 0.5)
                        {
                            which = n;
                            middle = x + wide * 0.5;
                        }
                        x += wide + space;
                    }
                    int knob = LINE_KNOBS[which];
                    Clear();
                    PutValue(knob);
                    bool wrong = knob == K_BIAS && Metered() && abs(Meter) >= 1.0;
                    // Gray is what the camera decides; white, what was chosen.
                    bool decided = IsAuto(knob) || (knob == K_BIAS && Metered());
                    float2 d = Turned(s - float2(middle, valuesAt + 32.0), sign_);
                    Over(knob == open ? ACCENT : wrong ? WARN : decided ? MUTED : TEXT, Number(d, float2(0.0, 0.0), SMALL, 0.5, W_REGULAR));
                }
                else if (s.y >= shutterAt && s.y < shutterAt + RAIL_SHUTTER)
                {
                    // ---- The last photo, the shutter and what moves the camera ----
                    float2 p = s - float2(0.0, shutterAt + 50.0);
                    if (s.x < 112.0)
                    {
                        float2 d = p - float2(62.0, 0.0);
                        float box = RoundBox(Turned(d, sign_), float2(0.0, 0.0), float2(26.0, 26.0), 10.0);
                        if (held && box < 2.0)
                        {
                            float2 v = Turned(d, sign_) / 52.0;
                            float2 part = shotTurn == 1 || shotTurn == 3 ? float2(1.0, _VRCamSensor.y / _VRCamSensor.x) : float2(_VRCamSensor.y / _VRCamSensor.x, 1.0);
                            Over(Photo(0.5 + float2(v.x, -v.y) * part, Pixel / 52.0 * part, shotTurn), Fill(box));
                            Over(LINE, Stroke(box, 1.0));
                        }
                        if (_UiRead > 0.0)
                        {
                            // How much of it the computer has read.
                            float ring = Fill(abs(length(d) - 34.5) - 1.5);
                            float around = frac(atan2(d.x, -d.y) / 6.2831853 + 1.0);
                            Over(around < saturate(_UiRead) ? ACCENT : LINE, ring);
                        }
                    }
                    else if (s.x < 248.0)
                    {
                        float r = length(p - float2(180.0, 0.0));
                        Over(misc.b > 0.5 ? GOOD : TEXT, Fill(abs(r - 38.5) - 1.75));
                        Over(_TimerLeft > 0.5 ? ACCENT : TEXT, Fill(r - 31.5 * lerp(1.0, 0.88, saturate(ui3.g))));
                    }
                    else if (_UiMove > 0.5)
                    {
                        bool first = s.x < 298.0;
                        float2 d = Turned(p - float2(first ? 274.0 : 322.0, 0.0), sign_);
                        Over(first && _UiMove > 1.5 ? ACCENT : TEXT, Icon(d, 22.0, first ? I_MOVE : I_CENTER));
                    }
                }

                // ---- Over all of it: the settings and the photo ----
                float2 all_ = quarters == 1 || quarters == 3 ? screen.yx : screen;
                float2 at_ = all_ * 0.5 + Turned(s - screen * 0.5, quarters);
                float settings = saturate(ui1.a);
                if (settings > 0.004)
                {
                    float3 under = Color;
                    Settings(at_, all_, quarters, settings, ui2.b, ui3.r, in1.a > 0.5, in1.b < 0.5);
                    Color = lerp(under, Color, settings * seen);
                }
                float photo = saturate(ui2.a);
                if (photo > 0.004)
                {
                    // The round corners take a part of the end of the lens.
                    float3 under = Color;
                    float2 room = float2(ACROSS, screen.y - EDGE_LENS);
                    float2 middle = float2(ACROSS, screen.y + EDGE_LENS) * 0.5;
                    float2 size = quarters == 1 || quarters == 3 ? room.yx : room;
                    if (s.y > EDGE_LENS)
                    {
                        Viewer(size * 0.5 + Turned(s - middle, quarters), size, shotTurn, VRCamState(_VRCamStateA, ST_SHOT), VRCamState(_VRCamStateA, ST_POSE2).a);
                        Color = lerp(BACK, Color, seen);
                    }
                    else
                    {
                        Color = BACK;
                    }
                    Color = lerp(under, Color, photo);
                }

                return float4(ToLinear(saturate(Color)) * _Brightness, 1.0);
            }
            ENDCG
        }
    }
}
