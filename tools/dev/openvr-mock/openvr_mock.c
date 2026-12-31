// Simulated SteamVR to test Nitro Cam Companion without a headset.
//
// It is compiled against the official header `openvr_capi.h` and builds the
// function tables by name. The app uses them by position: if a position or
// a signature does not match the header, the call lands in another function
// (or in the trap) and the test fails visibly. The events are built with the
// real `VREvent_t` structure, so how they are read is checked too.
//
// Script, in seconds (each point can be changed with an environment variable):
//   VRCAM_MOCK_CLICK_AT  (2)  the pointer presses "Read held photo" and then
//                             "Test haptics"
//   VRCAM_MOCK_FAIL_AT   (5)  SteamVR reports that it could not load the image
//   VRCAM_MOCK_QUIT_AT   (8)  SteamVR reports that it is closing
// VRCAM_MOCK_EYE (2016x2240) is the size the simulated headset renders per eye.
// The phone link asks for the poses while a phone is connected. The headset is
// where `vrcam-companion-cli phone-sim` says at every moment, so the two can be
// used together, and the right controller sways. With VRCAM_MOCK_PATH it goes
// where a file says instead: a line for each moment, with the seconds, the place
// and the turn as a quaternion (t x y z qx qy qz qw), in OpenVR's axes. It
// starts when the file appears, and again whenever another one takes its place.
// The first two are counted from when the tab is created; the last one, from
// the connection. Everything is logged in `mock.log`, inside VRCAM_MOCK_DIR,
// together with the images the tab received (headerless RGBA).

#define OPENVR_API_EXPORTS
#define _CRT_SECURE_NO_WARNINGS
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

// The OpenVR header defines this macro on its own.
#undef EXTERN_C
#include "openvr_capi.h"

#define MAIN_HANDLE 101
#define THUMBNAIL_HANDLE 102
#define DEVICE_LEFT 3
#define DEVICE_RIGHT 4

// Logical size of the interface and center of the buttons (companion/src/ui.rs).
#define UI_WIDTH 720.0f
#define UI_HEIGHT 636.0f
#define BUTTON_Y 364.0f
#define BUTTON_READ_X 447.0f
#define BUTTON_HAPTIC_X 621.0f

static FILE *g_log;
static char g_dir[MAX_PATH] = ".";
static ULONGLONG g_init_ms, g_panel_ms;
static double g_click_at = 2.0, g_fail_at = 5.0, g_quit_at = 8.0;
static float g_mouse_scale[2] = {1.0f, 1.0f};
static unsigned g_eye_width = 2016, g_eye_height = 2240;
static int g_panel_images, g_pulses;
static const char *g_path_file;

static void note(const char *format, ...) {
    if (!g_log) {
        return;
    }
    va_list args;
    va_start(args, format);
    fprintf(g_log, "%7.3f  ", (GetTickCount64() - g_init_ms) / 1000.0);
    vfprintf(g_log, format, args);
    fputc('\n', g_log);
    fflush(g_log);
    va_end(args);
}

static double seconds_since(ULONGLONG start) {
    return (GetTickCount64() - start) / 1000.0;
}

static void setting(const char *name, double *value) {
    const char *text = getenv(name);
    if (text && *text) {
        *value = atof(text);
    }
}

static void save(const char *name, const void *data, size_t size) {
    char path[MAX_PATH * 2];
    snprintf(path, sizeof path, "%s\\%s", g_dir, name);
    FILE *file = fopen(path, "wb");
    if (file) {
        fwrite(data, 1, size, file);
        fclose(file);
    }
}

static void trap(void) {
    note("ERROR: the app called a function it should not use");
    ExitProcess(3);
}

// The positions the app does not use lead to the trap.
static void fill(void *table, size_t size) {
    void **slots = (void **)table;
    for (size_t i = 0; i < size / sizeof(void *); i++) {
        if (!slots[i]) {
            slots[i] = (void *)trap;
        }
    }
}

// ---- IVRSystem ----

