#!/usr/bin/env bash
# Says the version of one part and checks that the tag that is being published
# is the one of that version. Usage: check-tag.sh companion|android|prop
#
# In a workflow it leaves `version` in the outputs of the step. Without a tag
# (a run by hand) it only says the version: nothing is published.
set -euo pipefail
cd "$(dirname "$0")/../.."
part=$1
case $part in
  companion) version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' companion/Cargo.toml | head -1) ;;
  android) version=$(sed -n 's/^ *versionName *= *"\(.*\)"/\1/p' android/app/build.gradle.kts | head -1) ;;
  prop) version=$(sed -n 's/.*const string Version = "\(.*\)".*/\1/p' Assets/VRCam/Editor/Installer/VRCamUpdates.cs | head -1) ;;
  *) echo "Unknown part: $part" >&2; exit 2 ;;
esac
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "The version of $part is not N.N.N: '$version'" >&2; exit 1; }
if [[ ${GITHUB_REF_TYPE:-} == tag && ${GITHUB_REF_NAME:-} != "$part-v$version" ]]; then
  echo "The tag is $GITHUB_REF_NAME, and the version in the files is $version: it should be $part-v$version" >&2
  exit 1
fi
echo "$part $version"
if [[ -n ${GITHUB_OUTPUT:-} ]]; then echo "version=$version" >> "$GITHUB_OUTPUT"; fi
