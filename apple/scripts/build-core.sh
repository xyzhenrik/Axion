#!/usr/bin/env bash
# Builds the Rust core for the Swift package (macOS only, needs Xcode and rustup):
#   1. libaxion_ffi.a (release) for every requested platform,
#   2. the UniFFI Swift bindings,
#   3. Frameworks/AxionCore.xcframework (one static library slice per platform + header + module map),
#   4. Sources/AxionFFI/axion_ffi.swift,
#   5. AxionIOS/Settings.bundle (the iOS/iPadOS app's page in the system Settings app, generated
#      from the settings schema by `gen-settings-bundle`).
# Usage: apple/scripts/build-core.sh   (from anywhere; paths are relative to the repository)
#
# AXION_APPLE_PLATFORMS picks the slices (space-separated, default "macos"):
#   macos     aarch64-apple-darwin     (the macOS app, `swift build`, `swift test`)
#   ios       aarch64-apple-ios        (iPhone and iPad devices)
#   ios-sim   aarch64-apple-ios-sim    (the iOS Simulator on Apple silicon)
# e.g. AXION_APPLE_PLATFORMS="macos ios ios-sim" apple/scripts/build-core.sh
# The bindings are generated from the macOS (host) build, so "macos" is always built too.
# Every target needs `rustup target add` first. There is no x86_64 slice: Intel Macs and the
# Intel iOS Simulator are not supported (build for the simulator with ARCHS=arm64).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
apple="$(cd "$here/.." && pwd)"
repo="$(cd "$apple/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$repo/target}"
gen="$target_dir/swift"
headers="$target_dir/swift-headers"
xcframework="$apple/Frameworks/AxionCore.xcframework"
platforms="${AXION_APPLE_PLATFORMS:-macos}"

# Older scripts set AXION_APPLE_TRIPLE for the macOS slice.
macos_triple="${AXION_APPLE_TRIPLE:-aarch64-apple-darwin}"

# Match the Swift package's deployment targets so the linker does not warn per object file.
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-26.0}"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-26.0}"

triple_of() {
  case "$1" in
    macos) echo "$macos_triple" ;;
    ios) echo "aarch64-apple-ios" ;;
    ios-sim) echo "aarch64-apple-ios-sim" ;;
    *)
      echo "unknown platform '$1' (use macos, ios, ios-sim)" >&2
      return 1
      ;;
  esac
}

# The macOS slice first (the bindings need its dylib), then the others in the given order.
ordered="macos"
for platform in $platforms; do
  triple_of "$platform" >/dev/null
  case " $ordered " in
    *" $platform "*) ;;
    *) ordered="$ordered $platform" ;;
  esac
done

cd "$repo"
libraries=()
for platform in $ordered; do
  triple="$(triple_of "$platform")"
  echo "== cargo build ($platform: $triple)"
  cargo build --release -p axion-ffi --target "$triple"
  libraries+=("$target_dir/$triple/release/libaxion_ffi.a")
done

echo "== native libraries the static library needs (for Package.swift linkerSettings)"
cargo rustc --release -p axion-ffi --target "$macos_triple" --lib --crate-type staticlib \
  -- --print native-static-libs 2>&1 | grep -i "native-static-libs" || true

echo "== uniffi-bindgen"
rm -rf "$gen" "$headers"
dylib="$target_dir/$macos_triple/release/libaxion_ffi.dylib"
# Built for the host triple (aarch64-apple-darwin on the arm64 runner), so it reuses the
# dependencies of the library build above.
host="$(rustc -vV | sed -n 's/^host: //p')"
cargo run --release -p axion-ffi --target "$host" --bin uniffi-bindgen -- generate \
  --library "$dylib" --language swift --out-dir "$gen"
ls -l "$gen"

mkdir -p "$headers"
cp "$gen/axion_ffiFFI.h" "$headers/"
cp "$gen/axion_ffiFFI.modulemap" "$headers/module.modulemap"

echo "== xcframework ($ordered)"
rm -rf "$xcframework"
mkdir -p "$apple/Frameworks"
args=()
for lib in "${libraries[@]}"; do
  args+=(-library "$lib" -headers "$headers")
done
xcodebuild -create-xcframework "${args[@]}" -output "$xcframework"
ls "$xcframework"

cp "$gen/axion_ffi.swift" "$apple/Sources/AxionFFI/axion_ffi.swift"

echo "== Settings.bundle"
cargo run --release -p axion-ffi --target "$host" --bin gen-settings-bundle -- "$apple/AxionIOS/Settings.bundle"
ls "$apple/AxionIOS/Settings.bundle"
echo "== done: $xcframework, Sources/AxionFFI/axion_ffi.swift and AxionIOS/Settings.bundle"
