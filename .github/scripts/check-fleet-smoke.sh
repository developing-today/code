#!/usr/bin/env bash
# Fleet smoke wiring checker (#6400).
#
# The contract: the fleet.smoke row of .github/test-suite-registry.json
# counts as covered only while all of these agree —
#   1. .github/workflows/fleet-smoke.yml exists, is basic-tier, and
#      runs on push to main (pkgs/fleet/** paths) and
#      workflow_dispatch — and declares no pull_request trigger
#      (main-only CI policy, .github/ci-policy.md, 2026-11-13);
#   2. its build step builds exactly the four root flake outputs
#      (fleet, fleet-serve, fleet-connect, fleet-connect-static), its
#      run step invokes pkgs/fleet/smoke.sh against them, and the run
#      asserts the suite's "passed, 0 failed" summary line, so a
#      silently skipped suite cannot report green;
#   3. the registry row fleet.smoke is status "mapped" and names this
#      workflow as its venue;
#   4. .github/ci-policy.md carries the fleet-smoke tier row;
#   5. the workflow also runs on atlas-search manifest changes and
#      runs check-fleet-lock.sh before the build, so a fleet lock
#      left stale by an atlas dependency change fails by name (#10363).
# A disagreement fails, naming the broken leg.
#
# Usage: check-fleet-smoke.sh [ROOT]   (default: repo root)
set -euo pipefail

# Argument contract (#3352): the whole command line is the single
# optional positional argument below; anything else is a usage
# error (exit 2) before any file is read. An explicitly empty or
# option-like ROOT is unaccounted for, not a request for the
# default root: silently substituting the script's own tree would
# certify a tree the caller never named.
usage_error() {
  echo "Usage: check-fleet-smoke.sh [ROOT]" >&2
  exit 2
}

[[ $# -le 1 ]] || usage_error
if [[ $# -eq 1 && ( -z $1 || $1 == -* ) ]]; then
  usage_error
fi

ROOT="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"
WF="$ROOT/.github/workflows/fleet-smoke.yml"
POLICY="$ROOT/.github/ci-policy.md"
REGISTRY="$ROOT/.github/test-suite-registry.json"
SUITE="$ROOT/pkgs/fleet/smoke.sh"

if [ ! -d "$ROOT" ]; then
  echo "check-fleet-smoke: ROOT is not a directory: $ROOT" >&2
  exit 2
fi

fail=0
err() {
  echo "::error::fleet-smoke contract: $1"
  fail=1
}

# Evidence must be live workflow text (#23805): a commented-out line
# certifies nothing, and a trigger key counts only under `on:` -- a
# `push:` key under some other mapping is not a trigger.
wf_live() { grep -v '^[[:space:]]*#' "$WF"; }
wf_has() { wf_live | grep -qF "$1"; }
on_block="$(awk '/^on:/{inon=1; print; next} inon && /^[^[:space:]#]/{inon=0} inon{print}' "$WF" | grep -v '^[[:space:]]*#' || true)"
has_trigger() {
  printf '%s\n' "$on_block" | grep -qE "^[[:space:]]+$1:" ||
    printf '%s\n' "$on_block" | grep -qE "^on:[[:space:]]*(\[[^]]*\b$1\b|$1[[:space:]]*$)"
}

for f in "$WF" "$POLICY" "$REGISTRY" "$SUITE"; do
  if [ ! -f "$f" ]; then
    err "required file missing: ${f#"$ROOT"/}"
  fi
done
if [ "$fail" -ne 0 ]; then
  exit 1
fi

# 1. Triggers and tier shape. Main-only CI policy (2026-11-13): the
# workflow runs on push to main and workflow_dispatch only; a
# pull_request trigger is a contract violation, not a requirement.
for trigger in push workflow_dispatch; do
  if ! has_trigger "$trigger"; then
    err "workflow does not declare the ${trigger} trigger"
  fi
done
for trigger in pull_request pull_request_target merge_group; do
  if has_trigger "$trigger"; then
    err "workflow declares the ${trigger} trigger - main-only CI policy forbids PR triggers"
  fi
done
if ! wf_has '"pkgs/fleet/**"'; then
  err "workflow path filter does not cover pkgs/fleet/** — a Fleet change could silently skip the suite"
fi
if ! wf_has 'basic: fleet per-variant smoke suite'; then
  err "job display name lost its basic-tier prefix ('basic: fleet per-variant smoke suite')"
fi

# 2. The four outputs, the suite invocation, and the summary assertion.
if ! wf_has '.#fleet .#fleet-serve .#fleet-connect .#fleet-connect-static'; then
  err "workflow build step does not build exactly the four flake outputs (.#fleet .#fleet-serve .#fleet-connect .#fleet-connect-static)"
fi
if ! wf_has 'bash pkgs/fleet/smoke.sh'; then
  err "workflow run step does not invoke pkgs/fleet/smoke.sh"
fi
if ! wf_has 'passed, 0 failed'; then
  err "workflow does not assert the suite's 'passed, 0 failed' summary — a skipped suite could report green"
fi

# 5. The lock guard and the atlas path filter (#10363).
if ! wf_has 'bash .github/scripts/check-fleet-lock.sh'; then
  err "workflow does not run check-fleet-lock.sh — a stale fleet lock would only fail inside the nix build"
fi
if ! wf_has '"pkgs/atlas-search/crates/**"'; then
  err "workflow path filter does not cover pkgs/atlas-search/crates/** — an atlas dependency change could skip the lock guard"
fi

# 3 + 4. Registry row and policy row agree with the workflow.
python3 - "$REGISTRY" <<'PYEOF' || err "registry row fleet.smoke is not mapped to .github/workflows/fleet-smoke.yml"
import json
import sys

with open(sys.argv[1]) as fh:
    registry = json.load(fh)
rows = [s for s in registry["suites"] if s["id"] == "fleet.smoke"]
if len(rows) != 1:
    sys.exit(1)
row = rows[0]
venue = row.get("venue") or {}
if row.get("status") != "mapped" or venue.get("workflow") != ".github/workflows/fleet-smoke.yml":
    sys.exit(1)
PYEOF
if ! grep -qiF "fleet-smoke" "$POLICY"; then
  err "ci-policy.md names no tier row for fleet-smoke"
fi

if [ "$fail" -ne 0 ]; then
  echo "fleet-smoke contract: FAILED"
  exit 1
fi
echo "fleet-smoke contract: OK"
