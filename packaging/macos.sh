#!/bin/bash
# Run with bash on macOS 14+ from a local checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
if [[ ${1:-} == --dmg ]]; then
  command -v dmgbuild >/dev/null
  command -v node >/dev/null
fi
export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --locked --release -p macdows
# Keep temporary apps out of Spotlight and Launch Services. Only the installed
# copy should appear as a candidate when macOS resolves our bundle identifier.
mkdir -p dist target/mac-packaging.noindex
stage=$(mktemp -d "$PWD/target/mac-packaging.noindex/mac-app.XXXXXXXX")
readonly stage
cleanup() {
  case "$stage" in
    "$PWD"/target/mac-packaging.noindex/mac-app.????????) rm -rf -- "$stage" ;;
  esac
}
trap cleanup EXIT
app="$stage/Macdows.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$stage/Macdows.iconset"
cp "${CARGO_TARGET_DIR:-target}/release/macdows" "$app/Contents/MacOS/Macdows"
cp packaging/Info.plist "$app/Contents/Info.plist"
if [[ ${1:-} == --dmg ]]; then
  cp LICENSE "$app/Contents/Resources/LICENSE.txt"
  node packaging/notices.cjs "$app/Contents/Resources/THIRD-PARTY.txt"
fi
for locale in en zh-Hans; do
  mkdir -p "$app/Contents/Resources/$locale.lproj"
  plutil -lint "packaging/$locale.lproj/InfoPlist.strings"
  cp "packaging/$locale.lproj/InfoPlist.strings" "$app/Contents/Resources/$locale.lproj/"
done
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" packaging/macdows.png --out "$stage/Macdows.iconset/icon_${size}x$size.png" >/dev/null
  sips -z "$((2*size))" "$((2*size))" packaging/macdows.png --out "$stage/Macdows.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$stage/Macdows.iconset" -o "$app/Contents/Resources/Macdows.icns"
plutil -lint "$app/Contents/Info.plist"
# A configured Apple signing identity gives successive builds a stable
# designated requirement. Keep ad-hoc signing for local development only.
pin="$HOME/Library/Developer/Macdows/signing-identity"
identity="${MACDOWS_SIGN_IDENTITY:-}"
if [[ -z "$identity" && -f "$pin" ]]; then
  identity=$(cat "$pin")
  if [[ ! "$identity" =~ ^[a-fA-F0-9]{40}$ ]]; then
    echo "Invalid Macdows signing identity in $pin" >&2
    exit 1
  fi
fi
identity="${identity:--}"
if [[ "$identity" == "-" ]]; then
  echo "Ad-hoc signature. macOS may ask for Accessibility and Screen Recording again after an update."
fi
codesign --force --sign "$identity" --identifier dev.macdows.desktop "$app"
codesign --verify --strict "$app"
if [[ "$identity" != "-" ]]; then
  requirement=$(codesign -d -r- "$app" 2>&1 | sed -n 's/^designated => //p')
  [[ -n "$requirement" && "$requirement" != *cdhash* ]] || { echo "Unstable signing identity" >&2; exit 1; }
  codesign --verify --strict -R="$requirement" "$app"
fi
archive=Macdows-macOS-arm64.zip
ditto -c -k --sequesterRsrc --keepParent "$app" "$stage/$archive"
ditto -x -k "$stage/$archive" "$stage/verify"
codesign --verify --strict "$stage/verify/Macdows.app"
cmp "$app/Contents/MacOS/Macdows" "$stage/verify/Macdows.app/Contents/MacOS/Macdows"
mv -f "$stage/$archive" "dist/$archive"
echo "Built $PWD/dist/$archive"
if [[ ${1:-} == --dmg ]]; then
  version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' packaging/Info.plist)
  image="Macdows-$version-macOS-arm64.dmg"
  (
    cd "$stage"
    clang -fobjc-arc -framework AppKit "$root/packaging/dmg/background.m" -o draw-background
    ./draw-background
    dmgbuild -s "$root/packaging/dmg/layout.py" Macdows "$image"
    hdiutil verify "$image"
    # Verify the mounted copy as well. Finder metadata can affect signing.
    mountpoint=$(mktemp -d "$root/target/mac-packaging.noindex/verify.XXXXXXXX")
    hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mountpoint" "$image" >/dev/null
    trap 'hdiutil detach "$mountpoint" >/dev/null && rmdir "$mountpoint"' EXIT
    codesign --verify --strict "$mountpoint/Macdows.app"
    test "$(readlink "$mountpoint/Applications")" = /Applications
    cmp "$app/Contents/MacOS/Macdows" "$mountpoint/Macdows.app/Contents/MacOS/Macdows"
  )
  mv -f "$stage/$image" "dist/$image"
  echo "Built $PWD/dist/$image"
fi
