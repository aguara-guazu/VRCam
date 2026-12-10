// Simulated SteamVR to test VRCam Companion without a headset.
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
// The first two are counted from when the tab is created; the last one, from
// the connection. Everything is logged in `mock.log`, inside VRCAM_MOCK_DIR,
// together with the images the tab received (headerless RGBA).

#define OPENVR_API_EXPORTS
#define _CRT_SECURE_NO_WARNINGS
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
#define UI_HEIGHT 552.0f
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

static struct VR_IVRSystem_FnTable g_system = {
    .GetRecommendedRenderTargetSize = sys_render_size,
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
