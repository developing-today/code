#!/usr/bin/env bash
set -euo pipefail
script="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)/id-smoke-check.sh"
plan="$(bash "$script" --print web cli reach book roster)"
expected='CARGO_INCREMENTAL=0 [cwd=pkgs/id] cargo test --locked -p id-web --lib templates::tests
CARGO_INCREMENTAL=0 [cwd=pkgs/id] cargo test --locked -p id-cli --lib app_manifest::tests
CARGO_INCREMENTAL=0 [cwd=.] bash .github/scripts/check-rust-module-reach.sh . pkgs/id
CARGO_INCREMENTAL=0 [cwd=.] python3 -B scripts/docs-check/check_books.py --book id
CARGO_INCREMENTAL=0 [cwd=.] python3 -B pkgs/id/scripts/app_roster.py --check'
[[ "$plan" == "$expected" ]]
[[ "$(bash "$script" --print core)" == *'cargo test --locked -p id-core --lib residency::' ]]
if bash "$script" --print core anything >/dev/null 2>&1; then exit 1; fi
if bash "$script" --print reach reach >/dev/null 2>&1; then exit 1; fi
if bash "$script" --print >/dev/null 2>&1; then exit 1; fi
if GITHUB_ACTIONS=false bash "$script" core >/dev/null 2>&1; then exit 1; fi
echo "ID_SMOKE_PLAN_CONTRACT_OK"
