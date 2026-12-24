#!/usr/bin/env sh
# Regenerates the application icons from crates/gui/ui/public/logo.svg (or from a square PNG
# given as argument).
set -eu
cd "$(dirname "$0")/.."
source=$(realpath "${1:-crates/gui/ui/public/logo.svg}")
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
(cd crates/gui/ui && npm run tauri -- icon "$source" -o "$out")
for name in 32x32.png 64x64.png 128x128.png 128x128@2x.png icon.png icon.ico icon.icns; do
    cp "$out/$name" "crates/gui/icons/$name"
done
