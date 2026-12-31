"""Draws the texts of the screen of the phone into one texture.

Usage: python tools/dev/make-labels.py FONT.ttf [--preview FILE.png]

Writes `Assets/VRCam/Shaders/TEX-VRCam-Labels.png` and
`Assets/VRCam/Shaders/VRCamLabels.cginc`, which says where each text is.
The screen shader (VRCamLCD.shader) draws them from there.

The screen of the prop is the one of the app for phones, so its texts are the
ones of the app: they are read from `android/app/src/main/res/values*/strings.xml`
and nothing has to be copied by hand. Only what the app does not have (the
settings of holding the prop) is written here.

The texture holds, for every text, the distance to the edge of its letters
(a signed distance field), so the letters stay sharp at any size. There is one
cell per character for the numbers, which the shader composes, in the three
weights the app uses, and one cell per whole label in each language of the
screen.

The font is Roboto, the one of Android, from
https://github.com/google/fonts/tree/main/ofl/roboto (the variable font, SIL Open
Font License 1.1). It is not part of this project: download it and give its
path. Only the drawn letters are kept.

Needs Pillow with FreeType, numpy and uharfbuzz (the space between letters).
"""
import os
import re
import sys
import xml.etree.ElementTree as ET

import numpy as np
import uharfbuzz as hb
from PIL import Image, ImageDraw, ImageFont

ATLAS = (2048, 1024)
SMALL = 28            # size of the font in the texture, in pixels
LARGE = 56            # the same for the numbers that are shown large
PAD = 4               # margin of every cell, and pixels of distance kept at each side of an edge
OVER = 4              # the letters are drawn this many times larger to measure the distances
RISE, FALL = 0.94, 0.25   # of the font, above and below the line the letters stand on

REGULAR, MEDIUM, STRONG = 400, 500, 600
WEIGHTS = [REGULAR, MEDIUM, STRONG]

# Characters the shader composes numbers with, and what goes with them. The
# order is the index; there is one of each per weight.
GLYPHS = [
    ("0", "0"), ("1", "1"), ("2", "2"), ("3", "3"), ("4", "4"),
    ("5", "5"), ("6", "6"), ("7", "7"), ("8", "8"), ("9", "9"),
    ("DOT", "."), ("SLASH", "/"), ("PLUS", "+"), ("MINUS", "−"), ("NONE", "±"), ("SEC", "\""),
    ("F", "f"), ("P", "P"), ("A", "A"), ("S", "S"), ("M", "M"), ("SPACE", " "), ("INF", "∞"),
    ("TIMES", " × "), ("ISO", "ISO "), ("MM", " mm"), ("METERS", " m"), ("EV", " EV"), ("SECONDS", " s"),
]

