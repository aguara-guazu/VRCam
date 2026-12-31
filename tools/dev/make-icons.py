"""Draws the icons of the phone: the ones of its screen and the ones of its menu.

Usage: python tools/dev/make-icons.py FONT.otf [--preview FILE.png]

Writes
  Assets/VRCam/Shaders/TEX-VRCam-Icons.png    the icons of the screen, in one texture
  Assets/VRCam/Shaders/VRCamIcons.cginc       which says where each one is
  Assets/VRCam/Icons/TEX-VRCam-Icon-NAME.png  the icons of the expression menu
  Assets/VRCam/Icons/LUCIDE-LICENSE.txt       the license of the icons of Lucide

One family for both places. Every icon is drawn on a grid of 24 units with a
line 2 units wide, round at its ends and at its corners. Most of them come
from Lucide (https://lucide.dev, ISC license; the files used are in
`tools/dev/icons/lucide` with their license). The ones Lucide does not have
(the mark of the phone, the tripod, the rotation lock, the exposure
compensation, the level) are drawn here the same way, and the
ones that are camera notation (P, A, S, M, ISO, AF-S, the seconds of the
self-timer, the megapixels) are set in the font of the screen.

To add an icon, give it a row in the table of `icons` and run this again.

The texture of the screen holds, for every icon, the distance to the edge of
its lines (a signed distance field), as TEX-VRCam-Labels.png does for the
texts, so the icons stay sharp at any size and the shader can make them a
little heavier where they are small.

In the menu, what is a thing is white and what is camera notation is amber,
the color the screen uses for the values.

The font of the menu is Aileron SemiBold, public domain (CC0 1.0),
https://dotcolon.net/font/aileron . It is not part of this project: download it
and give its path.

Needs Pillow with FreeType, and numpy.
"""
import hashlib
import math
import os
import re
import sys
import xml.etree.ElementTree as ET

import numpy as np
from PIL import Image, ImageDraw, ImageFont

GRID = 24.0           # side of the grid every icon is drawn on, in units
STROKE = 2.0          # width of the line
MARGIN = 4.0          # units kept around the grid in every drawing
PPU = 12              # pixels per unit while the distances are measured

# The texture of the screen.
CELL = 96             # side of the cell of an icon; its grid takes the middle 72
SPREAD = 8            # pixels of distance kept at each side of an edge
COLUMNS = 10
ATLAS = (1024, 512)

# The images of the menu. VRChat takes them up to 256 pixels.
MENU = 256
MENU_GRID = 204       # pixels the grid takes in the image
WHITE = (247, 247, 249)
AMBER = (255, 196, 46)

NL = chr(10)

# The sizes of the sensor and the seconds of the self-timer; they must match
# VRCamSpec.cs. The menu looks for the icon of each one by its number.
SENSORS = ((1620, 1080), (2160, 1440), (2700, 1800), (3240, 2160), (3840, 2560))
TIMER_SECONDS = (3, 5, 10, 20, 30)
# The distances of what is hidden near the lens, in centimeters (Spec.Near).
NEAR = (5, 10, 20)
NUMBER = re.compile(r"[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?")


# ---- Shapes -----------------------------------------------------------------
# A drawing is a list of parts. Each part gives lines (rows of points, closed
# or not), a filled dot (its center and its radius) or a text.

def arc_points(x0, y0, rx, ry, turn, large, sweep, x1, y1):
    """The points of an arc of an SVG path, without its first one."""
    if rx == 0.0 or ry == 0.0 or (x0 == x1 and y0 == y1):
        return [(x1, y1)]
    rx, ry = abs(rx), abs(ry)
    phi = math.radians(turn)
    cp, sp = math.cos(phi), math.sin(phi)
    dx, dy = (x0 - x1) / 2.0, (y0 - y1) / 2.0
    xp, yp = cp * dx + sp * dy, -sp * dx + cp * dy
    scale = xp * xp / (rx * rx) + yp * yp / (ry * ry)
    if scale > 1.0:
        rx, ry = rx * math.sqrt(scale), ry * math.sqrt(scale)
    top = rx * rx * ry * ry - rx * rx * yp * yp - ry * ry * xp * xp
    bottom = rx * rx * yp * yp + ry * ry * xp * xp
    k = math.sqrt(max(top / bottom, 0.0)) * (-1.0 if large == sweep else 1.0)
    cxp, cyp = k * rx * yp / ry, -k * ry * xp / rx
    cx, cy = cp * cxp - sp * cyp + (x0 + x1) / 2.0, sp * cxp + cp * cyp + (y0 + y1) / 2.0
    start = math.atan2((yp - cyp) / ry, (xp - cxp) / rx)
    end = math.atan2((-yp - cyp) / ry, (-xp - cxp) / rx)
    delta = end - start
    if sweep and delta < 0.0:
        delta += 2.0 * math.pi
    if not sweep and delta > 0.0:
        delta -= 2.0 * math.pi
    steps = max(4, int(math.ceil(abs(delta) / (math.pi / 32.0))))
    points = []
    for n in range(1, steps + 1):
        a = start + delta * n / steps
        x, y = rx * math.cos(a), ry * math.sin(a)
        points.append((cp * x - sp * y + cx, sp * x + cp * y + cy))
    points[-1] = (x1, y1)
    return points


