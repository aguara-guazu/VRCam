#!/usr/bin/env python3
"""Builds the Unity package the buyer imports, without opening Unity.

A .unitypackage is a gzipped tar with one folder per asset, named with the
asset's identifier (GUID): `asset` (the file; a folder has none), `asset.meta`
and `pathname` (where it goes in the project). Writing it from the files git
tracks keeps the identifiers of the project, so every reference inside the
prefab still resolves after the import.

What goes in is `Assets/VRCam` as git tracks it, except what EXCLUDED lists.
Before writing anything the script checks that the result is whole:

- no file is a Git LFS pointer (a clone without `git lfs pull`);
- every file has its .meta and no identifier is repeated;
- every reference of a delivered file points to another delivered file, to a
  package the buyer installs (ALLOWED_PACKAGES) or to something built into
  Unity;
- every delivered file is used by the prefab or is listed in EXTRAS;
- every `#include "VRCam…"` of a shader finds its file.

Usage: make_unitypackage.py OUTPUT.unitypackage [--root REPO] [--manifest FILE]
"""
import argparse
import gzip
import io
import os
import re
import subprocess
import sys
import tarfile

PRODUCT = "Assets/VRCam"
PREFAB = "Assets/VRCam/Prefabs/VRCam.prefab"

# What stays out of the package, and why.
EXCLUDED = [
    (
        re.compile(r"^Assets/VRCam/Editor/[^/]+\.(cs|asmdef)$"),
        "the generator of the prefab: the buyer gets the prefab already generated. Without it there is no "
        "'Rebuild prefab' menu to press by mistake, and no code compiled against the API of VRCFury",
    ),
    (
        re.compile(r"^Assets/VRCam/Models/[^/]+\.fbx$"),
        "the source model: the prefab uses the mesh baked from it, in Generated/Meshes",
    ),
]

# What goes in without being referenced from the prefab.
EXTRAS = [
    re.compile(r"^Assets/VRCam/Editor/Installer/"),          # the Tools > Nitro Cam > Install… window
    re.compile(r"^Assets/VRCam/Shaders/[^/]+\.cginc$"),      # included by path from the shaders
    re.compile(r"^Assets/VRCam/README(\.[a-z]+)?\.md$"),     # the user guide
    re.compile(r"^Assets/VRCam/LICENSE\.md$"),               # its license, which asks to travel with it
    re.compile(r"^Assets/VRCam/Icons/LUCIDE-LICENSE\.txt$"),  # the license of the icons
]

# Packages a delivered file may reference: the ones the guide asks the buyer for.
ALLOWED_PACKAGES = ["com.vrchat.base", "com.vrchat.avatars", "com.vrcfury.vrcfury"]

# Resources built into Unity ("Library/unity default resources" and "Resources/unity_builtin_extra").
BUILTIN = {"0000000000000000e000000000000000", "0000000000000000f000000000000000"}

GUID_LINE = re.compile(r"^guid:\s*([0-9a-f]{32})\s*$", re.M)
GUID_REF = re.compile(r"guid:\s*([0-9a-f]{32})")
INCLUDE = re.compile(r'^\s*#include\s+"([^"]+)"', re.M)
LFS_POINTER = b"version https://git-lfs.github.com/spec/v1"
# Files Unity writes as text (YAML), where references to other files appear.
TEXT_ASSETS = (".prefab", ".mat", ".asset", ".controller", ".renderTexture", ".anim", ".unity", ".overrideController", ".mask")


class PackageError(Exception):
    pass


def git(root, *arguments):
    return subprocess.run(["git", "-C", root, *arguments], capture_output=True, check=True).stdout


def tracked_files(root):
    # The .meta of the product folder sits next to it, not inside it.
    names = git(root, "ls-files", "-z", "--", PRODUCT, PRODUCT + ".meta").decode("utf-8").split("\0")
    return sorted(name for name in names if name)


