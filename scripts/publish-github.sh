#!/usr/bin/env sh
# Publishes a commit to GitHub without the folders that stay private (only on the owner's request).
#   publish-github.sh [--push] [vX.Y.Z]
# Without --push it only shows what would be sent. GitHub has its own history: each run adds one
# commit on top of it, so no force push is ever needed. A plain "git push" there would leak them.
set -eu
cd "$(dirname "$0")/.."
remote=${GITHUB_REMOTE:-github}
private='.claude'

push=
[ "${1:-}" != --push ] || { push=1; shift; }
tag=${1:-}
source=$(git rev-parse --verify -q "${tag:-develop}^{commit}") || { echo "unknown: ${tag:-develop}" >&2; exit 1; }

index=$(mktemp -u)
trap 'rm -f "$index"' EXIT INT TERM
GIT_INDEX_FILE=$index git read-tree "$source"
# shellcheck disable=SC2086
GIT_INDEX_FILE=$index git rm -r -q --cached --ignore-unmatch -- $private
tree=$(GIT_INDEX_FILE=$index git write-tree)

git fetch -q --no-tags "$remote" develop
base=$(git rev-parse FETCH_HEAD)
if [ "$(git rev-parse "$base^{tree}")" = "$tree" ]; then
    commit=$base
else
    subject="chore: update from develop"
    [ -z "$tag" ] || subject="chore(release): $tag"
    commit=$(git commit-tree "$tree" -p "$base" -m "$subject")
fi

git diff --stat "$base" "$commit"
if [ -z "$push" ]; then
    echo "Dry run: add --push to send."
    exit 0
fi
set -- "$commit:refs/heads/develop"
[ -z "$tag" ] || set -- "$@" "$commit:refs/tags/$tag"
git push "$remote" "$@"
