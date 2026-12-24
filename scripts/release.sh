#!/usr/bin/env sh
# Brings the app to a new version: ./scripts/release.sh X.Y.Z
# La versione sta solo in Cargo.toml; qui si aggiornano anche Cargo.lock e CHANGELOG.md,
# runs the checks and creates the commit with tag vX.Y.Z (no push).
set -eu
cd "$(dirname "$0")/.."
new=${1:-}
printf '%s' "$new" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || { echo "uso: $0 X.Y.Z" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "there are uncommitted changes" >&2; exit 1; }
! git rev-parse -q --verify "refs/tags/v$new" >/dev/null || { echo "v$new already exists" >&2; exit 1; }
grep -q '^## Unreleased' CHANGELOG.md || { echo "CHANGELOG.md: '## Unreleased' is missing" >&2; exit 1; }

sed -i "0,/^version = \".*\"/s//version = \"$new\"/" Cargo.toml
sed -i "s/^## Unreleased\$/## Unreleased\n\n## $new - $(date +%F)/" CHANGELOG.md
cargo update --workspace --quiet
./scripts/check.sh
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "chore(release): v$new"
git tag -a "v$new" -m "v$new"
echo "Done. To publish: git push origin develop v$new"
