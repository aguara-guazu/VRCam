"""Pictures of a window of another program, taken with the Win32 API.

PrintWindow asks the window to draw itself into a bitmap, so it works with the
window covered by others. Where a program answers with a black image, the
picture is copied from the screen instead, which needs the window in view.
"""

from __future__ import annotations

import ctypes
from ctypes import wintypes

import psutil
from PIL import Image

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)

PW_CLIENTONLY = 0x1
PW_RENDERFULLCONTENT = 0x2
SRCCOPY = 0x00CC0020
DIB_RGB_COLORS = 0
BI_RGB = 0

WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)


class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [
        ("biSize", wintypes.DWORD),
        ("biWidth", wintypes.LONG),
        ("biHeight", wintypes.LONG),
        ("biPlanes", wintypes.WORD),
        ("biBitCount", wintypes.WORD),
        ("biCompression", wintypes.DWORD),
        ("biSizeImage", wintypes.DWORD),
        ("biXPelsPerMeter", wintypes.LONG),
        ("biYPelsPerMeter", wintypes.LONG),
        ("biClrUsed", wintypes.DWORD),
        ("biClrImportant", wintypes.DWORD),
    ]


for function, restype, argtypes in [
    (user32.EnumWindows, wintypes.BOOL, [WNDENUMPROC, wintypes.LPARAM]),
    (user32.IsWindowVisible, wintypes.BOOL, [wintypes.HWND]),
    (user32.IsIconic, wintypes.BOOL, [wintypes.HWND]),
    (user32.GetWindowThreadProcessId, wintypes.DWORD, [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]),
    (user32.GetWindowTextW, ctypes.c_int, [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]),
    (user32.GetClientRect, wintypes.BOOL, [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]),
    (user32.ClientToScreen, wintypes.BOOL, [wintypes.HWND, ctypes.POINTER(wintypes.POINT)]),
    (user32.GetDC, wintypes.HDC, [wintypes.HWND]),
    (user32.ReleaseDC, ctypes.c_int, [wintypes.HWND, wintypes.HDC]),
    (user32.PrintWindow, wintypes.BOOL, [wintypes.HWND, wintypes.HDC, wintypes.UINT]),
    (user32.PostMessageW, wintypes.BOOL, [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]),
    (gdi32.CreateCompatibleDC, wintypes.HDC, [wintypes.HDC]),
    (gdi32.CreateCompatibleBitmap, wintypes.HBITMAP, [wintypes.HDC, ctypes.c_int, ctypes.c_int]),
    (gdi32.SelectObject, wintypes.HGDIOBJ, [wintypes.HDC, wintypes.HGDIOBJ]),
    (gdi32.DeleteObject, wintypes.BOOL, [wintypes.HGDIOBJ]),
    (gdi32.DeleteDC, wintypes.BOOL, [wintypes.HDC]),
    (gdi32.BitBlt, wintypes.BOOL, [wintypes.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.HDC, ctypes.c_int, ctypes.c_int, wintypes.DWORD]),
    (gdi32.GetDIBits, ctypes.c_int, [wintypes.HDC, wintypes.HBITMAP, wintypes.UINT, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p, wintypes.UINT]),
]:
    function.restype = restype
    function.argtypes = argtypes

# Sizes in real pixels on a scaled display. Fails harmlessly if already set.
try:
    user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
except (AttributeError, OSError):
    pass


class CaptureError(RuntimeError):
    pass


def windows_of(process_names: set[str]) -> list[dict]:
    """The visible top-level windows of the programs with those names, largest first."""
    wanted = {name.lower() for name in process_names}
    pids = {p.pid: (p.info["name"] or "") for p in psutil.process_iter(["name"]) if (p.info["name"] or "").lower() in wanted}
    found: list[dict] = []

    def visit(hwnd, _):
        if not user32.IsWindowVisible(hwnd):
            return True
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value not in pids:
            return True
        title = ctypes.create_unicode_buffer(256)
        user32.GetWindowTextW(hwnd, title, 256)
        rect = wintypes.RECT()
        user32.GetClientRect(hwnd, ctypes.byref(rect))
        found.append(
            {
                "hwnd": int(hwnd),
                "pid": pid.value,
                "process": pids[pid.value],
                "title": title.value,
                "width": rect.right - rect.left,
                "height": rect.bottom - rect.top,
                "minimized": bool(user32.IsIconic(hwnd)),
            }
        )
        return True

    user32.EnumWindows(WNDENUMPROC(visit), 0)
    found.sort(key=lambda w: w["width"] * w["height"], reverse=True)
    return found


def _grab(hwnd: int, width: int, height: int, from_screen: bool) -> Image.Image:
    window_dc = user32.GetDC(None if from_screen else hwnd)
    memory_dc = gdi32.CreateCompatibleDC(window_dc)
    bitmap = gdi32.CreateCompatibleBitmap(window_dc, width, height)
    previous = gdi32.SelectObject(memory_dc, bitmap)
    try:
        if from_screen:
            corner = wintypes.POINT(0, 0)
            user32.ClientToScreen(hwnd, ctypes.byref(corner))
            ok = gdi32.BitBlt(memory_dc, 0, 0, width, height, window_dc, corner.x, corner.y, SRCCOPY)
        else:
            ok = user32.PrintWindow(hwnd, memory_dc, PW_CLIENTONLY | PW_RENDERFULLCONTENT)
        if not ok:
            raise CaptureError("Windows could not copy the window")

        header = BITMAPINFOHEADER()
        header.biSize = ctypes.sizeof(BITMAPINFOHEADER)
        header.biWidth = width
        header.biHeight = -height  # top-down rows
        header.biPlanes = 1
        header.biBitCount = 32
        header.biCompression = BI_RGB
        pixels = ctypes.create_string_buffer(width * height * 4)
        # The bitmap must not be selected into a DC while GetDIBits reads it.
        gdi32.SelectObject(memory_dc, previous)
        rows = gdi32.GetDIBits(memory_dc, bitmap, 0, height, pixels, ctypes.byref(header), DIB_RGB_COLORS)
        if rows != height:
            raise CaptureError("Windows did not return the pixels of the window")
        return Image.frombuffer("RGB", (width, height), pixels, "raw", "BGRX", 0, 1).copy()
    finally:
        gdi32.SelectObject(memory_dc, previous)
        gdi32.DeleteObject(bitmap)
        gdi32.DeleteDC(memory_dc)
        user32.ReleaseDC(None if from_screen else hwnd, window_dc)


def capture_window(hwnd: int) -> tuple[Image.Image, str]:
    """The client area of a window and how it was taken ('window' or 'screen')."""
    if user32.IsIconic(hwnd):
        raise CaptureError("the window is minimized: a minimized window draws nothing")
    rect = wintypes.RECT()
    if not user32.GetClientRect(hwnd, ctypes.byref(rect)):
        raise CaptureError("the window no longer exists")
    width, height = rect.right - rect.left, rect.bottom - rect.top
    if width <= 0 or height <= 0:
        raise CaptureError("the window has no area")

    image = _grab(hwnd, width, height, from_screen=False)
    if image.getbbox() is not None:
        return image, "window"
    # All black: this program does not draw for PrintWindow.
    image = _grab(hwnd, width, height, from_screen=True)
    return image, "screen"


def close_window(hwnd: int) -> None:
    """Asks a window to close, as its X button does."""
    WM_CLOSE = 0x0010
    user32.PostMessageW(hwnd, WM_CLOSE, 0, 0)
