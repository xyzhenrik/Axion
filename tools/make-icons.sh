#!/usr/bin/env bash
# Regenerates the app icon set (librsvg's rsvg-convert + ImageMagick). The "A" is one polygon; colours are the
# Apple greys: dark mode = white A on #2C2C2E, light mode = #2C2C2E A on #F2F2F7.
# The LIGHT tile is the default app icon (installed set, master); the dark tile is what Axion switches to when
# its own appearance is dark (crates/axion-app/src/app_icon.rs, `appearance.app_icon`).
#   assets/icons/axion.png                        1024 px master: light tile (the installed app icon)
#   assets/icons/axion-dark.png                   1024 px dark tile
#   assets/icons/axion-dark-256.png               256 px dark tile (embedded in the binary)
#   assets/icons/axion-transparent.png           white A, no tile (for dark surfaces)
#   assets/icons/axion-transparent-dark.png       dark-grey A, no tile (for light surfaces)
#   assets/icons/hicolor/<n>x<n>/apps/axion.png   16 .. 512 (light tile), scalable/apps/axion.svg
#   assets/icons/hicolor-dark/...                 the same set with the dark tile (written over the installed icons in dark mode)
#   assets/icons/source/*.svg                     the four vector sources
#   assets/icons/hires/                           4096 px masters
# Run from the repository root.
set -euo pipefail
cd "$(dirname "$0")/.."
src=assets/icons/source
out=assets/icons
GLYPH='<polygon points="81,34 86,34 135,123 107,123 73,100 59,123 31,123 57,77 90,99 71,56"/>'
GREY=#2C2C2E; WHITE=#FFFFFF; LIGHT=#F2F2F7

tile() { # tile <bg> <fg> <file>
  cat > "$3" <<SVG
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
  <rect x="64" y="64" width="896" height="896" rx="212" fill="$1"/>
  <g fill="$2" transform="translate(512 520) scale(5.0) translate(-83 -78.5)">$GLYPH</g>
</svg>
SVG
}
bare() { # bare <fg> <file>
  cat > "$2" <<SVG
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
  <g fill="$1" transform="translate(512 520) scale(5.4) translate(-83 -78.5)">$GLYPH</g>
</svg>
SVG
}
rm -f "$src"/axion-a-*.svg "$out"/axion-light.png
tile "$GREY" "$WHITE" "$src/axion-tile-dark.svg"
tile "$LIGHT" "$GREY" "$src/axion-tile-light.svg"
bare "$WHITE" "$src/axion-transparent-white.svg"
bare "$GREY" "$src/axion-transparent-dark.svg"

png() { rsvg-convert -w "$2" -h "$2" "$1" -o "$3"; }
png "$src/axion-tile-light.svg" 1024 "$out/axion.png"
png "$src/axion-tile-dark.svg" 1024 "$out/axion-dark.png"
png "$src/axion-tile-dark.svg" 256 "$out/axion-dark-256.png"  # embedded for the dark window icon
png "$src/axion-transparent-white.svg" 1024 "$out/axion-transparent.png"
png "$src/axion-transparent-dark.svg" 1024 "$out/axion-transparent-dark.png"
for n in 512 256 128 64 48 32 24 16; do
  mkdir -p "$out/hicolor/${n}x${n}/apps"
  png "$src/axion-tile-light.svg" "$n" "$out/hicolor/${n}x${n}/apps/axion.png"
done
mkdir -p "$out/hicolor/scalable/apps"
cp "$src/axion-tile-light.svg" "$out/hicolor/scalable/apps/axion.svg"
# The dark set: what Axion writes over the installed icons while its chrome is dark
# (crates/axion-app/src/desktop_icon.rs, embedded in the binary).
for n in 512 256 128 64 48 32 24 16; do
  mkdir -p "$out/hicolor-dark/${n}x${n}/apps"
  png "$src/axion-tile-dark.svg" "$n" "$out/hicolor-dark/${n}x${n}/apps/axion.png"
done
mkdir -p "$out/hicolor-dark/scalable/apps"
cp "$src/axion-tile-dark.svg" "$out/hicolor-dark/scalable/apps/axion.svg"
for f in "$out"/hicolor/*/apps/axion.png "$out"/hicolor-dark/*/apps/axion.png "$out"/axion*.png; do
  magick "$f" -strip -define png:compression-level=9 "PNG32:$f"
done

# 4096 px masters for print/marketing (the SVG sources are resolution independent).
mkdir -p "$out/hires"
for v in tile-dark tile-light transparent-white transparent-dark; do
  rsvg-convert -w 4096 -h 4096 "$src/axion-$v.svg" -o "$out/hires/axion-$v-4096.png"
done
