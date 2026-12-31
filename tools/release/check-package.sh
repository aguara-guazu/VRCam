#!/bin/bash
# Imports the Unity package into a project that never had Nitro Cam, the way a
# buyer does, and checks it there in headless Unity (batch mode).
#
# Usage: tools/release/check-package.sh [PACKAGE.unitypackage [MANIFEST.tsv]]
#
# Without arguments it takes what release.py left in dist/ for the version in
# companion/Cargo.toml.
#
# The project is a copy of this one's packages and settings (the VRChat SDK
# and VRCFury) with an empty Assets folder and without the MCP for Unity
# package, which opens a port at startup.
# Optional variables:
#   VRCAM_RELEASE_PROJECT  folder of the copy (by default, in the temp folder)
#   UNITY_EXE              Unity executable
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
REAL="$(cd "$HERE/../.." && pwd)"
T="${VRCAM_RELEASE_PROJECT:-/tmp/vrcam-releasecheck}"
UNITY="${UNITY_EXE:-/c/Program Files/Unity/Hub/Editor/2022.3.22f1/Editor/Unity.exe}"
CLASS="VRCam.ReleaseCheck.VRCamReleaseCheck"

VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$REAL/companion/Cargo.toml" | head -1)"
PACKAGE="${1:-$REAL/dist/VRCam-$VERSION/VRCam-$VERSION.unitypackage}"
MANIFEST="${2:-$REAL/dist/VRCam-$VERSION.manifest.tsv}"
for needed in "$PACKAGE" "$MANIFEST"; do
  if [ ! -f "$needed" ]; then
    echo "$needed is missing. Run tools/release/release.py first."
    exit 1
  fi
done

if [ ! -d "$T/Packages" ]; then
  echo "Creating the clean project in $T (the first import takes several minutes)."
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

# Each run starts without Nitro Cam: what is checked is the import itself.
rm -rf "$T/Assets/VRCam" "$T/Assets/VRCam.meta" "$T/Assets/_ReleaseCheck" "$T/Assets/_ReleaseCheck.meta"
mkdir -p "$T/Assets/_ReleaseCheck/Editor"
cp "$HERE/VRCamReleaseCheck.cs" "$T/Assets/_ReleaseCheck/Editor/"

export VRCAM_PACKAGE="$(cygpath -w "$PACKAGE")"
export VRCAM_MANIFEST="$(cygpath -w "$MANIFEST")"
CODE=0
for STEP in Import Check; do
  LOG="$T/$STEP.log"
  rm -f "$LOG"
  # The import step ends itself: Unity imports a package some time after it
  # is asked to, and with -quit it would leave before doing it.
  QUIT="-quit"
  if [ "$STEP" = "Import" ]; then QUIT=""; fi
  "$UNITY" -batchmode -projectPath "$(cygpath -w "$T")" -executeMethod "$CLASS.$STEP" $QUIT -logFile "$(cygpath -w "$LOG")"
  CODE=$?
  # On a second run, the import step starts by compiling what the project
  # remembers from the run before, whose files were deleted above: those
  # compiler messages say nothing about the package. What counts is the
  # check step, which compiles what the import left.
  SHOW="VRCAM-RELEASE:"
  if [ "$STEP" = "Check" ]; then SHOW="error CS\|Shader error\|VRCAM-RELEASE:"; fi
  grep -n "$SHOW" "$LOG" | head -100
  if [ $CODE -ne 0 ]; then
    echo "Unity exited with code $CODE in the $STEP step. Log: $LOG"
    exit $CODE
  fi
done
echo "The package passed the check. Logs: $T/Import.log and $T/Check.log"
exit 0
