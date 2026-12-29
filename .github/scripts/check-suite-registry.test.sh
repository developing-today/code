#!/usr/bin/env bash
# check-suite-registry.test.sh — contract tests for the coverage
# ratchet (#6188). Builds fixture trees in a temp dir and asserts:
# a consistent registry passes; an unwired on-disk suite fails
# naming it; a dangling registry path fails naming it; a venue that
# stops naming its suite fails naming it.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-suite-registry.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

fail_count=0
expect_exit() {
  local want="$1" name="$2" pat="${3:-}"
  local out rc
  out="$(bash "$CHECK" "$FIXTURE" 2>&1)" && rc=0 || rc=$?
  if [ "$rc" -ne "$want" ]; then
    echo "FAIL $name: exit $rc, want $want"
    echo "$out" | head -5
    fail_count=$((fail_count + 1))
  elif [ "$want" -ne 0 ] && ! grep -q "$pat" <<<"$out"; then
    echo "FAIL $name: output does not name $pat"
    echo "$out" | head -5
    fail_count=$((fail_count + 1))
  else
    echo "pass $name"
  fi
}

FIXTURE="$TMP/repo"
mkdir -p "$FIXTURE/.github/workflows" "$FIXTURE/pkgs/id/tests" "$FIXTURE/pkgs/id/src"
cat >"$FIXTURE/.github/test-suite-registry.json" <<'JSON'
{
  "schema_version": 1,
  "scope": {"boundaries": [
    {"path": "pkgs/id/**", "decision": "in_scope"},
    {"path": "pkgs/id/vendor/**", "decision": "out_of_scope", "reason": "vendored"}
  ]},
  "excluded_suites": [],
  "waivers": [],
  "suites": [
    {"id": "id.rust.integration", "paths": ["pkgs/id/tests/*.rs"],
     "invocation": "bash scripts/test-shard-sandbox.sh",
     "venue": {"workflow": ".github/workflows/id-check.yml", "job_step": "basic: shard runs"},
     "status": "mapped"}
  ]
}
JSON
cat >"$FIXTURE/.github/workflows/id-check.yml" <<'YAML'
name: id-check
on: workflow_dispatch
jobs:
  checks:
    steps:
      - run: bash scripts/test-shard-sandbox.sh
YAML
touch "$FIXTURE/pkgs/id/tests/alpha.rs"

# 1. Consistent tree passes.
expect_exit 0 "consistent tree passes"

# The hosted-worker runner discovers only regular top-level test/*.test.ts
# files (#32027). A registry glob must not hide other suites (#34294).
cp -R "$FIXTURE" "$TMP/worker"
FIXTURE="$TMP/worker"
worker="$FIXTURE/pkgs/id/hosted-worker/test"
mkdir -p "$worker/nested"
python3 - "$FIXTURE" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1]) / ".github/test-suite-registry.json"
d = json.loads(p.read_text())
d["suites"].append({
    "id": "id.hosted-worker.package-tests",
    "paths": ["pkgs/id/hosted-worker/test/*.test.ts"],
    "invocation": "cd pkgs/id/hosted-worker && npm test",
    "venue": {"workflow": ".github/workflows/id-check.yml", "job_step": "Run hosted-worker tests"},
    "status": "mapped",
})
p.write_text(json.dumps(d))
PY
cat >>"$FIXTURE/.github/workflows/id-check.yml" <<'YAML'
      - name: Run hosted-worker tests
        run: cd pkgs/id/hosted-worker && npm test
YAML
expect_exit 1 "empty worker test glob dangles" "id.hosted-worker.package-tests"
touch "$worker/one.test.ts" "$worker/new.test.ts"
expect_exit 0 "new top-level worker tests are covered"
touch "$worker/nested/deep.test.ts"
expect_exit 1 "nested worker test stays unwired" "deep.test.ts"
rm "$worker/nested/deep.test.ts"
touch "$worker/other.test.mjs"
expect_exit 1 "different worker suffix stays unwired" "other.test.mjs"
FIXTURE="$TMP/repo"

# 2. An unwired on-disk suite fails, naming the file.
touch "$FIXTURE/pkgs/id/tests/stray.rs"
mkdir -p "$FIXTURE/pkgs/id/crates/id-core/tests"
touch "$FIXTURE/pkgs/id/crates/id-core/tests/stray_test.rs"
expect_exit 1 "unwired suite fails" "stray_test.rs"
rm "$FIXTURE/pkgs/id/tests/stray.rs" "$FIXTURE/pkgs/id/crates/id-core/tests/stray_test.rs"