static TrackedDeviceIndex_t OPENVR_FNTABLE_CALLTYPE sys_index_for_role(ETrackedControllerRole role) {
    if (role == ETrackedControllerRole_TrackedControllerRole_LeftHand) {
        return DEVICE_LEFT;
    }
    if (role == ETrackedControllerRole_TrackedControllerRole_RightHand) {
        return DEVICE_RIGHT;
    }
    note("ERROR: GetTrackedDeviceIndexForControllerRole with role %d", (int)role);
    return k_unTrackedDeviceIndexInvalid;
}

// Only the right controller is on.
static bool OPENVR_FNTABLE_CALLTYPE sys_connected(TrackedDeviceIndex_t index) {
    return index == DEVICE_RIGHT;
}

static bool OPENVR_FNTABLE_CALLTYPE sys_poll(struct VREvent_t *event, uint32_t size) {
    static int size_checked, quit_sent;
    if (!size_checked) {
        size_checked = 1;
        note("PollNextEvent: the app uses events of %u bytes; the header says %u, with the data at byte %u%s", size,
             (unsigned)sizeof(struct VREvent_t), (unsigned)offsetof(struct VREvent_t, data),
             size == sizeof(struct VREvent_t) ? "" : "  <-- ERROR: does not match");
    }
    if (!quit_sent && g_quit_at >= 0 && seconds_since(g_init_ms) >= g_quit_at && size >= sizeof(struct VREvent_t)) {
        quit_sent = 1;
        memset(event, 0, sizeof *event);
        event->eventType = EVREventType_VREvent_Quit;
        note("PollNextEvent -> VREvent_Quit");
        return true;
    }
    return false;
}

static void OPENVR_FNTABLE_CALLTYPE sys_haptic(TrackedDeviceIndex_t index, uint32_t axis, unsigned short micros) {
    static ULONGLONG last;
    ULONGLONG now = GetTickCount64();
    g_pulses++;
    // Each haptic vibration is a burst of pulses: the first one of each is logged.
    if (now - last > 60) {
        note("TriggerHapticPulse: a burst starts on device %u (axis %u, %u µs)%s", index, axis, (unsigned)micros,
             index == DEVICE_RIGHT ? "" : "  <-- ERROR: that controller is not connected");
    }
    last = now;
}

// The app should not call it: it stays open when SteamVR closes.
static void OPENVR_FNTABLE_CALLTYPE sys_acknowledge_quit(void) {
    note("AcknowledgeQuit_Exiting  <-- ERROR: the app does not exit with SteamVR");
}

static void OPENVR_FNTABLE_CALLTYPE sys_render_size(uint32_t *width, uint32_t *height) {
    static int noted;
    *width = g_eye_width;
    *height = g_eye_height;
    // The app asks every few seconds: the first time is logged.
    if (!noted) {
        noted = 1;
        note("GetRecommendedRenderTargetSize -> %u x %u", g_eye_width, g_eye_height);
    }
}

// ---- Poses, which the phone link asks for ----

static ETrackedDeviceClass OPENVR_FNTABLE_CALLTYPE sys_class(TrackedDeviceIndex_t index) {
    return index == 0                                      ? ETrackedDeviceClass_TrackedDeviceClass_HMD
           : index == DEVICE_LEFT || index == DEVICE_RIGHT ? ETrackedDeviceClass_TrackedDeviceClass_Controller
                                                           : ETrackedDeviceClass_TrackedDeviceClass_Invalid;
}

// A turn around the vertical and a place, with OpenVR's axes.
static struct HmdMatrix34_t placed(double yaw, double x, double y, double z) {
    struct HmdMatrix34_t m = {{{(float)cos(yaw), 0, (float)sin(yaw), (float)x},
                               {0, 1, 0, (float)y},
                               {(float)-sin(yaw), 0, (float)cos(yaw), (float)z}}};
    return m;
}

