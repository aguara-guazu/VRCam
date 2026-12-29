"""What a photo of the camera says about itself, and what its pixels show.

The companion app writes, for each shot, a DNG with the data of the capture
in its XMP packet, a developed PNG and a 16-bit PNG with the depth. This reads
the three and measures what a person would look for by eye: how the photo is
exposed, how sharp each distance came out next to what the lens model of the
camera says it should be, and how long the shutter was really open.

The constants are the ones of ``Assets/VRCam/Shaders/VRCamCommon.cginc``; if
they change there, they change here.
"""

from __future__ import annotations

import math
import mmap
import re
from pathlib import Path

SENSOR_WIDTH_MM = 36.0  # VRCAM_SENSOR_WIDTH_MM
MAX_COC_PX = 40.0  # VRCAM_MAX_COC: largest blur radius, in pixels of the sensor
DEPTH_NEAR_M = 0.25  # VRCAM_DEPTH_NEAR: the distance that is 0 in the depth map

# The two blurs the measurement adds on purpose, in pixels (see edge_blur).
PROBE_NARROW = 1.0
PROBE_WIDE = 2.5
# A central difference is a derivative seen through a box two pixels wide.
DIFFERENCE_VARIANCE = 1.0 / 3.0
# The image is measured whole and shrunk: a blur too wide for the pixels of
# one size is measured at the next. A size is trusted up to TRUSTED_SIGMA of
# its own pixels; past that the noise of the picture pulls the reading down.
LEVELS = (1, 4, 16)
TRUSTED_SIGMA = 2.0
MIN_EDGES = {1: 300, 4: 60, 16: 24}  # fewer edge pixels than this say nothing
# A disc of radius r blurs an edge about as a Gaussian of sigma r / 1.8: found
# with discs of known radius and noise (tests/selfcheck.py), good to a third.
RADIUS_PER_SIGMA = 1.8
SHARP_SIGMA = 0.5  # what the edges in focus of the first photos read, in pixels

# Distance bands, in meters: half a stop of distance each.
BANDS = [0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0, 2.8, 4.0, 5.6, 8.0, 11.0, 16.0, 22.0, 32.0, 45.0, 64.0, 90.0, 128.0, math.inf]

_ATTRIBUTE = re.compile(rb'\b(vrcam|vrc|xmp|photoshop|Iptc4xmpCore):([A-Za-z0-9]+)="([^"]*)"')
_NUMBER = re.compile(r"^-?\d+(\.\d+)?([eE]-?\d+)?$")


# -- the data of the capture --------------------------------------------------------


def read_xmp(dng: Path) -> dict:
    """The attributes of the XMP packet of a DNG, numbers as numbers.

    ``vrcam:`` attributes lose their prefix; the others keep it.
    """
    with dng.open("rb") as handle, mmap.mmap(handle.fileno(), 0, access=mmap.ACCESS_READ) as data:
        start = data.find(b"<x:xmpmeta")
        if start < 0:
            return {}
        end = data.find(b"</x:xmpmeta>", start)
        packet = data[start : end if end > 0 else start + 65536]
    values: dict = {}
    for prefix, name, raw in _ATTRIBUTE.findall(packet):
        text = raw.decode("utf-8", "replace")
        key = name.decode() if prefix == b"vrcam" else f"{prefix.decode()}:{name.decode()}"
        parts = text.split()
        if len(parts) == 3 and all(_NUMBER.match(p) for p in parts):
            values[key] = [float(p) for p in parts]
        elif _NUMBER.match(text):
            values[key] = float(text)
        elif text in ("True", "False"):
            values[key] = text == "True"
        else:
            values[key] = text
    return values


# -- the lens model of the camera ---------------------------------------------------


def coc_radius_px(depth_m: float, focus_m: float, focal_mm: float, f_number: float, long_side_px: float) -> float:
    """Radius of the defocus blur the camera draws at a distance: ``VRCamCoC``."""
    f = focal_mm * 0.001
    s = max(focus_m, f * 2.0)
    if math.isinf(depth_m):
        diameter = f * f / (f_number * (s - f))
    else:
        diameter = f * f * abs(depth_m - s) / (f_number * max(depth_m, 0.01) * (s - f))
    return min(0.5 * diameter / (SENSOR_WIDTH_MM * 0.001) * long_side_px, MAX_COC_PX)


