#!/usr/bin/env python3
"""Puts together what the buyer downloads: one folder and its zip.

    dist/VRCam-<version>/
        VRCam-<version>.unitypackage          the camera, for Unity
        VRCamCompanion-Setup-<version>.exe    the installer of the app
        Guide.en.html, Guide.es.html, Guide.ja.html
        README.txt                            what each file is and the steps, in the three languages
        SHA256SUMS.txt
        (whatever is in tools/release/extras: the terms of use, for example)
    dist/VRCam-<version>.zip                  that folder, zipped
    dist/VRCam-<version>.manifest.tsv         what the Unity package carries, for check-package.sh

The version is the one in companion/Cargo.toml: one number for the whole
product. Everything comes from the files git tracks; the script says so if
there are changes that are not committed.

Usage: python tools/release/release.py [--publisher NAME] [--skip-app-build]
       python tools/release/release.py --prop      only the camera, in dist/prop

It needs Python with the `markdown` package (pip install markdown), and what
companion/installer/build.ps1 needs: cargo and NSIS.
"""
import argparse
import hashlib
import html
import os
import re
import shutil
import subprocess
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import make_unitypackage  # noqa: E402

GUIDES = [("en", "Assets/VRCam/README.md"), ("es", "Assets/VRCam/README.es.md"), ("ja", "Assets/VRCam/README.ja.md")]

PAGE = """<!DOCTYPE html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
  :root {{ color-scheme: light dark; --text: #1c1c1e; --soft: #5b5b62; --line: #d9d9de; --paper: #ffffff; --band: #f4f4f6; --mark: #b25e00; }}
  @media (prefers-color-scheme: dark) {{ :root {{ --text: #e8e8ea; --soft: #a2a2aa; --line: #3a3a40; --paper: #17171a; --band: #222226; --mark: #f0a030; }} }}
  body {{ margin: 0; background: var(--paper); color: var(--text); font: 16px/1.6 "Segoe UI", "Yu Gothic UI", "Hiragino Sans", system-ui, sans-serif; }}
  main {{ max-width: 46rem; margin: 0 auto; padding: 2.5rem 1.25rem 4rem; }}
  h1 {{ font-size: 1.9rem; line-height: 1.25; margin: 0 0 1rem; }}
  h2 {{ font-size: 1.4rem; margin: 2.6rem 0 0.6rem; padding-top: 1.2rem; border-top: 1px solid var(--line); }}
  h3 {{ font-size: 1.12rem; margin: 2rem 0 0.4rem; }}
  h4 {{ font-size: 1rem; margin: 1.5rem 0 0.3rem; }}
  a {{ color: var(--mark); }}
  code {{ font: 0.9em Consolas, "Cascadia Mono", monospace; background: var(--band); padding: 0.1em 0.35em; border-radius: 4px; }}
  blockquote {{ margin: 1rem 0; padding: 0.1rem 1rem; border-left: 3px solid var(--mark); color: var(--soft); }}
  .table {{ overflow-x: auto; margin: 1rem 0; }}
  table {{ border-collapse: collapse; width: 100%; font-size: 0.94rem; }}
  th, td {{ text-align: left; vertical-align: top; padding: 0.5rem 0.7rem; border-bottom: 1px solid var(--line); }}
  th {{ background: var(--band); font-weight: 600; }}
  li {{ margin: 0.25rem 0; }}
  hr {{ border: 0; border-top: 1px solid var(--line); margin: 2.5rem 0; }}
</style>
</head>
<body>
<main>
{body}
</main>
</body>
</html>
"""


# What the zip carries of the licenses: the one of the app and the one of the camera.
LICENSES = [("companion/installer/LICENSE.txt", "LICENSE-Companion.txt"), ("Assets/VRCam/LICENSE.md", "LICENSE-Camera.md")]


