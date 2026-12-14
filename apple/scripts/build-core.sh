#!/usr/bin/env bash
# Builds the Rust core for the Swift package (macOS only, needs Xcode and rustup):
#   1. libaxion_ffi.a for aarch64-apple-darwin (release),
#   2. the UniFFI Swift bindings,
#   3. Frameworks/AxionCore.xcframework (static library + header + module map),
#   4. Sources/AxionFFI/axion_ffi.swift.
# Usage: apple/scripts/build-core.sh   (from anywhere; paths are relative to the repository)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
apple="$(cd "$here/.." && pwd)"
repo="$(cd "$apple/.." && pwd)"
triple="${AXION_APPLE_TRIPLE:-aarch64-apple-darwin}"
target_dir="${CARGO_TARGET_DIR:-$repo/target}"
lib="$target_dir/$triple/release/libaxion_ffi.a"
dylib="$target_dir/$triple/release/libaxion_ffi.dylib"
gen="$target_dir/swift"
headers="$target_dir/swift-headers"
xcframework="$apple/Frameworks/AxionCore.xcframework"

# Match the Swift package's deployment target so the linker does not warn per object file.
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"

cd "$repo"
echo "== cargo build ($triple)"
cargo build --release -p axion-ffi --target "$triple"

echo "== native libraries the static library needs (for Package.swift linkerSettings)"
cargo rustc --release -p axion-ffi --target "$triple" --lib --crate-type staticlib \
  -- --print native-static-libs 2>&1 | grep -i "native-static-libs" || true

echo "== uniffi-bindgen"
rm -rf "$gen" "$headers"
# Built for the host triple (aarch64-apple-darwin on the arm64 runner), so it reuses the
# dependencies of the library build above.
host="$(rustc -vV | sed -n 's/^host: //p')"
cargo run --release -p axion-ffi --target "$host" --bin uniffi-bindgen -- generate \
  --library "$dylib" --language swift --out-dir "$gen"
ls -l "$gen"

mkdir -p "$headers"
cp "$gen/axion_ffiFFI.h" "$headers/"
cp "$gen/axion_ffiFFI.modulemap" "$headers/module.modulemap"

echo "== xcframework"
rm -rf "$xcframework"
mkdir -p "$apple/Frameworks"
xcodebuild -create-xcframework -library "$lib" -headers "$headers" -output "$xcframework"

cp "$gen/axion_ffi.swift" "$apple/Sources/AxionFFI/axion_ffi.swift"
echo "== done: $xcframework and Sources/AxionFFI/axion_ffi.swift"
