#!/usr/bin/env sh
# Checks to run before every commit (the server has no CI runners).
# Tests against real servers: scripts/test-ssh.sh and scripts/test-rdp.sh.
set -eu
cd "$(dirname "$0")/.."

(
    cd crates/gui/ui
    [ -d node_modules ] || npm ci
    npm run lint
    npm run check
    npm test
    # The Rust GUI embeds the built frontend: build it before clippy.
    npm run build
    npm audit
)

cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo audit