def path_lines(d):
    """The lines of the `d` of an SVG path: a list of (points, closed)."""
    lines = []
    points = []
    at = [0]

    def skip():
        while at[0] < len(d) and d[at[0]] in " ,\t\r\n":
            at[0] += 1

    def number():
        skip()
        found = NUMBER.match(d, at[0])
        if not found:
            raise ValueError("number expected at %d in %r" % (at[0], d))
        at[0] = found.end()
        return float(found.group())

    def flag():
        skip()
        value = d[at[0]]
        at[0] += 1
        return value == "1"

    def more():
        skip()
        return at[0] < len(d) and not d[at[0]].isalpha()

    x = y = sx = sy = 0.0
    last = None           # the control point the smooth curves mirror
    command = None
    while True:
        skip()
        if at[0] >= len(d):
            break
        if d[at[0]].isalpha():
            command = d[at[0]]
            at[0] += 1
        elif command is None:
            raise ValueError("command expected in %r" % d)
        relative = command.islower()
        kind = command.upper()
        if kind == "Z":
            if points:
                lines.append((points, True))
            points = []
            x, y = sx, sy
            last = None
            continue
        if kind == "M":
            nx, ny = number(), number()
            if relative:
                nx, ny = x + nx, y + ny
            if points:
                lines.append((points, False))
            points = [(nx, ny)]
            x, y, sx, sy = nx, ny, nx, ny
            last = None
            # The pairs that follow a move are lines.
            command = "l" if relative else "L"
            continue
        if not points:
            points = [(x, y)]
        if kind == "L":
            nx, ny = number(), number()
            if relative:
                nx, ny = x + nx, y + ny
            points.append((nx, ny))
            x, y, last = nx, ny, None
        elif kind == "H":
            nx = number()
            x = x + nx if relative else nx
            points.append((x, y))
            last = None
        elif kind == "V":
            ny = number()
            y = y + ny if relative else ny
            points.append((x, y))
            last = None
        elif kind in "CS":
            if kind == "C":
                x1, y1 = number(), number()
                if relative:
                    x1, y1 = x + x1, y + y1
            else:
                x1, y1 = (2.0 * x - last[0], 2.0 * y - last[1]) if last and last[2] == "C" else (x, y)
            x2, y2, nx, ny = number(), number(), number(), number()
            if relative:
                x2, y2, nx, ny = x + x2, y + y2, x + nx, y + ny
            for n in range(1, 25):
                t = n / 24.0
                u = 1.0 - t
                points.append((u * u * u * x + 3 * u * u * t * x1 + 3 * u * t * t * x2 + t * t * t * nx,
                               u * u * u * y + 3 * u * u * t * y1 + 3 * u * t * t * y2 + t * t * t * ny))
            x, y, last = nx, ny, (x2, y2, "C")
        elif kind in "QT":
            if kind == "Q":
                x1, y1 = number(), number()
                if relative:
                    x1, y1 = x + x1, y + y1
            else:
                x1, y1 = (2.0 * x - last[0], 2.0 * y - last[1]) if last and last[2] == "Q" else (x, y)
            nx, ny = number(), number()
            if relative:
                nx, ny = x + nx, y + ny
            for n in range(1, 17):
                t = n / 16.0
                u = 1.0 - t
                points.append((u * u * x + 2 * u * t * x1 + t * t * nx, u * u * y + 2 * u * t * y1 + t * t * ny))
            x, y, last = nx, ny, (x1, y1, "Q")
        elif kind == "A":
            rx, ry, turn = number(), number(), number()
            large, sweep = flag(), flag()
            nx, ny = number(), number()
            if relative:
                nx, ny = x + nx, y + ny
            points.extend(arc_points(x, y, rx, ry, turn, large, sweep, nx, ny))
            x, y, last = nx, ny, None
        else:
            raise ValueError("command %r not understood in %r" % (command, d))
        if not more():
            command = None if kind == "Z" else command
    if points:
        lines.append((points, False))
    return lines


