#!/usr/bin/env bash
set -euo pipefail
script="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)/id-smoke-check.sh"
plan="$(bash "$script" --print web cli reach book roster)"
expected='CARGO_INCREMENTAL=0 [cwd=pkgs/id] cargo test --locked -p id-web --lib templates::tests
CARGO_INCREMENTAL=0 [cwd=pkgs/id] cargo test --locked -p id-cli --lib app_manifest::tests
CARGO_INCREMENTAL=0 [cwd=.] bash .github/scripts/check-rust-module-reach.sh . pkgs/id
CARGO_INCREMENTAL=0 [cwd=.] python3 -B scripts/docs-check/check_books.py --book id
CARGO_INCREMENTAL=0 [cwd=.] python3 -B pkgs/id/scripts/app_roster.py --check'
[[ $plan == "$expected" ]]
[[ "$(bash "$script" --print core)" == *'cargo test --locked -p id-core --lib residency::' ]]
[[ "$(bash "$script" --print render)" == 'CARGO_INCREMENTAL=0 [cwd=pkgs/id] cargo test --locked -p id-render --test pipeline' ]]
[[ "$(bash "$script" --print tui)" == 'CARGO_INCREMENTAL=0 [cwd=pkgs/id] cargo test --locked -p id-tui-shell --test capability_statement' ]]
[[ "$(bash "$script" --print netsim)" == 'CARGO_INCREMENTAL=0 [cwd=.] bash pkgs/id/examples/id-netsim/verify.sh tests::adjacent_trace_windows_reconstruct_seeded_replay' ]]
if GITHUB_ACTIONS=false bash "$script" netsim >/dev/null 2>&1; then exit 1; fi
[[ "$(bash "$script" --print roc-catalog)" == 'CARGO_INCREMENTAL=0 [cwd=.] python3 -B pkgs/id/scripts/test_roc_kit_catalog.py -v' ]]
if GITHUB_ACTIONS=false bash "$script" roc-catalog >/dev/null 2>&1; then exit 1; fi
if bash "$script" --print core anything >/dev/null 2>&1; then exit 1; fi
if bash "$script" --print reach reach >/dev/null 2>&1; then exit 1; fi
if bash "$script" --print >/dev/null 2>&1; then exit 1; fi
if GITHUB_ACTIONS=false bash "$script" core >/dev/null 2>&1; then exit 1; fi
# Only full checks may publish the watched workflow name. Distinct groups
# also keep a manual smoke dispatch from displacing a queued full run.
workflows="$(cd -- "$(dirname -- "$script")/../workflows" && pwd -P)"
full="$workflows/id-check.yml"
smoke_workflow="$workflows/id-smoke.yml"
grep -Fxq 'name: id' "$full"
grep -Fxq '  full-flake-check:' "$full"
if grep -Eq 'smoke_checks|fast-smoke' "$full"; then exit 1; fi
grep -Fxq 'name: id smoke' "$smoke_workflow"
grep -Fxq '  workflow_dispatch:' "$smoke_workflow"
grep -Fq 'smoke_checks:' "$smoke_workflow"
grep -Fq 'bash .github/scripts/id-smoke-check.test.sh' "$smoke_workflow"
grep -Fq 'ID_SMOKE_CHECKS: ${{ inputs.smoke_checks }}' "$smoke_workflow"
for workflow in "$full" "$smoke_workflow"; do
  grep -Fq 'group: ${{ github.workflow }}-' "$workflow"
done
# Fake cargo only to exercise the wrapper outcome and avoid accidental builds.
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch/bin" "$scratch/copy/.github/scripts" "$scratch/copy/pkgs/id"
cp -- "$script" "$scratch/copy/.github/scripts/"
test_script="$scratch/copy/.github/scripts/id-smoke-check.sh"
cat >"$scratch/bin/cargo" <<'CARGO'
#!/usr/bin/env bash
case "${SMOKE_TEST_RESULT:?}" in
empty) printf 'test result: ok. 0 passed; 0 failed; 0 ignored; 30 filtered out\n' ;;
passed) printf 'test result: ok. 1 passed; 0 failed; 0 ignored; 29 filtered out\n' ;;
failed) printf 'test result: FAILED. 0 passed; 1 failed; 0 ignored; 29 filtered out\n'; exit 101 ;;
esac
CARGO
chmod +x "$scratch/bin/cargo"
smoke() {
  PATH="$scratch/bin:$PATH" GITHUB_ACTIONS=true SMOKE_TEST_RESULT="$1" bash "$test_script" "$2"
}
for surface in core cli web tui render; do
  if smoke empty "$surface" >"$scratch/result" 2>&1; then exit 1; fi
  grep -F 'did not pass any tests' "$scratch/result" >/dev/null
  smoke passed "$surface" >"$scratch/result" 2>&1
  if smoke failed "$surface" >"$scratch/result" 2>&1; then exit 1; fi
  grep -F 'test result: FAILED' "$scratch/result" >/dev/null
done
echo "ID_SMOKE_PLAN_CONTRACT_OK"
