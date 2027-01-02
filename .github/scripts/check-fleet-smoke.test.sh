#!/usr/bin/env bash
# Contract tests for check-fleet-smoke.sh (#6400).
# Builds fixture roots and asserts the checker passes the good
# fixture and fails each mutated one, naming the broken leg.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-fleet-smoke.sh"
REAL_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

# Fixture: copy exactly the files the checker reads from the real
# tree, so the fixture can only drift when the checker gains a leg.
make_fixture() {
  local dest="$1"
  mkdir -p "$dest/.github/workflows" "$dest/.github/scripts" "$dest/pkgs/fleet"
  cp "$REAL_ROOT/.github/workflows/fleet-smoke.yml" "$dest/.github/workflows/"
  cp "$REAL_ROOT/.github/ci-policy.md" "$dest/.github/"
  cp "$REAL_ROOT/.github/test-suite-registry.json" "$dest/.github/"
  cp "$REAL_ROOT/pkgs/fleet/smoke.sh" "$dest/pkgs/fleet/"
}

expect_pass() { # expect_pass <root> <label>
  if bash "$CHECK" "$1" >/dev/null 2>&1; then
    echo "ok: $2 passes"
  else
    note_fail "$2 should pass"
  fi
}

expect_fail() { # expect_fail <root> <label>
  if bash "$CHECK" "$1" >/dev/null 2>&1; then
    note_fail "$2 should fail"
  else
    echo "ok: $2 fails"
  fi
}

GOOD="$TMP/good"
make_fixture "$GOOD"
expect_pass "$GOOD" "unmutated fixture"

for mutation in 's/cancel-in-progress: false/cancel-in-progress: true/' \
  's/github.ref/github.run_id/' \
  '/^concurrency:/a\  queue: max'; do
  MUT="$TMP/concurrency"
  make_fixture "$MUT"
  sed -i "$mutation" "$MUT/.github/workflows/fleet-smoke.yml"
  expect_fail "$MUT" "invalid concurrency ($mutation)"
done

MUT="$TMP/no-summary-assertion"
make_fixture "$MUT"
sed -i '/passed, 0 failed/d' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "workflow without the summary assertion"

MUT="$TMP/no-paths"
make_fixture "$MUT"
sed -i '/pkgs\/fleet\/\*\*/d' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "workflow without the pkgs/fleet path filter"

MUT="$TMP/no-lock-guard"
make_fixture "$MUT"
sed -i '/bash .github\/scripts\/check-fleet-lock.sh/d' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "workflow without the fleet lock guard"

MUT="$TMP/no-atlas-paths"
make_fixture "$MUT"
sed -i '/pkgs\/atlas-search\/crates/d' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "workflow without the atlas-search path filter"

MUT="$TMP/pr-trigger"
make_fixture "$MUT"
sed -i 's/^  workflow_dispatch:/  pull_request:\n  workflow_dispatch:/' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "workflow with a pull_request trigger (main-only policy)"

MUT="$TMP/no-push"
make_fixture "$MUT"
sed -i 's/^  push:/  pushx:/' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "workflow without the push trigger"

MUT="$TMP/registry-uncovered"
make_fixture "$MUT"
python3 - "$MUT/.github/test-suite-registry.json" <<'PYEOF'
import json
import sys

path = sys.argv[1]
with open(path) as fh:
    registry = json.load(fh)
for row in registry["suites"]:
    if row["id"] == "fleet.smoke":
        row["status"] = "uncovered"
        row["venue"] = None
with open(path, "w") as fh:
    json.dump(registry, fh, indent=2)
PYEOF
expect_fail "$MUT" "registry row fleet.smoke not mapped"

MUT="$TMP/commented-evidence"
make_fixture "$MUT"
sed -i -e 's|.*pkgs/fleet/\*\*.*|# &|' -e 's|.*pkgs/atlas-search/crates.*|# &|' -e 's|.*#fleet-serve.*|# &|' -e 's|.*bash pkgs/fleet/smoke.sh.*|# &|' -e 's|.*passed, 0 failed.*|# &|' -e 's|.*check-fleet-lock.sh.*|# &|' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "workflow whose evidence is only in comments (#23805)"