def circle_lines(cx, cy, rx, ry=None):
    ry = rx if ry is None else ry
    return [([(cx + rx * math.cos(2.0 * math.pi * n / 128.0), cy + ry * math.sin(2.0 * math.pi * n / 128.0)) for n in range(128)], True)]


def rect_lines(x, y, w, h, rx=0.0, ry=None):
    ry = rx if ry is None else ry
    rx, ry = min(rx, w / 2.0), min(ry, h / 2.0)
    if rx <= 0.0 or ry <= 0.0:
        return [([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], True)]
    d = "M%f %fH%fA%f %f 0 0 1 %f %fV%fA%f %f 0 0 1 %f %fH%fA%f %f 0 0 1 %f %fV%fA%f %f 0 0 1 %f %fZ" % (
        x + rx, y, x + w - rx, rx, ry, x + w, y + ry, y + h - ry, rx, ry, x + w - rx, y + h,
        x + rx, rx, ry, x, y + h - ry, y + ry, rx, ry, x + rx, y)
    return path_lines(d)


def svg_lines(path):
    """The lines of an icon file: every shape of it, drawn with its outline."""
    lines = []
    root = ET.parse(path).getroot()
    for node in root.iter():
        tag = node.tag.split("}")[-1]
        get = lambda name, default=0.0: float(node.get(name, default))
        if node.get("fill") not in (None, "none") and tag != "svg":
            raise ValueError("%s: a filled shape, which this tool does not draw" % path)
        if tag == "path":
            lines += path_lines(node.get("d"))
        elif tag == "circle":
            lines += circle_lines(get("cx"), get("cy"), get("r"))
        elif tag == "ellipse":
            lines += circle_lines(get("cx"), get("cy"), get("rx"), get("ry"))
        elif tag == "rect":
            rx = node.get("rx", node.get("ry", 0.0))
            ry = node.get("ry", rx)
            lines += rect_lines(get("x"), get("y"), get("width"), get("height"), float(rx), float(ry))
        elif tag == "line":
            lines.append(([(get("x1"), get("y1")), (get("x2"), get("y2"))], False))
        elif tag in ("polyline", "polygon"):
            values = [float(v) for v in NUMBER.findall(node.get("points"))]
            lines.append((list(zip(values[0::2], values[1::2])), tag == "polygon"))
        elif tag not in ("svg", "g", "title", "desc"):
            raise ValueError("%s: <%s> not understood" % (path, tag))
    return lines


LUCIDE = [None]       # folder of the Lucide files; `main` sets it


def L(name):
    """An icon of Lucide."""
    return ("lines", svg_lines(os.path.join(LUCIDE[0], name + ".svg")))


def P(d):
    """The lines of an SVG path."""
    return ("lines", path_lines(d))


def C(cx, cy, r):
    return ("lines", circle_lines(cx, cy, r))


def R(x, y, w, h, r=0.0):
    return ("lines", rect_lines(x, y, w, h, r))


def D(cx, cy, r):
    """A filled dot."""
    return ("dot", (cx, cy, r))


def T(text, cap, cx, cy, fit=None, heavier=0.0):
    """A text whose capital letters are `cap` units high, with its ink centered
    on `cx` and the middle of its capitals on `cy`. A text wider than `fit` is
    set smaller. `heavier` thickens it, in units, where it is small beside the
    lines."""
    return ("text", (text, cap, cx, cy, fit, heavier))


# ---- Distances --------------------------------------------------------------

def grid_points():
    side = int(round((GRID + 2.0 * MARGIN) * PPU))
    axis = (np.arange(side, dtype=np.float32) + 0.5) / PPU - MARGIN
    x, y = np.meshgrid(axis, axis)
    return side, x.ravel(), y.ravel()


