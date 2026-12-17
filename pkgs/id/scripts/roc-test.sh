#!/usr/bin/env bash
# Run the Roc library expect() tests (RocJson, Screen, Key) with the
# pinned Roc compiler (#813). Invoked as `bash scripts/roc-test.sh` by
# the roc-test just recipe: a just shebang recipe cannot execute in
# the Nix check sandbox, which has no /usr/bin/env (os error 2).
# Usage: roc-test.sh
#   Accepts no positional arguments.
set -euo pipefail

usage() {
  echo "Usage: roc-test.sh" >&2
}

if [[ $# -ne 0 ]]; then
  usage
  echo "Error: unaccounted argument(s): $*" >&2
  exit 1
fi

# Resolve symlinks before anchoring (#23921): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would run/certify the wrong tree.
script_path="$(readlink -f "$0")" || script_path=""
if [[ -z $script_path ]]; then
  echo "error: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 1
fi
cd "$(dirname "$script_path")/.."

if ! command -v roc >/dev/null 2>&1; then
  echo "roc-test: the pinned Roc compiler (nix/roc.nix) is not on PATH." >&2
  echo "roc-test: run inside 'nix develop' or the roc-test flake check — refusing to skip silently (#813)." >&2
  exit 1
fi
echo "roc-test: $(roc version)"
echo "=== Calendar: external recurrence model and consumers (#26120) ==="
roc test packages/id-calendar-recurrence/tests/package.roc
echo "=== Personal Calendar: external daily/yearly command oracle (#26120) ==="
roc test scripts/roc-fixtures/calendar-app/package.roc
echo "=== Mind Map: external rooted-tree and edit-order witness (#23194) ==="
roc test scripts/roc-fixtures/mind-map-tree/package.roc

echo "=== Sketch: external checkpoint, undo and attributed redo (#23194) ==="
roc test scripts/roc-fixtures/sketch-app/package.roc
for module in RocJson Screen Key Term RocCap Viewer; do
  echo "=== roc test examples/roc-world/${module}.roc ==="
  roc test "examples/roc-world/${module}.roc"
done
echo "=== Layout: external split geometry consumer (#26133) ==="
roc test packages/id-layout/tests/package.roc
echo "=== viewer identity: exported package consumer and model-based identity matrix (#21985) ==="
roc test examples/roc-world/viewer-tests/package.roc
echo "=== key-parity: kitty-disambiguate-v1 corpus vs the actual Roc decoder (#787 Slice D) ==="
bash scripts/key-parity-test.sh
echo "=== term-parity: paint-primary fixtures vs the actual Roc Term contract (#14861 slice 2) ==="
bash scripts/term-parity-test.sh
echo "=== roc-cap-demo: capability-dependent library + app, both negative tests (#5957) ==="
bash examples/roc-cap-demo/roc-cap-demo-test.sh
echo "=== QR: independent matrix and portable encoder consumer (#26130) ==="
roc test packages/id-qr/tests/package.roc
echo "=== Colony and Orbit: public game conservation and tick-order witnesses (#23193) ==="
roc test scripts/roc-fixtures/colony-ledger/package.roc
roc test scripts/roc-fixtures/orbit-tick/package.roc

echo "=== id-currency-quote: synthetic captured-rate importing fixture (#19948) ==="
roc test packages/id-currency-quote/tests/package.roc
echo "=== Portions: external fixed-point package consumer (#26133) ==="
roc test scripts/roc-fixtures/portions/package.roc
echo "=== Starter witness: cross-package consumer behaviors (#26133) ==="
roc test packages/id-starter-witness/package.roc
echo "=== id-journal: immutable typed append descriptor model (#21986) ==="
roc test packages/id-journal/tests/package.roc
echo "=== RSS/Atom feed reader: portable parser consumer (#26127) ==="
roc test packages/id-feed-reader/tests/package.roc
echo "=== SemVer: portable precedence consumer (#26055) ==="
roc test packages/id-semver/tests/package.roc
echo "=== Seeded RNG: legacy dice replay consumer (#26099) ==="
roc test packages/id-rng/tests/package.roc

echo "=== Hidden view: concealed-hand non-interference (#26103) ==="
roc test packages/id-hidden-view/tests/package.roc
echo "=== Portable Roc libraries, starter and relocated consumer imports ==="
python3 scripts/test_roc_kit.py
python3 scripts/test_roc_kit_catalog.py
python3 scripts/test_roc_package_conformance.py
echo "=== Roc package inventory and documented zero-dependency guard ==="
python3 scripts/test_roc_package_import_policy.py
python3 scripts/roc_package_import_policy.py
echo "=== Generated Roc host ABI drift gate ==="
python3 scripts/test_roc_abi_check.py
python3 scripts/roc_abi_check.py
for app in bill-split bookmarks drive-time floor-pack focus-blocks paint-plan power-cost print-fit \
    reading-pace recipe-scaler sale-price savings-goal shift-hours trip-cost unit-price compound-growth ups-runtime lumber-boardfoot; do
  echo "=== roc test apps/$app/core/main.roc ==="
  roc test "apps/$app/core/main.roc"
done
echo "=== Epoch & Duration Converter (#26067) ==="
roc test apps/epoch-time-convert/core/main.roc
echo "=== word-search seeded state and adapter contract (#26190) ==="
roc test apps/word-search/program/main.roc
echo "=== nonogram-picross deals, unique-solution check and moves (#26126) ==="
roc test apps/nonogram-picross/game/main.roc
echo "=== slitherlink deals, unique-solution check and moves (#26150) ==="
roc test apps/slitherlink/game/main.roc
echo "=== sokoban episodes, pushes, undo and best scores (#26138) ==="
roc test apps/sokoban/game/main.roc
echo "=== fillomino deals, region check and moves (#26234) ==="
roc test apps/fillomino/game/main.roc
echo "=== cube-drills bank, scoring and moves (#26258) ==="
roc test apps/cube-drills/game/main.roc
echo "=== shogi rules, drops and checkmate (#26282) ==="
roc test apps/shogi/game/main.roc
echo "=== falling sand elements, burning and replay (#26090) ==="
roc test apps/falling-sand-lab/game/main.roc
echo "=== traffic flow signals, cars and scoring (#26078) ==="
roc test apps/traffic-flow-sim/game/main.roc
echo "=== gravity slalom physics, gates and replay (#26102) ==="
roc test apps/gravity-slalom/game/main.roc
echo "=== tunnel digger digging, pumping, apples and bot wins (#26054) ==="
roc test apps/tunnel-digger/game/main.roc
echo "=== vector tank movement, shells, enemies and bot wins (#26066) ==="
roc test apps/vector-tank/game/main.roc
echo "=== pinball physics, ramp, lanes, multiball and replay (#26006) ==="
roc test apps/pinball-table/game/main.roc
echo "=== metronome tap tempo, beat times and accents (#26174) ==="
roc test apps/metronome-tap-tempo/core/main.roc
echo "=== room BTU heating load and equipment size (#26128) ==="
roc test apps/btu-sizing/core/main.roc
echo "=== PDF: external document and xref consumer (#26130) ==="
roc test packages/id-pdf/tests/package.roc
echo "=== roc-import-policy: #5994 section 4 fixture matrix for the import gate (#10027) ==="
if command -v cargo >/dev/null 2>&1; then
  bash examples/roc-import-policy/roc-import-policy-test.sh
else
  echo "roc-test: cargo not on PATH - the roc-import-policy fixtures run in the cargo test suite (cargo test -p id-caps --test roc_import_policy); not skipped silently."
fi
echo "✓ Roc library expectations passed (RocJson, Screen, Key, Term, RocCap, Viewer; viewer package consumer; roc-cap-demo positive + negative tests; id-currency-quote captured-rate importer)"
