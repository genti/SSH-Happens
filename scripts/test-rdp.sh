#!/usr/bin/env sh
# RDP tests with FreeRDP against an xrdp server (needs Docker, xvfb and freerdp3-x11).
set -eu
cd "$(dirname "$0")/.."
name=sshh-test-rdp-$$
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT INT TERM
docker build -q -t sshh-test-xrdp tests/rdp >/dev/null
docker run -d --name "$name" -p 127.0.0.1::3389 sshh-test-xrdp >/dev/null
SSHH_TEST_RDP_PORT=$(docker port "$name" 3389 | head -1 | sed 's/.*://')
export SSHH_TEST_RDP_PORT
sleep 3
xvfb-run -a cargo test -p sshh-protocols --test rdp --test desktop --locked -- --ignored --test-threads=1 "$@"
