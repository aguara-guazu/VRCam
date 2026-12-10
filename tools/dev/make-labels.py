"""Draws the texts of the screen of the phone into one texture.

Usage: python tools/dev/make-labels.py FONT.otf [--preview FILE.png]

Writes `Assets/VRCam/Shaders/TEX-VRCam-Labels.png` and
`Assets/VRCam/Shaders/VRCamLabels.cginc`, which says where each text is.
The screen shader (VRCamLCD.shader) draws them from there.

The texture holds, for every text, the distance to the edge of its letters
(a signed distance field), so the letters stay sharp at any size. There is one
cell per character for the numbers, which the shader composes, and one cell per
whole label in each language of the screen.

The font is Aileron SemiBold, version 0.102, which its author released to the
public domain (CC0 1.0): https://dotcolon.net/font/aileron . It is not part of
this project: download it and give its path. Only the drawn letters are kept.

Needs Pillow with FreeType, and numpy.
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

ATLAS = 1024          # the texture is square
EM = 36               # size of the font in the texture, in pixels
PAD = 4               # margin of every cell, and pixels of distance kept at each side of an edge
OVER = 4              # the letters are drawn this many times larger to measure the distances

# Characters the shader composes numbers with. The order is the index.
GLYPHS = [
    ("0", "0"), ("1", "1"), ("2", "2"), ("3", "3"), ("4", "4"),
    ("5", "5"), ("6", "6"), ("7", "7"), ("8", "8"), ("9", "9"),
    ("DOT", "."), ("SLASH", "/"), ("PLUS", "+"), ("MINUS", "−"), ("SEC", "\""),
    ("COLON", ":"), ("F", "f"), ("P", "P"), ("A", "A"), ("S", "S"),
    ("M", "M"), ("SPACE", " "), ("INF", "∞"), ("TIMES", "×"),
]

# Labels: name, English, Spanish. Japanese uses the English ones: the font has
# no kana. None of them is cut on the screen: the shader makes a label that
# does not fit its place smaller.
LABELS = [
    # Buttons of the panel.
    ("VIEW", "VIEW", "VISTA"),
    ("MENU", "MENU", "MENÚ"),
    ("MODE", "MODE", "MODO"),
    ("FLIP", "SELFIE", "SELFIE"),
    # What the slider moves; also tiles of the quick menu.
    ("ZOOM", "Zoom", "Zoom"),
    ("SHUTTER", "Shutter", "Velocidad"),
    ("APERTURE", "Aperture", "Apertura"),
    ("ISO", "ISO", "ISO"),
    ("EXPOSURE", "Exposure", "Exposición"),
    ("FOCUS", "Focus", "Enfoque"),
    ("LIGHT", "Scene light", "Luz de escena"),
    # Values of the tiles.
    ("AFS", "AF-S", "AF-S"),
    ("AFC", "AF-C", "AF-C"),
    ("MF", "MF", "MF"),
    ("SPOT", "Point", "Punto"),
    ("CENTER", "Center", "Centro"),
    ("OFF", "Off", "No"),
    ("T1", "3 s", "3 s"),
    ("T2", "5 s", "5 s"),
    ("T3", "10 s", "10 s"),
    ("T4", "20 s", "20 s"),
    ("T5", "30 s", "30 s"),
    ("MP1", "1.7 MP", "1.7 MP"),
    ("MP2", "3.1 MP", "3.1 MP"),
    ("MP3", "4.9 MP", "4.9 MP"),
    ("MP4", "7.0 MP", "7.0 MP"),
    ("MP5", "9.8 MP", "9.8 MP"),
    ("LANGNAME", "English", "Español"),
    # Names of the tiles of the quick menu. One with two lines has its
    # second line right after it (the name ends in 2).
    ("AFMODE", "Focus", "Modo"),
    ("AFMODE2", "mode", "de foco"),
    ("AFAREA", "Focus", "Zona"),
    ("AFAREA2", "area", "de foco"),
    ("PEAKING", "Peaking", "Resalte"),
    ("AUTOISO", "Auto ISO", "ISO auto"),
    ("TIMER", "Self-timer", "Temporizador"),
    ("GRID", "Grid", "Cuadrícula"),
    ("SILENT", "Silent", "Silencio"),
    ("TRIPOD", "Tripod", "Trípode"),
    ("MORE", "More ›", "Más ›"),
    ("LOCK", "Lock", "Bloquear"),
    ("LOCK2", "rotation", "giro"),
    ("LEFT", "Left", "Mano"),
    ("LEFT2", "hand", "izquierda"),
    ("GRIPHOLD", "Grip", "Agarrar"),
    ("GRIPHOLD2", "to hold", "y soltar"),
    ("FREE", "Free", "Agarre"),
    ("FREE2", "grip", "libre"),
    ("SENSOR", "Sensor", "Sensor"),
    ("AUTO", "Auto", "Auto"),
    ("DATA", "Exposure", "Datos de"),
    ("DATA2", "data", "exposición"),
    ("FRAME", "Focus", "Marco"),
    ("FRAME2", "frame", "de foco"),
    ("SLIDER", "Slider", "Deslizador"),
    ("SHUTBTN", "Shutter", "Botón de"),
    ("SHUTBTN2", "button", "disparo"),
    ("MODEBTN", "Mode", "Botón"),
    ("MODEBTN2", "button", "de modo"),
    ("LIGHTA", "Scene", "Luz de"),
    ("LIGHTA2", "light", "escena"),
    ("MONITOR", "Desktop", "Vista"),
    ("MONITOR2", "view", "en PC"),
    ("VRCOUT", "VRChat", "Cámara"),
    ("VRCOUT2", "camera", "VRChat"),
    ("LANG", "Language", "Idioma"),
    ("SELFIE", "Selfie", "Selfie"),
    ("EXPMODE", "Exposure", "Modo de"),
    ("EXPMODE2", "mode", "exposición"),
    ("QUICK", "Quick", "Menú"),
    ("QUICK2", "menu", "rápido"),
    ("TOUCH", "Touch", "Panel"),
    ("TOUCH2", "panel", "táctil"),
    ("POWER", "Turn off", "Apagar"),
    ("BACK", "‹ Back", "‹ Volver"),
    # Over the image.
    ("RAW", "RAW", "RAW"),
    ("MM", "mm", "mm"),
    ("M", "m", "m"),
    ("EV", "EV", "EV"),
    ("EXPOSING", "Exposing", "Exponiendo"),
    ("TRACK", "FOLLOW", "SIGUE"),
    ("VRCAM", "VRCam", "VRCam"),
]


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


def field(text, font, ascent, row):
    """The cell of `text`: values 0 to 1, 0.5 on the edge of the letters."""
    advance = font.getlength(text) / OVER
    width = int(np.ceil(advance)) + 2 * PAD
    image = Image.new("L", (width * OVER, row * OVER), 0)
    ImageDraw.Draw(image).text((PAD * OVER, (PAD + ascent) * OVER), text, font=font, fill=255, anchor="ls")
    ink = np.asarray(image) >= 128
    reach = PAD * OVER
    signed = distances(~ink, reach) - distances(ink, reach)   # positive inside the letters
    value = np.clip(0.5 + signed / (2.0 * reach), 0.0, 1.0)
    small = value.reshape(row, OVER, width, OVER).mean(axis=(1, 3))
    return small, advance


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    args = sys.argv[1:]
    preview = None
    if "--preview" in args:
        at = args.index("--preview")
        preview = args[at + 1]
        del args[at:at + 2]
    if len(args) != 1:
        sys.exit(__doc__)
    here = os.path.dirname(os.path.abspath(__file__))
    shaders = os.path.join(os.path.dirname(os.path.dirname(here)), "Assets", "VRCam", "Shaders")

    font = ImageFont.truetype(args[0], EM * OVER)
    rise, fall = font.getmetrics()
    ascent = int(np.ceil(rise / OVER))
    descent = int(np.ceil(fall / OVER))
    row = ascent + descent + 2 * PAD
    box = font.getbbox("H", anchor="ls")
    cap = (box[3] - box[1]) / OVER

    # One cell per different text: a label that is the same in both languages is drawn once.
    texts = [char for _, char in GLYPHS]
    for _, english, spanish in LABELS:
        for text in (english, spanish):
            if text not in texts:
                texts.append(text)
    cells = {text: field(text, font, ascent, row) for text in texts}

    # The widest first, each one in the first row where it fits.
    atlas = np.zeros((ATLAS, ATLAS), dtype=np.float32)
    used = []
    place = {}
    for text in sorted(texts, key=lambda t: -cells[t][0].shape[1]):
        width = cells[text][0].shape[1]
        for index, taken in enumerate(used):
            if taken + width <= ATLAS:
                break
        else:
            used.append(0)
            index = len(used) - 1
        if (index + 1) * row > ATLAS:
            sys.exit("The texts do not fit in the texture.")
        x, y = used[index], index * row
        atlas[y:y + row, x:x + width] = cells[text][0]
        place[text] = (x, ATLAS - (y + row), width)
        used[index] += width

    Image.fromarray(np.round(atlas * 255.0).astype(np.uint8), "L").save(os.path.join(shaders, "TEX-VRCam-Labels.png"))
    if preview:
        Image.fromarray(((atlas >= 0.5) * 255).astype(np.uint8), "L").save(preview)

    def cell(text):
        x, y, width = place[text]
        return "float3(%d, %d, %d)" % (x, y, width)

    lines = [
        "// Generated by tools/dev/make-labels.py. Do not edit by hand.",
        "//",
        "// Where each text of the screen is in TEX-VRCam-Labels.png, in pixels. The",
        "// texture holds the distance to the edge of the letters: 0.5 on the edge,",
        "// more inside. Font: Aileron SemiBold, public domain (CC0 1.0),",
        "// https://dotcolon.net/font/aileron",
        "#ifndef VRCAM_LABELS_INCLUDED",
        "#define VRCAM_LABELS_INCLUDED",
        "",
        "#define VRCAM_LABELS_SIZE %.1f      // side of the texture" % ATLAS,
        "#define VRCAM_LABELS_ROW %.1f        // height of every cell" % row,
        "#define VRCAM_LABELS_CAP %.2f       // height of a capital letter" % cap,
        "#define VRCAM_LABELS_BASE %.1f       // from the bottom of a cell to the line the letters stand on" % (PAD + descent),
        "#define VRCAM_LABELS_PAD %.1f         // margin of a cell at each side of its text" % PAD,
        "#define VRCAM_LABELS_SPREAD %.1f      // pixels of distance kept at each side of an edge" % PAD,
        "",
        "// Characters, to compose numbers.",
    ]
    for index, (name, _) in enumerate(GLYPHS):
        lines.append("#define C_%s %d" % (name, index))
    lines.append("#define C_COUNT %d" % len(GLYPHS))
    lines.append("")
    lines.append("// Labels. The cell of one is C_COUNT + language * L_COUNT + label.")
    for index, (name, english, spanish) in enumerate(LABELS):
        lines.append("#define L_%s %d" % (name, index))
    lines.append("#define L_COUNT %d" % len(LABELS))
    lines.append("#define VRCAM_LANGUAGES 2      // English, Spanish")
    lines.append("")
    lines.append("// x, y from the bottom of the texture, width with its margins.")
    lines.append("static const float3 VRCAM_CELL[C_COUNT + VRCAM_LANGUAGES * L_COUNT] = {")
    rows = ["    " + cell(char) for _, char in GLYPHS]
    rows += ["    " + cell(english) for _, english, _ in LABELS]
    rows += ["    " + cell(spanish) for _, _, spanish in LABELS]
    lines.append(",\n".join(rows))
    lines.append("};")
    lines.append("")
    lines.append("#endif")
    with open(os.path.join(shaders, "VRCamLabels.cginc"), "w", encoding="utf-8", newline="\n") as handle:
        handle.write("\n".join(lines) + "\n")
    print("%d texts in %d rows of %d pixels; capital letters %.2f pixels high." % (len(texts), len(used), row, cap))


if __name__ == "__main__":
    main()
