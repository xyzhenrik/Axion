#!/usr/bin/env bash
# Builds the AppImage from what tools/package.sh made: its AppDir (dist/Axion.AppDir) or a
# release tarball. Unlike package.sh's own AppImage step (which skips AppStream), this one adds
# the AppStream metainfo, checks the desktop entry and the metainfo with the linters that are
# installed, and can embed update information for AppImageUpdate.
#
#   tools/package-appimage.sh [--appdir DIR | --tarball FILE] [--out DIR] [options]
#
#   --appdir DIR       the AppDir to pack (default: dist/Axion.AppDir, made by tools/package.sh)
#   --tarball FILE     unpack this Axion-X.Y.Z-linux-x86_64.tar.gz into a fresh AppDir instead
#   --out DIR          where the AppImage goes (default: dist/)
#   --comp xz|zstd     squashfs compression (default zstd)
#   --runtime FILE     the AppImage runtime when `appimagetool` is not installed (also
#                      $APPIMAGE_RUNTIME, or ~/.cache/axion/appimage-runtime-x86_64)
#   --update-info STR  embed AppImageUpdate information, e.g.
#                      "gh-releases-zsync|xyzhenrik|Axion|latest|Axion-*-x86_64.AppImage.zsync"
#                      (appimagetool only; it also writes the .zsync file next to the AppImage)
#   --check            only assemble and lint the AppDir, build nothing
#
# Tooling, in this order: `appimagetool` (or $APPIMAGETOOL), else `mksquashfs` plus an AppImage
# runtime file. Nothing is downloaded. The AppImage is named Axion-<version>-x86_64.AppImage
# after the version in the AppDir's marker or Cargo.toml, and SHA256SUMS in --out is updated.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root"

appdir=""
tarball=""
out=dist
comp=zstd
runtime=${APPIMAGE_RUNTIME:-}
update_info=""
check_only=0
app_id=io.github.xyzhenrik.Axion

die() { echo "package-appimage.sh: $*" >&2; exit 1; }
say() { echo "==> $*"; }

while [ $# -gt 0 ]; do
  case $1 in
    --appdir) appdir=${2:?}; shift 2 ;;
    --tarball) tarball=${2:?}; shift 2 ;;
    --out) out=${2:?}; shift 2 ;;
    --comp) comp=${2:?}; shift 2 ;;
    --runtime) runtime=${2:?}; shift 2 ;;
    --update-info) update_info=${2:?}; shift 2 ;;
    --check) check_only=1; shift ;;
    -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option: $1 (try --help)" ;;
  esac
done
[ -z "$appdir" ] || [ -z "$tarball" ] || die "--appdir and --tarball exclude each other"
case $comp in zstd|xz) ;; *) die "--comp must be xz or zstd" ;; esac
[ "$(uname -m)" = x86_64 ] || die "only x86_64 is packaged today (this machine: $(uname -m))"
arch=x86_64

mkdir -p "$out"
out=$(cd "$out" && pwd)

# ---- the AppDir --------------------------------------------------------------------------
work=""
cleanup() { [ -z "$work" ] || rm -rf "$work"; }
trap cleanup EXIT
if [ -n "$tarball" ]; then
  [ -f "$tarball" ] || die "$tarball does not exist"
  work=$(mktemp -d "$out/.appimage-XXXXXX")
  say "unpacking $tarball"
  tar -C "$work" -xzf "$tarball"
  top=$(find "$work" -mindepth 1 -maxdepth 1 -type d | head -n1)
  [ -n "$top" ] || die "the tarball holds no folder"
  appdir=$top
  # The tarball's extras: the AppImage has no launcher symlink, install script or marker
  # (the updater recognises an AppImage by $APPIMAGE).
  rm -f "$appdir/axion" "$appdir/install.sh" "$appdir/axion-install.json"
else
  appdir=${appdir:-dist/Axion.AppDir}
  [ -d "$appdir" ] || die "$appdir does not exist: run tools/package.sh first (or pass --tarball)"
  # Work on a hard-linked copy: the original AppDir stays as package.sh left it.
  work=$(mktemp -d "$out/.appimage-XXXXXX")
  cp -al "$appdir" "$work/Axion.AppDir" 2>/dev/null || cp -a "$appdir" "$work/Axion.AppDir"
  appdir=$work/Axion.AppDir
fi
[ -x "$appdir/usr/bin/axion" ] || die "$appdir/usr/bin/axion is missing"
[ -x "$appdir/AppRun" ] || die "$appdir/AppRun is missing"

