#!/usr/bin/env bash
# Fleet static release wiring checker (#14999).
#
# The contract: the newest fetchable fleet binary tracks current main
# only while all of these agree —
#   1. .github/workflows/fleet-static-release.yml exists, declares a
#      schedule and workflow_dispatch, and declares no push or
#      PR-derived trigger (main-only CI policy, .github/ci-policy.md,
#      2026-11-13; the cadence is the daily schedule);
#   2. the workflow publishes through scripts/muse/publish-fleet.sh
#      (one publisher, two drivers — the manual path and this one can
#      never drift apart), checks for an existing release before
#      building, and holds contents: write and nothing broader;
#   3. the registry row fleet.static-release in
#      .github/test-suite-registry.json is status "mapped" and names
#      this workflow as its venue;
#   4. doc/fleet-schedule-registry.md carries the fleet-static-release
#      row in its GitHub Actions schedules surface;
#   5. the seat-side keeper scripts/muse/fleet-binary-keeper.sh
#      exists, so a published release has a consumer that restores
#      seats from it.
# A disagreement fails, naming the broken leg.
#
# Usage: check-fleet-static-release.sh [ROOT]   (default: repo root)
set -euo pipefail

# Argument contract (#3352): the whole command line is the single
# optional positional argument below; anything else is a usage
# error (exit 2) before any file is read. An explicitly empty or
# option-like ROOT is unaccounted for, not a request for the
# default root: silently substituting the script's own tree would
# certify a tree the caller never named.
usage_error() {
  echo "Usage: check-fleet-static-release.sh [ROOT]" >&2
  exit 2
}

