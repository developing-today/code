#!/usr/bin/env bash
# Contract tests for prune-ci-events.py argument refusal (#23770).
# Every case must exit 2 before any token fetch or network work, so
# this suite needs no credentials and makes no requests.
set -euo pipefail
SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/prune-ci-events.py"

expect_usage() {
  set +e
  python3 "$SCRIPT" "$@" >/dev/null 2>&1
  local rc=$?
  set -e
  if [ "$rc" -ne 2 ]; then
    echo "FAIL: prune-ci-events $*: expected usage exit 2, got $rc"
    exit 1
  fi
  echo "pass: refused: $*"
}

expect_usage --da 90
expect_usage --days 90 --days 30
expect_usage --dry-run --dry-run
expect_usage --days 0
expect_usage --days -5
expect_usage --days 3651
expect_usage --days 999999999999999999999
expect_usage --days ninety
expect_usage --unknown
expect_usage extra

echo "prune-ci-events: all contract tests passed"
