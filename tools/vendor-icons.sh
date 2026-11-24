#!/usr/bin/env bash
# Copies the Phosphor SVGs listed in crates/axion-icons/icons.txt (weights regular, bold, fill)
# from a checkout of https://github.com/phosphor-icons/core into crates/axion-icons/svg/.
# Fails on a slug that does not exist. Usage: tools/vendor-icons.sh PATH/TO/core
set -euo pipefail
core="${1:?usage: vendor-icons.sh PATH_TO_PHOSPHOR_CORE_CHECKOUT}"
here="$(cd "$(dirname "$0")/.." && pwd)"
out="$here/crates/axion-icons/svg"
rm -rf "$out"
mkdir -p "$out/regular" "$out/bold" "$out/fill"
status=0
while read -r slug; do
    case "$slug" in ''|\#*) continue ;; esac
    for weight in regular bold fill; do
        if [ "$weight" = regular ]; then file="$slug.svg"; else file="$slug-$weight.svg"; fi
        if [ -f "$core/assets/$weight/$file" ]; then
            cp "$core/assets/$weight/$file" "$out/$weight/$file"
        else
            echo "missing Phosphor icon: assets/$weight/$file" >&2
            status=1
        fi
    done
done < "$here/crates/axion-icons/icons.txt"
cp "$core/LICENSE" "$out/LICENSE-phosphor"
exit $status