# Labels: name, weight and what it says: a text of the app by its name, or
# the text itself in English and in Spanish. Japanese uses the English ones.
LABELS = [
    ("VRCAM", STRONG, ("Nitro Cam", "Nitro Cam")),
    # The dials.
    ("ZOOM", REGULAR, "zoom"),
    ("SHUTTER", REGULAR, "shutter_speed"),
    ("APERTURE", REGULAR, "aperture"),
    ("ISO", REGULAR, "iso"),
    ("BIAS", REGULAR, "compensation"),
    ("AFS_TITLE", REGULAR, "af_single"),
    ("AFC_TITLE", REGULAR, "af_continuous"),
    ("MF_TITLE", REGULAR, "af_manual"),
    ("MODE", REGULAR, "mode"),
    ("MODE_P", STRONG, "mode_p"),
    ("MODE_A", STRONG, "mode_a"),
    ("MODE_S", STRONG, "mode_s"),
    ("MODE_M", STRONG, "mode_m"),
    ("AFS", MEDIUM, ("AF-S", "AF-S")),
    ("AFC", MEDIUM, ("AF-C", "AF-C")),
    ("MF", MEDIUM, ("MF", "MF")),
    ("AUTO", MEDIUM, "auto"),
    # The settings.
    ("SETTINGS", STRONG, "settings"),
    ("PART_IMAGE", REGULAR, "settings_image"),
    ("PART_CAMERA", REGULAR, "settings_camera"),
    ("PART_PHONE", REGULAR, "settings_phone"),
    ("GRID", REGULAR, "grid"),
    ("LEVEL", REGULAR, "level"),
    ("PEAKING", REGULAR, "peaking"),
    ("STEADY", REGULAR, "steady"),
    ("TOUCH", REGULAR, "touch_in_game"),
    ("POWER", REGULAR, "power"),
    ("SPOT", REGULAR, "center_spot"),
    ("SILENT", REGULAR, "silent"),
    ("MONITOR", REGULAR, "desktop_view"),
    ("SIZE", REGULAR, "photo_size"),
    ("SIZE1", MEDIUM, ("1620", "1620")),
    ("SIZE2", MEDIUM, ("2160", "2160")),
    ("SIZE3", MEDIUM, ("2700", "2700")),
    ("SIZE4", MEDIUM, ("3240", "3240")),
    ("SIZE5", MEDIUM, ("3840", "3840")),
    ("NEAR", REGULAR, "near"),
    ("NEAR0", MEDIUM, "near_off"),
    ("NEAR1", MEDIUM, ("5 cm", "5 cm")),
    ("NEAR2", MEDIUM, ("10 cm", "10 cm")),
    ("NEAR3", MEDIUM, ("20 cm", "20 cm")),
    ("LIGHT", REGULAR, "scene_light"),
    # The ones of the real phone, while there is one.
    ("BUTTONS", REGULAR, "volume_shoots"),
    ("LEFT", REGULAR, "shutter_left"),
    ("VIBRATION", REGULAR, "vibration"),
    ("KEEP", REGULAR, "keep_photos"),
    # The ones of holding the prop, in its place otherwise, as in the menu
    # of VRChat (VRCamExpressions.cs).
    ("TRIPOD", REGULAR, ("Leave it here", "Dejarla aquí")),
    ("GRIPHOLD", REGULAR, ("Grip to hold", "Agarrar y soltar")),
    ("GRIPFREE", REGULAR, ("Free grip", "Agarre libre")),
    ("TURNLOCK", REGULAR, ("Lock rotation", "Bloquear giro")),
    ("LEFTHAND", REGULAR, ("Left-handed", "Modo zurdo")),
    ("VRCOUT", REGULAR, ("VRChat camera", "Cámara VRChat")),
    ("SPANISH", REGULAR, ("Spanish screen", "Texto en español")),
    # Who made it. The license of the prefab asks to keep the switch and the
    # two lines of the message as they are (Assets/VRCam/LICENSE.md, part 4).
    ("CREDITS", REGULAR, "credits"),
    ("CREDITS_BY", REGULAR, "credits_by"),
    ("CREDITS_AT", REGULAR, "credits_at"),
]

# What the app has to say over the image, by the number it sends in `UiSay`
# (`Attention.say`, in Attention.kt): title, text and what can be done.
MESSAGES = [
    ("trouble_dark", None, None),
    ("trouble_fast", None, None),
    ("trouble_plain", None, None),
    ("trouble_camera", None, None),
    ("trouble_starting", None, None),
    ("trouble_still", None, None),
    ("trouble_aside", None, None),
    ("trouble_searching", None, None),
    ("trouble_searching", None, "trouble_learn"),
    ("trouble_failed", None, None),
    ("not_learned", None, "not_learned_do"),
    ("not_placed", None, "not_placed_do"),
    ("placed_again", "placed_again_text", "not_placed_do"),
    ("game_minimized", "game_minimized_text", None),
    ("camera_taking", None, None),
    # The app does not send this one: it is there while `Credits` is on.
    ("credits_by", "credits_at", None),
]

# The settings that are turned on and off, one per row, and the room their
# text has there in the app (`SwitchRow`, in Style.kt), in dp: with the phone
# standing up, where a long one takes two lines, and lying down.
ROWS = ["GRID", "LEVEL", "PEAKING", "STEADY", "TOUCH", "POWER", "SPOT", "SILENT", "MONITOR", "BUTTONS", "LEFT", "VIBRATION", "KEEP",
        "TRIPOD", "GRIPHOLD", "GRIPFREE", "TURNLOCK", "LEFTHAND", "VRCOUT", "SPANISH", "CREDITS"]
BODY = 15.0
ROW_ROOM = (254.0, 314.0)

