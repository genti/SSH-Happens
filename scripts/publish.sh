#!/usr/bin/env sh
# Uploads the packages built by scripts/package.sh to the private package registry:
# the .deb to the Debian registry, AppImage and TUI to the generic one.
# The token ("write:package" permission) is read from a file, never from the arguments.
set -eu
cd "$(dirname "$0")/.."

config=${REGISTRY_CONFIG:-$HOME/.config/rsm/registry.env}
[ -r "$config" ] || { echo "Registry configuration missing: $config (REGISTRY_URL, REGISTRY_OWNER, REGISTRY_TOKEN_FILE)" >&2; exit 1; }
. "$config"
url=${REGISTRY_URL:?not set in $config}
owner=${REGISTRY_OWNER:?not set in $config}
token_file=${REGISTRY_TOKEN_FILE:?not set in $config}
[ -r "$token_file" ] || { echo "Token file missing: $token_file" >&2; exit 1; }
token=$(tr -d ' \r\n' < "$token_file")

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# Only what matches a tag is published: one version, one content.
[ -z "$(git status --porcelain)" ] && [ "$(git rev-parse HEAD)" = "$(git rev-parse -q --verify "v$version^{commit}")" ] ||
    { echo "HEAD is not tag v$version: see scripts/release.sh" >&2; exit 1; }
bundle=target/release/bundle
deb="$bundle/deb/SSH Happens_${version}_amd64.deb"
appimage="$bundle/appimage/SSH Happens_${version}_amd64.AppImage"
for file in "$deb" "$appimage" target/release/sshh; do
    [ -f "$file" ] || { echo "$file is missing: run scripts/package.sh" >&2; exit 1; }
done

upload() {
    echo "uploading $2"
    # The header goes through stdin: the token does not show among the processes.
    printf 'header = "Authorization: token %s"\n' "$token" |
        curl --config - --fail-with-body --silent --show-error --upload-file "$1" "$2"
    echo
}

generic="$url/api/packages/$owner/generic/ssh-happens/$version"
upload "$deb" "$url/api/packages/$owner/debian/pool/noble/main/upload"
upload "$appimage" "$generic/ssh-happens_${version}_amd64.AppImage"
upload target/release/sshh "$generic/sshh_${version}_linux_amd64"
# The registry keeps only the latest version and the 2 before it.
./scripts/prune-packages.sh
echo "Done: $url/$owner/-/packages"
