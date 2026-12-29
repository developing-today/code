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
if [ ! -f ../../../examples/roc-web-wasm/targets/wasm32/host.wasm ]; then
  (cd ../../../examples/roc-web-wasm && bash ./build-host.sh >/dev/null)
fi
"$ROC" build main.roc --target=wasm32 --wasm-memory=8454144 --output=letter-lattice-web.wasm
$WASM_OPT -Os --all-features letter-lattice-web.wasm -o letter-lattice-web.wasm.opt
mv letter-lattice-web.wasm.opt letter-lattice-web.wasm
$WASM_TOOLS strip letter-lattice-web.wasm -o letter-lattice-web.wasm.stripped
mv letter-lattice-web.wasm.stripped letter-lattice-web.wasm
$WASM_TOOLS validate letter-lattice-web.wasm
echo "Built letter-lattice-web.wasm"
source ../../../examples/wasm-size-budget.sh
wasm_size_budget letter-lattice letter-lattice-web.wasm