def lines_distance(lines, px, py):
    """Distance from every point to the middle of the nearest line, in units."""
    first, second = [], []
    for points, closed in lines:
        if len(points) == 1:
            points = points * 2
        first += points[:-1]
        second += points[1:]
        if closed:
            first.append(points[-1])
            second.append(points[0])
    a = np.asarray(first, dtype=np.float32)
    b = np.asarray(second, dtype=np.float32)
    best = np.full(px.shape, 1.0e9, dtype=np.float32)
    for start in range(0, len(a), 16):
        ax, ay = a[start:start + 16, 0][None, :], a[start:start + 16, 1][None, :]
        dx, dy = b[start:start + 16, 0][None, :] - ax, b[start:start + 16, 1][None, :] - ay
        along = ((px[:, None] - ax) * dx + (py[:, None] - ay) * dy) / np.maximum(dx * dx + dy * dy, 1.0e-12)
        along = np.clip(along, 0.0, 1.0)
        ex, ey = px[:, None] - (ax + along * dx), py[:, None] - (ay + along * dy)
        best = np.minimum(best, (ex * ex + ey * ey).min(axis=1))
    return np.sqrt(best)


def distances(inside, reach):
    """Distance from every pixel to the nearest pixel of `inside`, up to `reach`."""
    height, width = inside.shape
    far = float(reach * reach * 4)
    # Along each row first, then down each column: exact inside the window.
    row = np.full((height, width), far, dtype=np.float32)
    for dx in range(-reach, reach + 1):
        shifted = np.zeros_like(inside)
        if dx >= 0:
            shifted[:, dx:] = inside[:, :width - dx]
        else:
            shifted[:, :dx] = inside[:, -dx:]
        row = np.where(shifted, np.minimum(row, float(dx * dx)), row)
    best = np.full((height, width), far, dtype=np.float32)
    for dy in range(-reach, reach + 1):
        shifted = np.full((height, width), far, dtype=np.float32)
        if dy >= 0:
            shifted[dy:, :] = row[:height - dy, :]
        else:
            shifted[:dy, :] = row[-dy:, :]
        best = np.minimum(best, shifted + float(dy * dy))
    return np.sqrt(best)


class Font:
    def __init__(self, path):
        self.path = path
        self.sizes = {}
        box = self.at(1000).getbbox("H", anchor="ls")
        self.cap = (box[3] - box[1]) / 1000.0     # height of a capital letter, for a size of 1

    def at(self, size):
        if size not in self.sizes:
            self.sizes[size] = ImageFont.truetype(self.path, size)
        return self.sizes[size]


def text_distance(font, spec, side):
    """Signed distance to the edge of a text, in units: negative inside."""
    text, cap, cx, cy, fit, heavier = spec
    over = 2                                       # drawn this many times larger than the grid of points
    scale = PPU * over
    size = int(round(cap * scale / font.cap))
    face = font.at(size)
    box = face.getbbox(text, anchor="ls")
    if fit is not None and box[2] - box[0] > fit * scale:
        size = int(size * fit * scale / (box[2] - box[0]))
        face = font.at(size)
        box = face.getbbox(text, anchor="ls")
        cap = size * font.cap / scale
    image = Image.new("L", (side * over, side * over), 0)
    x = (cx + MARGIN) * scale - (box[0] + box[2]) / 2.0
    y = (cy + MARGIN + cap / 2.0) * scale
    ImageDraw.Draw(image).text((x, y), text, font=face, fill=255, anchor="ls")
    ink = np.asarray(image) >= 128
    reach = int(math.ceil((SPREAD * GRID / (CELL - 2.0 * SPREAD * 1.5) + 1.0) * scale))
    signed = np.where(ink, 0.5 - distances(~ink, reach), distances(ink, reach) - 0.5)
    signed = signed.reshape(side, over, side, over).mean(axis=(1, 3)) / scale
    return signed.ravel() - heavier


def layer_distance(parts, font, side, px, py):
    """Signed distance to the edge of the ink of some parts, in units."""
    best = np.full(px.shape, 1.0e9, dtype=np.float32)
    lines = []
    for kind, what in parts:
        if kind == "lines":
            lines += what
        elif kind == "dot":
            best = np.minimum(best, np.hypot(px - what[0], py - what[1]) - what[2])
        else:
            best = np.minimum(best, text_distance(font, what, side))
    if lines:
        best = np.minimum(best, lines_distance(lines, px, py) - STROKE / 2.0)
    return best


