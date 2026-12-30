#!/usr/bin/env bash
set -euo pipefail

# Idempotently configures the gitignored Tauri iOS project (tauri-app/src-tauri/gen/apple)
# with Finora's native Swift bridge (AVFoundation QR scanner + Face ID / Touch ID),
# required Info.plist permissions, portrait lock, and optional APPLE_DEVELOPMENT_TEAM.
#
# Never hardcode or commit your Team ID — pass it via environment variable:
#   APPLE_DEVELOPMENT_TEAM=YOURTEAMID ./scripts/setup-ios.sh

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
TAURI_DIR="$ROOT_DIR/tauri-app"
APPLE_DIR="$TAURI_DIR/src-tauri/gen/apple"
SRC_DIR="$APPLE_DIR/Sources/finance-os-app"
BRIDGE_SRC="$TAURI_DIR/src-tauri/ios-native/FinoraNativeBridge.swift"
PROJECT_YML="$APPLE_DIR/project.yml"
MAIN_MM="$SRC_DIR/main.mm"

if ! command -v xcodegen >/dev/null 2>&1; then
  echo "xcodegen is required. Install it with: brew install xcodegen" >&2
  exit 1
fi

if [ ! -d "$APPLE_DIR" ] || [ ! -f "$PROJECT_YML" ]; then
  echo "==> Initializing Tauri iOS project..."
  (cd "$TAURI_DIR" && npx tauri ios init --ci)
fi

echo "==> Installing Finora iOS AppIcon set..."
APPICON_SRC="$TAURI_DIR/src-tauri/icons/ios"
APPICON_DST="$APPLE_DIR/Assets.xcassets/AppIcon.appiconset"
if [ -d "$APPICON_SRC" ] && [ -d "$APPICON_DST" ]; then
  cp -f "$APPICON_SRC"/*.png "$APPICON_DST"/
fi

echo "==> Installing FinoraNativeBridge.swift..."
mkdir -p "$SRC_DIR"
cp -f "$BRIDGE_SRC" "$SRC_DIR/FinoraNativeBridge.swift"

echo "==> Ensuring main.mm invokes [FinoraNativeBridge bootstrap]..."
python3 - "$MAIN_MM" <<'PY'
import sys
from pathlib import Path

path = Path(sys.argv[1])
text = path.read_text(encoding="utf-8")
if "FinoraNativeBridge" not in text:
    if '#include "bindings/bindings.h"' in text:
        text = text.replace(
            '#include "bindings/bindings.h"',
            '#include "bindings/bindings.h"\n\n@interface FinoraNativeBridge : NSObject\n+ (void)bootstrap;\n@end',
            1,
        )
    text = text.replace(
        "ffi::start_app();",
        "[FinoraNativeBridge bootstrap];\n\tffi::start_app();",
        1,
    )
    path.write_text(text, encoding="utf-8")
PY

echo "==> Updating project.yml permissions, frameworks, and signing settings..."
TEAM_ID="${APPLE_DEVELOPMENT_TEAM:-}"
ruby -ryaml -e '
  path = ARGV[0]
  team = ARGV[1].to_s.strip
  cfg = YAML.load_file(path)
  target = cfg.dig("targets", "finance-os-app_iOS")
  abort("Missing targets.finance-os-app_iOS in #{path}") unless target

  info_props = (target["info"] ||= {})["properties"] ||= {}
  info_props["UISupportedInterfaceOrientations"] = ["UIInterfaceOrientationPortrait"]
  info_props["UISupportedInterfaceOrientations~ipad"] = ["UIInterfaceOrientationPortrait"]
  info_props["NSCameraUsageDescription"] = "Finora uses the camera to scan desktop pairing QR codes."
  info_props["NSPhotoLibraryUsageDescription"] = "Finora reads QR codes from photos you select for desktop pairing."
  info_props["NSLocalNetworkUsageDescription"] = "Finora connects to your paired desktop over your local Wi-Fi network for encrypted sync."
  info_props["NSBonjourServices"] = ["_financeos._tcp", "_finora._tcp"]
  info_props["NSFaceIDUsageDescription"] = "Finora uses Face ID to lock and protect your financial data."

  # Exclude built static libs so xcodegen does not turn libapp.a copies into duplicate resources.
  (target["sources"] || []).each do |src|
    if src.is_a?(Hash) && src["path"] == "Externals"
      src["excludes"] = ["**/*.a"]
    end
  end

  deps = target["dependencies"] ||= []
  existing_sdks = deps.select { |d| d.is_a?(Hash) && d["sdk"] }.map { |d| d["sdk"] }
  %w[CoreImage.framework AVFoundation.framework LocalAuthentication.framework PhotosUI.framework].each do |fw|
    deps << { "sdk" => fw } unless existing_sdks.include?(fw)
  end

  unless team.empty?
    base = (target["settings"] ||= {})["base"] ||= {}
    base["CODE_SIGN_STYLE"] = "Automatic"
    base["DEVELOPMENT_TEAM"] = team
  end

  File.write(path, YAML.dump(cfg))
' "$PROJECT_YML" "$TEAM_ID"

echo "==> Regenerating Xcode project with xcodegen..."
(cd "$APPLE_DIR" && xcodegen generate)
echo "==> iOS project setup complete!"
