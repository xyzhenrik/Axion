#!/usr/bin/env bash
# Regenerates the Apple app icon from the Axion mark (our own art, see assets/icons/source):
#   apple/AppIcon/AppIcon.icon/            layered Icon Composer document (SVG layers + icon.json)
#   apple/AppIcon/Assets.xcassets/AppIcon.appiconset/   asset catalog set (iOS 1024 px any/dark/tinted,
#                                          macOS 16..512 @1x/@2x), the one the builds compile
#   apple/AppIcon/Assets.xcassets/AppIconDark.appiconset/   alternate icon (the dark artwork as its
#                                          only, "any" image) that the iOS app sets itself in Dark Mode
#   apple/AppIcon/preview.png            flat preview of the layered composition (no glass)
# Needs rsvg-convert and ImageMagick (`magick`). Linux or macOS; nothing Mac-specific.
# Usage: apple/scripts/make-app-icon.sh
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="$(cd "$here/.." && pwd)/AppIcon"
icon="$out/AppIcon.icon"
set_dir="$out/Assets.xcassets/AppIcon.appiconset"
alt_dir="$out/Assets.xcassets/AppIconDark.appiconset"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# The mark, centred on the 1024 canvas (same polygon as assets/icons/source).
POLY="81,34 86,34 135,123 107,123 73,100 59,123 31,123 57,77 90,99 71,56"
glyph_g() { # fill scale
  printf '<g fill="%s" transform="translate(512 505) scale(%s) translate(-83 -78.5)"><polygon points="%s"/></g>' "$1" "$2" "$POLY"
}
svg() { # body
  printf '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">%s</svg>\n' "$1"
}
gradient() { # top bottom
  printf '<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="%s"/><stop offset="1" stop-color="%s"/></linearGradient></defs>' "$1" "$2"
}

# Palette (neutral grey, the chrome's own colours: never warm).
LIGHT_TOP="#F7F7FA"; LIGHT_BOT="#DCDCE3"; INK="#2C2C2E"
DARK_TOP="#3A3A3C";  DARK_BOT="#1C1C1E"; PAPER="#FFFFFF"
TINT_TOP="#3A3A3A";  TINT_BOT="#0E0E0E"; TINT_FG="#F2F2F2"
SCALE=5.2          # layer size: 541 px wide of 1024, well inside the safe area
TILE_SCALE=4.6     # macOS tile: 824 px square, mark ~ 58 % of it

mkdir -p "$icon/Assets" "$set_dir" "$alt_dir"

# 1. Icon Composer layers: square, unmasked, no gloss/shadow (the system adds glass itself).
svg "$(glyph_g "$INK" "$SCALE")" > "$icon/Assets/glyph.svg"
svg "$(glyph_g "$PAPER" "$SCALE")" > "$icon/Assets/glyph-dark.svg"
svg "$(glyph_g "$TINT_FG" "$SCALE")" > "$icon/Assets/glyph-mono.svg"
bg() { svg "$(gradient "$1" "$2")<rect width=\"1024\" height=\"1024\" fill=\"url(#g)\"/>"; }
bg "$LIGHT_TOP" "$LIGHT_BOT" > "$work/bg-light.svg"
bg "$DARK_TOP" "$DARK_BOT" > "$work/bg-dark.svg"
bg "$TINT_TOP" "$TINT_BOT" > "$work/bg-tint.svg"

# Background: the document's fill (an automatic gradient from one colour), light and dark.
# Schema written from memory of Icon Composer's format; see apple/README.md, section App icon.
cat > "$icon/icon.json" <<'JSON'
{
  "fill": {
    "automatic-gradient": "srgb:0.96863,0.96863,0.98039,1.00000"
  },
  "fill-specializations": [
    {
      "appearance": "dark",
      "value": {
        "automatic-gradient": "srgb:0.16863,0.16863,0.18039,1.00000"
      }
    }
  ],
  "groups": [
    {
      "layers": [
        {
          "name": "Axion mark",
          "image-name": "glyph.svg",
          "image-name-specializations": [
            {
              "appearance": "dark",
              "value": "glyph-dark.svg"
            }
          ],
          "glass": true
        }
      ],
      "shadow": {
        "kind": "neutral",
        "opacity": 0.5
      },
      "translucency": {
        "enabled": true,
        "value": 0.5
      }
    }
  ],
  "supported-platforms": {
    "squares": "shared"
  }
}
JSON

# 2. Flat composition of a layer set (preview and catalog PNGs): background + mark, no glass.
compose() { # bg.svg glyph.svg out.png size
  rsvg-convert -w "$4" -h "$4" "$1" -o "$work/c-bg.png"
  rsvg-convert -w "$4" -h "$4" "$2" -o "$work/c-fg.png"
  magick "$work/c-bg.png" "$work/c-fg.png" -compose over -composite -alpha off "$3"
}