# 3. A dangling registry path fails, naming the suite.
python3 - "$FIXTURE" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1]) / ".github/test-suite-registry.json"
d = json.loads(p.read_text())
d["suites"][0]["paths"] = ["pkgs/id/tests/gone.rs"]
p.write_text(json.dumps(d))
PY
expect_exit 1 "dangling path fails" "id.rust.integration"
python3 - "$FIXTURE" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1]) / ".github/test-suite-registry.json"
d = json.loads(p.read_text())
d["suites"][0]["paths"] = ["pkgs/id/tests/*.rs"]
p.write_text(json.dumps(d))
PY

# 4. A venue that stops naming the suite fails, naming the suite.
cat >"$FIXTURE/.github/workflows/id-check.yml" <<'YAML'
name: id-check
on: workflow_dispatch
jobs:
  checks:
    steps:
      - run: echo nothing relevant here
YAML
expect_exit 1 "venue no longer naming suite fails" "id.rust.integration"

# 5. A misshapen registry fails naming the shape, never a vacuous OK
#    and never a traceback (#23701).
cp "$FIXTURE/.github/test-suite-registry.json" "$TMP/good-registry.json"
expect_shape_fail() {
  local name="$1" json="$2" pat="$3" out rc
  printf '%s' "$json" >"$FIXTURE/.github/test-suite-registry.json"
  out="$(timeout 10 bash "$CHECK" "$FIXTURE" 2>&1)" && rc=0 || rc=$?
  if [ "$rc" -ne 1 ] || ! grep -q "$pat" <<<"$out" ||
    grep -q "Traceback" <<<"$out"; then
    echo "FAIL $name: exit $rc, want 1 naming $pat without traceback"
    echo "$out" | head -5
    fail_count=$((fail_count + 1))
  else
    echo "pass $name"
  fi
}
expect_shape_fail "empty registry fails" '{}' 'FAIL registry: suites'
expect_shape_fail "no-scope registry fails" '{"suites":[]}' 'FAIL registry:'
expect_shape_fail "top-level list fails" '[]' 'top level must be an object'
expect_shape_fail "suites as string fails" '{"suites":"abc"}' 'suites must be'
expect_shape_fail "suite without id fails" \
  '{"suites":[{"paths":["gone.rs"]}]}' 'id must be a non-empty string'
expect_shape_fail "venue as string fails" \
  '{"suites":[{"id":"x","paths":["a"],"status":"mapped","venue":"wf"}]}' \
  'venue must be an object or null'
expect_shape_fail "excluded row without path fails" \
  '{"excluded_suites":[{}],"suites":[{"id":"x","paths":["a"]}]}' \
  'excluded_suites\[0\]: path'
expect_shape_fail "bogus in-scope boundary fails" \
  '{"scope":{"boundaries":[{"path":"nope/**","decision":"in_scope"}]},"suites":[{"id":"x","paths":["pkgs/id/tests/*.rs"]}]}' \
  'in-scope boundary nope'
expect_shape_fail "no in-scope boundary fails" \
  '{"scope":{"boundaries":[{"path":"pkgs/id/**","decision":"out_of_scope"}]},"suites":[{"id":"x","paths":["pkgs/id/tests/*.rs"]}]}' \
  'at least one in_scope'

# 6. A FIFO registry refuses instead of hanging.
rm "$FIXTURE/.github/test-suite-registry.json"
mkfifo "$FIXTURE/.github/test-suite-registry.json"
out="$(timeout 10 bash "$CHECK" "$FIXTURE" 2>&1)" && rc=0 || rc=$?
if [ "$rc" -ne 1 ] || ! grep -q 'not a regular file' <<<"$out"; then
  echo "FAIL FIFO registry: exit $rc, want 1 naming not-a-regular-file"
  echo "$out" | head -5
  fail_count=$((fail_count + 1))
else
  echo "pass FIFO registry refuses"
fi
rm "$FIXTURE/.github/test-suite-registry.json"
cp "$TMP/good-registry.json" "$FIXTURE/.github/test-suite-registry.json"
# Restore the venue naming the consistent registry expects (case 4
# rewrote it), then the consistent tree passes again.
cat >"$FIXTURE/.github/workflows/id-check.yml" <<'YAML'
name: id-check
on: workflow_dispatch
jobs:
  checks:
    steps:
      - run: bash scripts/test-shard-sandbox.sh
YAML
expect_exit 0 "consistent tree passes again after shape cases"

# 6b. Value-level shape (#23791): a typo'd status exempts a suite
#     from the venue check, and reason-less waivers/exclusions are
#     silent exemptions. All fail naming the offender.
expect_shape_fail "typo status fails" \
  '{"scope":{"boundaries":[{"path":"pkgs/id/**","decision":"in_scope"}]},"suites":[{"id":"x","paths":["pkgs/id/tests/*.rs"],"status":"mappedd"}]}' \
  'status must be mapped'
expect_shape_fail "missing status fails" \
  '{"scope":{"boundaries":[{"path":"pkgs/id/**","decision":"in_scope"}]},"suites":[{"id":"x","paths":["pkgs/id/tests/*.rs"]}]}' \
  'status must be mapped'
