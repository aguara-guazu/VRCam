// Nitro Cam, by aguara-guazu and contributors
// https://github.com/aguara-guazu/NitroCam
// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.
//
// Generated from companion/src/nominal.rs. Do not edit by hand.
// A test of the app (cargo test) checks that it matches.
#ifndef VRCAM_NOMINAL_INCLUDED
#define VRCAM_NOMINAL_INCLUDED

// Nominal exposure time by third-of-a-stop index (0 = 30 s ... 54 = 1/8000).
// Positive: seconds. Negative: denominator of the fraction (1/250 is stored as -250).
static const float VRCAM_SHUTTER_NOMINAL[55] = {
    30, 25, 20, 15, 13, 10, 8, 6, 5, 4, 3.2, 2.5, 2, 1.6, 1.3, 1, 0.8, 0.6, 0.5, 0.4, 0.3, -4, -5, -6, -8, -10, -13, -15, -20, -25, -30, -40, -50, -60, -80, -100, -125, -160, -200, -250, -320, -400, -500, -640, -800, -1000, -1250, -1600, -2000, -2500, -3200, -4000, -5000, -6400, -8000
};

// Nominal f-number by third-of-a-stop index (0 = f/1 ... 30 = f/32).
static const float VRCAM_FNUMBER_NOMINAL[31] = {
    1, 1.1, 1.2, 1.4, 1.6, 1.8, 2, 2.2, 2.5, 2.8, 3.2, 3.5, 4, 4.5, 5, 5.6, 6.3, 7.1, 8, 9, 10, 11, 13, 14, 16, 18, 20, 22, 25, 29, 32
};

// Nominal ISO by third-of-a-stop index (0 = 50, 3 = 100 ... 33 = 102400).
static const float VRCAM_ISO_NOMINAL[34] = {
    50, 64, 80, 100, 125, 160, 200, 250, 320, 400, 500, 640, 800, 1000, 1250, 1600, 2000, 2500, 3200, 4000, 5000, 6400, 8000, 10000, 12800, 16000, 20000, 25600, 32000, 40000, 51200, 64000, 80000, 102400
};

// Font of 3 x 5 pixels: 15 bits per character, top row first.
#define G_0 0
#define G_1 1
#define G_2 2
#define G_3 3
#define G_4 4
#define G_5 5
#define G_6 6
#define G_7 7
#define G_8 8
#define G_9 9
#define G_SLASH 10
#define G_DOT 11
#define G_SEC 12
#define G_F 13
#define G_I 14
#define G_S 15
#define G_O 16
#define G_P 17
#define G_A 18
#define G_M 19
#define G_PLUS 20
#define G_MINUS 21
#define G_C 22
#define G_R 23
#define G_W 24
#define G_SPACE 25
#define G_E 26
#define G_V 27
#define G_B 28
#define G_U 29
#define G_Y 30
#define G_L 31
#define G_K 32
#define G_N 33
#define G_D 34
#define G_T 35
static const uint VRCAM_FONT[36] = {
    31599, 11415, 29671, 29647, 23497, 31183, 31215, 29257, 31727, 31695, 4772, 2, 23040, 31140, 29847, 14478, 11114, 27556, 11245, 24557, 1488, 448, 14627, 27565, 23549, 0, 31143, 23402, 27566, 23407, 23186, 18727, 23469, 27501, 27502, 29842
};

#endif
