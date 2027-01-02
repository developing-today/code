#!/usr/bin/env bash
# Contract tests for check-fleet-static-release.sh (#14999).
# Builds a fixture root holding copies of the real wiring (workflow,
# registries, keeper, publisher), proves the checker passes it, then
# breaks one leg at a time and proves the checker fails naming that
# leg. Path-only, so it runs offline in seconds.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CHECK="$SCRIPT_DIR/.github/scripts/check-fleet-static-release.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

FIX="$TMP/fixture"
mkdir -p "$FIX/.github/workflows" "$FIX/doc" "$FIX/scripts/muse"
cp "$SCRIPT_DIR/.github/workflows/fleet-static-release.yml" "$FIX/.github/workflows/"
cp "$SCRIPT_DIR/.github/test-suite-registry.json" "$FIX/.github/"
cp "$SCRIPT_DIR/doc/fleet-schedule-registry.md" "$FIX/doc/"
cp "$SCRIPT_DIR/scripts/muse/fleet-binary-keeper.sh" "$FIX/scripts/muse/"
cp "$SCRIPT_DIR/scripts/muse/publish-fleet.sh" "$FIX/scripts/muse/"

if bash "$CHECK" "$FIX" >/dev/null 2>&1; then
  echo "ok: the shipped wiring passes"
else
  note_fail "the shipped wiring should pass"
fi

expect_leg_failure() { # expect_leg_failure <name> <needle>
  local name=$1 needle=$2
  if out=$(bash "$CHECK" "$FIX" 2>&1); then
    note_fail "$name: checker should fail"
  elif ! printf '%s' "$out" | grep -qF "$needle"; then
    note_fail "$name: failure should name the leg ($needle)"
    printf '%s\n' "$out" | sed 's/^/       /'
  else
    echo "ok: $name fails, naming the leg"
  fi
}

# Break leg 1: a push trigger appears.
cp "$FIX/.github/workflows/fleet-static-release.yml" "$TMP/wf.bak"
printf '  push:\n    branches: [main]\n' >>"$FIX/.github/workflows/fleet-static-release.yml"
expect_leg_failure "push trigger" "schedule + dispatch only"
cp "$TMP/wf.bak" "$FIX/.github/workflows/fleet-static-release.yml"

# Break leg 2: the workflow stops publishing through publish-fleet.sh.
sed -i 's|scripts/muse/publish-fleet.sh|scripts/muse/publish-fleet-copy.sh|' "$FIX/.github/workflows/fleet-static-release.yml"
expect_leg_failure "publisher drift" "publish-fleet.sh"
cp "$TMP/wf.bak" "$FIX/.github/workflows/fleet-static-release.yml"

# Break leg 3: the registry row goes missing.
python3 - "$FIX/.github/test-suite-registry.json" <<'PYEOF'
import json, sys
p = sys.argv[1]
d = json.load(open(p))
d["suites"] = [s for s in d["suites"] if s["id"] != "fleet.static-release"]
json.dump(d, open(p, "w"))
PYEOF
expect_leg_failure "registry row" "fleet.static-release is missing"
cp "$SCRIPT_DIR/.github/test-suite-registry.json" "$FIX/.github/"

# Break leg 4: the schedule registry row vanishes.
grep -v 'fleet-static-release' "$SCRIPT_DIR/doc/fleet-schedule-registry.md" >"$FIX/doc/fleet-schedule-registry.md"
expect_leg_failure "schedule registry row" "no fleet-static-release row"
cp "$SCRIPT_DIR/doc/fleet-schedule-registry.md" "$FIX/doc/"

# Break leg 5: the keeper disappears.
rm "$FIX/scripts/muse/fleet-binary-keeper.sh"
expect_leg_failure "keeper missing" "required file missing: scripts/muse/fleet-binary-keeper.sh"

# Argument contract: empty/extra/non-directory/option-like ROOT is a
# usage error (exit 2), never a silent default or an ignored argument.
expect_usage_error() { # expect_usage_error <label> [args...]
  local label=$1
  shift
  local rc=0
  bash "$CHECK" "$@" >/dev/null 2>&1 || rc=$?
  if [ "$rc" -eq 2 ]; then
    echo "ok: $label is a usage error"
  else
    note_fail "$label should exit 2 (got $rc)"
  fi
}
expect_usage_error "empty ROOT" ""
expect_usage_error "extra argument" "$FIX" extra
expect_usage_error "non-directory ROOT" "$TMP/does-not-exist"
expect_usage_error "option-like ROOT" --root

# A newline-bearing path must not forge a GitHub workflow-command line.
forge_root="$TMP/does-not-exist"$'\n::error::FORGED-static'
forge_out="$(bash "$CHECK" "$forge_root" 2>&1)" || forge_rc=$?
forge_rc=${forge_rc:-0}
if [ "$forge_rc" -ne 2 ] || printf '%s\n' "$forge_out" | grep -qx '::error::FORGED-static'; then
  note_fail "newline-bearing ROOT must not forge a workflow error"
else
  echo "ok: newline ROOT diagnostic is escaped"
fi

