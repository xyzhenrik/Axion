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

# Ad-hoc signature: enough to launch on the CI runner and on the developer's own Mac.
codesign --force --sign - --timestamp=none "$app"
echo "built $app"
