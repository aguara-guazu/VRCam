#!/usr/bin/env bash
# Publishes the release with the three parts together, from the ones of each part.
# Their files are the same, byte for byte: they are downloaded, checked against
# the SHA-256 that GitHub keeps of them, and uploaded with a name without version.
# The workflow `release-all.yml` calls it.
#
# With DRY_RUN=1 it leaves the files and the notes in the folder `out` and
# publishes nothing.
set -euo pipefail
cd "$(dirname "$0")/../.."
tag=${GITHUB_REF_NAME:?the tag to publish}
[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "The tag is not vN.N.N: $tag" >&2; exit 1; }
rm -rf out && mkdir out

notes=$(awk -v head="## ${tag#v}" '$0 == head {on = 1; next} /^## / {on = 0} on' CHANGELOG.md)
[[ -n ${notes//[[:space:]]/} ]] || { echo "CHANGELOG.md says nothing about ${tag#v}" >&2; exit 1; }

# part, name of its file, name here
bring() {
  local version from file sum
  # Not a tag of the part: check-tag.sh only has to say its version.
  version=$(GITHUB_REF_TYPE='' GITHUB_OUTPUT='' bash tools/release/check-tag.sh "$1" | cut -d' ' -f2)
  from=$1-v$version file=${2/VERSION/$version}
  gh release download "$from" --pattern "$file" --output "out/$3"
  sum=$(gh release view "$from" --json assets --jq ".assets[] | select(.name == \"$file\") | .digest")
  echo "${sum#sha256:}  out/$3" | sha256sum --check --strict
}
bring companion VRCamCompanion-Setup-VERSION.exe NitroCamCompanion-Setup.exe
bring android VRCam-VERSION.apk NitroCam.apk
bring prop VRCam-VERSION.unitypackage NitroCam.unitypackage

{
  echo "## Which file do I need?"
  echo
  echo "- \`NitroCam.unitypackage\` is the camera. Import it in the Unity project of your avatar."
  echo "- \`NitroCamCompanion-Setup.exe\` is the PC app. It saves your photos."
  echo "- \`NitroCam.apk\` is the Android app. Get it only if you want your phone to be the camera."
  echo
  echo "The [README](https://github.com/aguara-guazu/NitroCam#readme) explains how to install each one."
  echo
  echo "## What's new"
  echo "$notes"
  echo
  echo "## SHA-256"
  echo
  echo '```'
  (cd out && sha256sum -- *)
  echo '```'
} > notes.tmp

if [[ -n ${DRY_RUN:-} ]]; then mv notes.tmp out/notes.md; exit; fi
gh release create "$tag" --verify-tag --latest --title "Nitro Cam ${tag#v}" --notes-file notes.tmp out/*
rm notes.tmp
