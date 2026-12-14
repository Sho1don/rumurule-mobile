#!/usr/bin/env bash
# Align and sign the unsigned release APK with the key kept outside the repository.
# Usage: scripts/sign-release.sh <unsigned-apk> <output-apk>
set -euo pipefail

if [ "$#" -lt 2 ]; then
  echo "usage: $0 <unsigned-apk> <output-apk>" >&2
  exit 2
fi

IN=$1
OUT=$2
: "${ANDROID_HOME:=$HOME/Android/Sdk}"
KEYSTORE=${RUMURULE_KEYSTORE:-$HOME/.config/rumurule/rumurule-release.p12}
PROPS=${RUMURULE_KEYSTORE_PROPS:-$HOME/.config/rumurule/keystore.properties}
BUILD_TOOLS=$(find "$ANDROID_HOME/build-tools" -maxdepth 1 -mindepth 1 -type d | sort -V | tail -1)

if [ ! -f "$IN" ]; then
  echo "missing APK: $IN" >&2
  exit 1
fi
if [ ! -f "$KEYSTORE" ] || [ ! -f "$PROPS" ]; then
  echo "release keystore or keystore.properties not found" >&2
  exit 1
fi

store_password=$(grep '^storePassword=' "$PROPS" | cut -d= -f2-)
key_password=$(grep '^keyPassword=' "$PROPS" | cut -d= -f2-)
alias=$(grep '^alias=' "$PROPS" | cut -d= -f2-)

aligned=$(mktemp "${TMPDIR:-/tmp}/rumurule-aligned.XXXXXX.apk")
trap 'rm -f "$aligned"' EXIT

"$BUILD_TOOLS/zipalign" -p -f 4 "$IN" "$aligned"
"$BUILD_TOOLS/apksigner" sign \
  --ks "$KEYSTORE" --ks-type PKCS12 --ks-key-alias "$alias" \
  --ks-pass "pass:$store_password" --key-pass "pass:$key_password" \
  --out "$OUT" "$aligned"
"$BUILD_TOOLS/apksigner" verify --print-certs "$OUT" | grep -E 'DN|SHA-256'
sha256sum "$OUT" > "$OUT.sha256"
echo "signed: $OUT"
