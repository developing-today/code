#!/usr/bin/env bash
# Run a deliberately small, named ID check on the dispatched commit.
set -euo pipefail

usage() {
  echo "usage: $0 [--print] <core|cli|web|tui|render|netsim|roc-catalog|reach|book|roster> [...]" >&2
  exit 2
}

print_only=false
if [[ ${1-} == --print ]]; then
  print_only=true
  shift
fi
(($# > 0)) || usage
seen=:
for check in "$@"; do
  case "$check" in
  core | cli | web | tui | render | netsim | roc-catalog | reach | book | roster) ;;
  *) usage ;;
  esac
  [[ $seen != *":$check:"* ]] || usage
  seen+="$check:"
done

if ! $print_only && [[ ${GITHUB_ACTIONS-} != true ]]; then
  echo "Use Fleet to dispatch this check on the pushed ref; locally use --print." >&2
  exit 2
fi

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd -P)"
export CARGO_INCREMENTAL=0
run() {
  local dir="$1"
  shift
  printf 'CARGO_INCREMENTAL=0 [cwd=%s]' "$dir"
  printf ' %q' "$@"
  printf '\n'
  if ! $print_only; then
    (cd -- "$root/$dir" && "$@")
  fi
}

run_test() (
  local package="$1" target="$2" filter="$3" log
  local -a command=(cargo test --locked -p "$package" "$target")
  if [[ -n $filter ]]; then command+=("$filter"); fi
  if $print_only; then
    run pkgs/id "${command[@]}"
    return
  fi
  log=$(mktemp)
  trap 'rm -f -- "$log"' EXIT
  CARGO_TERM_COLOR=never run pkgs/id "${command[@]}" 2>&1 | tee "$log"
  if ! grep -Eq '^test result: ok\. [1-9][0-9]* passed;' "$log"; then
    printf 'ID smoke check did not pass any tests for %s (%s).\n' "$package" "$filter" >&2
    return 1
  fi
)

for check in "$@"; do
  case "$check" in
  core) run_test id-core --lib residency:: ;;
  cli) run_test id-cli --lib app_manifest::tests ;;
  web) run_test id-web --lib templates::tests ;;
  tui) run_test id-tui-shell --test capability_statement "" ;;
  render) run_test id-render --test pipeline "" ;;
  netsim) run . bash pkgs/id/examples/id-netsim/verify.sh tests::adjacent_trace_windows_reconstruct_seeded_replay ;;
  roc-catalog) run . python3 -B pkgs/id/scripts/test_roc_kit_catalog.py -v ;;
  reach) run . bash .github/scripts/check-rust-module-reach.sh . pkgs/id ;;
  book) run . python3 -B scripts/docs-check/check_books.py --book id ;;
  roster) run . python3 -B pkgs/id/scripts/app_roster.py --check ;;
  esac
done