def commit_time(root):
    try:
        return int(git(root, "log", "-1", "--format=%ct").decode("ascii").strip())
    except (subprocess.CalledProcessError, ValueError):
        return 0


def read_guid(path):
    with open(path, encoding="utf-8", errors="replace") as handle:
        found = GUID_LINE.search(handle.read())
    return found.group(1) if found else None


def excluded_reason(name):
    for pattern, reason in EXCLUDED:
        if pattern.search(name):
            return reason
    return None


def package_guids(root, package):
    """Identifiers of the files of one of the project's packages."""
    found = set()
    base = os.path.join(root, "Packages", package)
    for folder, _folders, files in os.walk(base):
        for name in files:
            if name.endswith(".meta"):
                guid = read_guid(os.path.join(folder, name))
                if guid:
                    found.add(guid)
    return found


def references(root, name, own):
    """Identifiers a delivered file points to, from its content and from its .meta."""
    found = set()
    candidates = [name + ".meta"]
    if name.endswith(TEXT_ASSETS):
        candidates.append(name)
    for candidate in candidates:
        path = os.path.join(root, candidate)
        if os.path.isfile(path):
            with open(path, encoding="utf-8", errors="replace") as handle:
                found.update(GUID_REF.findall(handle.read()))
    found.discard(own)
    return found


def plan(root):
    """Decides what the package carries and checks that it is whole.

    Returns (entries, report). Each entry is (path, guid, is_folder).
    """
    tracked = tracked_files(root)
    if not tracked:
        raise PackageError("git tracks nothing under " + PRODUCT + " in " + root)
    tracked_set = set(tracked)
    problems = []

    files = []
    left_out = []
    for name in tracked:
        if name.endswith(".meta"):
            continue
        reason = excluded_reason(name)
        if reason:
            left_out.append((name, reason))
        else:
            files.append(name)

    # Every folder between the product root and a delivered file, the root included.
    folders = set()
    for name in files:
        folder = os.path.dirname(name)
        while folder and folder != "Assets":
            folders.add(folder)
            folder = os.path.dirname(folder)

    guid_of = {}
    for name in sorted(folders) + files:
        meta = name + ".meta"
        if meta not in tracked_set or not os.path.isfile(os.path.join(root, meta)):
            problems.append(name + ": its .meta is not in the repository")
            continue
        guid = read_guid(os.path.join(root, meta))
        if not guid:
            problems.append(meta + ": no identifier (guid) in it")
            continue
        guid_of[name] = guid
    path_of = {}
    for name, guid in guid_of.items():
        if guid in path_of:
            problems.append("the identifier " + guid + " is repeated: " + path_of[guid] + " and " + name)
        path_of[guid] = name

    for name in files:
        with open(os.path.join(root, name), "rb") as handle:
            if handle.read(len(LFS_POINTER)) == LFS_POINTER:
                problems.append(name + ": it is a Git LFS pointer, not the file. Run `git lfs pull`")

    # Where the identifiers of what was left out and of the rest of the project are.
    left_out_guid = {}
    for name, _reason in left_out:
        guid = read_guid(os.path.join(root, name + ".meta")) if os.path.isfile(os.path.join(root, name + ".meta")) else None
        if guid:
            left_out_guid[guid] = name
    allowed = {package: package_guids(root, package) for package in ALLOWED_PACKAGES}

    used_packages = {}
    edges = {}
    for name in files:
        targets = set()
        for guid in references(root, name, guid_of.get(name)):
            if guid in path_of:
                targets.add(path_of[guid])
            elif guid in BUILTIN:
                continue
            elif guid in left_out_guid:
                problems.append(name + ": it references " + left_out_guid[guid] + ", which is left out of the package")
            else:
                package = next((p for p, guids in allowed.items() if guid in guids), None)
                if package:
                    used_packages.setdefault(package, set()).add(name)
                else:
                    problems.append(name + ": it references " + guid + ", which is neither in the package nor in " + ", ".join(ALLOWED_PACKAGES))
        edges[name] = targets

    if PREFAB not in guid_of:
        problems.append(PREFAB + " is not in the package")
    reached = {PREFAB}
    queue = [PREFAB]
    while queue:
        for target in edges.get(queue.pop(), ()):
            if target not in reached:
                reached.add(target)
                queue.append(target)
    for name in files:
        if name not in reached and not any(pattern.search(name) for pattern in EXTRAS):
            problems.append(name + ": the prefab does not use it and it is not listed in EXTRAS. Add it there, or to EXCLUDED")

    delivered = set(files)
    for name in files:
        if not name.endswith((".shader", ".cginc")):
            continue
        with open(os.path.join(root, name), encoding="utf-8", errors="replace") as handle:
            for included in INCLUDE.findall(handle.read()):
                if os.path.basename(included).startswith("VRCam"):
                    target = os.path.normpath(os.path.join(os.path.dirname(name), included)).replace("\\", "/")
                    if target not in delivered:
                        problems.append(name + ': #include "' + included + '" is not in the package')

    if problems:
        raise PackageError("The package would not be whole:\n  " + "\n  ".join(problems))

    entries = [(name, guid_of[name], True) for name in sorted(folders)] + [(name, guid_of[name], False) for name in files]
    entries.sort(key=lambda entry: entry[0])
    report = {
        "files": len(files),
        "folders": len(folders),
        "bytes": sum(os.path.getsize(os.path.join(root, name)) for name in files),
        "left_out": left_out,
        "packages": {package: len(users) for package, users in sorted(used_packages.items())},
    }
    return entries, report