expect_shape_fail "reason-less waiver fails" \
  '{"scope":{"boundaries":[{"path":"pkgs/id/**","decision":"in_scope"}]},"waivers":[{"suite":"x"}],"suites":[{"id":"x","paths":["pkgs/id/tests/*.rs"],"status":"mapped"}]}' \
  'waivers\[0\]: reason must be a non-empty string'
expect_shape_fail "reason-less exclusion fails" \
  '{"scope":{"boundaries":[{"path":"pkgs/id/**","decision":"in_scope"}]},"excluded_suites":[{"path":"pkgs/id/tests/*.rs"}],"suites":[{"id":"x","paths":["pkgs/id/tests/*.rs"],"status":"mapped"}]}' \
  'excluded_suites\[0\]: reason must be a non-empty string'
cp "$TMP/good-registry.json" "$FIXTURE/.github/test-suite-registry.json"

# 7. Argument contract: extra or empty REPO_ROOT is a usage error.
for args in extra empty; do
  if [ "$args" = extra ]; then
    out="$(bash "$CHECK" "$FIXTURE" EXTRA 2>&1)" && rc=0 || rc=$?
  else
    out="$(bash "$CHECK" "" 2>&1)" && rc=0 || rc=$?
  fi
  if [ "$rc" -ne 2 ] || ! grep -q 'usage error' <<<"$out"; then
    echo "FAIL $args argument: exit $rc, want 2 usage error"
    echo "$out" | head -5
    fail_count=$((fail_count + 1))
  else
    echo "pass $args argument is a usage error"
  fi
done

# 8. Duplicate registry keys and comment-only venue anchors fail
#    (#23906): duplicate keys last-won in json.loads, and a venue
#    whose only anchor mention is a YAML comment names no suite.
cat >"$FIXTURE/.github/test-suite-registry.json" <<'JSON'
{"scope":{"boundaries":[{"path":"pkgs/id/**","decision":"in_scope"}]},"suites":[{"id":"id.rust.integration","paths":["pkgs/id/tests/*.rs"],"invocation":"bash scripts/test-shard-sandbox.sh","venue":{"workflow":".github/workflows/id-check.yml"},"status":"uncovered","status":"mapped"}]}
JSON
expect_exit 1 "duplicate status key fails" "duplicate key"
cat >"$FIXTURE/.github/test-suite-registry.json" <<'JSON'
{"suites":[],"scope":{"boundaries":[{"path":"pkgs/id/**","decision":"in_scope"}]},"suites":[{"id":"id.rust.integration","paths":["pkgs/id/tests/*.rs"],"invocation":"bash scripts/test-shard-sandbox.sh","venue":{"workflow":".github/workflows/id-check.yml"},"status":"mapped"}]}
JSON
expect_exit 1 "duplicate top-level suites key fails" "duplicate key"
cp "$TMP/good-registry.json" "$FIXTURE/.github/test-suite-registry.json"
cat >"$FIXTURE/.github/workflows/id-check.yml" <<'YAML'
name: id-check
on: workflow_dispatch
jobs:
  checks:
    steps:
      # bash scripts/test-shard-sandbox.sh (disabled)
      - run: echo nothing # test-shard-sandbox.sh
YAML
expect_exit 1 "comment-only venue anchor fails" "id.rust.integration"

# Symlink anchor (#23948): invoking a symlinked copy with no REPO_ROOT
# must check the script's own tree, not the decoy tree (no registry).
mkdir -p "$TMP/real/.github/scripts" "$TMP/real/.github/workflows" "$TMP/real/pkgs/id/tests" "$TMP/decoy/.github/scripts"
cp "$CHECK" "$TMP/real/.github/scripts/check-suite-registry.sh"
cp "$TMP/good-registry.json" "$TMP/real/.github/test-suite-registry.json"
cat >"$TMP/real/.github/workflows/id-check.yml" <<'YAML'
name: id-check
on: workflow_dispatch
jobs:
  checks:
    steps:
      - run: bash scripts/test-shard-sandbox.sh
YAML
touch "$TMP/real/pkgs/id/tests/alpha.rs"
ln -s "$TMP/real/.github/scripts/check-suite-registry.sh" "$TMP/decoy/.github/scripts/check-suite-registry.sh"
out="$(bash "$TMP/decoy/.github/scripts/check-suite-registry.sh" 2>&1)" && rc=0 || rc=$?
if [ "$rc" -ne 0 ]; then
  echo "FAIL symlinked invocation checks the script tree: exit $rc"
  echo "$out" | head -5
  fail_count=$((fail_count + 1))
else
  echo "pass symlinked invocation checks the script tree, not the decoy tree"
fi

if [ "$fail_count" -ne 0 ]; then
  echo "check-suite-registry.test: $fail_count failure(s)"
  exit 1
fi
echo "check-suite-registry.test: all pass"
