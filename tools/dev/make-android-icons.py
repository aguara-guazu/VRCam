"""Draws the icons of the Android app.

    python tools/dev/make-android-icons.py

Turns the files of Lucide in `icons/lucide` into the vector drawables Android
uses, `android/app/src/main/res/drawable/ic_*.xml`, and leaves their license
next to the app, which shows it. The icon of the app itself is drawn by hand in
`ic_launcher_*.xml`.
"""

import os
import re
import xml.etree.ElementTree as ET

# Name in the app: name in Lucide.
ICONS = {
    "alert": "triangle-alert",
    "back": "arrow-left",
    "center": "locate-fixed",
    "check": "check",
    "close": "x",
    "controller": "gamepad-2",
    "headset": "rectangle-goggles",
    "move": "move",
    "next": "chevron-right",
    "peaking": "highlighter",
    "phone": "smartphone",
    "save": "download",
    "scan": "scan-qr-code",
    "selfie": "user-round",
    "settings": "settings",
    "share": "share-2",
    "timer_off": "timer-off",
    "turn": "rotate-3d",
}

HEAD = """<!-- From Lucide (https://lucide.dev, ISC license), by tools/dev/make-android-icons.py. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp"
    android:height="24dp"
    android:viewportWidth="24"
    android:viewportHeight="24">
"""
PATH = """    <path
        android:pathData="{}"
        android:strokeColor="#FFFFFFFF"
        android:strokeWidth="2"
        android:strokeLineCap="round"
        android:strokeLineJoin="round" />
"""


def number(value):
    return f"{float(value):.4f}".rstrip("0").rstrip(".")


def spaced(data):
    """The same path with a space between all its numbers: Android does not take
    the flags of an arc glued to what follows."""
    out = []
    for command, body in re.findall(r"([MmLlHhVvCcSsQqTtAaZz])([^MmLlHhVvCcSsQqTtAaZz]*)", data):
        values = []
        rest = body
        while rest.strip(" ,\n\t"):
            rest = rest.lstrip(" ,\n\t")
            flag = command in "Aa" and len(values) % 7 in (3, 4)
            match = re.match(r"[01]" if flag else r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?", rest)
            if not match:
                raise ValueError(f"path not understood: {data}")
            values.append(number(match.group()))
            rest = rest[match.end():]
        out.append(command + " ".join(values))
    return "".join(out)


def ring(cx, cy, rx, ry):
    n = number
    return f"M{n(cx - rx)} {n(cy)}a{n(rx)} {n(ry)} 0 1 0 {n(2 * rx)} 0a{n(rx)} {n(ry)} 0 1 0 {n(-2 * rx)} 0"


def shape(element):
    kind = element.tag.split("}")[-1]
    at = lambda name, default=0.0: float(element.get(name, default))
    n = number
    if kind == "path":
        return spaced(element.get("d"))
    if kind == "line":
        return f"M{n(at('x1'))} {n(at('y1'))}L{n(at('x2'))} {n(at('y2'))}"
    if kind == "circle":
        return ring(at("cx"), at("cy"), at("r"), at("r"))
    if kind == "ellipse":
        return ring(at("cx"), at("cy"), at("rx"), at("ry"))
    if kind in ("polyline", "polygon"):
        points = [n(v) for v in re.findall(r"[-+]?[\d.]+", element.get("points"))]
        pairs = [f"{x} {y}" for x, y in zip(points[::2], points[1::2])]
        return "M" + "L".join(pairs) + ("Z" if kind == "polygon" else "")
    if kind == "rect":
        x, y, w, h = at("x"), at("y"), at("width"), at("height")
        r = min(at("rx", element.get("ry", 0)), w / 2, h / 2)
        if r == 0:
            return f"M{n(x)} {n(y)}h{n(w)}v{n(h)}h{n(-w)}Z"
        corner = lambda dx, dy: f"a{n(r)} {n(r)} 0 0 1 {n(dx)} {n(dy)}"
        return (
            f"M{n(x + r)} {n(y)}h{n(w - 2 * r)}{corner(r, r)}v{n(h - 2 * r)}{corner(-r, r)}"
            f"h{n(-(w - 2 * r))}{corner(-r, -r)}v{n(-(h - 2 * r))}{corner(r, -r)}Z"
        )
    raise ValueError(f"not understood: <{kind}>")


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    source = os.path.join(here, "icons", "lucide")
    target = os.path.join(here, "..", "..", "android", "app", "src", "main", "res")
    os.makedirs(os.path.join(target, "drawable"), exist_ok=True)
    os.makedirs(os.path.join(target, "raw"), exist_ok=True)
    for name, lucide in sorted(ICONS.items()):
        root = ET.parse(os.path.join(source, lucide + ".svg")).getroot()
        body = "".join(PATH.format(shape(element)) for element in root)
        with open(os.path.join(target, "drawable", f"ic_{name}.xml"), "w", encoding="utf-8", newline="\n") as handle:
            handle.write(HEAD + body + "</vector>\n")
    with open(os.path.join(source, "LICENSE"), encoding="utf-8") as handle:
        text = handle.read()
    with open(os.path.join(target, "raw", "license_lucide.txt"), "w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)
    print(f"{len(ICONS)} icons")


if __name__ == "__main__":
    main()