// Seconds of the counter that every program shares.
static double exact_time(void) {
    LARGE_INTEGER count, frequency;
    QueryPerformanceCounter(&count);
    QueryPerformanceFrequency(&frequency);
    return (double)count.QuadPart / (double)frequency.QuadPart;
}

// The same as `idle` in companion/src/phone/sim.rs, with the same counter.
static struct HmdMatrix34_t headset(void) {
    double t = exact_time();
    double yaw = 8.0 * sin(t * 0.5) / 57.29577951308232, pitch = 4.0 * cos(t * 0.8) / 57.29577951308232;
    double cy = cos(yaw), sy = sin(yaw), cp = cos(pitch), sp = sin(pitch);
    struct HmdMatrix34_t m = {{{(float)cy, (float)(sy * sp), (float)(-sy * cp), (float)(0.03 * sin(t * 0.7))},
                               {0, (float)cp, (float)sp, (float)(1.62 + 0.01 * sin(t * 1.1))},
                               {(float)sy, (float)(-cy * sp), (float)(cy * cp), (float)(-0.02 * cos(t))}}};
    return m;
}

// Where the file of VRCAM_MOCK_PATH says the right controller is now.
static bool along_the_path(struct HmdMatrix34_t *pose) {
    static double (*rows)[8];
    static size_t count, at;
    static double start;
    static WIN32_FILE_ATTRIBUTE_DATA read, found;
    if (!g_path_file || !GetFileAttributesExA(g_path_file, GetFileExInfoStandard, &found)) {
        return false;
    }
    if (!rows || CompareFileTime(&found.ftLastWriteTime, &read.ftLastWriteTime) != 0) {
        FILE *file = fopen(g_path_file, "r");
        if (!file) {
            return false;
        }
        start = exact_time();
        read = found;
        count = at = 0;
        if (!rows) rows = calloc(200000, sizeof *rows);
        while (rows && count < 200000) {
            double *r = rows[count];
            if (fscanf(file, "%lf %lf %lf %lf %lf %lf %lf %lf", r, r + 1, r + 2, r + 3, r + 4, r + 5, r + 6, r + 7) != 8) break;
            count++;
        }
        fclose(file);
        note("The right controller follows a path of %u places", (unsigned)count);
    }
    if (count < 2) {
        return false;
    }
    double t = exact_time() - start;
    while (at + 2 < count && rows[at + 1][0] < t) at++;
    const double *a = rows[at], *b = rows[at + 1];
    double part = fmin(1.0, fmax(0.0, (t - a[0]) / fmax(1e-6, b[0] - a[0]))), v[8], size = 0.0;
    double side = a[4] * b[4] + a[5] * b[5] + a[6] * b[6] + a[7] * b[7] < 0.0 ? -1.0 : 1.0;
    for (int i = 1; i < 8; i++) v[i] = a[i] * (1.0 - part) + b[i] * part * (i < 4 ? 1.0 : side);
    for (int i = 4; i < 8; i++) size += v[i] * v[i];
    for (int i = 4; i < 8; i++) v[i] /= sqrt(size);
    double x = v[4], y = v[5], z = v[6], w = v[7];
    struct HmdMatrix34_t m = {
        {{(float)(1 - 2 * (y * y + z * z)), (float)(2 * (x * y - z * w)), (float)(2 * (x * z + y * w)), (float)v[1]},
         {(float)(2 * (x * y + z * w)), (float)(1 - 2 * (x * x + z * z)), (float)(2 * (y * z - x * w)), (float)v[2]},
         {(float)(2 * (x * z - y * w)), (float)(2 * (y * z + x * w)), (float)(1 - 2 * (x * x + y * y)), (float)v[3]}}};
    *pose = m;
    return true;
}

