#!/usr/bin/env python3
"""Brings the VRChat SDK and VRCFury into Packages/, as the Creator Companion does.

They are not in the repository. `make_unitypackage.py` needs their identifiers
to know that what the prefab refers to exists. The versions are the ones of
Packages/vpm-manifest.json. What is already there is left as it is.
"""
import hashlib
import io
import json
import os
import urllib.request
import zipfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FEEDS = ["https://packages.vrchat.com/official", "https://vcc.vrcfury.com/"]
WANTED = ["com.vrchat.base", "com.vrchat.avatars", "com.vrcfury.vrcfury"]


def read(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "VCC"}), timeout=120) as answer:
        return answer.read()


def main():
    with open(os.path.join(ROOT, "Packages", "vpm-manifest.json"), encoding="utf-8") as handle:
        locked = json.load(handle)["locked"]
    known = {}
    for feed in FEEDS:
        known.update(json.loads(read(feed))["packages"])
    for name in WANTED:
        folder = os.path.join(ROOT, "Packages", name)
        if os.path.isdir(folder):
            print(name, "is already there")
            continue
        version = known[name]["versions"][locked[name]["version"]]
        data = read(version["url"])
        expected = version.get("zipSHA256")
        if expected and hashlib.sha256(data).hexdigest() != expected.lower():
            raise SystemExit(name + ": the file is not the one of the list")
        with zipfile.ZipFile(io.BytesIO(data)) as packed:
            packed.extractall(folder)
        print(name, version["version"], "%.1f MB" % (len(data) / 1e6))


if __name__ == "__main__":
    main()