def sharp_range_m(focus_m: float, focal_mm: float, f_number: float, long_side_px: float, radius_px: float = 1.0) -> tuple[float, float]:
    """Nearest and farthest distance whose blur radius stays under ``radius_px``."""
    f = focal_mm * 0.001
    s = max(focus_m, f * 2.0)
    # radius = k * |z - s| / z, with k the radius at infinity
    k = 0.5 * f * f / (f_number * (s - f)) / (SENSOR_WIDTH_MM * 0.001) * long_side_px
    if k <= 0:
        return (0.0, math.inf)
    near = s * k / (k + radius_px)
    far = s * k / (k - radius_px) if k > radius_px else math.inf
    return (near, far)


def depth_to_meters(code, near_m: float = DEPTH_NEAR_M, far_m: float = 0.0):
    """Distance of a value of the depth map (0 to 1): inverse depth, 0 at near.

    ``far_m`` 0 is infinity, as in the header of the capture. Works on a
    number or on a numpy array.
    """
    import numpy as np

    z = np.asarray(code, dtype=np.float64)
    with np.errstate(divide="ignore"):
        if far_m and far_m > near_m:
            return near_m * far_m / np.maximum(far_m - z * (far_m - near_m), 1e-12)
        return near_m / np.maximum(1.0 - z, 1e-12)


# -- the pixels ---------------------------------------------------------------------


def _blur(image, sigma: float):
    """Gaussian blur of a float image, edges repeated."""
    import numpy as np

    radius = max(1, int(math.ceil(sigma * 3)))
    taps = np.exp(-0.5 * (np.arange(-radius, radius + 1) / sigma) ** 2)
    taps /= taps.sum()
    out = image
    for axis in (0, 1):
        pad = [(0, 0), (0, 0)]
        pad[axis] = (radius, radius)
        padded = np.pad(out, pad, mode="edge")
        acc = np.zeros_like(out)
        length = out.shape[axis]
        for index, weight in enumerate(taps):
            cut = [slice(None), slice(None)]
            cut[axis] = slice(index, index + length)
            acc += weight * padded[tuple(cut)]
        out = acc
    return out


def _gradient(image):
    """Size of the gradient, by central differences; the border is left out."""
    import numpy as np

    gx = (image[1:-1, 2:] - image[1:-1, :-2]) * 0.5
    gy = (image[2:, 1:-1] - image[:-2, 1:-1]) * 0.5
    return np.hypot(gx, gy)


def _neighbourhood(image, fold):
    """``fold`` (np.maximum or np.minimum) over each 3 x 3 neighbourhood; the border is left out."""
    height, width = image.shape
    out = image[1:-1, 1:-1].copy()
    for dy in (0, 1, 2):
        for dx in (0, 1, 2):
            if dy == 1 and dx == 1:
                continue
            out = fold(out, image[dy : dy + height - 2, dx : dx + width - 2])
    return out


def edge_blur(luma):
    """Blur of each edge of an image, as the sigma of a Gaussian, in pixels.

    The image is blurred twice, a little and more, and the gradient of each
    edge is compared between the two: a sharp edge loses much from one to the
    other, an edge that was already soft loses little. For an edge of sigma
    ``b``, the gradient at its middle is as ``1 / sqrt(b² + p²)`` after a blur
    ``p``. The first blur is there for the noise of the sensor, which is all
    gradient and would pass for sharpness.

    Returns ``(sigma, is_edge)`` for the image without its 2-pixel border.
    """
    import numpy as np

    before = _gradient(_blur(luma, PROBE_NARROW))
    after = _gradient(_blur(luma, PROBE_WIDE))
    # The noise of the picture is gradient too, more of it after the small
    # blur than after the large one: left in, it passes for sharpness. Where
    # the picture is flat the gradient is all noise, and the weakest tenth of
    # it gives its mean square (the gradient of noise follows a Rayleigh law).
    few = (slice(None, None, 5), slice(None, None, 5))
    noise_before = 2.0 * (float(np.percentile(before[few], 10)) / 0.459) ** 2
    noise_after = 2.0 * (float(np.percentile(after[few], 10)) / 0.459) ** 2
    # An edge stands clear of the noise, and of the flat areas; a picture that
    # is edges all over has no flat areas, and there the strong ones count.
    typical, strong = (float(v) for v in np.percentile(after[few], [50, 99]))
    floor = max(1.0, 4.0 * math.sqrt(noise_after), min(6.0 * typical, 0.25 * strong))
    crest = after[1:-1, 1:-1] >= _neighbourhood(after, np.maximum) - 1e-6
    is_edge = (after[1:-1, 1:-1] > floor) & crest
    square = np.maximum(before[1:-1, 1:-1] ** 2 - noise_before, 0.0) / np.maximum(after[1:-1, 1:-1] ** 2 - noise_after, 1e-9)
    ratio = np.sqrt(square)
    with np.errstate(divide="ignore", invalid="ignore"):
        variance = (PROBE_WIDE**2 - square * PROBE_NARROW**2) / np.maximum(square - 1.0, 1e-6) - DIFFERENCE_VARIANCE
    sigma = np.sqrt(np.clip(variance, 0.0, 900.0))
    # An edge the second blur did not weaken at all is wider than this can measure.
    sigma[ratio <= 1.003] = 30.0
    return sigma, is_edge