static void OPENVR_FNTABLE_CALLTYPE sys_poses(ETrackingUniverseOrigin origin, float ahead, struct TrackedDevicePose_t *poses,
                                              uint32_t count) {
    static int noted;
    double t = seconds_since(g_init_ms);
    if (!noted) {
        noted = 1;
        note("GetDeviceToAbsoluteTrackingPose: %u devices, universe %d, %.3f s ahead%s", count, (int)origin, ahead,
             origin == ETrackingUniverseOrigin_TrackingUniverseRawAndUncalibrated ? "" : "  <-- ERROR: the raw one was expected");
    }
    memset(poses, 0, count * sizeof *poses);
    for (uint32_t i = 0; i < count; i++) {
        if (i != 0 && i != DEVICE_RIGHT) {
            continue;
        }
        if (i == 0) {
            poses[i].mDeviceToAbsoluteTracking = headset();
        } else if (!along_the_path(&poses[i].mDeviceToAbsoluteTracking)) {
            poses[i].mDeviceToAbsoluteTracking = placed(0.6 * sin(t * 1.7), 0.25 + 0.1 * sin(t * 1.9), 1.0 + 0.1 * cos(t * 2.3), -0.3);
        }
        poses[i].eTrackingResult = ETrackingResult_TrackingResult_Running_OK;
        poses[i].bPoseIsValid = true;
        poses[i].bDeviceIsConnected = true;
    }
}

static struct HmdMatrix34_t OPENVR_FNTABLE_CALLTYPE sys_raw_to_standing(void) {
    return placed(0, 0, 0, 0);
}

static struct HmdMatrix34_t OPENVR_FNTABLE_CALLTYPE sys_eye(EVREye eye) {
    return placed(0, eye == EVREye_Eye_Left ? -0.032 : 0.032, 0, -0.015);
}

static struct VR_IVRSystem_FnTable g_system = {
    .GetRecommendedRenderTargetSize = sys_render_size,
    .GetEyeToHeadTransform = sys_eye,
    .GetDeviceToAbsoluteTrackingPose = sys_poses,
    .GetRawZeroPoseToStandingAbsoluteTrackingPose = sys_raw_to_standing,
    .GetTrackedDeviceClass = sys_class,
    .GetTrackedDeviceIndexForControllerRole = sys_index_for_role,
    .IsTrackedDeviceConnected = sys_connected,
    .PollNextEvent = sys_poll,
    .TriggerHapticPulse = sys_haptic,
    .AcknowledgeQuit_Exiting = sys_acknowledge_quit,
};

// ---- IVROverlay ----

static EVROverlayError OPENVR_FNTABLE_CALLTYPE ovr_create_dashboard(char *key, char *name, VROverlayHandle_t *main_handle,
                                                                    VROverlayHandle_t *thumbnail_handle) {
    *main_handle = MAIN_HANDLE;
    *thumbnail_handle = THUMBNAIL_HANDLE;
    g_panel_ms = GetTickCount64();
    note("CreateDashboardOverlay key=\"%s\" name=\"%s\"", key, name);
    return EVROverlayError_VROverlayError_None;
}

static EVROverlayError OPENVR_FNTABLE_CALLTYPE ovr_destroy(VROverlayHandle_t handle) {
    note("DestroyOverlay %llu", (unsigned long long)handle);
    return EVROverlayError_VROverlayError_None;
}

static char *OPENVR_FNTABLE_CALLTYPE ovr_error_name(EVROverlayError error) {
    (void)error;
    return "VROverlayError_Simulated";
}

static EVROverlayError OPENVR_FNTABLE_CALLTYPE ovr_width(VROverlayHandle_t handle, float meters) {
    note("SetOverlayWidthInMeters %llu: %.2f m", (unsigned long long)handle, meters);
    return EVROverlayError_VROverlayError_None;
}

static EVROverlayError OPENVR_FNTABLE_CALLTYPE ovr_input_method(VROverlayHandle_t handle, VROverlayInputMethod method) {
    note("SetOverlayInputMethod %llu: %d%s", (unsigned long long)handle, (int)method,
         method == VROverlayInputMethod_Mouse ? " (pointer)" : "  <-- ERROR: the pointer was expected");
    return EVROverlayError_VROverlayError_None;
}

