#!/usr/bin/env bash
# Usage: build-midway.sh <path to an app's web, program or stdio directory>
set -euo pipefail
if [[ $# != 1 || ! $1 =~ (^|/)apps/([a-z0-9-]+)/(web|program|stdio)$ ]]; then
  printf 'Expected one apps/<id>/{web,program,stdio} path, got %s\n' "$*" >&2
  exit 2
fi
id=${BASH_REMATCH[2]}
target=${BASH_REMATCH[3]}
cd "$1"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
case "$target" in
  web) platform=roc-web-wasm; out="$id-web.wasm" ;;
  program) platform=roc-world; out="$id.wasm" ;;
  stdio)
    if [[ ! -f ../../../examples/roc-stdio/targets/x64musl/libhost.a ]]; then
      bash ../../../examples/roc-stdio/build-host.sh
    fi
    exec "$ROC" build main.roc --target=x64musl --output="$id-stdio"
    ;;
esac
if [[ ! -f ../../../examples/$platform/targets/wasm32/host.wasm ]]; then
  bash "../../../examples/$platform/build-host.sh"
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output="$out"
"${WASM_OPT:-wasm-opt}" -Os --all-features "$out" -o "$out.opt"
"${WASM_TOOLS:-wasm-tools}" strip "$out.opt" -o "$out"
rm -f "$out.opt"
"${WASM_TOOLS:-wasm-tools}" validate "$out"
