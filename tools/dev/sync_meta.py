"""Brings to the test copy the Unity identifiers of the real project.

Usage: python sync_meta.py REAL_ASSETS COPY_ASSETS

For each `.meta` of `Assets/VRCam` in the real project that is missing in the
copy or has another identifier, copies the `.meta` and, if it does not exist in
the copy, also the file it accompanies. Files that only exist in the copy are
not touched. unity-test.sh uses it before opening Unity.
"""
import os
import shutil
import sys


def guid(path):
    try:
        with open(path, encoding="utf-8") as handle:
            for line in handle:
                if line.startswith("guid:"):
                    return line.split()[1]
    except OSError:
        pass
    return None


def main():
    # The Windows console is not always in UTF-8.
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    real, copy = sys.argv[1], sys.argv[2]
    metas = [os.path.join(real, "VRCam.meta")]
    for folder, _, files in os.walk(os.path.join(real, "VRCam")):
        metas += [os.path.join(folder, name) for name in files if name.endswith(".meta")]
    changed = 0
    for meta in sorted(metas):
        if not os.path.isfile(meta):
            continue
        target = os.path.join(copy, os.path.relpath(meta, real))
        if guid(target) == guid(meta):
            continue
        asset, target_asset = meta[:-5], target[:-5]
        os.makedirs(os.path.dirname(target), exist_ok=True)
        if os.path.isdir(asset):
            os.makedirs(target_asset, exist_ok=True)
        elif not os.path.exists(target_asset):
            if not os.path.isfile(asset):
                continue
            shutil.copy2(asset, target_asset)
        shutil.copy2(meta, target)
        changed += 1
    print(f"Identifiers taken from the real project: {changed}")


if __name__ == "__main__":
    main()
