#!/usr/bin/env bash
# #3352: this release gate takes no arguments. Reject any before inspecting assets.
# Usage: bash test/staged-release.sh (no arguments, from pkgs/id-explorer).
# Run after the full player, the live module and the Brotli decoder are built.
set -euo pipefail
if (( $# )); then
  printf 'Unexpected argument %q\nUsage: bash test/staged-release.sh\n' "$1" >&2
  exit 2
fi

export ID_OWNED_PLAYER="$PWD/built/try/player"
export LIVE_WASM="$PWD/built/try/live/driftline.wasm"
export ID_BROTLI_WASM="$PWD/graph/brotli/target/wasm32-unknown-unknown/release/id_brotli_decoder.wasm"
if [[ ! -x ${CHROME_BIN:-} ]]; then
  echo "CHROME_BIN must point to an executable browser" >&2
  exit 1
fi
for asset in "$ID_OWNED_PLAYER/catalog.json" "$ID_OWNED_PLAYER"/apps/{connect-four,reversi,checklist,launchpad,chip8}-web.wasm \
             "$LIVE_WASM" "$ID_BROTLI_WASM"; do
  if [[ ! -s $asset ]]; then
    echo "Missing or empty release test input: $asset" >&2
    exit 1
  fi
done

# Candidate tests can skip until their assets exist. No skips are valid here.
report=$(mktemp)
trap 'rm -f "$report"' EXIT
node --experimental-transform-types --test --test-reporter=tap \
  graph/brotli/decoder.test.mjs test/{live-room,live-session,board-bot}.test.mjs \
  test/{native-offline-install,offline-home,offline-library,offline-private}.test.mjs \
  platforms/test/{system-console,vm-replay,issue-32083-browser}.test.mjs \
  platforms/e2e/tier4/01-browser-chip8-player.test.mjs test/mail-panel-browser.mjs | tee "$report"
if ! grep -Eq '^# tests [1-9][0-9]*
  echo "Incomplete staged release tests" >&2
  exit 1
fi
 "$report" ||
   ! grep -qx '# skipped 0' "$report" || ! grep -qx '# todo 0' "$report"; then
  echo "Incomplete staged release tests" >&2
  exit 1
fi
