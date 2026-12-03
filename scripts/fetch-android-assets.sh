#!/usr/bin/env sh
# Fetch the pinned Android Xray core and its geo data into src-tauri/resources/android.
# The binary stays out of git; scripts/android-assets.sh then packs it into the Gradle project.
set -eu

VERSION="v26.11.9"
ASSET="Xray-android-arm64-v8a.zip"
SHA256="edcefc25b9b3195b11e18624c8269a969d6aabc39c6298a9a5ab29de15d46f3b"

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
dest="$root/src-tauri/resources/android"
url="https://github.com/XTLS/Xray-core/releases/download/${VERSION}/${ASSET}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$dest"
echo "Downloading ${ASSET} (${VERSION})"
curl -fsSL -o "$tmp/${ASSET}" "$url"

actual=$(sha256sum "$tmp/${ASSET}" | cut -d' ' -f1)
if [ "$actual" != "$SHA256" ]; then
    echo "checksum mismatch: expected ${SHA256}, got ${actual}" >&2
    exit 1
fi

unzip -oq "$tmp/${ASSET}" xray geosite.dat geoip.dat LICENSE README.md -d "$dest"
chmod 755 "$dest/xray"
echo "Android core ${VERSION} unpacked into ${dest}"
