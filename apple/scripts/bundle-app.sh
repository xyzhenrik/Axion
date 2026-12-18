#!/usr/bin/env bash
# Builds the AxionMac executable with SwiftPM and wraps it into build/Axion.app (ad-hoc signed).
# Needs scripts/build-core.sh to have run first.
# Usage: apple/scripts/bundle-app.sh [debug|release]   (default: release)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
apple="$(cd "$here/.." && pwd)"
config="${1:-release}"

cd "$apple"
swift build -c "$config" --product AxionMac
bin="$(swift build -c "$config" --show-bin-path)/AxionMac"

app="$apple/build/Axion.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/AxionMac"
cp "$apple/Support/Info.plist" "$app/Contents/Info.plist"
# Translated purpose strings of the microphone and speech recognition prompts (voice search).
cp -R "$apple"/Support/Resources/*.lproj "$app/Contents/Resources/"
# SwiftPM resource bundles (the start page's wallpapers are in Axion_AxionUI.bundle); the app
# looks for them in Contents/Resources (StartWallpaperFiles).
for resources in "$(dirname "$bin")"/*.bundle; do
    [ -e "$resources" ] && cp -R "$resources" "$app/Contents/Resources/"
done

# App icon (apple/AppIcon, made by make-app-icon.sh). actool compiles the asset catalog into
# Assets.car + AppIcon.icns; if that fails, AppIcon.icns is built from the catalog's PNGs with
# iconutil. The Info.plist already names it (CFBundleIconFile / CFBundleIconName = AppIcon).
set_dir="$apple/AppIcon/Assets.xcassets/AppIcon.appiconset"
res="$app/Contents/Resources"
if ! xcrun actool "$apple/AppIcon/Assets.xcassets" --compile "$res" --platform macosx \
    --minimum-deployment-target 26.0 --app-icon AppIcon \
    --output-partial-info-plist "$apple/build/actool-partial.plist" >/dev/null 2>&1; then
  echo "warning: actool failed, falling back to iconutil"
fi
if [ ! -f "$res/AppIcon.icns" ]; then
  iconset="$apple/build/AppIcon.iconset"
  rm -rf "$iconset"
  mkdir -p "$iconset"
  for s in 16 32 128 256 512; do
    cp "$set_dir/mac-$s.png" "$iconset/icon_${s}x${s}.png"
    cp "$set_dir/mac-$s@2x.png" "$iconset/icon_${s}x${s}@2x.png"
  done
  iconutil -c icns "$iconset" -o "$res/AppIcon.icns" || echo "warning: iconutil failed, the app has no icon"
fi
ls -l "$res"

# Ad-hoc signature: enough to launch on the CI runner and on the developer's own Mac.
codesign --force --sign - --timestamp=none "$app"
echo "built $app"
