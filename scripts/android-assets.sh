#!/usr/bin/env sh
# Packs the Android Xray core and its geo data into the Gradle project. Android
# may only execute binaries from the unpacked native library directory, so the
# core is shipped as libxray.so and the data as two more libraries.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
libs="$root/src-tauri/gen/android/app/src/main/jniLibs/arm64-v8a"
src="$root/src-tauri/resources/android"

[ -d "$root/src-tauri/gen/android" ] || {
    echo "run 'tauri android init' first" >&2
    exit 1
}

mkdir -p "$libs"
cp "$src/xray" "$libs/libxray.so"
cp "$src/geosite.dat" "$libs/libgeosite.so"
cp "$src/geoip.dat" "$libs/libgeoip.so"
chmod 644 "$libs"/libgeosite.so "$libs"/libgeoip.so
echo "packed into $libs"
