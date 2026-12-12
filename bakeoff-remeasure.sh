#!/usr/bin/env bash
# Re-measure the graph encoding bake-off with the current redb pin (code#23230).
# Throwaway-branch helper, never merged: runs the harness with BAKEOFF_RESULTS
# pointed at the in-tree results file, prints the regenerated report blocks
# and the JSON diff for the lane to carry back (precedent: #15261).
set -euo pipefail
ROOT="$(pwd)"
PART="doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-a-graph"
RESULTS="$ROOT/$PART/real-encoding-bakeoff-results.json"
VALIDATOR="$ROOT/$PART/validate_real_encoding_bakeoff.py"
cd "$ROOT/pkgs/id"
CARGO_TARGET_DIR=/tmp/id-target nix --extra-experimental-features "nix-command flakes" develop --command env BAKEOFF_RESULTS="$RESULTS" cargo test -q -p id-store --test graph_encoding_bakeoff -- --exact graph_encoding_bakeoff
cd "$ROOT"
echo "=== RENDERED REPORT BLOCKS ==="
python3 -I "$VALIDATOR" --render-report-blocks
echo "=== GIT STATUS ==="
git status --porcelain -- "$PART"
echo "=== JSON DIFF ==="
git diff -- "$RESULTS"
echo "=== CHECK-COMMITTED (expected FAIL until the report is patched) ==="
python3 -I "$VALIDATOR" --check-committed || echo "check-committed failed as expected pre-patch"