MUT="$TMP/non-on-push"
make_fixture "$MUT"
sed -i 's/^  push:/  pushx:/' "$MUT/.github/workflows/fleet-smoke.yml"
printf 'x-custom:\n  push:\n' >>"$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "push key outside on: is not a trigger (#23805)"

MUT="$TMP/non-on-pr"
make_fixture "$MUT"
printf 'x-custom:\n  pull_request:\n' >>"$MUT/.github/workflows/fleet-smoke.yml"
expect_pass "$MUT" "pull_request key outside on: is not a trigger (#23805)"

# Branch filter, trailing comments, duplicate keys (#23945): the push
# trigger must be scoped to exactly main, evidence in a trailing
# comment certifies nothing, and a duplicate registry key must not
# last-win its way to "mapped".
MUT="$TMP/branches-dev"
make_fixture "$MUT"
sed -i 's/branches: \[main\]/branches: [dev]/' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "push branches [dev] instead of [main] (#23945)"

MUT="$TMP/branches-ignore-main"
make_fixture "$MUT"
sed -i 's/branches: \[main\]/branches-ignore: [main]/' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "push branches-ignore [main] (#23945)"

MUT="$TMP/no-branches"
make_fixture "$MUT"
sed -i '/branches: \[main\]/d' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "push trigger with no branches filter (#23945)"

MUT="$TMP/branches-block-list"
make_fixture "$MUT"
python3 - "$MUT/.github/workflows/fleet-smoke.yml" <<'PYEOF'
import sys
path = sys.argv[1]
text = open(path).read()
text = text.replace("    branches: [main]", "    branches:\n      - main")
open(path, "w").write(text)
PYEOF
expect_pass "$MUT" "push branches block list naming only main (#23945)"

MUT="$TMP/trailing-comment-evidence"
make_fixture "$MUT"
sed -i 's|.*bash pkgs/fleet/smoke.sh.*|      - run: echo hi # bash pkgs/fleet/smoke.sh|' "$MUT/.github/workflows/fleet-smoke.yml"
expect_fail "$MUT" "suite invocation only in a trailing comment (#23945)"

MUT="$TMP/registry-duplicate-status"
make_fixture "$MUT"
python3 - "$MUT/.github/test-suite-registry.json" <<'PYEOF'
import sys
path = sys.argv[1]
text = open(path).read()
row = text.find('"fleet.smoke"')
status = text.find('"status": "mapped"', row)
assert row >= 0 and status >= 0
text = text[:status] + '"status": "uncovered", ' + text[status:]
open(path, "w").write(text)
PYEOF
expect_fail "$MUT" "registry row with duplicate status keys (#23945)"

# Masked, disabled, and misplaced evidence (#23978): substring
# presence used to certify invocations that cannot fail the job.
WF_REL=".github/workflows/fleet-smoke.yml"

# py_replace FILE OLD NEW — literal first-occurrence replace, fail if absent
py_replace() {
  OLD=$2 NEW=$3 python3 - "$1" <<'PYEOF'
import os, pathlib, sys
path = pathlib.Path(sys.argv[1]); text = path.read_text()
old, new = os.environ["OLD"], os.environ["NEW"]
if old not in text: sys.exit(f"py_replace: not found in {path}: {old!r}")
path.write_text(text.replace(old, new, 1))
PYEOF
}

MUT="$TMP/smoke-or-true"
make_fixture "$MUT"
py_replace "$MUT/$WF_REL" 'bash pkgs/fleet/smoke.sh \' 'bash pkgs/fleet/smoke.sh || true # \'
expect_fail "$MUT" "smoke suite masked with || true (#23978)"

MUT="$TMP/lock-or-true"
make_fixture "$MUT"
py_replace "$MUT/$WF_REL" 'bash .github/scripts/check-fleet-lock.sh' 'bash .github/scripts/check-fleet-lock.sh || true'
expect_fail "$MUT" "lock guard masked with || true (#23978)"

MUT="$TMP/summary-or-true"
make_fixture "$MUT"
py_replace "$MUT/$WF_REL" "passed, 0 failed$' smoke.log" "passed, 0 failed$' smoke.log || true"
expect_fail "$MUT" "summary assertion masked with || true (#23978)"

MUT="$TMP/echo-evidence"
make_fixture "$MUT"
sed -i 's|bash pkgs/fleet/smoke.sh \\|echo bash pkgs/fleet/smoke.sh # \\|' "$MUT/$WF_REL"
expect_fail "$MUT" "suite invocation only echoed (#23978)"

MUT="$TMP/extra-output"
make_fixture "$MUT"
sed -i 's|.#fleet-connect-static)|.#fleet-connect-static .#extra)|' "$MUT/$WF_REL"
expect_fail "$MUT" "fifth flake output beside the pinned four (#23978)"

MUT="$TMP/paths-ignore"
make_fixture "$MUT"
sed -i 's|^    paths:|    paths-ignore:|' "$MUT/$WF_REL"
expect_fail "$MUT" "paths-ignore inverting the path filter (#23978)"

MUT="$TMP/paths-elsewhere"
make_fixture "$MUT"
sed -i 's|- "pkgs/fleet/\*\*"|- "pkgs/other/**"|' "$MUT/$WF_REL"
printf 'x-custom: "pkgs/fleet/**"\n' >>"$MUT/$WF_REL"
expect_fail "$MUT" "fleet path string outside the push filter (#23978)"

MUT="$TMP/job-if-false"
make_fixture "$MUT"
sed -i 's|^    runs-on: ubuntu-latest|    if: false\n    runs-on: ubuntu-latest|' "$MUT/$WF_REL"
expect_fail "$MUT" "job disabled with if: false (#23978)"

MUT="$TMP/smoke-step-continue-on-error"
make_fixture "$MUT"
sed -i 's|      - name: Run the per-variant smoke suite|      - name: Run the per-variant smoke suite\n        continue-on-error: true|' "$MUT/$WF_REL"
expect_fail "$MUT" "smoke step with continue-on-error (#23978)"

MUT="$TMP/build-step-continue-on-error"
make_fixture "$MUT"
sed -i '/^        id: build$/a\        continue-on-error: true' "$MUT/$WF_REL"
expect_fail "$MUT" "build step with continue-on-error"

MUT="$TMP/reintroduced-mnc"
make_fixture "$MUT"
py_replace "$MUT/$WF_REL" \
  '      - uses: actions/cache/restore@' \
  $'      - uses: DeterminateSystems/magic-nix-cache-action@84c0677f58dcedf3b91f8223ce36a9ea5b3c84b7\n      - uses: actions/cache/restore@'
expect_fail "$MUT" "workflow reintroducing magic-nix-cache-action (#36101)"

MUT="$TMP/missing-nix-fallback"
make_fixture "$MUT"
sed -i '/^[[:space:]]*fallback[[:space:]]*=[[:space:]]*true[[:space:]]*$/d' "$MUT/$WF_REL"
expect_fail "$MUT" "nix-installer-action missing fallback = true (#36101)"

# Exercise the workflow's actual build shell without Nix or retry delays.
# A failed command may still have printed four paths.
awk '
  /^        id: build$/ { build = 1; next }
  build && /^        run: [|]$/ { body = 1; next }
  body && /^      - / { exit }
  body { sub(/^          /, ""); print }
' "$GOOD/$WF_REL" >"$TMP/build.sh"
mkdir "$TMP/bin"
cat >"$TMP/bin/nix" <<'STUB'
#!/usr/bin/env bash
echo attempt >>"$ATTEMPTS"
if [ "$CASE" = blank ]; then
  printf '%s\n' /fleet '' /connect /static
  exit 0
fi
printf '%s\n' /fleet /serve /connect
if [ "$CASE" = incomplete ]; then exit 0; fi
echo /static
if [ "$CASE" = failure ]; then exit 7; fi
if [ "$CASE" = retry ] && [ "$(wc -l <"$ATTEMPTS")" -eq 1 ]; then exit 7; fi
exit 0
STUB
printf '#!/bin/sh\nexit 0\n' >"$TMP/bin/sleep"
chmod +x "$TMP/bin/"*
for scenario in failure incomplete blank retry success; do
  : >"$TMP/outputs"
  : >"$TMP/attempts"
  rc=0
  PATH="$TMP/bin:$PATH" RUNNER_TEMP="$TMP" CASE="$scenario" ATTEMPTS="$TMP/attempts" GITHUB_OUTPUT="$TMP/outputs" \
    bash -e "$TMP/build.sh" >"$TMP/log" 2>&1 || rc=$?
  attempts=$(wc -l <"$TMP/attempts")
  case "$scenario" in
    failure | incomplete | blank)
      if [[ $rc -eq 0 || $attempts -ne 3 || -s "$TMP/outputs" ]]; then
        note_fail "$scenario must exhaust retries and publish nothing"
      fi
      ;;
    retry | success)
      expected=1
      if [[ $scenario == retry ]]; then expected=2; fi
      if [[ $rc -ne 0 || $attempts -ne $expected ]] ||
        ! diff -u - "$TMP/outputs" <<'EXPECTED'
