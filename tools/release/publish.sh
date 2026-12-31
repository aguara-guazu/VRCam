#!/usr/bin/env bash
# Publishes one part: its release on GitHub, with its files and the changes since
# the version before. The workflows call it. Usage: publish.sh PART TITLE FOLDER PATH…
#
# The release only becomes visible once every file is up, so nobody updates to
# one that is half done. It is never the "latest" of the repository: that one is
# the release with the three parts (publish-all.sh), which the README links to.
set -euo pipefail
part=$1 title=$2 folder=$3
shift 3
tag=$GITHUB_REF_NAME
before=$(git tag --list "$part-v*" --sort=-v:refname | grep -vx "$tag" | head -1 || true)
notes=$(mktemp)
{
  echo "## Changes"
  echo
  git log --no-merges --format='- %s' ${before:+"$before..$tag"} -- "$@" | head -60
  echo
  echo "## SHA-256"
  echo
  echo '```'
  (cd "$folder" && sha256sum -- *)
  echo '```'
} > "$notes"
gh release create "$tag" --verify-tag --latest=false --title "$title" --notes-file "$notes" "$folder"/*
