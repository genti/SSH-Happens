#!/usr/bin/env sh
# Linux packages (deb and AppImage) in target/release/bundle. The deb includes the TUI too.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --locked -p sshh-tui
cd crates/gui/ui
npm ci
npm run tauri -- build --config '{"bundle":{"linux":{"deb":{"files":{"/usr/bin/sshh":"../../target/release/sshh"}}}}}' "$@"
