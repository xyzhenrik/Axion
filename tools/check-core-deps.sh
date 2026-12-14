#!/usr/bin/env bash
# The "UI-free core" rule (docs/roadmap.md, WP2): core crates must not depend on UI, windowing or
# rendering crates, so they can be used from the SwiftUI and other native frontends through FFI.
# Usage: tools/check-core-deps.sh        (exit code 1 on a violation)
set -euo pipefail
cd "$(dirname "$0")/.."

# Crates that must stay UI-free.
CORE=(
  axion-store axion-config axion-shields axion-vault axion-sync axion-tabs axion-i18n
  axion-reader axion-translate axion-mediadl axion-net axion-net-types axion-media axion-accounts
  axion-import axion-update axion-extensions axion-safebrowsing axion-ffi
)
# Dependencies a core crate must not pull in.
FORBIDDEN='^(winit|wgpu|wgpu-core|wgpu-hal|glyphon|cosmic-text|taffy|raw-window-handle|axion-kit|axion-glass|axion-anim|axion-ui|axion-app|axion-compositor|axion-icons|axion-engine) '

fail=0
for crate in "${CORE[@]}"; do
  if ! cargo metadata --format-version 1 --no-deps 2>/dev/null | grep -q "\"name\":\"$crate\""; then
    continue # crate does not exist (yet)
  fi
  bad=$(cargo tree -p "$crate" --edges normal --prefix none 2>/dev/null | sort -u | grep -E "$FORBIDDEN" || true)
  if [ -n "$bad" ]; then
    echo "VIOLATION: $crate depends on:"
    echo "$bad" | sed 's/^/    /'
    fail=1
  fi
done
# axion-config must stay free of the heavy network stacks (WireGuard, Tor, TLS), so it builds for
# Apple targets without a C toolchain. Its network types live in axion-net-types.
heavy=$(cargo tree -p axion-config --edges normal --prefix none 2>/dev/null | sort -u | grep -E '^(ring|boringtun|arti-client|rustls|axion-net) ' || true)
if [ -n "$heavy" ]; then
  echo "VIOLATION: axion-config depends on the network stacks:"
  echo "$heavy" | sed 's/^/    /'
  fail=1
fi
# Apple cross check (only where the target is installed): config is pure Rust.
if rustup target list --installed 2>/dev/null | grep -qx aarch64-apple-darwin; then
  cargo check -q --target aarch64-apple-darwin -p axion-config || { echo "VIOLATION: axion-config does not build for aarch64-apple-darwin"; fail=1; }
fi
if [ "$fail" -eq 0 ]; then echo "core crates are UI-free"; fi
exit "$fail"
