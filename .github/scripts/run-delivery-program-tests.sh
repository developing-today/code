#!/usr/bin/env bash
# run-delivery-program-tests.sh — execute all offline unit, contract, property,
# model, and mutation suites for the Fleet release & IaC delivery program.
#
# Command line: no positional arguments; accepts only -h|--help or --verbose.
# Strict argument contract (doc/agents/operator-script-argument-contract.md):
# rejects unknown flags, duplicates, and stray positionals with exit 2 before
# running any test.
#
# Exit: 0 all suites passed; 1 one or more suites failed; 2 usage error.
set -euo pipefail

VERBOSE=0
while [ "$#" -gt 0 ]; do
  case "$1" in
  -h | --help)
    sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
  --verbose)
    [ "$VERBOSE" -eq 0 ] || {
      echo "run-delivery-program-tests: duplicate flag --verbose" >&2
      exit 2
    }
    VERBOSE=1
    shift
    ;;
  *)
    echo "run-delivery-program-tests: unknown argument '$1'" >&2
    exit 2
    ;;
  esac
done

script_path="$(readlink -f "${BASH_SOURCE[0]}")"
ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"

passed=0
failed=0
run_suite() {
  local label="$1"
  shift
  printf '==> [%s] %s\n' "$label" "$*"
  if [ "$VERBOSE" -eq 1 ]; then
    if (cd "$ROOT" && "$@"); then
      passed=$((passed + 1))
    else
      echo "::error::suite failed: $label" >&2
      failed=$((failed + 1))
    fi
  else
    local log
    log="$(mktemp)"
    if (cd "$ROOT" && "$@") >"$log" 2>&1; then
      printf '    PASS\n'
      passed=$((passed + 1))
    else
      printf '    FAIL\n'
      cat "$log" >&2
      echo "::error::suite failed: $label" >&2
      failed=$((failed + 1))
    fi
    rm -f "$log"
  fi
}

run_suite "evidence" python3 -I scripts/test_delivery_evidence.py
run_suite "checklist" python3 -I scripts/test_delivery_checklist.py
run_suite "laptop-converge" python3 -I scripts/test_laptop_converge.py
run_suite "workers-matrix" python3 -I deploy/test_workers_matrix.py
run_suite "tofu-import" python3 -I infra/cloudflare/test_import_inventory.py
run_suite "tofu-plan-safe" bash .github/scripts/check-tofu-plan-safe.test.sh
run_suite "two-secret-proof" bash .github/scripts/fleet-two-secret-proof.test.sh
run_suite "worker-adapter" bash .github/scripts/delivery-worker-release.test.sh
run_suite "binary-adapter" bash .github/scripts/delivery-binary-release.test.sh
run_suite "baseline-seeder" python3 -I scripts/test_seed_delivery_baselines.py
run_suite "laptop-systemd" bash infra/fleet-converge/systemd/test-install-units.sh
run_suite "live-workers-drift" python3 -I scripts/test_check_live_workers_drift.py

if [ -f "$ROOT/.github/scripts/delivery-scripts.test.sh" ]; then
  run_suite "delivery-scripts" bash .github/scripts/delivery-scripts.test.sh
fi

printf 'run-delivery-program-tests: %d passed, %d failed\n' "$passed" "$failed"
[ "$failed" -eq 0 ]