# iOS: opaque, unmasked, full bleed (the system rounds and adds the glass).
compose "$work/bg-light.svg" "$icon/Assets/glyph.svg" "$set_dir/icon-any.png" 1024
compose "$work/bg-dark.svg" "$icon/Assets/glyph-dark.svg" "$set_dir/icon-dark.png" 1024
compose "$work/bg-tint.svg" "$icon/Assets/glyph-mono.svg" "$work/tint-rgb.png" 1024
magick "$work/tint-rgb.png" -colorspace Gray -alpha off "$set_dir/icon-tinted.png"

# macOS: the catalog set has no layers, so the rounded tile is baked in (824 px rounded square
# centred on the canvas, transparent margin, no shadow).
svg "$(gradient "$LIGHT_TOP" "$LIGHT_BOT")<rect x=\"100\" y=\"100\" width=\"824\" height=\"824\" rx=\"185\" fill=\"url(#g)\"/>$(glyph_g "$INK" "$TILE_SCALE")" > "$work/mac.svg"
for s in 16 32 128 256 512; do
  rsvg-convert -w "$s" -h "$s" "$work/mac.svg" -o "$set_dir/mac-${s}.png"
  rsvg-convert -w "$((s * 2))" -h "$((s * 2))" "$work/mac.svg" -o "$set_dir/mac-${s}@2x.png"
done

cat > "$set_dir/Contents.json" <<'JSON'
{
  "images" : [
    { "filename" : "icon-any.png", "idiom" : "universal", "platform" : "ios", "size" : "1024x1024" },
    { "appearances" : [ { "appearance" : "luminosity", "value" : "dark" } ], "filename" : "icon-dark.png", "idiom" : "universal", "platform" : "ios", "size" : "1024x1024" },
    { "appearances" : [ { "appearance" : "luminosity", "value" : "tinted" } ], "filename" : "icon-tinted.png", "idiom" : "universal", "platform" : "ios", "size" : "1024x1024" },
    { "filename" : "mac-16.png", "idiom" : "mac", "scale" : "1x", "size" : "16x16" },
    { "filename" : "mac-16@2x.png", "idiom" : "mac", "scale" : "2x", "size" : "16x16" },
    { "filename" : "mac-32.png", "idiom" : "mac", "scale" : "1x", "size" : "32x32" },
    { "filename" : "mac-32@2x.png", "idiom" : "mac", "scale" : "2x", "size" : "32x32" },
    { "filename" : "mac-128.png", "idiom" : "mac", "scale" : "1x", "size" : "128x128" },
    { "filename" : "mac-128@2x.png", "idiom" : "mac", "scale" : "2x", "size" : "128x128" },
    { "filename" : "mac-256.png", "idiom" : "mac", "scale" : "1x", "size" : "256x256" },
    { "filename" : "mac-256@2x.png", "idiom" : "mac", "scale" : "2x", "size" : "256x256" },
    { "filename" : "mac-512.png", "idiom" : "mac", "scale" : "1x", "size" : "512x512" },
    { "filename" : "mac-512@2x.png", "idiom" : "mac", "scale" : "2x", "size" : "512x512" }
  ],
  "info" : { "author" : "xcode", "version" : 1 }
}
JSON
# Alternate icon for Dark Mode (UIApplication.setAlternateIconName("AppIconDark")): the same dark
# artwork as AppIcon's dark appearance, but as the set's ANY image, because an alternate icon is
# shown as it is (the system's appearance switching only applies to the primary icon).
cp "$set_dir/icon-dark.png" "$alt_dir/icon-dark-any.png"
cat > "$alt_dir/Contents.json" <<'JSON'
{
  "images" : [
    { "filename" : "icon-dark-any.png", "idiom" : "universal", "platform" : "ios", "size" : "1024x1024" }
  ],
  "info" : { "author" : "xcode", "version" : 1 }
}
JSON
cat > "$out/Assets.xcassets/Contents.json" <<'JSON'
{ "info" : { "author" : "xcode", "version" : 1 } }
JSON

# 3. Preview: light, dark and tinted side by side, masked like the system would (flat, no glass).
magick -size 360x360 xc:black -fill white -draw "roundrectangle 0,0 359,359 80,80" "$work/mask.png"
for v in any dark tinted; do
  magick "$set_dir/icon-$v.png" -resize 360x360 "$work/mask.png" -alpha off -compose copy_opacity -composite "$work/pv-$v.png"
done
magick -size 1200x420 xc:'#808086' "$work/pv-any.png" -geometry +30+30 -composite \
  "$work/pv-dark.png" -geometry +420+30 -composite "$work/pv-tinted.png" -geometry +810+30 -composite "$out/preview.png"
echo "app icon written to $out"
