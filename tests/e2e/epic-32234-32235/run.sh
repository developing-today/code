#!/usr/bin/env bash
# E2E Test Suite Runner for Epics #32234 & #32235.
#
# Operator script argument contract (#3352):
#   run.sh [--tier 1|2|3|4|all] [--help|-h]
# All flags are parsed strictly before executing any test runner or subprocess.
# Unknown flags, stray positionals, missing values, or invalid --tier values
# exit with code 2.
#
# Optional environment overrides for worktree or merged-tree resolution:
#   WORKTREE_M1, WORKTREE_M2, WORKTREE_M3, WORKTREE_M4, WORKTREE_M5,
#   WORKTREE_M6, WORKTREE_M7, REPO_ROOT

set -euo pipefail

usage() {
  cat <<'EOF'
Usage: run.sh [--tier 1|2|3|4|all] [--help|-h]

Runs the opaque-box Tiers 1-4 E2E test suite for Epics #32234 and #32235.
Uses only Node 22+ stdlib (node:test, node:sqlite, node:crypto, node:http)
and Python 3 stdlib (unittest) — zero external dependencies.

Options:
  --tier <1|2|3|4|all>   Select which tier to run (default: all)
  -h, --help             Show this help and exit 0

Environment overrides:
  WORKTREE_M1 .. WORKTREE_M7, REPO_ROOT
EOF
}

TIER="all"
TIER_SEEN=0

while (($# > 0)); do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --tier)
      if (($# < 2)) || [[ -z "${2:-}" ]]; then
        echo "usage error: --tier requires a value (1|2|3|4|all)" >&2
        exit 2
      fi
      if ((TIER_SEEN == 1)); then
        echo "usage error: --tier specified more than once" >&2
        exit 2
      fi
      TIER="$2"
      TIER_SEEN=1
      shift 2
      ;;
    --tier=*)
      val="${1#--tier=}"
      if [[ -z "$val" ]]; then
        echo "usage error: --tier= requires a value (1|2|3|4|all)" >&2
        exit 2
      fi
      if ((TIER_SEEN == 1)); then
        echo "usage error: --tier specified more than once" >&2
        exit 2
      fi
      TIER="$val"
      TIER_SEEN=1
      shift
      ;;
    --*)
      echo "usage error: unknown option: $1" >&2
      exit 2
      ;;
    -*)
      echo "usage error: unknown flag: $1" >&2
      exit 2
      ;;
    *)
      echo "usage error: unexpected positional argument: $1" >&2
      exit 2
      ;;
  esac
done

case "$TIER" in
  1|2|3|4|all) ;;
  *)
    echo "usage error: invalid --tier value '$TIER' (expected 1|2|3|4|all)" >&2
    exit 2
    ;;
esac

SUITE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export REPO_ROOT="${REPO_ROOT:-$(cd "$SUITE_DIR/../../.." && pwd)}"

if [[ "$TIER" == "all" ]]; then
  TIERS=(1 2 3 4)
else
  TIERS=("$TIER")
fi

EXIT_CODE=0

for t in "${TIERS[@]}"; do
  dir="$SUITE_DIR/tier${t}"
  echo "============================================================"
  echo "Running E2E Tier ${t} ($dir)"
  echo "============================================================"

  mjs_files=()
  while IFS= read -r f; do
    [[ -n "$f" ]] && mjs_files+=("$f")
  done < <(find "$dir" -maxdepth 1 -name '*.test.mjs' | sort)

  if ((${#mjs_files[@]} > 0)); then
    echo "--- Node 22 tests (${#mjs_files[@]} files) ---"
    if ! node --experimental-transform-types --test "${mjs_files[@]}"; then
      EXIT_CODE=1
    fi
  fi

  py_files=()
  while IFS= read -r f; do
    [[ -n "$f" ]] && py_files+=("$f")
  done < <(find "$dir" -maxdepth 1 -name '*.test.py' | sort)

  if ((${#py_files[@]} > 0)); then
    echo "--- Python unittest tests (${#py_files[@]} files) ---"
    for pf in "${py_files[@]}"; do
      if ! python3 "$pf" -v; then
        EXIT_CODE=1
      fi
    done
  fi
done

exit "$EXIT_CODE"