static EVROverlayError OPENVR_FNTABLE_CALLTYPE ovr_mouse_scale(VROverlayHandle_t handle, struct HmdVector2_t *scale) {
    g_mouse_scale[0] = scale->v[0];
    g_mouse_scale[1] = scale->v[1];
    note("SetOverlayMouseScale %llu: %.0f x %.0f", (unsigned long long)handle, scale->v[0], scale->v[1]);
    return EVROverlayError_VROverlayError_None;
}

static EVROverlayError OPENVR_FNTABLE_CALLTYPE ovr_raw(VROverlayHandle_t handle, void *buffer, uint32_t width, uint32_t height,
                                                       uint32_t bytes_per_pixel) {
    static uint32_t last_width;
    char name[128];
    size_t size = (size_t)width * height * bytes_per_pixel;
    if (handle == THUMBNAIL_HANDLE) {
        snprintf(name, sizeof name, "icon-%ux%u.rgba", width, height);
        save(name, buffer, size);
        note("SetOverlayRaw icon: %u x %u, %u bytes per pixel", width, height, bytes_per_pixel);
        return EVROverlayError_VROverlayError_None;
    }
    g_panel_images++;
    if (width != last_width) {
        // The first image of each size is saved separately.
        last_width = width;
        snprintf(name, sizeof name, "tab-%ux%u-first.rgba", width, height);
        save(name, buffer, size);
        note("SetOverlayRaw tab: %u x %u, %u bytes per pixel (image %d)", width, height, bytes_per_pixel, g_panel_images);
    }
    snprintf(name, sizeof name, "tab-%ux%u-last.rgba", width, height);
    save(name, buffer, size);
    return EVROverlayError_VROverlayError_None;
}

// The tab becomes visible one second after it is created.
static bool OPENVR_FNTABLE_CALLTYPE ovr_is_active(VROverlayHandle_t handle) {
    return handle == MAIN_HANDLE && seconds_since(g_panel_ms) >= 1.0;
}

static void mouse(struct VREvent_t *event, uint32_t type, float x, const char *what) {
    event->eventType = type;
    // Pointer coordinates: in the requested scale and with the origin at the bottom left.
    event->data.mouse.x = x / UI_WIDTH * g_mouse_scale[0];
    event->data.mouse.y = (1.0f - BUTTON_Y / UI_HEIGHT) * g_mouse_scale[1];
    event->data.mouse.button = EVRMouseButton_VRMouseButton_Left;
    note("PollNextOverlayEvent -> %s at (%.1f, %.1f)", what, event->data.mouse.x, event->data.mouse.y);
}

static bool OPENVR_FNTABLE_CALLTYPE ovr_poll(VROverlayHandle_t handle, struct VREvent_t *event, uint32_t size) {
    static int step;
    double t = seconds_since(g_panel_ms);
    if (handle != MAIN_HANDLE || size < sizeof(struct VREvent_t) || g_click_at < 0) {
        return false;
    }
    memset(event, 0, sizeof *event);
    switch (step) {
    case 0:
        if (t < g_click_at) return false;
        mouse(event, EVREventType_VREvent_MouseMove, BUTTON_READ_X, "the pointer reaches \"Read held photo\"");
        break;
    case 1:
        mouse(event, EVREventType_VREvent_MouseButtonDown, BUTTON_READ_X, "presses");
        break;
    case 2:
        mouse(event, EVREventType_VREvent_MouseButtonUp, BUTTON_READ_X, "releases");
        break;
    case 3:
        if (t < g_click_at + 0.6) return false;
        mouse(event, EVREventType_VREvent_MouseMove, BUTTON_HAPTIC_X, "the pointer reaches \"Test haptics\"");
        break;
    case 4:
        mouse(event, EVREventType_VREvent_MouseButtonDown, BUTTON_HAPTIC_X, "presses");
        break;
    case 5:
        mouse(event, EVREventType_VREvent_MouseButtonUp, BUTTON_HAPTIC_X, "releases");
        break;
    case 6:
        if (t < g_click_at + 1.2) return false;
        event->eventType = EVREventType_VREvent_FocusLeave;
        note("PollNextOverlayEvent -> VREvent_FocusLeave");
        break;
    case 7:
        if (g_fail_at < 0 || t < g_fail_at) return false;
        event->eventType = EVREventType_VREvent_ImageFailed;
        note("PollNextOverlayEvent -> VREvent_ImageFailed");
        break;
    default:
        return false;
    }
    step++;
    return true;
}

