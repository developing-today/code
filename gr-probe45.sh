#!/usr/bin/env bash
# Lane 0900-GR probe for #17815 + #17816. Temporary; removed before merge.
set -u
cd "$(dirname "$0")"
run_py() {
  dir="$1"; pat="$2"
  out=$(python3 -I -m unittest discover -s "$dir" -p "$pat" 2>&1)
  code=$?
  ran=$(printf '%s\n' "$out" | grep -oE 'Ran [0-9]+ test' | head -1)
  if [ $code -eq 0 ]; then verdict=PASS; else verdict=FAIL; fi
  echo "PROBE45 $verdict py $dir/$pat [$ran]"
  if [ $code -ne 0 ]; then printf '%s\n' "$out" | tail -12; fi
}
run_py pkgs/gh-fleet test-gh-post-app-leg.py
run_py pkgs/gh-fleet test-gh-post-runtime.py
run_py pkgs/gh-fleet/content-ledger test_content_ledger.py
run_py pkgs/gh-fleet/content-throttle test_content_throttle.py
run_py pkgs/id/benchmarks/tests test_cloud_preflight.py
run_py pkgs/id/benchmarks/tests test_local_runner.py
echo "PROBE45 DONE"
