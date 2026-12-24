#!/usr/bin/env sh
# SSH integration tests: a bastion exposed on localhost and an internal host (needs Docker).
set -eu
cd "$(dirname "$0")/.."
work=$(mktemp -d)
net=sshh-test-$$
cleanup() {
    docker rm -f "$net-bastion" "$net-inner" >/dev/null 2>&1 || true
    docker network rm "$net" >/dev/null 2>&1 || true
    [ -n "${SSH_AGENT_PID:-}" ] && kill "$SSH_AGENT_PID" 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT INT TERM

# Chiavi usa e getta, create a ogni esecuzione.
ssh-keygen -q -t ed25519 -N '' -C test -f "$work/id_plain"
ssh-keygen -q -t rsa -b 3072 -N 'test-passphrase' -C test -f "$work/id_locked"
cat "$work/id_plain.pub" "$work/id_locked.pub" >"$work/authorized_keys"
chmod 755 "$work"
chmod 644 "$work/authorized_keys"

docker build -q -t sshh-test-sshd tests/ssh >/dev/null
docker network create "$net" >/dev/null
docker run -d --name "$net-inner" --network "$net" --network-alias inner \
    -v "$work/authorized_keys:/keys/authorized_keys:ro" sshh-test-sshd >/dev/null
docker run -d --name "$net-bastion" --network "$net" -p 127.0.0.1::22 \
    -v "$work/authorized_keys:/keys/authorized_keys:ro" sshh-test-sshd >/dev/null

eval "$(ssh-agent -s)" >/dev/null
ssh-add -q "$work/id_plain"
SSHH_TEST_SSH_PORT=$(docker port "$net-bastion" 22 | head -1 | sed 's/.*://')
SSHH_TEST_KEYS=$work
export SSHH_TEST_SSH_PORT SSHH_TEST_KEYS
sleep 1
cargo test -p sshh-protocols --test ssh --test sync --locked -- --ignored "$@"
