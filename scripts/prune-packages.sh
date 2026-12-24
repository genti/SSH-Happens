#!/usr/bin/env sh
# Keeps only the most recent versions of the app packages in the private registry (3: the latest
# and the 2 before it). Git tags and sources are not touched.
#   prune-packages.sh [--dry-run]
set -eu

config=${REGISTRY_CONFIG:-$HOME/.config/rsm/registry.env}
[ -r "$config" ] || { echo "Registry configuration missing: $config (REGISTRY_URL, REGISTRY_OWNER, REGISTRY_TOKEN_FILE)" >&2; exit 1; }
. "$config"
url=${REGISTRY_URL:?not set in $config}
owner=${REGISTRY_OWNER:?not set in $config}
token_file=${REGISTRY_TOKEN_FILE:?not set in $config}
name=ssh-happens
keep=3
dry=${1:-}
[ -z "$dry" ] || [ "$dry" = --dry-run ] || { echo "usage: $0 [--dry-run]" >&2; exit 1; }
[ -r "$token_file" ] || { echo "Token file missing: $token_file" >&2; exit 1; }
token=$(tr -d ' \r\n' < "$token_file")

# The header goes through stdin: the token does not show among the processes.
api() {
    printf 'header = "Authorization: token %s"\n' "$token" |
        curl --config - --fail-with-body --silent --show-error "$@"
}

for type in debian generic; do
    all=
    page=1
    while :; do
        found=$(api "$url/api/v1/packages/$owner?type=$type&q=$name&limit=50&page=$page" |
            python3 -I -c '
import json, sys
items = json.load(sys.stdin)
print("end" if not items else "more")
for p in items:
    if p["name"] == sys.argv[1]:
        print(p["version"])
' "$name")
        [ "$(printf '%s\n' "$found" | head -1)" = more ] || break
        all="$all $(printf '%s\n' "$found" | tail -n +2 | tr '\n' ' ')"
        page=$((page + 1))
    done
    # Version numbers only: anything else stays where it is.
    sorted=$(printf '%s\n' $all | grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' | sort -uVr || true)
    echo "$type: keeping $(printf '%s\n' "$sorted" | head -n $keep | tr '\n' ' ')"
    for version in $(printf '%s\n' "$sorted" | tail -n +$((keep + 1))); do
        if [ -n "$dry" ]; then
            echo "$type: would remove $version"
        else
            api -X DELETE "$url/api/v1/packages/$owner/$type/$name/$version"
            echo "$type: removed $version"
        fi
    done
done