def run(*command, cwd=ROOT):
    return subprocess.run(command, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace")


def version():
    with open(os.path.join(ROOT, "companion", "Cargo.toml"), encoding="utf-8") as handle:
        found = re.search(r'^version\s*=\s*"(\d+\.\d+\.\d+)"', handle.read(), re.M)
    if not found:
        raise SystemExit("The version was not found in companion/Cargo.toml.")
    return found.group(1)


def prop_version():
    """The version of the camera, which goes on its own (see `--prop`)."""
    with open(os.path.join(ROOT, "Assets", "VRCam", "Editor", "Installer", "VRCamUpdates.cs"), encoding="utf-8") as handle:
        return re.search(r'const string Version = "(\d+\.\d+\.\d+)"', handle.read()).group(1)


def build_prop(folder):
    """What the release `prop-v…` on GitHub carries: the Unity package and the guides."""
    name = "VRCam-" + prop_version()
    if os.path.isdir(folder):
        shutil.rmtree(folder)
    os.makedirs(folder)
    try:
        report = make_unitypackage.build(ROOT, os.path.join(folder, name + ".unitypackage"), os.path.join(ROOT, "dist", name + ".prop.manifest.tsv"))
    except make_unitypackage.PackageError as problem:
        raise SystemExit(str(problem))
    for lang, source in GUIDES:
        render_guide(lang, source, os.path.join(folder, "Guide.%s.html" % lang))
    print("%s: %d files in the Unity package" % (folder, report["files"]))


def uncommitted():
    result = run("git", "status", "--porcelain")
    return [line for line in result.stdout.splitlines() if line.strip()]


def build_installer(number, publisher, skip_build):
    script = os.path.join(ROOT, "companion", "installer", "build.ps1")
    command = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", script]
    if publisher:
        command += ["-Publisher", publisher]
    if skip_build:
        command.append("-SkipBuild")
    done = subprocess.run(command, cwd=ROOT)
    if done.returncode != 0:
        raise SystemExit("The installer could not be built.")
    installer = os.path.join(ROOT, "companion", "installer", "dist", "VRCamCompanion-Setup-%s.exe" % number)
    if not os.path.isfile(installer):
        raise SystemExit(installer + " is missing after the build.")
    return installer


def render_guide(lang, source, target):
    try:
        import markdown
    except ImportError:
        raise SystemExit("The `markdown` package of Python is missing: pip install markdown")
    with open(os.path.join(ROOT, source), encoding="utf-8") as handle:
        text = handle.read()
    # The guides link to each other by the name they have in the repository.
    for code, path in GUIDES:
        text = text.replace("](%s)" % os.path.basename(path), "](Guide.%s.html)" % code)
    left = re.findall(r"\]\((?!https?://|#|Guide\.)([^)]+)\)", text)
    if left:
        raise SystemExit("%s links to files the buyer does not get: %s" % (source, ", ".join(sorted(set(left)))))
    body = markdown.markdown(text, extensions=["tables", "sane_lists"], output_format="html5")
    body = body.replace("<table>", '<div class="table"><table>').replace("</table>", "</table></div>")
    title = re.search(r"^# (.+)$", text, re.M)
    page = PAGE.format(lang=lang, title=html.escape(title.group(1) if title else "Nitro Cam"), body=body)
    with open(target, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(page)


def write_readme(number, target):
    with open(os.path.join(HERE, "zip-readme.txt"), encoding="utf-8") as handle:
        text = handle.read().replace("{version}", number)
    # With a byte order mark and Windows line ends, so that Notepad shows the Japanese on any Windows.
    with open(target, "w", encoding="utf-8-sig", newline="\r\n") as handle:
        handle.write(text)


def checksum(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def main():
    parser = argparse.ArgumentParser(description="Puts together the folder and the zip the buyer downloads.")
    parser.add_argument("--publisher", default="", help="who publishes the app: it goes into the installer's data")
    parser.add_argument("--skip-app-build", action="store_true", help="use the executable already in companion/target/release")
    parser.add_argument("--prop", action="store_true", help="only the camera, with its own version: what its release on GitHub carries")
    arguments = parser.parse_args()
    # Line by line, so that what the build of the installer prints stays in its place when the output is piped.
    sys.stdout.reconfigure(line_buffering=True)

    if arguments.prop:
        build_prop(os.path.join(ROOT, "dist", "prop"))
        return 0

    number = version()
    name = "VRCam-" + number
    dist = os.path.join(ROOT, "dist")
    folder = os.path.join(dist, name)
    notes = []

    changes = uncommitted()
    if changes:
        notes.append("%d changes are not committed: this package does not match a commit" % len(changes))

    print("== Nitro Cam Companion %s: app and installer" % number)
    installer = build_installer(number, arguments.publisher, arguments.skip_app_build)
    if not arguments.publisher:
        notes.append("the installer does not say who publishes the app (--publisher)")
    notes.append("the installer and the app are not signed: Windows shows the unknown publisher warning")

    if os.path.isdir(folder):
        shutil.rmtree(folder)
    os.makedirs(folder)
    shutil.copy2(installer, folder)

    print("== Unity package")
    package = os.path.join(folder, name + ".unitypackage")
    try:
        report = make_unitypackage.build(ROOT, package, os.path.join(dist, name + ".manifest.tsv"))
    except make_unitypackage.PackageError as problem:
        raise SystemExit(str(problem))
    print("%d files in %d folders, %.1f MB packed; %d left out (the generator and the source model)" % (
        report["files"], report["folders"], os.path.getsize(package) / 1e6, len(report["left_out"])))

    print("== Guides")
    for lang, source in GUIDES:
        render_guide(lang, source, os.path.join(folder, "Guide.%s.html" % lang))
    write_readme(number, os.path.join(folder, "README.txt"))

    for source, target in LICENSES:
        shutil.copy2(os.path.join(ROOT, source), os.path.join(folder, target))

    extras = os.path.join(HERE, "extras")
    if os.path.isdir(extras):
        for each in sorted(os.listdir(extras)):
            if os.path.isfile(os.path.join(extras, each)) and not each.startswith("."):
                shutil.copy2(os.path.join(extras, each), folder)

    files = sorted(each for each in os.listdir(folder) if each != "SHA256SUMS.txt")
    with open(os.path.join(folder, "SHA256SUMS.txt"), "w", encoding="utf-8", newline="\n") as handle:
        for each in files:
            handle.write("%s  %s\n" % (checksum(os.path.join(folder, each)), each))

    archive = os.path.join(dist, name + ".zip")
    if os.path.exists(archive):
        os.remove(archive)
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as packed:
        for each in sorted(os.listdir(folder)):
            packed.write(os.path.join(folder, each), name + "/" + each)

    print()
    print("Folder: " + folder)
    for each in sorted(os.listdir(folder)):
        print("  %-42s %8.1f KB" % (each, os.path.getsize(os.path.join(folder, each)) / 1024))
    print("Zip:    %s (%.1f MB)" % (archive, os.path.getsize(archive) / 1e6))
    print("SHA-256 of the zip: " + checksum(archive))
    for note in notes:
        print("NOTE: " + note)
    print("Next: tools/release/check-package.sh imports the Unity package into a clean project and checks it.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