# Unresolvable newline-bearing BASH_SOURCE must not forge a workflow command.
mkdir -p "$TMP/fakebin"
printf '#!/bin/sh\nexit 1\n' >"$TMP/fakebin/readlink"
chmod +x "$TMP/fakebin/readlink"
forge_script="$TMP/"$'check\n::error::FORGED-static-script.sh'
cp "$CHECK" "$forge_script"
forge_out="$(PATH="$TMP/fakebin:/usr/bin:/bin" "$BASH" "$forge_script" 2>&1)" || forge_rc=$?
forge_rc=${forge_rc:-0}
if [ "$forge_rc" -ne 2 ] || printf '%s\n' "$forge_out" | grep -qx '::error::FORGED-static-script.sh'; then
  note_fail "newline BASH_SOURCE must not forge a workflow error"
else
  echo "ok: newline BASH_SOURCE diagnostic is escaped"
fi

cp "$SCRIPT_DIR/scripts/muse/fleet-binary-keeper.sh" "$FIX/scripts/muse/"
# Registry shape (#23760): duplicate rows and misshapen JSON fail by
# the named leg, with no Python traceback.
for variant in duplicate malformed suites-not-list venue-not-object; do
  python3 - "$FIX/.github/test-suite-registry.json" "$variant" <<'PYEOF'
import json, sys
p, variant = sys.argv[1], sys.argv[2]
if variant == "malformed":
    open(p, "w").write("{not json")
else:
    d = json.load(open(p))
    if variant == "duplicate":
        row = [s for s in d["suites"] if s["id"] == "fleet.static-release"][0]
        stale = dict(row, status="unmapped")
        d["suites"] = [stale] + d["suites"]
    elif variant == "suites-not-list":
        d["suites"] = {"fleet.static-release": {}}
    elif variant == "venue-not-object":
        for s in d["suites"]:
            if s["id"] == "fleet.static-release":
                s["venue"] = ".github/workflows/fleet-static-release.yml"
    json.dump(d, open(p, "w"))
PYEOF
  out="$TMP/registry-$variant.out"
  if bash "$CHECK" "$FIX" >"$out" 2>&1; then
    note_fail "registry $variant should fail"
  elif grep -q "Traceback" "$out"; then
    note_fail "registry $variant leaked a traceback"
  elif ! grep -q "fleet.static-release is missing, unmapped" "$out"; then
    note_fail "registry $variant did not name the registry leg"
  else
    echo "ok: registry $variant fails by name"
  fi
  cp "$SCRIPT_DIR/.github/test-suite-registry.json" "$FIX/.github/"
done

# Exact grant (#23803): permissions beyond the allowed publish set
# (e.g. packages: write), top-level write escalation, and scalar
# write-all fail naming the grant leg; the shipped split-job workflow
# passes (proven above). Restore the keeper first: leg 5 removed it.
cp "$SCRIPT_DIR/scripts/muse/fleet-binary-keeper.sh" "$FIX/scripts/muse/"
cp "$FIX/.github/workflows/fleet-static-release.yml" "$TMP/wf2.bak"
sed -i 's/^      contents: write$/      contents: write\n      packages: write/' \
  "$FIX/.github/workflows/fleet-static-release.yml"
expect_leg_failure "extra write permissions" "broader than contents: write"
cp "$TMP/wf2.bak" "$FIX/.github/workflows/fleet-static-release.yml"
sed -i 's/^  contents: read$/  contents: write/' \
  "$FIX/.github/workflows/fleet-static-release.yml"
expect_leg_failure "top-level write escalation" "broader than contents: write"
cp "$TMP/wf2.bak" "$FIX/.github/workflows/fleet-static-release.yml"
sed -i 's/^permissions:$/permissions: write-all/' \
  "$FIX/.github/workflows/fleet-static-release.yml"
expect_leg_failure "scalar write-all grant" "broader than contents: write"
cp "$TMP/wf2.bak" "$FIX/.github/workflows/fleet-static-release.yml"
if bash "$CHECK" "$FIX" >/dev/null 2>&1; then
  echo "ok: restored least-privilege grant passes"
else
  note_fail "restored least-privilege grant should pass"
fi

# Symlink anchor (#23967): invoking a symlinked copy with no ROOT must
# check the script's own fixture tree, not the decoy tree.
mkdir -p "$FIX/.github/scripts" "$TMP/decoy/.github/scripts"
cp "$CHECK" "$FIX/.github/scripts/check-fleet-static-release.sh"
ln -s "$FIX/.github/scripts/check-fleet-static-release.sh" "$TMP/decoy/.github/scripts/check-fleet-static-release.sh"
if bash "$TMP/decoy/.github/scripts/check-fleet-static-release.sh" >/dev/null 2>&1; then
  echo "ok: symlinked invocation checks the script tree, not the decoy tree"
else
  note_fail "symlinked invocation should check the script tree"
fi

if [ "$failures" -ne 0 ]; then
  echo "check-fleet-static-release.test: $failures failure(s)"
  exit 1
fi
echo "check-fleet-static-release.test: all cases passed"