static struct VR_IVROverlay_FnTable g_overlay = {
    .DestroyOverlay = ovr_destroy,
    .GetOverlayErrorNameFromEnum = ovr_error_name,
    .SetOverlayWidthInMeters = ovr_width,
    .PollNextOverlayEvent = ovr_poll,
    .SetOverlayInputMethod = ovr_input_method,
    .SetOverlayMouseScale = ovr_mouse_scale,
    .SetOverlayRaw = ovr_raw,
    .CreateDashboardOverlay = ovr_create_dashboard,
    .IsActiveDashboardOverlay = ovr_is_active,
};

// ---- Library entry point ----

S_API intptr_t VR_InitInternal(EVRInitError *error, EVRApplicationType type) {
    char path[MAX_PATH * 2];
    const char *dir = getenv("VRCAM_MOCK_DIR");
    if (dir && *dir) {
        snprintf(g_dir, sizeof g_dir, "%s", dir);
    }
    setting("VRCAM_MOCK_CLICK_AT", &g_click_at);
    setting("VRCAM_MOCK_FAIL_AT", &g_fail_at);
    setting("VRCAM_MOCK_QUIT_AT", &g_quit_at);
    g_path_file = getenv("VRCAM_MOCK_PATH");
    if (g_path_file && !*g_path_file) {
        g_path_file = NULL;
    }
    const char *eye = getenv("VRCAM_MOCK_EYE");
    if (eye && sscanf(eye, "%ux%u", &g_eye_width, &g_eye_height) != 2) {
        g_eye_width = 2016;
        g_eye_height = 2240;
    }
    snprintf(path, sizeof path, "%s\\mock.log", g_dir);
    g_log = fopen(path, "w");
    g_init_ms = GetTickCount64();
    fill(&g_system, sizeof g_system);
    fill(&g_overlay, sizeof g_overlay);
    note("VR_InitInternal: application type %d%s", (int)type,
         type == EVRApplicationType_VRApplication_Overlay      ? " (Overlay)"
         : type == EVRApplicationType_VRApplication_Background ? " (Background)"
                                                               : "  <-- ERROR: unexpected type");
    *error = EVRInitError_VRInitError_None;
    return 1;
}

S_API void VR_ShutdownInternal(void) {
    note("VR_ShutdownInternal: the tab received %d images and there were %d haptic pulses", g_panel_images, g_pulses);
    if (g_log) {
        fclose(g_log);
        g_log = NULL;
    }
}

S_API intptr_t VR_GetGenericInterface(const char *version, EVRInitError *error) {
    char wanted[128];
    *error = EVRInitError_VRInitError_None;
    // Only the versions of the header it was compiled with are served.
    snprintf(wanted, sizeof wanted, "FnTable:%s", IVRSystem_Version);
    if (strcmp(version, wanted) == 0) {
        note("VR_GetGenericInterface %s", version);
        return (intptr_t)&g_system;
    }
    snprintf(wanted, sizeof wanted, "FnTable:%s", IVROverlay_Version);
    if (strcmp(version, wanted) == 0) {
        note("VR_GetGenericInterface %s", version);
        return (intptr_t)&g_overlay;
    }
    note("ERROR: VR_GetGenericInterface %s: this header does not carry that version", version);
    *error = EVRInitError_VRInitError_Init_InterfaceNotFound;
    return 0;
}

S_API const char *VR_GetVRInitErrorAsEnglishDescription(EVRInitError error) {
    (void)error;
    return "simulated error";
}