def _shrink(image, factor: int):
    """The image with each ``factor`` x ``factor`` block averaged into one pixel."""
    if factor == 1:
        return image
    height, width = image.shape[0] // factor * factor, image.shape[1] // factor * factor
    return image[:height, :width].reshape(height // factor, factor, width // factor, factor).mean(axis=(1, 3))


def _centres(image, factor: int):
    """The value at the middle of each block ``_shrink`` averages."""
    if factor == 1:
        return image
    rows, columns = image.shape[0] // factor, image.shape[1] // factor
    return image[factor // 2 : rows * factor : factor, factor // 2 : columns * factor : factor]


def _whole_pixels(sigma: float, factor: int) -> float:
    """A sigma measured on a shrunk image, in pixels of the whole one."""
    return math.sqrt(max((sigma * factor) ** 2 - (factor * factor - 1) / 12.0, 0.0))


def measure_levels(luma) -> list[dict]:
    """``edge_blur`` of the image at each size of LEVELS."""
    levels = []
    for factor in LEVELS:
        small = _shrink(luma, factor)
        if min(small.shape) < 24:
            break
        sigma, is_edge = edge_blur(small)
        levels.append({"factor": factor, "sigma": sigma, "edge": is_edge})
    return levels


def pick_blur(levels: list[dict], masks: list | None = None) -> dict | None:
    """The blur of the edges of an image, or of the part of it ``masks`` select.

    Takes the first size that reads a blur it can be trusted with. When none
    does, the blur is wider than the last reading, which is returned with
    ``at_least``.
    """
    import numpy as np

    last = None
    for index, level in enumerate(levels):
        chosen = level["edge"] if masks is None else level["edge"] & masks[index]
        values = level["sigma"][chosen]
        if values.size < MIN_EDGES[level["factor"]]:
            continue
        own = float(np.median(values))
        last = {"sigma_px": round(_whole_pixels(own, level["factor"]), 2), "shrunk_by": level["factor"], "edge_pixels": int(values.size)}
        if own <= TRUSTED_SIGMA:
            return last
    if last is not None:
        last["at_least"] = True
    return last


def analyze(picture: Path, depth: Path | None, meta: dict) -> dict:
    """Exposure, sharpness by distance and shutter of one photo.

    ``meta`` is what ``read_xmp`` returned for its DNG; without it, or
    without the depth, only what the picture alone shows is measured.
    """
    import numpy as np
    from PIL import Image

    with Image.open(picture) as opened:
        rgb = np.asarray(opened.convert("RGB"), dtype=np.float32)
    height, width = rgb.shape[:2]
    long_side = float(max(width, height))
    luma = rgb @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)

    report: dict = {"width": width, "height": height}
    low, median, high = (float(v) for v in np.percentile(luma, [1, 50, 99]))
    report["exposure"] = {
        "mean": round(float(luma.mean()), 1),
        "median": round(median, 1),
        "p1": round(low, 1),
        "p99": round(high, 1),
        "clipped_high": round(float((rgb.max(axis=2) >= 254).mean()), 4),
        "clipped_low": round(float((luma <= 2).mean()), 4),
    }

    levels = measure_levels(luma)
    sigma, is_edge = levels[0]["sigma"], levels[0]["edge"]
    edges = int(is_edge.sum())
    report["sharpness"] = {"edge_pixels": edges, **(pick_blur(levels) or {})}
    report["sharpness"]["sigma_px_sharpest_tenth"] = round(float(np.percentile(sigma[is_edge], 10)), 2) if edges else None
    # A 3 x 3 map of the same thing: where in the frame the sharp edges are.
    rows = np.array_split(np.arange(sigma.shape[0]), 3)
    columns = np.array_split(np.arange(sigma.shape[1]), 3)
    grid = []
    for row in rows:
        line = []
        for column in columns:
            block_edges = is_edge[row[0] : row[-1] + 1, column[0] : column[-1] + 1]
            block = sigma[row[0] : row[-1] + 1, column[0] : column[-1] + 1][block_edges]
            line.append(round(float(np.median(block)), 2) if block.size >= MIN_EDGES[1] else None)
        grid.append(line)
    report["sharpness"]["sigma_px_grid"] = grid

    shutter = {}
    nominal, actual, frames = meta.get("ExposureTime"), meta.get("ExposureActual"), meta.get("Frames")
    if nominal:
        shutter["nominal_s"] = nominal
    if actual:
        shutter["actual_s"] = actual
        if nominal:
            shutter["actual_over_nominal"] = round(actual / nominal, 3)
    if frames is not None:
        shutter["frames"] = int(frames)
        if actual:
            shutter["frames_per_second"] = round(frames / actual, 1)
    # The camera multiplies the picture by Gain = 2 ^ (SceneEV - the EV of the
    # settings), VRCamGain in VRCamCommon.cginc: here, how far the photo is from that.
    gain, scene_ev, iso, f_stop = meta.get("Gain"), meta.get("SceneEV"), meta.get("ISO"), meta.get("FNumber")
    if nominal and gain and scene_ev is not None and iso and f_stop:
        settings_ev = math.log2(f_stop * f_stop / nominal) - math.log2(iso / 100.0)
        shutter["settings_ev"] = round(settings_ev, 3)
        shutter["scene_ev"] = scene_ev
        shutter["metered_ev"] = meta.get("MeteredEV")
        shutter["gain_stops"] = round(math.log2(gain), 3)
        shutter["gain_minus_expected_stops"] = round(math.log2(gain) - (scene_ev - settings_ev), 3)
    if shutter:
        report["shutter"] = shutter

    focus, focal, f_number = meta.get("FocusDistance"), meta.get("FocalLength"), meta.get("FNumber")
    have_lens = bool(focus and focal and f_number)
    if have_lens:
        near, far = sharp_range_m(focus, focal, f_number, long_side)
        report["lens"] = {
            "focus_m": focus,
            "focal_mm": focal,
            "f_number": f_number,
            "sharp_from_m": round(near, 3),
            "sharp_to_m": None if math.isinf(far) else round(far, 3),
            "coc_px_at_infinity": round(coc_radius_px(math.inf, focus, focal, f_number, long_side), 2),
        }

    if depth is None or not depth.is_file():
        return report
    with Image.open(depth) as opened:
        code = np.asarray(opened, dtype=np.float32) / 65535.0
    if code.shape != (height, width):
        report["depth"] = {"error": f"the depth map is {code.shape[1]} x {code.shape[0]}, the picture {width} x {height}"}
        return report
    meters = depth_to_meters(code, meta.get("DepthNear") or DEPTH_NEAR_M, meta.get("DepthFar") or 0.0)
    sky = code >= 0.99998
    meters[sky] = np.inf

    # The middle of the frame is what the autofocus looks at.
    cy, cx, ry, rx = height // 2, width // 2, max(2, height // 40), max(2, width // 40)
    middle = meters[cy - ry : cy + ry, cx - rx : cx + rx]
    finite = middle[np.isfinite(middle)]
    report["depth"] = {
        "nearest_m": round(float(np.min(meters)), 3),
        "median_m": None if not np.isfinite(np.median(meters)) else round(float(np.median(meters)), 3),
        "sky": round(float(sky.mean()), 4),
        "middle_m": round(float(np.median(finite)), 3) if finite.size else None,
    }

    # An edge between two distances is nobody's: leave out where depth jumps
    # within two pixels of it, at each size.
    closeness = 1.0 - code  # near / distance: its ratio is the ratio of the distances
    steady, distances = [], []
    for level in levels:
        near = _centres(closeness, level["factor"])
        highest = _neighbourhood(_neighbourhood(near, np.maximum), np.maximum)
        lowest = _neighbourhood(_neighbourhood(near, np.minimum), np.minimum)
        steady.append(highest / np.maximum(lowest, 1e-6) < 1.1)
        distances.append(_centres(meters, level["factor"])[2:-2, 2:-2])
    bands = []
    for nearest, farthest in zip(BANDS[:-1], BANDS[1:]):
        inside = [(d >= nearest) & (d < farthest) for d in distances]
        share = float(inside[0].mean())
        if share < 0.0005:
            continue
        entry = {"from_m": nearest, "to_m": None if math.isinf(farthest) else farthest, "share": round(share, 4)}
        entry.update(pick_blur(levels, [i & s for i, s in zip(inside, steady)]) or {})
        if have_lens:
            typical = float(np.median(distances[0][inside[0]]))
            entry["coc_px"] = round(coc_radius_px(typical, focus, focal, f_number, long_side), 2)
        bands.append(entry)

    measured = [b for b in bands if "sigma_px" in b]
    if measured:
        best = min(measured, key=lambda b: b["sigma_px"])
        report["depth"]["sharpest_band_m"] = [best["from_m"], best["to_m"]]
        report["depth"]["sharpest_sigma_px"] = best["sigma_px"]
        # What a sharp edge of the camera reads: the sharpest band, when there
        # is a sharp one; in a photo where nothing is sharp, SHARP_SIGMA.
        base = min(best["sigma_px"], SHARP_SIGMA)
        for band in measured:
            extra = max(band["sigma_px"] ** 2 - base**2, 0.0)
            band["blur_radius_px"] = round(RADIUS_PER_SIGMA * math.sqrt(extra), 2)
    report["bands"] = bands
    return report


def flags(report: dict, meta: dict) -> list[str]:
    """What is worth a second look in a photo, in words."""
    found: list[str] = []
    exposure = report.get("exposure", {})
    if exposure.get("clipped_high", 0) > 0.05:
        found.append(f"overexposed: {exposure['clipped_high']:.0%} of the frame is burnt out")
    if exposure.get("mean", 128) < 25:
        found.append(f"underexposed: mean level {exposure['mean']:.0f} of 255")

    shutter = report.get("shutter", {})
    ratio = shutter.get("actual_over_nominal")
    if ratio is not None and abs(ratio - 1.0) > 0.15 and shutter.get("nominal_s", 0) >= 1 / 30:
        found.append(f"the shutter was open {shutter['actual_s']:.3f} s, {ratio:.2f} times the {shutter['nominal_s']:.3f} s asked for")
    if shutter.get("nominal_s", 0) >= 0.25 and shutter.get("frames", 99) <= 1:
        found.append("a long exposure made of a single frame")

    depth, lens = report.get("depth", {}), report.get("lens", {})
    band = depth.get("sharpest_band_m")
    if band and lens:
        focus = lens["focus_m"]
        nearest, farthest = band[0], band[1] if band[1] is not None else math.inf
        # One band of margin on each side: the bands are coarse.
        if focus < nearest / 1.45 or focus > farthest * 1.45:
            far_text = "infinity" if math.isinf(farthest) else f"{farthest:g} m"
            found.append(f"the sharpest distance is {nearest:g} m to {far_text}, the focus says {focus:.2f} m")
    middle = depth.get("middle_m")
    if middle and lens and meta.get("FocusMode") != "MF" and meta.get("FocusArea") is not None:
        focus = lens["focus_m"]
        if focus > 0 and not (0.67 < middle / focus < 1.5):
            found.append(f"the middle of the frame is at {middle:.2f} m, the focus at {focus:.2f} m")
    if abs(shutter.get("gain_minus_expected_stops", 0.0)) > 0.1:
        found.append(f"the gain is {shutter['gain_minus_expected_stops']:+.2f} stops away from what scene and settings give")
    for entry in report.get("bands", []):
        if "blur_radius_px" not in entry or "coc_px" not in entry:
            continue
        expected, got = entry["coc_px"], entry["blur_radius_px"]
        far_text = "infinity" if entry["to_m"] is None else f"{entry['to_m']:g} m"
        # The measurement is good to a third; a reading marked at_least is a floor, not a value.
        if expected >= 6.0 and got < expected * 0.4 and not entry.get("at_least"):
            found.append(f"{entry['from_m']:g} m to {far_text} should be blurred by {expected:.0f} px and measures {got:.1f} px")
        elif expected <= 1.0 and got > 4.0:
            found.append(f"{entry['from_m']:g} m to {far_text} should be sharp and measures a blur of {got:.1f} px")
    return found
