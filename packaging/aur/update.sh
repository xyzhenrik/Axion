#!/usr/bin/env bash
# Points the PKGBUILD at a release: sets pkgver (pkgrel back to 1) and pins the tarball's
# sha256 from that release's SHA256SUMS, then regenerates .SRCINFO (needs makepkg).
#
#   packaging/aur/update.sh VERSION [SHA256SUMS]
#
#   SHA256SUMS  the release's checksum file (default: dist/SHA256SUMS, as tools/package.sh
#               writes it). Nothing is downloaded: fetch it from the release page yourself.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../.." && pwd)
version=${1:?usage: update.sh VERSION [SHA256SUMS]}
version=${version#v}
sums=${2:-$root/dist/SHA256SUMS}
[ -f "$sums" ] || { echo "update.sh: $sums does not exist" >&2; exit 1; }

tarball="Axion-${version}-linux-x86_64.tar.gz"
sum=$(awk -v f="$tarball" '$2 == f || $2 == "*" f {print $1}' "$sums")
[ -n "$sum" ] || { echo "update.sh: $sums does not list $tarball" >&2; exit 1; }
case $sum in
  *[!0-9a-f]*|'') echo "update.sh: '$sum' is not a sha256" >&2; exit 1 ;;
esac
[ ${#sum} -eq 64 ] || { echo "update.sh: '$sum' is not a sha256" >&2; exit 1; }

pkgbuild=$here/PKGBUILD
sed -i \
  -e "s/^pkgver=.*/pkgver=${version}/" \
  -e "s/^pkgrel=.*/pkgrel=1/" \
  -e "/^sha256sums=(/,/)/{s/^sha256sums=('[^']*'/sha256sums=('${sum}'/}" \
  "$pkgbuild"
grep -q "^sha256sums=('${sum}'" "$pkgbuild" || { echo "update.sh: could not pin the sum" >&2; exit 1; }
echo "PKGBUILD: pkgver=${version}, ${tarball} sha256 ${sum}"

if command -v makepkg >/dev/null; then
  (cd "$here" && makepkg --printsrcinfo >.SRCINFO)
  echo ".SRCINFO regenerated"
else
  echo "note: makepkg is not installed: regenerate .SRCINFO on Arch (makepkg --printsrcinfo > .SRCINFO)" >&2
fi
