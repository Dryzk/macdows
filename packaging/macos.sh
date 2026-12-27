#!/bin/bash
# Run with bash on macOS 14+ from a local checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --locked --release -p macdows
mkdir -p dist target
stage=$(mktemp -d "$PWD/target/mac-app.XXXXXXXX")
app="$stage/Macdows.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$stage/Macdows.iconset"
cp target/release/macdows "$app/Contents/MacOS/Macdows"
cp packaging/Info.plist "$app/Contents/Info.plist"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" packaging/macdows.png --out "$stage/Macdows.iconset/icon_${size}x$size.png" >/dev/null
  sips -z "$((2*size))" "$((2*size))" packaging/macdows.png --out "$stage/Macdows.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$stage/Macdows.iconset" -o "$app/Contents/Resources/Macdows.icns"
plutil -lint "$app/Contents/Info.plist"
# A configured Apple signing identity gives successive builds a stable
# designated requirement. Keep ad-hoc signing for local development only.
identity="${MACDOWS_SIGN_IDENTITY:--}"
if [[ "$identity" == "-" ]]; then
  echo "Ad-hoc signature. macOS may ask for Accessibility and Screen Recording again after an update."
fi
codesign --force --sign "$identity" --identifier dev.macdows.desktop "$app"
codesign --verify --strict "$app"
ditto -c -k --sequesterRsrc --keepParent "$app" dist/Macdows-macOS-arm64.zip
ditto "$app" dist/Macdows.app
codesign --verify --strict dist/Macdows.app
echo "Built $PWD/dist/Macdows.app"
