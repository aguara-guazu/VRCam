"""Brings to the real project what the test generated in the copy.

Usage: python tools/dev/apply-generated.py [COPY_FOLDER] [--dry-run]

Leaves `Assets/VRCam/Generated` and `Assets/VRCam/Prefabs` of the real project
equal to those of the copy, with their `.meta`: copies what is new and what
changed, and deletes what the copy no longer has. It also brings the `.meta`
of `Assets/VRCam/Models`, `Shaders` and `Icons`: the model, the textures and
the icons are made by hand or by a tool, but the generator writes how they are
imported. First it checks that the Unity identifiers of the hand-made files
(shaders, scripts, models and icons) match on both sides; if they do not match
it touches nothing, because the references would end up broken. With --dry-run
it only says what it would do.
"""
import filecmp
import os
import shutil
import sys
import tempfile

FOLDERS = ("Generated", "Prefabs")
HAND_WRITTEN = ("Shaders", "Editor", "Models", "Icons")
# Hand-made folders whose `.meta` the generator writes.
SETTINGS = ("Models", "Shaders", "Icons")


def guid(path):
    try:
        with open(path, encoding="utf-8") as handle:
            for line in handle:
                if line.startswith("guid:"):
                    return line.split()[1]
    except OSError:
        pass
    return None


def files_under(root):
    found = set()
    for folder, _, names in os.walk(root):
        for name in names:
            found.add(os.path.relpath(os.path.join(folder, name), root))
    return found


def main():
    # The Windows console is not always in UTF-8.
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    args = [a for a in sys.argv[1:] if a != "--dry-run"]
    dry = "--dry-run" in sys.argv[1:]
    here = os.path.dirname(os.path.abspath(__file__))
    real = os.path.join(os.path.dirname(os.path.dirname(here)), "Assets", "VRCam")
    copy_root = args[0] if args else os.environ.get("VRCAM_TEST_PROJECT") or os.path.join(tempfile.gettempdir(), "vrcam-unitytest")
    copy = os.path.join(copy_root, "Assets", "VRCam")
    if not os.path.isfile(os.path.join(copy, "Prefabs", "VRCam.prefab")):
        sys.exit(f"There is no generated prefab in {copy}. Run tools/dev/unity-test.sh first.")

    different = []
    for folder in HAND_WRITTEN:
        for rel in sorted(files_under(os.path.join(real, folder))):
            if not rel.endswith(".meta"):
                continue
            theirs = guid(os.path.join(copy, folder, rel))
            if theirs is not None and theirs != guid(os.path.join(real, folder, rel)):
                different.append(os.path.join(folder, rel))
    for folder in FOLDERS:
        for rel in sorted(files_under(os.path.join(real, folder)) & files_under(os.path.join(copy, folder))):
            if rel.endswith(".meta") and guid(os.path.join(copy, folder, rel)) != guid(os.path.join(real, folder, rel)):
                different.append(os.path.join(folder, rel))
    if different:
        print("The Unity identifiers do not match between the copy and the real project:")
        for rel in different[:20]:
            print("  " + rel)
        sys.exit("Nothing was copied. Run tools/dev/unity-test.sh again: it takes the identifiers from the real project.")

    copied = removed = 0
    for folder in FOLDERS:
        source, target = os.path.join(copy, folder), os.path.join(real, folder)
        ours, theirs = files_under(source), files_under(target)
        for rel in sorted(ours):
            a, b = os.path.join(source, rel), os.path.join(target, rel)
            if os.path.isfile(b) and filecmp.cmp(a, b, shallow=False):
                continue
            print(("would copy   " if dry else "copied       ") + os.path.join(folder, rel))
            copied += 1
            if not dry:
                os.makedirs(os.path.dirname(b), exist_ok=True)
                shutil.copy2(a, b)
        for rel in sorted(theirs - ours):
            print(("would delete " if dry else "deleted      ") + os.path.join(folder, rel))
            removed += 1
            if not dry:
                os.remove(os.path.join(target, rel))
    for folder in SETTINGS:
        metas = [folder + ".meta"]
        metas += [os.path.join(folder, rel) for rel in sorted(files_under(os.path.join(copy, folder))) if rel.endswith(".meta")]
        for rel in metas:
            a, b = os.path.join(copy, rel), os.path.join(real, rel)
            # Only for what the real project has: the files themselves are not brought.
            if not os.path.isfile(a) or not os.path.exists(b[:-5]):
                continue
            if os.path.isfile(b) and filecmp.cmp(a, b, shallow=False):
                continue
            print(("would copy   " if dry else "copied       ") + rel)
            copied += 1
            if not dry:
                shutil.copy2(a, b)
    print(f"{'No changes applied (--dry-run): ' if dry else ''}{copied} files copied, {removed} deleted.")


if __name__ == "__main__":
    main()
