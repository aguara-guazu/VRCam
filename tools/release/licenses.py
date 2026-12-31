"""Writes the texts of the licenses that travel with the programs.

Usage: python tools/release/licenses.py [--check]

Writes
  companion/installer/LICENSE.txt               the license of the companion, without marks
  companion/installer/THIRD-PARTY-NOTICES.txt   what it carries that others made
  android/app/src/main/res/raw/license_vrcam.txt   the license of the app, for its screen of licenses

The first and the last ones come from LICENSE-NONCOMMERCIAL.md. The notices, from
the packages Cargo.lock names, as cargo has them on this computer. To be run again
when that license or the packages change; with --check it writes nothing and fails
if something is not up to date.

Needs cargo in the PATH.
"""
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TARGET = "x86_64-pc-windows-msvc"

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""

# What does not carry its text: who made it, as its own files say.
WITHOUT_TEXT = {"qrcodegen": "Copyright (c) Project Nayuki. https://www.nayuki.io/page/qr-code-generator-library"}
RUST = ("The Rust Standard Library", "https://www.rust-lang.org", "MIT OR Apache-2.0", "Copyright (c) The Rust Project Contributors\n\n" + MIT)


def plain(text):
    """Markdown as it is read, without its marks."""
    text = re.sub(r"\[([^\]]+)\]\((?:#[^)]*)\)", r"\1", text)
    text = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r"\1 (\2)", text)
    text = re.sub(r"^#+ (.+)$", lambda found: found.group(1).upper(), text, flags=re.M)
    text = re.sub(r"\*{1,3}([^*\n]+)\*{1,3}", r"\1", text)
    text = re.sub(r"<(https?://[^>]+)>", r"\1", text)
    return text.replace("`", "")


def packages():
    """What ends up in the program, and what builds it: not what only tests it."""
    done = subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET],
        cwd=os.path.join(ROOT, "companion"), capture_output=True, encoding="utf-8",
    )
    if done.returncode != 0:
        sys.exit(done.stderr)
    data = json.loads(done.stdout)
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    known = {package["id"]: package for package in data["packages"]}
    seen, left = set(), list(data["workspace_members"])
    while left:
        each = left.pop()
        if each not in seen:
            seen.add(each)
            left += [d["pkg"] for d in nodes[each]["deps"] if any(kind["kind"] is None for kind in d["dep_kinds"])]
    return sorted((known[each] for each in seen if known[each]["source"]), key=lambda package: (package["name"], package["version"]))


def texts(package):
    """The license that is taken where there are several to choose from, and the ones that go with it."""
    folder = os.path.dirname(package["manifest_path"])
    files = sorted(name for name in os.listdir(folder) if name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "UNLICENSE", "NOTICE")))
    files = [name for name in files if os.path.isfile(os.path.join(folder, name))]
    if not files:
        if package["name"] not in WITHOUT_TEXT:
            sys.exit(package["name"] + " carries no license: look for who made it and write it in WITHOUT_TEXT.")
        return [WITHOUT_TEXT[package["name"]] + "\n\n" + MIT]
    first = [name for name in files if "MIT" in name.upper()] or [name for name in files if name.upper().split(".")[0] in ("LICENSE", "LICENCE", "COPYING")] or files[:1]
    chosen = first[:1] + [name for name in files if "UNICODE" in name.upper() or name.upper().startswith("NOTICE")]
    out = []
    for name in chosen:
        with open(os.path.join(folder, name), encoding="utf-8", errors="replace") as handle:
            out.append("\n".join(line.rstrip() for line in handle.read().replace("\x0c", "").strip("\ufeff\n ").splitlines()))
    return out


def notices():
    by_text = {}
    for package in packages():
        for text in texts(package):
            by_text.setdefault(text, []).append("%s %s (%s)  %s" % (package["name"], package["version"], package["license"], package["repository"] or ""))
    name, page, license_, text = RUST
    by_text.setdefault(text, []).append("%s (%s)  %s" % (name, license_, page))
    line = "=" * 78
    out = [
        "Nitro Cam Companion carries these works of others, each one under its own license.",
        "Where there are several to choose from, the text is the one of the license taken.",
    ]
    for text, names in sorted(by_text.items(), key=lambda pair: pair[1][0].lower()):
        out += ["", line] + [each.rstrip() for each in names] + [line, "", text]
    return "\n".join(out) + "\n"


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] and not check:
        sys.exit(__doc__)
    with open(os.path.join(ROOT, "LICENSE-NONCOMMERCIAL.md"), encoding="utf-8") as handle:
        license_ = plain(handle.read())
    wanted = {
        "companion/installer/LICENSE.txt": license_,
        "companion/installer/THIRD-PARTY-NOTICES.txt": notices(),
        "android/app/src/main/res/raw/license_vrcam.txt": license_,
    }
    old = []
    for name, text in wanted.items():
        path = os.path.join(ROOT, name)
        current = None
        if os.path.isfile(path):
            with open(path, encoding="utf-8") as handle:
                current = handle.read()
        if current != text:
            old.append(name)
            if not check:
                with open(path, "w", encoding="utf-8", newline="\n") as handle:
                    handle.write(text)
    if check and old:
        sys.exit("Not up to date: %s. Run tools/release/licenses.py." % ", ".join(old))
    print("Written: " + ", ".join(old) if old else "Up to date.")


if __name__ == "__main__":
    main()
