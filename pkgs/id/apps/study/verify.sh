#!/usr/bin/env bash
# Usage: bash verify.sh (no arguments)
# Builds and drives the actual roc-web-wasm and roc-stdio Study Cards hosts.
set -euo pipefail
if (($# != 0)); then
  printf 'usage: bash verify.sh\n' >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
export PATH="/usr/local/bun/bin:/opt/nvm/current/bin:$PATH"
BUN="${BUN:-bun}"

echo "== 1/4 Roc model tests"
"$ROC" test program/main.roc

echo "== 2/4 build browser WebAssembly host"
bash web/build.sh

echo "== 3/4 build terminal stdio host"
bash stdio/build.sh

echo "== 4/4 drive the compiled hosts through one shared scenario"
"$BUN" run verify.test.mjs