[[ $# -le 1 ]] || usage_error
if [[ $# -eq 1 && (-z $1 || $1 == -*) ]]; then
  usage_error
fi

# Resolve symlinks before anchoring (#23967): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would certify the wrong tree.
if [[ $# -eq 1 ]]; then
  ROOT="$1"
else
  script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
  if [[ -z $script_path ]]; then
    printf 'check-fleet-static-release: cannot resolve script path: %q\n' "${BASH_SOURCE[0]}" >&2
    exit 2
  fi
  ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
fi
WF="$ROOT/.github/workflows/fleet-static-release.yml"
REGISTRY="$ROOT/.github/test-suite-registry.json"
SCHEDULES="$ROOT/doc/fleet-schedule-registry.md"
KEEPER="$ROOT/scripts/muse/fleet-binary-keeper.sh"
PUBLISHER="$ROOT/scripts/muse/publish-fleet.sh"

if [ ! -d "$ROOT" ]; then
  printf 'check-fleet-static-release: ROOT is not a directory: %q\n' "$ROOT" >&2
  exit 2
fi

fail=0
err() {
  echo "::error::fleet-static-release contract: $1"
  fail=1
}

for f in "$WF" "$REGISTRY" "$SCHEDULES" "$KEEPER" "$PUBLISHER"; do
  if [ ! -f "$f" ]; then
    err "required file missing: ${f#"$ROOT"/}"
  fi
done
if [ "$fail" -ne 0 ]; then
  exit 1
fi

# 1. Triggers: the daily cadence plus manual dispatch; nothing else.
for trigger in schedule workflow_dispatch; do
  if ! grep -qE "^  ${trigger}:" "$WF"; then
    err "workflow does not declare the ${trigger} trigger"
  fi
done
for trigger in push pull_request pull_request_target merge_group; do
  if grep -qE "^  ${trigger}:" "$WF"; then
    err "workflow declares the ${trigger} trigger — the fleet-static cadence is schedule + dispatch only (main-only CI policy)"
  fi
done
if ! grep -qF 'cron:' "$WF"; then
  err "workflow schedule declares no cron expression"
fi

# 2. One publisher, an existence pre-check, and a narrow token.
if ! grep -qF 'scripts/muse/publish-fleet.sh' "$WF"; then
  err "workflow does not publish through scripts/muse/publish-fleet.sh — a second publishing implementation would drift from the manual path"
fi
if ! grep -qF 'gh release view' "$WF"; then
  err "workflow lost its existing-release pre-check — every run would rebuild even when main has not moved"
fi
if ! grep -qE '^[[:space:]]+contents: write$' "$WF"; then
  err "workflow does not declare contents: write, the one permission release creation needs"
fi
# The grant is exact, not a denylist (#23803): top-level and build
# permissions must stay read-only (contents: read only), job-level
# publish permissions may declare exactly contents + attestations +
# id-token (and nothing broader), and any scalar grant
# (write-all/read-all) is refused by name.
if ! python3 - "$WF" <<'PYEOF'
import re
import sys

lines = open(sys.argv[1]).read().splitlines()
problems = []
blocks = 0
publish_blocks = 0
i = 0
while i < len(lines):
    m = re.match(r"^(\s*)permissions:\s*(\S.*)?$", lines[i])
    if not m:
        i += 1
        continue
    indent = len(m.group(1))
    scalar = (m.group(2) or "").split("#", 1)[0].strip()
    if scalar:
        problems.append(f"scalar permissions grant: {scalar}")
        i += 1
        continue
    blocks += 1
    entries = []
    i += 1
    while i < len(lines):
        line = lines[i]
        if not line.strip() or line.lstrip().startswith("#"):
            i += 1
            continue
        cur = len(line) - len(line.lstrip())
        if cur <= indent:
            break
        if cur == indent + 2:
            km = re.match(r"^\s*([A-Za-z][A-Za-z0-9-]*):\s*(\S+)", line)
            if km:
                entries.append((km.group(1), km.group(2).split("#", 1)[0].strip()))
        i += 1
    keys = [k for k, _ in entries]
    if indent == 0:
        if entries != [("contents", "read")]:
            problems.append(
                f"top-level permissions block declares {entries or 'nothing'}, expected [('contents', 'read')]"
            )
    else:
        if entries == [("contents", "read")]:
            pass
        elif keys == ["contents", "attestations", "id-token"] and all(v == "write" for _, v in entries):
            publish_blocks += 1
        else:
            problems.append(
                f"job permissions block declares {entries or 'nothing'}, expected read-only contents or exact publish set ['contents', 'attestations', 'id-token']"
            )
if blocks == 0 and not problems:
    problems.append("no permissions block declared")
elif publish_blocks == 0 and not problems:
    problems.append("no publish permissions block declared")
for p in problems:
    print(p, file=sys.stderr)
sys.exit(1 if problems else 0)
PYEOF
then
  err "workflow permissions are broader than contents: write (+ attestations: write, id-token: write)"
fi

# 3. The registry row is mapped and names this workflow.
if ! python3 - "$REGISTRY" <<'PYEOF'
import json, sys
try:
    with open(sys.argv[1]) as fh:
        registry = json.load(fh)
    suites = registry["suites"] if isinstance(registry, dict) else None
    if not isinstance(suites, list) or not all(isinstance(s, dict) for s in suites):
        sys.exit(1)
    rows = [s for s in suites if s.get("id") == "fleet.static-release"]
    if len(rows) != 1:
        sys.exit(1)
    row = rows[0]
    venue = row.get("venue")
    ok = (
        row.get("status") == "mapped"
        and isinstance(venue, dict)
        and venue.get("workflow") == ".github/workflows/fleet-static-release.yml"
    )
except (OSError, ValueError, KeyError, TypeError):
    sys.exit(1)
sys.exit(0 if ok else 1)
PYEOF
then
  err "registry row fleet.static-release is missing, unmapped, or names a different venue workflow"
fi

# 4. The schedule registry carries the row.
if ! grep -qF '`fleet-static-release` (`.github/workflows/fleet-static-release.yml`)' "$SCHEDULES"; then
  err "doc/fleet-schedule-registry.md has no fleet-static-release row in the GitHub Actions schedules surface"
fi

# 5. The keeper exists (existence checked above) and reads the same
# release family the workflow publishes.
if ! grep -qF 'fleet-static-' "$KEEPER"; then
  err "scripts/muse/fleet-binary-keeper.sh does not select fleet-static-* releases — publisher and keeper disagree on the release family"
fi

if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "fleet-static-release contract: OK — cadence, publisher, registry, schedule record, and keeper agree"
