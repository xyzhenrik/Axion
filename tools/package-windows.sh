#!/usr/bin/env bash
# Builds Axion for Windows on this Linux host (cross, cargo-xwin) and packages it as a folder,
# a zip and a per-user installer (each with its .sha256): axion.exe and axion.dll, the CEF
# runtime next to them, the licences. The installer, axion-X.Y.Z-windows-x86_64-setup.exe, is the `axion-setup`
# program with the folder appended as a tar.gz (see crates/axion-setup): it installs into
# %LOCALAPPDATA%\Programs\Axion without administrator rights.
#
#   tools/package-windows.sh [--version X.Y.Z] [--cef-path DIR] [--out DIR] [--skip-build] [-j N]
#
#   --version X.Y.Z  version in the file names (default: the workspace version in Cargo.toml;
#                    a different value is refused: bump Cargo.toml first, the app shows it)
#   --cef-path DIR   the CEF Windows distribution: a folder with libcef.dll, or a folder that
#                    holds <version>/cef_windows_x86_64 (the layout of third_party/cef).
#                    Default: $CEF_PATH, else third_party/cef. cargo builds against the same one.
#   --out DIR        where the artifacts go (default: dist/)
#   --skip-build     use the existing target/x86_64-pc-windows-msvc/release/axion.exe,
#                    axion_winmain.dll and axion-setup.exe
#   -j N             cargo jobs (default 3; the build runs at nice 19 / idle I/O)
#
# Needs: the `x86_64-pc-windows-msvc` rustup target and `cargo-xwin` (its MSVC CRT and Windows
# SDK cache in ~/.cache/cargo-xwin), `zip`, `tar` with gzip. Nothing else is downloaded (cef-dll-sys fetches the
# CEF archive once when third_party/cef has none). The C runtime is linked statically
# (.cargo/config.toml), so no VC++ redistributable is needed.
#
# The Chromium sandbox: CEF 156 for Windows sets it up only in its prebuilt bootstrap.exe, which
# then loads the client DLL named like itself and calls its RunWinMain. So the packaged axion.exe
# is CEF's bootstrap (given Axion's icon, version, manifest and 8 MiB main-thread stack by
# crates/axion-winpack, a host tool) and the browser is axion.dll (crates/axion-winmain). The
# plain axion.exe cargo builds runs without the sandbox; it only lends its resources here.
# Settings key `hardware.windows_sandbox = false` turns the sandbox off for troubleshooting.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root"

target=x86_64-pc-windows-msvc
version=""
cef_path=${CEF_PATH:-}
out=dist
skip_build=0
jobs=3

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) version=$2; shift 2 ;;
    --cef-path) cef_path=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    --skip-build) skip_build=1; shift ;;
    -j) jobs=$2; shift 2 ;;
    -h|--help) sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

cargo_version=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml | head -n1)
if [[ -z $version ]]; then
  version=$cargo_version
elif [[ $version != "$cargo_version" ]]; then
  echo "--version $version differs from Cargo.toml ($cargo_version): bump Cargo.toml first" >&2
  exit 1
fi

cef_path=${cef_path:-$root/third_party/cef}
cef_path=$(cd "$cef_path" && pwd -P)
if [[ -f $cef_path/libcef.dll ]]; then
  cef_dir=$cef_path
else
  cef_dir=$(find -L "$cef_path" -maxdepth 2 -type d -name cef_windows_x86_64 | sort | tail -n1)
fi
if [[ -z ${cef_dir:-} || ! -f $cef_dir/libcef.dll ]]; then
  echo "no CEF Windows distribution (libcef.dll) under $cef_path" >&2
  exit 1
fi