# How the app lays out one of the messages (`Banner`, in Attention.kt), in dp:
# the room it has standing up and lying down.
BANNERS = (336.0, 460.0)
HEAD, HEAD_LINE = 16.0, 22.0
TEXT, TEXT_LINE = 13.0, 18.0
# The room of the name of the exposure mode beside its four buttons, standing up.
MODE_ROOM = 110.0


def app_texts(res, folder):
    texts = {}
    for node in ET.parse(os.path.join(res, folder, "strings.xml")).getroot().iter("string"):
        text = "".join(node.itertext())
        texts[node.get("name")] = re.sub(r"\\(['\"@?\\])", r"\1", text).strip('"')
    return texts


class Font:
    def __init__(self, path):
        self.path = path
        self.face = hb.Face(hb.Blob.from_file_path(path))
        self.shapers = {}
        self.drawers = {}

    def advances(self, text, weight):
        """How far each letter goes, for a size of 1."""
        if weight not in self.shapers:
            shaper = hb.Font(self.face)
            shaper.set_variations({"wght": weight, "wdth": 100})
            self.shapers[weight] = shaper
        buffer = hb.Buffer()
        buffer.add_str(text)
        buffer.guess_segment_properties()
        # Without ligatures there is one glyph per letter.
        hb.shape(self.shapers[weight], buffer, {"liga": False, "clig": False})
        if len(buffer.glyph_positions) != len(text):
            sys.exit("Not one glyph per letter: " + text)
        return [p.x_advance / self.face.upem for p in buffer.glyph_positions]

    def width(self, text, weight, size):
        return sum(self.advances(text, weight)) * size

    def drawer(self, weight, size):
        if (weight, size) not in self.drawers:
            font = ImageFont.truetype(self.path, size)
            font.set_variation_by_axes([{b"Weight": weight, b"Width": 100}[axis["name"]] for axis in font.get_variation_axes()])
            self.drawers[weight, size] = font
        return self.drawers[weight, size]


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


def above(em):
    return int(np.ceil(em * RISE)) + PAD


def row_height(em):
    return above(em) + int(np.ceil(em * FALL)) + PAD


def field(font, text, weight, em):
    """The cell of `text`: values 0 to 1, 0.5 on the edge of the letters; and how wide the text is."""
    advances = [a * em for a in font.advances(text, weight)]
    width = int(np.ceil(sum(advances))) + 2 * PAD
    row = row_height(em)
    image = Image.new("L", (width * OVER, row * OVER), 0)
    draw = ImageDraw.Draw(image)
    face = font.drawer(weight, em * OVER)
    x = 0.0
    for letter, advance in zip(text, advances):
        draw.text(((PAD + x) * OVER, above(em) * OVER), letter, font=face, fill=255, anchor="ls")
        x += advance
    ink = np.asarray(image) >= 128
    reach = PAD * OVER
    signed = distances(~ink, reach) - distances(ink, reach)   # positive inside the letters
    value = np.clip(0.5 + signed / (2.0 * reach), 0.0, 1.0)
    return value.reshape(row, OVER, width, OVER).mean(axis=(1, 3)), sum(advances)


