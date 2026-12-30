#!/usr/bin/env bash
set -euo pipefail

# Builds an ARM64 iOS .ipa for Finora.
#
# Usage:
#   ./scripts/build-ios-ipa.sh                         # unsigned IPA for SideStore / AltStore
#   APPLE_DEVELOPMENT_TEAM=TEAMID ./scripts/build-ios-ipa.sh --signed
#
# Team IDs are never committed to the repository.

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
TAURI_DIR="$ROOT_DIR/tauri-app"
APPLE_DIR="$TAURI_DIR/src-tauri/gen/apple"
OUT_DIR="$ROOT_DIR/build/ios-ipa"
SIGNED=0

if [ "${1:-}" = "--signed" ]; then
  SIGNED=1
fi

if [ "$SIGNED" -eq 1 ] && [ -z "${APPLE_DEVELOPMENT_TEAM:-}" ]; then
  echo "Error: --signed requires APPLE_DEVELOPMENT_TEAM=<10-char Team ID>." >&2
  exit 1
fi

if [ ! -d "$APPLE_DIR/finance-os-app.xcodeproj" ] || [ ! -f "$APPLE_DIR/Sources/finance-os-app/FinoraNativeBridge.swift" ]; then
  "$ROOT_DIR/scripts/setup-ios.sh"
elif [ "$SIGNED" -eq 1 ]; then
  "$ROOT_DIR/scripts/setup-ios.sh"
fi

echo "==> Checking JS modules..."
node --input-type=module --check < "$ROOT_DIR/frontend/static/i18n.js"
node --input-type=module --check < "$ROOT_DIR/frontend/static/app.js"
node --input-type=module --check < "$ROOT_DIR/frontend/static/mobile.js"

BUILT_IPA="$APPLE_DIR/build/arm64/Finora.ipa"
mkdir -p "$OUT_DIR"

if [ "$SIGNED" -eq 1 ]; then
  echo "==> Building signed ARM64 iOS IPA via Tauri (Team: $APPLE_DEVELOPMENT_TEAM)..."
  (cd "$TAURI_DIR" && APPLE_DEVELOPMENT_TEAM="$APPLE_DEVELOPMENT_TEAM" npx tauri ios build --target aarch64 --ci)
  if [ ! -f "$BUILT_IPA" ]; then
    echo "Expected IPA not found at $BUILT_IPA" >&2
    exit 1
  fi
  cp -f "$BUILT_IPA" "$OUT_DIR/Finora_signed_arm64.ipa"
  ls -lh "$OUT_DIR/Finora_signed_arm64.ipa"
  echo "==> Done! Install onto a USB-connected iPhone with:"
  echo "    xcrun devicectl device install app --device <UDID> $OUT_DIR/Finora_signed_arm64.ipa"
else
  echo "==> Building unsigned ARM64 iOS IPA via Tauri..."
  (cd "$TAURI_DIR" && npx tauri ios build --target aarch64 --no-sign --ci)
  if [ ! -f "$BUILT_IPA" ]; then
    echo "Expected IPA not found at $BUILT_IPA" >&2
    exit 1
  fi
  cp -f "$BUILT_IPA" "$OUT_DIR/Finora_unsigned_arm64.ipa"
  ls -lh "$OUT_DIR/Finora_unsigned_arm64.ipa"
  echo "==> Done! Import $OUT_DIR/Finora_unsigned_arm64.ipa into SideStore or AltStore."
fi