cargo_version=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p}' Cargo.toml | head -n1)
version=$(sed -n 's/^X-AppImage-Version=//p' "$appdir/axion.desktop" 2>/dev/null | head -n1)
version=${version:-$cargo_version}
[ -n "$version" ] || die "cannot tell the version"

# AppStream metainfo (validated below); its <launchable> names axion.desktop.
mkdir -p "$appdir/usr/share/metainfo"
install -m 644 "packaging/linux/$app_id.metainfo.xml" "$appdir/usr/share/metainfo/$app_id.metainfo.xml"
# The desktop entry at the root is the one AppImage tools read; it must match usr/share's.
if [ ! -f "$appdir/axion.desktop" ]; then
  sed -e '/^Version=/a X-AppImage-Version='"$version" assets/axion.desktop >"$appdir/axion.desktop"
fi
mkdir -p "$appdir/usr/share/applications"
cp "$appdir/axion.desktop" "$appdir/usr/share/applications/axion.desktop"
[ -f "$appdir/axion.png" ] || cp assets/icons/hicolor/256x256/apps/axion.png "$appdir/axion.png"
[ -e "$appdir/.DirIcon" ] || ln -s axion.png "$appdir/.DirIcon"

# ---- lint --------------------------------------------------------------------------------
lint_failed=0
if command -v desktop-file-validate >/dev/null; then
  say "desktop-file-validate"
  desktop-file-validate "$appdir/axion.desktop" || lint_failed=1
else
  echo "note: desktop-file-validate is not installed: the desktop entry is not checked" >&2
fi
if command -v appstreamcli >/dev/null; then
  say "appstreamcli validate"
  appstreamcli validate --no-net "$appdir/usr/share/metainfo/$app_id.metainfo.xml" || lint_failed=1
else
  echo "note: appstreamcli is not installed: the metainfo is not checked" >&2
fi
[ "$lint_failed" = 0 ] || die "the desktop entry or the metainfo did not validate (see above)"
if [ "$check_only" = 1 ]; then
  say "AppDir checked: $appdir (removed again; --check builds nothing)"
  exit 0
fi

# ---- the AppImage ------------------------------------------------------------------------
name=Axion-$version-$arch.AppImage
appimage=$out/$name
rm -f "$appimage" "$appimage.zsync"
tool=${APPIMAGETOOL:-$(command -v appimagetool || true)}
if [ -z "$runtime" ] && [ -f "$HOME/.cache/axion/appimage-runtime-$arch" ]; then
  runtime=$HOME/.cache/axion/appimage-runtime-$arch
fi
if [ -n "$tool" ]; then
  say "AppImage with $tool ($comp)"
  args=(--comp "$comp")
  [ -z "$update_info" ] || args+=(--updateinformation "$update_info")
  ARCH=$arch "$tool" "${args[@]}" "$appdir" "$appimage"
  [ ! -f "$name.zsync" ] || mv "$name.zsync" "$out/"
elif command -v mksquashfs >/dev/null && [ -n "$runtime" ] && [ -f "$runtime" ]; then
  [ -z "$update_info" ] || echo "note: --update-info needs appimagetool; the AppImage has none" >&2
  say "AppImage with mksquashfs ($comp) and the runtime $runtime"
  sqfs=$work/axion.squashfs
  case $comp in
    zstd) comp_args=(-comp zstd -Xcompression-level 19) ;;
    xz) comp_args=(-comp xz -Xdict-size 100%) ;;
  esac
  mksquashfs "$appdir" "$sqfs" -root-owned -noappend -b 1M "${comp_args[@]}" -quiet
  cat "$runtime" "$sqfs" >"$appimage"
  chmod 755 "$appimage"
else
  cat >&2 <<EOF
note: no AppImage tooling found, so no AppImage was built (the AppDir passed the checks).
      Install ONE of these and run this script again:
        - appimagetool   (put it in PATH, or set APPIMAGETOOL=/path/to/appimagetool-x86_64.AppImage)
        - squashfs-tools (mksquashfs) plus an AppImage runtime file saved as
                         ~/.cache/axion/appimage-runtime-x86_64 (or --runtime FILE)
EOF
  exit 1
fi
say "AppImage: $appimage ($(du -h "$appimage" | cut -f1))"

# ---- checksums ---------------------------------------------------------------------------
( cd "$out"
  touch SHA256SUMS
  grep -v "  $name\$" SHA256SUMS >SHA256SUMS.new || true
  sha256sum "$name" >>SHA256SUMS.new
  sort -k2 SHA256SUMS.new >SHA256SUMS
  rm -f SHA256SUMS.new
  say "SHA256SUMS:"; sed 's/^/    /' SHA256SUMS
)
