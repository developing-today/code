#!/usr/bin/env bash
# Fleet smoke wiring checker (#6400).
#
# The contract: the fleet.smoke row of .github/test-suite-registry.json
# counts as covered only while all of these agree —
#   1. .github/workflows/fleet-smoke.yml exists, is basic-tier, and
#      runs on workflow_call and workflow_dispatch — and declares no
#      pull_request trigger (main-only CI policy, .github/ci-policy.md,
#      2026-11-13);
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
#   6. local Nix cache population/save are best-effort only; a failed
#      export cannot suppress the smoke run or save a partial cache.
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
if [[ $# -eq 1 && (-z $1 || $1 == -*) ]]; then
  usage_error
fi

# Symlink anchor (#24080): resolve the script file before anchoring
# the default ROOT, or a symlinked invocation certifies the decoy
# tree beside the symlink. An explicit ROOT is unchanged.
if [[ $# -eq 1 ]]; then
  ROOT="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [[ -z $script_path || ! -f $script_path ]]; then
    printf 'check-fleet-smoke: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
fi
WF="$ROOT/.github/workflows/fleet-smoke.yml"
POLICY="$ROOT/.github/ci-policy.md"
REGISTRY="$ROOT/.github/test-suite-registry.json"
SUITE="$ROOT/pkgs/fleet/smoke.sh"

if [ ! -d "$ROOT" ]; then
  printf 'check-fleet-smoke: ROOT is not a directory: %q\n' "$ROOT" >&2
  exit 2
fi

fail=0
err() {
  echo "::error::fleet-smoke contract: $1"
  fail=1
}

# Evidence must be live workflow text (#23805): a commented-out line
# certifies nothing, and a trigger key counts only under `on:` -- a
# `push:` key under some other mapping is not a trigger. A trailing
# comment is not evidence either (#23945): `- run: echo hi # bash
# pkgs/fleet/smoke.sh` runs echo, not the suite, so strip everything
# from a whitespace-preceded '#' before matching.
wf_live() { grep -v '^[[:space:]]*#' "$WF" | sed 's/[[:space:]][[:space:]]*#.*$//'; }
wf_has() { wf_live | grep -qF "$1"; }
# Anchored evidence (#23978): the line must actually execute the
# command, not echo or quote it. grep without -q consumes wf_live's
# output so pipefail cannot SIGPIPE the verdict.
wf_line() { wf_live | grep -E "$1" >/dev/null; }
wf_step() {
  local wanted="$1"
  wf_live | awk -v wanted="$wanted" '
    /^      - / { active = 0 }
    /^      - name:/ {
      name = $0
      sub(/^      - name: /, "", name)
      active = (name == wanted)
    }
    active { print }
  '
}

# Keep the default single pending slot. A per-run key, cancellation or
# queue: max would defeat the bounded main smoke policy (#35894).
concurrency="$(wf_live | awk '
  /^[^[:space:]]/ { active = /^concurrency:$/ }
  active && NF { print }
')"
if [[ $concurrency != 'concurrency:
  group: fleet-smoke-${{ github.ref }}
  cancel-in-progress: false' ]]; then
  err "fleet-smoke must keep one active and one latest pending run per ref"
fi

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

# 1. Triggers and tier shape. Orchestrator-callable CI policy (P1-11): the
# workflow runs on workflow_call and workflow_dispatch; a pull_request
# trigger is a contract violation. If a push trigger is ever re-added, it
# must be scoped to branches: [main] with pkgs/fleet/** and atlas paths.
for trigger in workflow_call workflow_dispatch; do
  if ! has_trigger "$trigger"; then
    err "workflow does not declare the ${trigger} trigger"
  fi
done
for trigger in pull_request pull_request_target merge_group; do
  if has_trigger "$trigger"; then
    err "workflow declares the ${trigger} trigger - main-only CI policy forbids PR triggers"
  fi
done
if has_trigger push; then
  push_block="$(printf '%s\n' "$on_block" | awk '
    function indent(line) { match(line, /^[[:space:]]*/); return RLENGTH }
    /^[[:space:]]+push:/ { inpush=1; push_indent=indent($0); print; next }
    inpush && /^[[:space:]]*[A-Za-z_-]+:/ && indent($0) <= push_indent { inpush=0 }
    inpush { print }')"
  if printf '%s\n' "$push_block" | grep -qE '^[[:space:]]+(branches|tags)-ignore:'; then
    err "push trigger uses branches-ignore/tags-ignore - main-only CI policy requires an explicit branches: [main] filter"
  fi
  branches_line="$(printf '%s\n' "$push_block" | grep -E '^[[:space:]]+branches:' | head -1 || true)"
  if [ -z "$branches_line" ]; then
    err "push trigger has no branches filter - it would run on pushes to any branch, not only main"
  elif ! printf '%s' "$branches_line" | grep -qE 'branches:[[:space:]]*\[[[:space:]]*"?main"?[[:space:]]*\][[:space:]]*$'; then
    branch_entries="$(printf '%s\n' "$push_block" | awk '/^[[:space:]]+branches:[[:space:]]*$/{inb=1; next} inb && /^[[:space:]]+-/{print; next} inb{inb=0}')"
    if [ "$(printf '%s\n' "$branch_entries" | grep -cE '^[[:space:]]+-[[:space:]]+"?main"?[[:space:]]*$' || true)" -ne 1 ] ||
      [ "$(printf '%s\n' "$branch_entries" | grep -cE '^[[:space:]]+-' || true)" -ne 1 ]; then
      printf -v escaped_branches '%q' "${branches_line#*branches:}"
      err "push trigger branches filter does not name exactly main: $escaped_branches"
    fi
  fi
  if printf '%s\n' "$push_block" | grep -E '^[[:space:]]+paths-ignore:' >/dev/null; then
    err "push trigger uses paths-ignore - the path filter must include fleet changes, not skip them"
  fi
  if ! printf '%s\n' "$push_block" | grep -E '^[[:space:]]+paths:' >/dev/null; then
    err "push trigger has no paths filter"
  fi
  if ! printf '%s\n' "$push_block" | grep -F -- '- "pkgs/fleet/**"' >/dev/null; then
    err "workflow path filter does not cover pkgs/fleet/** — a Fleet change could silently skip the suite"
  fi
  if ! printf '%s\n' "$push_block" | grep -F -- '- "pkgs/atlas-search/crates/**"' >/dev/null; then
    err "workflow path filter does not cover pkgs/atlas-search/crates/** — an atlas dependency change could skip the lock guard"
  fi
fi
if ! wf_line '^[[:space:]]+name:[[:space:]]*"?basic: fleet per-variant smoke suite"?[[:space:]]*$'; then
  err "job display name lost its basic-tier prefix ('basic: fleet per-variant smoke suite')"
fi

# 2. The four outputs, the suite invocation, and the summary assertion.
# Evidence is anchored to executing lines (#23978): an echo of the
# invocation, a fifth flake output beside the pinned four, or a
# `|| true` mask on the suite/lock/summary lines certifies a run
# that cannot fail the job.
if ! wf_line '^[[:space:]]*\.#fleet \.#fleet-serve \.#fleet-connect \.#fleet-connect-static\)[[:space:]]*$'; then
  err "workflow build step does not build exactly the four flake outputs (.#fleet .#fleet-serve .#fleet-connect .#fleet-connect-static)"
fi
flake_outputs="$(wf_live | grep -oE '\.#[A-Za-z0-9_-]+' | sort -u | tr '\n' ' ' || true)"
if [ "$flake_outputs" != ".#fleet .#fleet-connect .#fleet-connect-static .#fleet-serve " ]; then
  err "workflow names flake outputs other than exactly the four fleet variants: ${flake_outputs:-none}"
fi
if ! wf_line '^[[:space:]]*bash pkgs/fleet/smoke\.sh([[:space:]\\]|$)'; then
  err "workflow run step does not invoke pkgs/fleet/smoke.sh"
fi
if ! wf_line '^[[:space:]]*grep .*passed, 0 failed'; then
  err "workflow does not assert the suite's 'passed, 0 failed' summary — a skipped suite could report green"
fi
if wf_line '(smoke\.sh|check-fleet-lock\.sh|passed, 0 failed).*(\|\|[[:space:]]*(true|:|exit[[:space:]]+0)|;[[:space:]]*true([[:space:]]|$))'; then
  err "workflow masks the smoke suite, lock guard, or summary assertion with || true - a failing suite would report green"
fi
if wf_line '^[[:space:]]*set \+e([[:space:]]|$)'; then
  err "workflow disables errexit (set +e) - a failing contract step would report green"
fi
# Required test steps cannot be disabled, including the build that publishes
# the paths. Cache-only steps have their narrower best-effort contract below.
if wf_line '^[[:space:]]+if:[[:space:]]*(false|\$\{\{[[:space:]]*false[[:space:]]*\}\})[[:space:]]*$'; then
  err "workflow disables a job or step with if: false - the suite would never run"
fi
unallowed_continue="$(wf_live | awk '
  /^      - / { step = "" }
  /^      - name:/ {
    step = $0
    sub(/^      - name: /, "", step)
  }
  /^[[:space:]]+continue-on-error:[[:space:]]*true[[:space:]]*$/ &&
    step != "Populate local Nix binary cache" &&
    step != "Save local Nix binary cache" {
    print step == "" ? "unnamed workflow step" : step
  }
')"
if [[ -n $unallowed_continue ]]; then
  err "only Nix cache steps may be best-effort; required build/smoke steps carry continue-on-error: ${unallowed_continue}"
fi
cache_population_block="$(wf_step 'Populate local Nix binary cache')"
if ! printf '%s\n' "$cache_population_block" | grep -E '^[[:space:]]+continue-on-error:[[:space:]]*true[[:space:]]*$' >/dev/null; then
  err "local Nix cache population must not block the smoke suite"
fi
if ! printf '%s\n' "$cache_population_block" | grep -F 'nix copy --to' >/dev/null; then
  err "local Nix binary cache population must copy complete Nix closures with nix copy --to"
fi
if printf '%s\n' "$cache_population_block" | grep -E 'nix copy[[:space:]].*--(no-)?recursive([[:space:]]|$)' >/dev/null; then
  err "nix copy copies closures recursively by default and rejects --recursive (and --no-recursive breaks binary cache references)"
fi
cache_save_block="$(wf_step 'Save local Nix binary cache')"
if ! printf '%s\n' "$cache_save_block" | grep -E '^[[:space:]]+continue-on-error:[[:space:]]*true[[:space:]]*$' >/dev/null; then
  err "local Nix cache save must not block the smoke suite"
fi
if ! printf '%s\n' "$cache_save_block" | grep -Fq "steps.populate-cache.outcome == 'success'"; then
  err "do not save a partial local Nix cache after population failure"
fi
# Reject magic-nix-cache-action and require fallback = true on nix-installer-action
# (#36101): the GitHub cache proxy hits HTTP 418, so fleet-smoke relies on
# fallback = true and the local file:// binary cache instead.
if wf_line 'magic-nix-cache-action'; then
  err "workflow uses magic-nix-cache-action - use the local file:// Nix binary cache instead (#36101)"
fi
nix_installer_block="$(wf_live | awk '
  /^[[:space:]]*-[[:space:]]+uses:[[:space:]]*DeterminateSystems\/nix-installer-action@/ { inst=1; print; next }
  inst && /^[[:space:]]*-[[:space:]]/ { inst=0 }
  inst { print }
')"
if ! printf '%s\n' "$nix_installer_block" | grep -E '^[[:space:]]+fallback[[:space:]]*=[[:space:]]*true[[:space:]]*$' >/dev/null; then
  err "nix-installer-action must set fallback = true in extra-conf (#36101)"
fi

# 5. The lock guard (#10363).
if ! wf_line '^[[:space:]]*bash \.github/scripts/check-fleet-lock\.sh[[:space:]]*$'; then
  err "workflow does not run check-fleet-lock.sh — a stale fleet lock would only fail inside the nix build"
fi

# 3 + 4. Registry row and policy row agree with the workflow.
python3 - "$REGISTRY" <<'PYEOF' || err "registry row fleet.smoke is not mapped to .github/workflows/fleet-smoke.yml"
import json
import sys


def no_duplicate_keys(pairs):
    # Duplicate keys last-win in plain json.load, so a row saying
    # "status":"uncovered","status":"mapped" would certify coverage
    # the registry does not unambiguously state (#23945; same guard
    # as check-suite-registry.sh, #23906).
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError(f"duplicate key {key!r} in registry JSON")
        obj[key] = value
    return obj


try:
    with open(sys.argv[1]) as fh:
        registry = json.load(fh, object_pairs_hook=no_duplicate_keys)
except Exception:
    sys.exit(1)
rows = [s for s in registry["suites"] if s["id"] == "fleet.smoke"]
if len(rows) != 1:
    sys.exit(1)
row = rows[0]
venue = row.get("venue") or {}
if row.get("status") != "mapped" or venue.get("workflow") != ".github/workflows/fleet-smoke.yml":
    sys.exit(1)
PYEOF
# The tier row itself, not a mention (#23978): "fleet-smoke was
# removed" must not certify the policy leg.
if ! grep -E '^\| fleet-smoke[[:space:]]*\|[[:space:]]*main push, path gated[[:space:]]*\|[[:space:]]*yes[[:space:]]*\|[[:space:]]*$' "$POLICY" >/dev/null; then
  err "ci-policy.md names no tier row for fleet-smoke"
fi

if [ "$fail" -ne 0 ]; then
  echo "fleet-smoke contract: FAILED"
  exit 1
fi
echo "fleet-smoke contract: OK"