def lines_of(font, text, weight, size, room):
    """The lines Android cuts a text into (`LineBreak.Strategy.Balanced`): as few as
    possible, and about as long."""
    words = text.split(" ")
    measure = lambda i, j: font.width(" ".join(words[i:j]), weight, size)
    best = {0: (0, 0.0, [])}
    for j in range(1, len(words) + 1):
        for i in range(j):
            width = measure(i, j)
            if i not in best or width > room:
                continue
            count, cost, cuts = best[i]
            option = (count + 1, cost + (room - width) ** 2, cuts + [i])
            if j not in best or option[:2] < best[j][:2]:
                best[j] = option
    if len(words) not in best:
        sys.exit("A word does not fit: " + text)
    cuts = best[len(words)][2] + [len(words)]
    return [" ".join(words[a:b]) for a, b in zip(cuts, cuts[1:])]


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
    root = os.path.dirname(os.path.dirname(here))
    shaders = os.path.join(root, "Assets", "VRCam", "Shaders")
    res = os.path.join(root, "android", "app", "src", "main", "res")
    english = app_texts(res, "values")
    # What is not translated is only among the first ones.
    languages = [english, {**english, **app_texts(res, "values-es")}]
    font = Font(args[0])

    # Every text once, with its weight and the size it is kept at.
    wanted = []

    def cell(text, weight, em=SMALL):
        key = (text, weight, em)
        if key not in wanted:
            wanted.append(key)
        return key

    order = [cell(char, weight, LARGE if weight == STRONG else SMALL) for weight in WEIGHTS for _, char in GLYPHS]
    for language, texts in enumerate(languages):
        for _, weight, what in LABELS:
            order.append(cell(texts[what] if isinstance(what, str) else what[language], weight))

    # The names of the modes in two lines, for where there is no room for one.
    first_mode = len(order)
    for texts in languages:
        for mode in "pasm":
            lines = lines_of(font, texts["mode_" + mode], STRONG, HEAD, MODE_ROOM)
            if len(lines) > 2:
                sys.exit("The name of a mode takes more than two lines.")
            order += [cell(line, STRONG) for line in (lines + [""])[:2]]

    # The rows of the settings in two lines, the same way.
    first_row = len(order)
    for language, texts in enumerate(languages):
        for name, weight, what in LABELS:
            lines = [""]
            if name in ROWS:
                text = texts[what] if isinstance(what, str) else what[language]
                lines = lines_of(font, text, weight, BODY, ROW_ROOM[0])
                if len(lines) > 2 or font.width(text, weight, BODY) > ROW_ROOM[1]:
                    sys.exit("A row of the settings is too long: " + text)
            order += [cell(line, weight) for line in (lines + [""])[:2]]

    # The messages: how large the sheet of each one is, and its lines.
    sheets = []
    for texts, banner in ((texts, banner) for banner in BANNERS for texts in languages):
        for title, text, action in MESSAGES:
            room = banner - 32.0
            does = 0.0
            if action:
                does = font.width(texts[action], STRONG, HEAD)
                room = banner - 16.0 - 6.0 - 12.0 - (does + 28.0)
            titles = lines_of(font, texts[title], STRONG, HEAD, room)
            under = lines_of(font, texts[text], REGULAR, TEXT, room) if text else []
            widest = max([font.width(line, STRONG, HEAD) for line in titles] + [font.width(line, REGULAR, TEXT) for line in under])
            # A text that is cut takes all the room there is.
            column = room if len(titles) > 1 or len(under) > 1 else widest
            width = 32.0 + column if not action else 16.0 + column + 12.0 + does + 28.0 + 6.0
            height = max(20.0 + len(titles) * HEAD_LINE + len(under) * TEXT_LINE, 48.0 if action else 0.0)
            sheets.append((width, height, len(titles), len(under), len(order), len(order) + len(titles) + len(under) if action else -1))
            order += [cell(line, STRONG) for line in titles] + [cell(line, REGULAR) for line in under]
            if action:
                order.append(cell(texts[action], STRONG))

    cells = {key: field(font, *key) for key in wanted if key[0]}

    # The tallest first and then the widest, each one in the first row where it fits.
    atlas = np.zeros((ATLAS[1], ATLAS[0]), dtype=np.float32)
    rows = []                                      # from where, how high, how much is taken
    place = {}
    for key in sorted(cells, key=lambda k: (-k[2], -cells[k][0].shape[1])):
        height, width = cells[key][0].shape
        for row in rows:
            if row[1] >= height and row[2] + width <= ATLAS[0]:
                break
        else:
            row = [rows[-1][0] + rows[-1][1] if rows else 0, height, 0]
            rows.append(row)
        if row[0] + height > ATLAS[1]:
            sys.exit("The texts do not fit in the texture.")
        atlas[row[0]:row[0] + height, row[2]:row[2] + width] = cells[key][0]
        # Where the line the letters stand on starts, from the bottom left of the texture.
        place[key] = (row[2] + PAD, ATLAS[1] - row[0] - above(key[2]), cells[key][1], key[2])
        row[2] += width

    Image.fromarray(np.round(atlas * 255.0).astype(np.uint8), "L").save(os.path.join(shaders, "TEX-VRCam-Labels.png"))
    if preview:
        Image.fromarray(((atlas >= 0.5) * 255).astype(np.uint8), "L").save(preview)

    out = [
        "// Nitro Cam, by aguara-guazu and contributors",
        "// https://github.com/aguara-guazu/NitroCam",
        "// Under the Nitro Cam Prefab License: Assets/VRCam/LICENSE.md. Keep this notice.",
        "//",
        "// Generated by tools/dev/make-labels.py. Do not edit by hand.",
        "//",
        "// Where each text of the screen is in TEX-VRCam-Labels.png, in pixels. The",
        "// texture holds the distance to the edge of the letters: 0.5 on the edge,",
        "// more inside. The texts are the ones of the app for phones. Font: Roboto,",
        "// SIL Open Font License 1.1, https://github.com/google/fonts/tree/main/ofl/roboto",
        "#ifndef VRCAM_LABELS_INCLUDED",
        "#define VRCAM_LABELS_INCLUDED",
        "",
        "#define VRCAM_LABELS_SIZE float2(%.1f, %.1f)   // the texture" % ATLAS,
        "#define VRCAM_LABELS_PAD %.1f         // margin of a cell around its text, and pixels of distance kept at each side of an edge" % PAD,
        "#define VRCAM_LABELS_RISE %.2f       // of the letters over their line, for a size of 1" % RISE,
        "#define VRCAM_LABELS_FALL %.2f       // and under it" % FALL,
        "",
        "// Weights of the letters.",
        "#define W_REGULAR 0",
        "#define W_MEDIUM 1",
        "#define W_STRONG 2",
        "",
        "// Characters, to compose numbers. The cell of one is weight * C_COUNT + character.",
    ]
    out += ["#define C_%s %d" % (name, index) for index, (name, _) in enumerate(GLYPHS)]
    out += ["#define C_COUNT %d" % len(GLYPHS), "", "// Labels. The cell of one is %d * C_COUNT + language * L_COUNT + label." % len(WEIGHTS)]
    out += ["#define L_%s %d" % (name, index) for index, (name, _, _) in enumerate(LABELS)]
    out += [
        "#define L_COUNT %d" % len(LABELS),
        "#define VRCAM_LANGUAGES 2      // English, Spanish",
        "#define VRCAM_LABELS_FIRST %d" % (len(WEIGHTS) * len(GLYPHS)),
        "// The name of a mode in two lines: + language * 8 + mode * 2 + line.",
        "#define VRCAM_MODES_FIRST %d" % first_mode,
        "// The rows of the settings in two lines: + (language * L_COUNT + label) * 2 + line.",
        "#define VRCAM_ROWS_FIRST %d" % first_row,
        "",
        "// Where the line the letters stand on starts, from the bottom left of the",
        "// texture; how wide the text is; and the size of its letters.",
        "static const float4 VRCAM_CELL[%d] = {" % len(order),
        ",\n".join("    float4(%d, %d, %.2f, %d)" % (place[key] if key[0] else (0, 0, 0.0, key[2])) for key in order),
        "};",
        "",
        "// What the app says over the image (`_UiSay`, from 1), in dp: width and",
        "// height of its sheet, lines of its title and lines of its text; then the",
        "// cell of its first line and the one of what can be done (-1: nothing).",
        "// The one of a message is (lying * 2 + language) * M_COUNT + message - 1.",
        "#define M_COUNT %d" % len(MESSAGES),
        "#define M_CREDITS %d" % len(MESSAGES),
        "static const float4 VRCAM_SHEET[%d] = {" % len(sheets),
        ",\n".join("    float4(%.2f, %.1f, %d, %d)" % sheet[:4] for sheet in sheets),
        "};",
        "static const int2 VRCAM_SHEET_TEXT[%d] = {" % len(sheets),
        ",\n".join("    int2(%d, %d)" % sheet[4:] for sheet in sheets),
        "};",
        "",
        "#endif",
    ]
    with open(os.path.join(shaders, "VRCamLabels.cginc"), "w", encoding="utf-8", newline="\n") as handle:
        handle.write("\n".join(out) + "\n")
    print("%d texts in %d rows, %d of %d pixels high; %d cells." % (len(cells), len(rows), rows[-1][0] + rows[-1][1], ATLAS[1], len(order)))
    for (width, height, titles, under, first, action), number in zip(sheets, range(len(sheets))):
        print("  %-3d %5.1f x %5.1f  %s" % (number % len(MESSAGES) + 1, width, height, " | ".join(key[0] for key in order[first:first + titles + under + (1 if action >= 0 else 0)])))


if __name__ == "__main__":
    main()
