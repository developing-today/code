#!/usr/bin/env bash
# Verifies parity between the native stdio guest (../flock-roc/main.roc via
# ../roc-stdio/platform.roc) and the browser wasm32 guest (../flock-roc/web/main.roc
# via ../roc-web-wasm/platform.roc; see ../roc-web-wasm/ABI.md for web_* ABI v1).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
bash stage.sh "$work/public"

# Native guest emits row 0 before reading the first command.
awk 'BEGIN {
  for (i=1; i<120; i++) print (i==1 ? "scatter" : i==21 ? "regroup" : i==42 ? "glide" : i==63 ? "migrate" : "step")
}' | ../flock-roc/flock-stdio > "$work/flight.plan"
cargo run --manifest-path ../flock-lab/Cargo.toml --locked --release -- \
  --birds 10000 --ticks 120 --backend bevy --switch 60:hecs \
  --plan "$work/flight.plan" --record "$work/reference.flock"
bun check-live.cjs "$work/public" "$work/reference.flock"
html="${FLIGHT_OUTPUT:-$work/Flight.html}"
bun standalone.mjs "$html"
bun check-live.cjs "$html" "$work/reference.flock"