def write(root, entries, output):
    """Writes the package. The same input gives the same bytes: no dates of today, no user names."""
    stamp = commit_time(root)

    def add(archive, name, data):
        info = tarfile.TarInfo(name)
        info.size = len(data)
        info.mtime = stamp
        info.mode = 0o644
        archive.addfile(info, io.BytesIO(data))

    os.makedirs(os.path.dirname(os.path.abspath(output)), exist_ok=True)
    with open(output, "wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=stamp) as packed:
            with tarfile.open(fileobj=packed, mode="w", format=tarfile.USTAR_FORMAT) as archive:
                for name, guid, is_folder in entries:
                    if not is_folder:
                        with open(os.path.join(root, name), "rb") as handle:
                            add(archive, guid + "/asset", handle.read())
                    with open(os.path.join(root, name + ".meta"), "rb") as handle:
                        add(archive, guid + "/asset.meta", handle.read())
                    add(archive, guid + "/pathname", name.encode("utf-8"))


def write_manifest(entries, path):
    """One line per entry, for the check in Unity: identifier, kind and path."""
    with open(path, "w", encoding="utf-8", newline="\n") as handle:
        for name, guid, is_folder in entries:
            handle.write(guid + "\t" + ("folder" if is_folder else "file") + "\t" + name + "\n")


def build(root, output, manifest=None):
    entries, report = plan(root)
    write(root, entries, output)
    if manifest:
        write_manifest(entries, manifest)
    return report


def main():
    parser = argparse.ArgumentParser(description="Builds the Unity package of Nitro Cam without opening Unity.")
    parser.add_argument("output", help="the .unitypackage to write")
    parser.add_argument("--root", default=os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..")), help="root of the repository")
    parser.add_argument("--manifest", help="also write the list of what the package carries, for check-package.sh")
    arguments = parser.parse_args()
    try:
        report = build(os.path.abspath(arguments.root), arguments.output, arguments.manifest)
    except PackageError as problem:
        print(problem, file=sys.stderr)
        return 1
    print("%s: %d files in %d folders, %.1f MB before compression, %.1f MB packed" % (
        arguments.output, report["files"], report["folders"], report["bytes"] / 1e6, os.path.getsize(arguments.output) / 1e6))
    for name, reason in report["left_out"]:
        print("  left out: " + name)
    for package, count in report["packages"].items():
        print("  needs %s (%d files reference it)" % (package, count))
    return 0


if __name__ == "__main__":
    sys.exit(main())