if [[ $skip_build -eq 0 ]]; then
  command -v cargo-xwin >/dev/null || { echo "cargo-xwin is missing (cargo install cargo-xwin)" >&2; exit 1; }
  # whisper.cpp (axion-voice) is built by cmake, which defaults to the DLL runtime (/MD); the
  # rest links it statically (/MT, .cargo/config.toml), and the linker refuses the mix.
  # whisper-rs-sys passes CMAKE_* variables from the environment on to cmake.
  CEF_PATH=$cef_path CMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded CMAKE_POLICY_DEFAULT_CMP0091=NEW \
    nice -n 19 ionice -c3 \
    cargo xwin build --release -p axion-app -p axion-winmain -p axion-setup --target "$target" -j "$jobs"
fi
exe=${CARGO_TARGET_DIR:-$root/target}/$target/release/axion.exe
dll=${CARGO_TARGET_DIR:-$root/target}/$target/release/axion_winmain.dll
setup_exe=${CARGO_TARGET_DIR:-$root/target}/$target/release/axion-setup.exe
[[ -f $exe ]] || { echo "missing $exe (build first)" >&2; exit 1; }
[[ -f $dll ]] || { echo "missing $dll (build first)" >&2; exit 1; }
[[ -f $setup_exe ]] || { echo "missing $setup_exe (build first)" >&2; exit 1; }
[[ -f $cef_dir/bootstrap.exe ]] || { echo "missing $cef_dir/bootstrap.exe (the sandbox bootstrap)" >&2; exit 1; }

name=axion-$version-windows-x86_64
stage=$out/$name
rm -rf "$stage" "$out/$name.zip" "$out/$name-setup.exe"
mkdir -p "$stage/locales"

# axion.exe: CEF's sandbox bootstrap dressed as Axion (built for this host, not cross).
nice -n 19 ionice -c3 cargo run -q --release -p axion-winpack -j "$jobs" -- bootstrap \
  --bootstrap "$cef_dir/bootstrap.exe" --resources "$exe" --out "$stage/axion.exe"
chmod 755 "$stage/axion.exe"
# axion.dll: the browser; the bootstrap loads the DLL named like itself.
install -m 755 "$dll" "$stage/axion.dll"
# The CEF runtime: libraries, resources, the SwiftShader fallback, the locales.
for f in "$cef_dir"/*; do
  case "$(basename "$f")" in
    *.dll|*.pak|*.dat|*.bin|vk_swiftshader_icd.json) install -m 644 "$f" "$stage/" ;;
  esac
done
install -m 644 "$cef_dir"/locales/*.pak "$stage/locales/"
install -m 644 LICENSE "$stage/LICENSE.txt"
[[ -f $cef_dir/CREDITS.html ]] && install -m 644 "$cef_dir/CREDITS.html" "$stage/CREDITS-chromium.html"
# Not shipped: bootstrap*.exe as such (axion.exe is the bootstrap), libcef.lib and the headers
# (build only).

(cd "$out" && rm -f "$name.zip" && nice -n 19 ionice -c3 zip -q -r -9 "$name.zip" "$name")
(cd "$out" && sha256sum "$name.zip" > "$name.zip.sha256")

# The installer: setup program + payload (tar.gz of the folder) + trailer (payload length as a
# little-endian u64, then "AXSETUP1"; crates/axion-setup/src/payload.rs reads it).
le64() {
  local n=$1 i
  for i in 0 1 2 3 4 5 6 7; do
    printf "\\x$(printf %02x $(((n >> (8 * i)) & 255)))"
  done
}
payload=$(mktemp "$out/.payload.XXXXXX")
trap 'rm -f "$payload"' EXIT
nice -n 19 ionice -c3 tar -C "$out" -czf "$payload" "$name"
setup=$out/$name-setup.exe
cat "$setup_exe" "$payload" > "$setup"
{ le64 "$(stat -c %s "$payload")"; printf 'AXSETUP1'; } >> "$setup"
(cd "$out" && sha256sum "$name-setup.exe" > "$name-setup.exe.sha256")
echo "packaged: $stage ($(du -sh "$stage" | cut -f1)), $out/$name.zip ($(du -h "$out/$name.zip" | cut -f1)), $setup ($(du -h "$setup" | cut -f1))"
