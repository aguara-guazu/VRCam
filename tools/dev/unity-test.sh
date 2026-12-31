#!/bin/bash
# Tests the prop in headless Unity (batch mode), on a copy of the project.
#
# Usage: tools/dev/unity-test.sh [nographics | phone | screen | touch]
#
# `phone` runs only the test of the phone mode (VRCamPhoneTest.cs), `screen`
# only the images of the screen and `touch` only what a touch on it does
# (VRCamScreenTest.cs). With a copy each they can run at the same time.
#
# The copy carries the project's packages and settings, but not the
# MCP for Unity package, which opens a port at startup and is not needed here.
# Optional variables:
#   VRCAM_TEST_PROJECT  folder of the copy (by default, in the temp folder)
#   UNITY_EXE           Unity executable
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
REAL="$(cd "$HERE/../.." && pwd)"
T="${VRCAM_TEST_PROJECT:-/tmp/vrcam-unitytest}"
UNITY="${UNITY_EXE:-/c/Program Files/Unity/Hub/Editor/2022.3.22f1/Editor/Unity.exe}"
METHOD="VRCam.EditorTools.Dev.VRCamDevTest.Run"
OUT="testout"
if [ "${1:-}" = "phone" ]; then METHOD="VRCam.EditorTools.Dev.VRCamPhoneTest.Run"; OUT="testout-phone"; fi
if [ "${1:-}" = "screen" ]; then METHOD="VRCam.EditorTools.Dev.VRCamDevTest.RunScreen"; OUT="testout-screen"; fi
if [ "${1:-}" = "touch" ]; then METHOD="VRCam.EditorTools.Dev.VRCamDevTest.RunTouch"; OUT="testout-touch"; fi

if [ ! -d "$T/Packages" ]; then
  echo "Creating the test copy in $T (the first import takes several minutes)."
  mkdir -p "$T"
  cp -r "$REAL/Packages" "$REAL/ProjectSettings" "$T/"
  rm -f "$T/Packages/packages-lock.json"
  python - "$(cygpath -w "$T/Packages/manifest.json")" <<'PY'
import json, sys
path = sys.argv[1]
manifest = json.load(open(path, encoding="utf-8"))
manifest["dependencies"] = {k: v for k, v in manifest["dependencies"].items() if "unity-mcp" not in k}
manifest.pop("scopedRegistries", None)
json.dump(manifest, open(path, "w", encoding="utf-8"), indent=2)
PY
fi

# Only the hand-made files (shaders, scripts, the model of the phone and the
# icons of the menu): the .meta files and the generated ones are created in
# the copy.
mkdir -p "$T/Assets/VRCam/Editor/Dev"
(cd "$REAL/Assets/VRCam" && find Shaders Editor Models Icons -type f ! -name "*.meta" -print0 |
  while IFS= read -r -d '' f; do
    mkdir -p "$T/Assets/VRCam/$(dirname "$f")"
    cp -u "$f" "$T/Assets/VRCam/$f"
  done)
cp -u "$HERE/VRCamDevTest.cs" "$HERE/VRCamScreenTest.cs" "$HERE/VRCamPhoneTest.cs" "$T/Assets/VRCam/Editor/Dev/"

# The identifiers (.meta) of the real project rule in the copy. That way what
# is generated here can be brought back with apply-generated.py without breaking
# the references between files.
python "$(cygpath -w "$HERE/sync_meta.py")" "$(cygpath -w "$REAL/Assets")" "$(cygpath -w "$T/Assets")" || exit 1

LOG="$T/run.log"
rm -f "$LOG"
EXTRA=""
if [ "${1:-}" = "nographics" ]; then EXTRA="-nographics"; fi
"$UNITY" -batchmode $EXTRA -projectPath "$(cygpath -w "$T")" -executeMethod "$METHOD" -quit -logFile "$(cygpath -w "$LOG")"
CODE=$?
grep -n "error CS\|Shader error\|Exception\|VRCAM:" "$LOG" | head -200
echo "Unity exited with code $CODE. Report and images: $T/$OUT"
exit $CODE
