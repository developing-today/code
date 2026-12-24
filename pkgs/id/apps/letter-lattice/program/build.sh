#!/usr/bin/env bash
# Usage: build.sh accepts no arguments.
set -euo pipefail
if [[ $# -ne 0 ]]; then
  echo "Usage: build.sh" >&2
  exit 2
fi
cd "$(dirname "${BASH_SOURCE[0]}")"
export ROC="${ROC:-roc}"
source ../../../examples/roc-toolchain.sh
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
if [ ! -f ../../../examples/roc-world/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-world && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=letter-lattice.wasm
$WASM_OPT -Os --all-features letter-lattice.wasm -o letter-lattice.wasm.opt
mv letter-lattice.wasm.opt letter-lattice.wasm
$WASM_TOOLS strip letter-lattice.wasm -o letter-lattice.wasm.stripped
mv letter-lattice.wasm.stripped letter-lattice.wasm
$WASM_TOOLS validate letter-lattice.wasm
echo "Built letter-lattice.wasm"
