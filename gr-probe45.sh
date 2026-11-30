#!/usr/bin/env bash
# Lane 0900-GR probe for #17815 + #17816 (script-form suites). Temporary.
set -u
cd "$(dirname "$0")"
run_script() {
  f="$1"; shift
  out=$(python3 -I "$f" "$@" 2>&1)
  code=$?
  ran=$(printf '%s\n' "$out" | grep -oE 'Ran [0-9]+ test' | head -1)
  if [ $code -eq 0 ]; then verdict=PASS; else verdict=FAIL; fi
  echo "PROBE45 $verdict script $f $* [$ran]"
  printf '%s\n' "$out" | tail -3
  if [ $code -ne 0 ]; then printf '%s\n' "$out" | tail -12; fi
}
run_script pkgs/gh-fleet/test-gh-post-app-leg.py
run_script pkgs/gh-fleet/test-gh-post-runtime.py
run_script pkgs/gh-fleet/content-ledger/test_content_ledger.py
run_script pkgs/gh-fleet/content-throttle/test_content_throttle.py
run_script pkgs/id/benchmarks/tests/test_cloud_preflight.py
run_script pkgs/id/benchmarks/tests/test_local_runner.py --fixture-only
echo "PROBE45 DONE"