fleet=/fleet
fleet_serve=/serve
fleet_connect=/connect
fleet_connect_static=/static
EXPECTED
      then
        note_fail "$scenario must publish exactly four ordered paths after $expected attempt(s)"
      fi
      ;;
  esac
done

MUT="$TMP/policy-mention"
make_fixture "$MUT"
printf 'fleet-smoke was removed\n' >"$MUT/.github/ci-policy.md"
expect_fail "$MUT" "policy mention instead of the tier row (#23978)"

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
expect_usage_error "extra argument" "$GOOD" extra
expect_usage_error "non-directory ROOT" "$TMP/does-not-exist"
expect_usage_error "option-like ROOT" --root

# A newline-bearing path must not forge a GitHub workflow-command line.
forge_root="$TMP/does-not-exist"$'\n::error::FORGED-smoke'
forge_out="$(bash "$CHECK" "$forge_root" 2>&1)" || forge_rc=$?
forge_rc=${forge_rc:-0}
if [ "$forge_rc" -ne 2 ] || printf '%s\n' "$forge_out" | grep -qx '::error::FORGED-smoke'; then
  note_fail "newline-bearing ROOT must not forge a workflow error"
else
  echo "ok: newline ROOT diagnostic is escaped"
fi

# Unresolvable newline-bearing BASH_SOURCE must not forge a workflow command.
mkdir -p "$TMP/fakebin"
printf '#!/bin/sh\nexit 1\n' >"$TMP/fakebin/readlink"
chmod +x "$TMP/fakebin/readlink"
forge_script="$TMP/"$'check\n::error::FORGED-smoke-script.sh'
cp "$CHECK" "$forge_script"
forge_out="$(PATH="$TMP/fakebin:/usr/bin:/bin" "$BASH" "$forge_script" 2>&1)" || forge_rc=$?
forge_rc=${forge_rc:-0}
if [ "$forge_rc" -ne 2 ] || printf '%s\n' "$forge_out" | grep -qx '::error::FORGED-smoke-script.sh'; then
  note_fail "newline BASH_SOURCE must not forge a workflow error"
else
  echo "ok: newline BASH_SOURCE diagnostic is escaped"
fi

# Symlink anchor (#24080): invoking a symlinked copy with no ROOT
# must check the script's own tree, not the decoy tree beside the
# symlink (which has none of the contract files).
ANCHOR_REAL="$TMP/anchor-real"
make_fixture "$ANCHOR_REAL"
cp "$CHECK" "$ANCHOR_REAL/.github/scripts/check-fleet-smoke.sh"
mkdir -p "$TMP/anchor-decoy/.github/scripts"
ln -s "$ANCHOR_REAL/.github/scripts/check-fleet-smoke.sh" \
  "$TMP/anchor-decoy/.github/scripts/check-fleet-smoke.sh"
if bash "$TMP/anchor-decoy/.github/scripts/check-fleet-smoke.sh" >/dev/null 2>&1; then
  echo "ok: symlinked invocation checks the script tree, not the decoy tree"
else
  note_fail "symlinked invocation should check the script tree"
fi

if [ "$failures" -ne 0 ]; then
  echo "check-fleet-smoke.test: $failures failure(s)"
  exit 1
fi
echo "check-fleet-smoke.test: OK"
