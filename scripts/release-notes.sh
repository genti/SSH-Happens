#!/usr/bin/env sh
# Prints the section of CHANGELOG.md for a version: the text of its release.
#   release-notes.sh X.Y.Z
set -eu
cd "$(dirname "$0")/.."
notes=$(awk -v version="${1:?usage: $0 X.Y.Z}" '
    /^## / { found = ($2 == version); next }
    found' CHANGELOG.md)
[ -n "$notes" ] || { echo "CHANGELOG.md has no section for $1" >&2; exit 1; }
printf '%s\n' "$notes"
