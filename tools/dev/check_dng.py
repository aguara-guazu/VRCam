import sys, numpy as np, tifffile
path = sys.argv[1]
with tifffile.TiffFile(path) as t:
    print("pages:", len(t.pages), "series:", len(t.series))
    p = t.pages[0]
    print("IFD0:", p.shape, p.dtype, "photometric", p.photometric, "compression", p.compression)
    for tag in p.tags.values():
        v = tag.value
        if isinstance(v, (bytes, str)) and len(v) > 70: v = str(v[:70]) + "..."
        print(f"  {tag.code:6d} {tag.name:28s} {v}")
    a = p.asarray()
    print("  raw min/max/mean:", a.min(), a.max(), round(float(a.mean()), 1))
    subs = p.pages if p.pages else []
    for sp in subs:
        print("SubIFD:", sp.shape, sp.dtype, "subfile", sp.tags.get(254).value if sp.tags.get(254) else None, "photometric", sp.tags[262].value)
        d = sp.asarray()
        print("  depth min/max:", d.min(), d.max())
    exif = p.tags.get(34665)
    print("ExifIFD:", {k: v for k, v in (exif.value.items() if exif else [])})
try:
    import rawpy
    with rawpy.imread(path) as r:
        print("LibRaw:", r.raw_type, r.sizes.raw_width, r.sizes.raw_height, "colors", r.num_colors, "white", r.white_level, "black", r.black_level_per_channel)
        rgb = r.postprocess(use_camera_wb=True, no_auto_bright=True, output_bps=8)
        print("LibRaw developed:", rgb.shape, rgb.dtype, "mean", rgb.mean(axis=(0,1)).round(1))
except Exception as e:
    print("LibRaw ERROR:", type(e).__name__, e)
