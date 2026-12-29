#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# CI fixture for T4-MO-17 on a clean checkout. Run inside starter-tools.nix.
# Build the single real app exercised by the test, not the whole catalog.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
source_wasm=../id/apps/asteroids/web/asteroids-web.wasm
target=built/try/player/apps/asteroids-web.wasm
if [[ -e $target ]]; then
  printf '%s\n' 'Using the already staged Asteroids Wasm.'
else
  bash ../id/apps/asteroids/web/build.sh
  mkdir -p "$(dirname "$target")"
  cp "$source_wasm" "$target"
fi
wasm-tools validate "$target"
