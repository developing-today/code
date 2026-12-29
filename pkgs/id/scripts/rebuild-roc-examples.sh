#!/usr/bin/env bash
# Rebuild every Roc example under pkgs/id.
# Usage: rebuild-roc-examples.sh
#   Accepts no positional arguments.
set -euo pipefail

usage() {
  echo "Usage: rebuild-roc-examples.sh" >&2
}

if [[ $# -ne 0 ]]; then
  usage
  echo "Error: unaccounted argument(s): $*" >&2
  exit 1
fi

# Resolve symlinks before anchoring (#23921): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would run/certify the wrong tree.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [[ -z $script_path ]]; then
  echo "error: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 1
fi
cd "$(dirname "$script_path")/.."

examples=(
  examples/lounge
  examples/roc-chat
  examples/roc-counter
  examples/roc-grid
  examples/roc-burrow
  examples/roc-mind-map
  examples/roc-screen
  examples/roc-text-counter
  examples/territory
  apps/tic-tac-toe/program
  apps/space-invaders/program
  apps/checkers/program
  apps/loomdeep/program
)

for example in "${examples[@]}"; do
  echo "=== Rebuilding Roc example: $example ==="
  (cd "$example" && bash ./build.sh)
done