def sample(field, side, size, grid_pixels):
    """The distances seen as an image of `size` pixels whose grid takes `grid_pixels`."""
    scale = grid_pixels / GRID
    edge = (size - grid_pixels) / 2.0
    units = (np.arange(size, dtype=np.float32) + 0.5 - edge) / scale
    at = np.clip((units + MARGIN) * PPU - 0.5, 0.0, side - 1.001)
    low = at.astype(np.int32)
    part = at - low
    grid = field.reshape(side, side)
    rows = grid[low, :] * (1.0 - part)[:, None] + grid[low + 1, :] * part[:, None]
    return (rows[:, low] * (1.0 - part)[None, :] + rows[:, low + 1] * part[None, :]) * scale


# ---- The icons --------------------------------------------------------------
# name, what is a thing (white in the menu), what is camera notation (amber in
# the menu), and where it is used: on the screen, in the menu or in both.
# The names differ in more than their capitals: they become file names.

SCREEN, MENU_ONLY, BOTH = "screen", "menu", "both"


def icons():
    watch = [P("M10 2h4"), C(12, 14, 8)]
    megapixels = T("MP", 4.4, 12, 18.2, 20.0, 0.12)
    table = [
        # The phone itself: the three lenses of its back, and its lamp.
        ("Mark", [R(3, 3, 18, 18, 5.5), C(8.5, 8.3, 2), C(8.5, 15.7, 2), C(15.6, 12, 2)], [D(15.8, 6.4, 1.1)], BOTH),
        # The buttons of the screen: the same ones, from the same files, as
        # the app for phones (android/app/src/main/res/drawable).
        ("Selfie", [L("user-round")], [], BOTH),
        ("Close", [L("x")], [], SCREEN),
        ("Back", [L("arrow-left")], [], SCREEN),
        ("Save", [L("download")], [], SCREEN),
        ("Share", [L("share-2")], [], SCREEN),
        ("Move", [L("move")], [], SCREEN),
        ("Center", [L("locate-fixed")], [], SCREEN),
        # The camera.
        ("Focus", [L("focus")], [], MENU_ONLY),
        ("Spot", [L("crosshair")], [], MENU_ONLY),
        ("Peaking", [L("highlighter")], [], BOTH),
        ("Timer", [L("timer")], [], MENU_ONLY),
        ("TimerOff", [L("timer-off")], [], BOTH),
        ("Zoom", [L("zoom-in")], [], MENU_ONLY),
        ("Shutter", [L("gauge")], [], MENU_ONLY),
        ("Aperture", [L("aperture")], [], MENU_ONLY),
        ("Exposure", [R(3, 3, 18, 18, 2), P("M19.5 4.5 4.5 19.5"), P("M6 8.5h5"), P("M8.5 6v5"), P("M13 15.5h5")], [], MENU_ONLY),
        ("Distance", [L("ruler")], [], MENU_ONLY),
        ("Light", [L("sun")], [], MENU_ONLY),
        ("Grid", [L("grid-3x3")], [], MENU_ONLY),
        # The horizon across the screen.
        ("Level", [C(12, 12, 10), P("M6 12h3"), P("M15 12h3"), P("M11 12h2")], [], MENU_ONLY),
        # The hand shakes; the camera goes straight.
        ("Steady", [P("M2 7.5c1.7-3.4 3.3-3.4 5 0s3.3 3.4 5 0 3.3-3.4 5 0 3.3 3.4 5 0"), P("M2 17h20")], [], MENU_ONLY),
        ("Shoot", [L("camera")], [], MENU_ONLY),
        ("Pasm", [], [T("P", 7.4, 7.1, 6.9, None, 0.12), T("A", 7.4, 16.9, 6.9, None, 0.12), T("S", 7.4, 7.1, 17.1, None, 0.12), T("M", 7.4, 16.9, 17.1, None, 0.12)], MENU_ONLY),
        # The phone.
        ("Tripod", [R(8, 3, 8, 5.5, 1.5), P("M12 8.5V21"), P("M12 12.5 6 21"), P("M12 12.5 18 21")], [], MENU_ONLY),
        ("Pin", [L("pin")], [], MENU_ONLY),
        ("GripHold", [L("grab")], [], MENU_ONLY),
        ("GripFree", [L("rotate-3d")], [], MENU_ONLY),
        ("TurnLock", [L("rotate-cw"), R(8.5, 11.5, 7, 5.5, 1.2), P("M10 11.5V10a2 2 0 0 1 4 0v1.5")], [], MENU_ONLY),
        ("LeftHand", [L("hand")], [], MENU_ONLY),
        ("Silent", [L("volume-x")], [], MENU_ONLY),
        ("Sensor", [L("cpu")], [], MENU_ONLY),
        ("Monitor", [L("monitor")], [], MENU_ONLY),
        ("VrcCamera", [L("video")], [], MENU_ONLY),
        ("Settings", [L("settings")], [], BOTH),
        # The screen.
        ("Interface", [L("smartphone")], [], MENU_ONLY),
        # A phone lying down, with the button that shoots at its left.
        ("ShutterLeft", [R(2, 6, 20, 12, 2.5)], [D(7, 12, 2.4)], MENU_ONLY),
        # A real phone in the place of the prop.
        ("Phone", [R(4, 2, 10, 20, 2), P("M9 18h.01"), P("M17.5 8.8a5 5 0 0 1 0 6.4"), P("M20.2 6.2a9 9 0 0 1 0 11.6")], [], MENU_ONLY),
        ("Touch", [L("pointer")], [], MENU_ONLY),
        ("Language", [L("languages")], [], MENU_ONLY),
        ("Credits", [L("info")], [], MENU_ONLY),
        ("Power", [L("power")], [], MENU_ONLY),
        # Camera notation, for the menu.
        ("ModeP", [], [T("P", 14.0, 12.4, 12, None, 0.1)], MENU_ONLY),
        ("ModeA", [], [T("A", 14.0, 12, 12, None, 0.1)], MENU_ONLY),
        ("ModeS", [], [T("S", 14.0, 12, 12, None, 0.1)], MENU_ONLY),
        ("ModeM", [], [T("M", 14.0, 12, 12, None, 0.1)], MENU_ONLY),
        ("Iso", [], [T("ISO", 8.6, 12, 12, 20.0, 0.14)], MENU_ONLY),
        ("IsoAuto", [T("AUTO", 4.4, 12, 18.2, 20.0, 0.12)], [T("ISO", 8.0, 12, 8.4, 20.0, 0.14)], MENU_ONLY),
        ("AfS", [L("scan")], [T("AF-S", 5.0, 12, 12, 13.6, 0.12)], MENU_ONLY),
        ("AfC", [L("scan")], [T("AF-C", 5.0, 12, 12, 13.6, 0.12)], MENU_ONLY),
        ("Mf", [L("scan")], [T("MF", 5.6, 12, 12, 13.6, 0.1)], MENU_ONLY),
    ]
    # What is closer to the lens than a line is hidden, and how far the line is.
    lens = [P("M7 7.5a6 6 0 0 1 0 9")]
    table.append(("Near", lens + [P("M13 3v2.5"), P("M13 9v2"), P("M13 14v2"), P("M13 18.5V21")], [D(18.5, 12, 2.4)], MENU_ONLY))
    centimeters = T("CM", 4.4, 12, 18.2, 20.0, 0.12)
    table.append(("NearOff", [P("M2.5 12c2.2-4.2 5.5-6.3 9.5-6.3s7.3 2.1 9.5 6.3c-2.2 4.2-5.5 6.3-9.5 6.3S4.7 16.2 2.5 12z"), C(12, 12, 2.8)], [], MENU_ONLY))
    for reach in NEAR:
        table.append(("Near%d" % reach, [centimeters], [T(str(reach), 8.4, 12, 8.4, 20.4, 0.12)], MENU_ONLY))
    for seconds in TIMER_SECONDS:
        table.append(("Timer%d" % seconds, watch, [T(str(seconds), 6.6, 12, 14, 10.4, 0.12)], MENU_ONLY))
    table.append(("SensorAuto", [megapixels], [T("AUTO", 6.2, 12, 8.6, 20.4, 0.12)], MENU_ONLY))
    for width, height in SENSORS:
        # Its megapixels, to the tenth: 3.1 MP is "Sensor31".
        tenths = int(round(width * height / 1.0e5))
        table.append(("Sensor%d" % tenths, [megapixels], [T("%d.%d" % (tenths // 10, tenths % 10), 8.4, 12, 8.4, 20.4, 0.12)], MENU_ONLY))
    names = [row[0].lower() for row in table]
    if len(set(names)) != len(names):
        sys.exit("Two icons have the same name.")
    return table


def identify(path, settings=""):
    """Gives a new file its Unity identifier: its `.meta`. The identifier comes
    from the name, so it is the same wherever the project is copied, and a
    file that already has one keeps it.

    `settings` is the rest of the `.meta` of an image: how it is imported.
    An image needs it: with the identifier alone Unity imports it as a cube
    map. The generator of the prop sets it again when it builds the prop."""
    meta = path + ".meta"
    guid = None
    if os.path.exists(meta):
        with open(meta, encoding="utf-8") as handle:
            text = handle.read()
        if not settings or "TextureImporter:" in text:
            return
        guid = re.search("^guid: ([0-9a-f]+)", text, re.MULTILINE).group(1)
    if guid is None:
        guid = hashlib.md5(("VRCam " + os.path.basename(path)).encode("utf-8")).hexdigest()
    lines = ["fileFormatVersion: 2", "guid: " + guid]
    if os.path.isdir(path):
        lines.append("folderAsset: yes")
    with open(meta, "w", encoding="utf-8", newline=NL) as handle:
        handle.write(NL.join(lines) + NL + settings)


def import_settings(shaders):
    """How Unity imports the images: the texture of the screen as the one of
    its texts, whose `.meta` Unity wrote, and the images of the menu the same
    with what VRChat asks of them (colors, transparency, up to 256 pixels,
    compressed)."""
    with open(os.path.join(shaders, "TEX-VRCam-Labels.png.meta"), encoding="utf-8") as handle:
        text = handle.read()
    field = text[text.index("TextureImporter:"):]
    menu = field
    for old, new in (
            ("    enableMipMap: 0", "    enableMipMap: 1"),
            ("    sRGBTexture: 0", "    sRGBTexture: 1"),
            ("  alphaUsage: 2", "  alphaUsage: 1"),
            ("  alphaIsTransparency: 0", "  alphaIsTransparency: 1"),
            ("  textureType: 10", "  textureType: 0"),
            ("    buildTarget: DefaultTexturePlatform" + NL + "    maxTextureSize: 2048", "    buildTarget: DefaultTexturePlatform" + NL + "    maxTextureSize: %d" % MENU),
            ("    textureFormat: -1" + NL + "    textureCompression: 0", "    textureFormat: -1" + NL + "    textureCompression: 1")):
        if menu.count(old) != 1:
            sys.exit("TEX-VRCam-Labels.png.meta is not as expected: " + old.strip())
        menu = menu.replace(old, new)
    return field, menu


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    args = sys.argv[1:]
    preview = None
    if "--preview" in args:
        at = args.index("--preview")
        preview = args[at + 1]
        del args[at:at + 2]
    here = os.path.dirname(os.path.abspath(__file__))
    LUCIDE[0] = os.path.join(here, "icons", "lucide")
    if len(args) != 1:
        sys.exit(__doc__)
    assets = os.path.join(os.path.dirname(os.path.dirname(here)), "Assets", "VRCam")
    shaders = os.path.join(assets, "Shaders")
    folder = os.path.join(assets, "Icons")
    os.makedirs(folder, exist_ok=True)

    field_settings, menu_settings = import_settings(shaders)
    font = Font(args[0])
    side, px, py = grid_points()
    table = icons()
    on_screen = [name for name, _, _, where in table if where != MENU_ONLY]
    in_menu = [name for name, _, _, where in table if where != SCREEN]
    if len(on_screen) > COLUMNS * (ATLAS[1] // CELL):
        sys.exit("The icons of the screen do not fit in the texture.")

    atlas = np.zeros((ATLAS[1], ATLAS[0]), dtype=np.float32)
    shown = []
    for name, things, notation, where in table:
        thing = layer_distance(things, font, side, px, py)
        note = layer_distance(notation, font, side, px, py)
        if where != MENU_ONLY:
            # One channel: the whole icon, 0.5 on its edge and more inside.
            index = on_screen.index(name)
            both = sample(np.minimum(thing, note), side, CELL, CELL - 2.0 * SPREAD * 1.5)
            x, y = (index % COLUMNS) * CELL, (index // COLUMNS) * CELL
            atlas[y:y + CELL, x:x + CELL] = np.clip(0.5 - both / (2.0 * SPREAD), 0.0, 1.0)
        # The image of the menu: the notation over the things.
        white = np.clip(0.5 - sample(thing, side, MENU, MENU_GRID), 0.0, 1.0)
        amber = np.clip(0.5 - sample(note, side, MENU, MENU_GRID), 0.0, 1.0)
        alpha = 1.0 - (1.0 - white) * (1.0 - amber)
        image = np.zeros((MENU, MENU, 4), dtype=np.float32)
        weight = np.where(alpha > 0.0, amber / np.maximum(alpha, 1.0e-6), 0.0 if things else 1.0)
        for channel in range(3):
            image[:, :, channel] = WHITE[channel] + (AMBER[channel] - WHITE[channel]) * weight
        image[:, :, 3] = alpha * 255.0
        picture = Image.fromarray(np.round(image).astype(np.uint8), "RGBA")
        if where != SCREEN:
            target = os.path.join(folder, "TEX-VRCam-Icon-%s.png" % name)
            picture.save(target)
            identify(target, menu_settings)
        shown.append((name, picture))

    # The image of an icon the menu no longer has goes away, with its `.meta`.
    for stale in sorted(os.listdir(folder)):
        found = re.match("TEX-VRCam-Icon-(.+)[.]png([.]meta)?$", stale)
        if found and found.group(1) not in in_menu:
            os.remove(os.path.join(folder, stale))

    Image.fromarray(np.round(atlas * 255.0).astype(np.uint8), "L").save(os.path.join(shaders, "TEX-VRCam-Icons.png"))
    identify(os.path.join(shaders, "TEX-VRCam-Icons.png"), field_settings)
    identify(folder)
    # The license of Lucide travels with its icons.
    with open(os.path.join(LUCIDE[0], "LICENSE"), encoding="utf-8") as handle:
        notice = handle.read()
    with open(os.path.join(folder, "LUCIDE-LICENSE.txt"), "w", encoding="utf-8", newline=NL) as handle:
        handle.write(notice)
    identify(os.path.join(folder, "LUCIDE-LICENSE.txt"))

    lines = [
        "// Nitro Cam, by aguara-guazu and contributors",
        "// https://github.com/aguara-guazu/NitroCam",
        "// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.",
        "//",
        "// Generated by tools/dev/make-icons.py. Do not edit by hand.",
        "//",
        "// Where each icon of the screen is in TEX-VRCam-Icons.png. The texture",
        "// holds the distance to the edge of the lines of the icon: 0.5 on the",
        "// edge, more inside. Most of the icons are from Lucide (https://lucide.dev,",
        "// ISC license); see tools/dev/make-icons.py.",
        "#ifndef VRCAM_ICONS_INCLUDED",
        "#define VRCAM_ICONS_INCLUDED",
        "",
        "#define VRCAM_ICONS_SIZE float2(%.1f, %.1f)   // the texture" % ATLAS,
        "#define VRCAM_ICONS_CELL %.1f                  // side of the cell of an icon" % CELL,
        "#define VRCAM_ICONS_GRID %.1f                  // side of the icon inside its cell" % (CELL - 2.0 * SPREAD * 1.5),
        "#define VRCAM_ICONS_SPREAD %.1f                 // pixels of distance kept at each side of an edge" % SPREAD,
        "#define VRCAM_ICONS_COLUMNS %.1f               // cells in a row, the first row at the top" % COLUMNS,
        "",
    ]
    for index, name in enumerate(on_screen):
        lines.append("#define I_%s %d" % (re.sub(r"(?<!^)(?=[A-Z])", "_", name).upper(), index))
    lines.append("#define I_COUNT %d" % len(on_screen))
    lines.append("")
    lines.append("#endif")
    with open(os.path.join(shaders, "VRCamIcons.cginc"), "w", encoding="utf-8", newline=NL) as handle:
        handle.write(NL.join(lines) + NL)
    identify(os.path.join(shaders, "VRCamIcons.cginc"))

    if preview:
        # Every icon as the menu shows it, and small, as the screen does.
        columns = 10
        rows = -(-len(shown) // columns)
        sheet = Image.new("RGBA", (columns * 112, rows * 136), (17, 22, 26, 255))
        draw = ImageDraw.Draw(sheet)
        for index, (name, picture) in enumerate(shown):
            x, y = (index % columns) * 112, (index // columns) * 136
            sheet.alpha_composite(picture.resize((88, 88), Image.LANCZOS), (x + 12, y + 6))
            sheet.alpha_composite(picture.resize((28, 28), Image.LANCZOS), (x + 6, y + 98))
            draw.text((x + 40, y + 106), name, fill=(150, 156, 164, 255))
        sheet.save(preview)
    print("%d icons: %d on the screen (%d places in the texture), %d in the menu." % (len(table), len(on_screen), COLUMNS * (ATLAS[1] // CELL), len(in_menu)))


if __name__ == "__main__":
    main()
