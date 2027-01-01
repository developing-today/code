#!/usr/bin/env bash
# Contract tests for check-fleet-rust-tests.sh (#8941).
# Builds fixture roots and asserts the checker passes the good
# fixture and fails each mutated one, naming the broken leg.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-fleet-rust-tests.sh"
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
  cp "$REAL_ROOT/.github/workflows/fleet-rust-tests.yml" "$dest/.github/workflows/"
  cp "$REAL_ROOT/.github/ci-policy.md" "$dest/.github/"
  cp "$REAL_ROOT/.github/test-suite-registry.json" "$dest/.github/"
  cp "$REAL_ROOT/.github/scripts/check-root-rustup-toolchain.sh" "$dest/.github/scripts/"
  cp "$REAL_ROOT/.github/scripts/check-root-rustup-toolchain.test.sh" "$dest/.github/scripts/"
  cp "$REAL_ROOT/pkgs/fleet/rust-toolchain.toml" "$dest/pkgs/fleet/"
  cp "$REAL_ROOT/pkgs/fleet/Cargo.toml" "$dest/pkgs/fleet/"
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

MUT="$TMP/no-ci-live-smoke"
make_fixture "$MUT"
sed -i '/ci status --repo developing-today\/code --json --allow-fail/d' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "workflow without the live fleet ci status smoke"

MUT="$TMP/ci-smoke-without-run-view-check"
make_fixture "$MUT"
sed -i '/"gh", "run", "view"/d' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "live fleet ci status smoke without gh run view comparison"

MUT="$TMP/ci-smoke-without-read-token-route"
make_fixture "$MUT"
sed -i '/FLEET_GH_RAW:/d' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "live fleet ci status smoke without read-only GitHub token route"

MUT="$TMP/no-locked"
make_fixture "$MUT"
sed -i 's/ --locked//' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "workflow without --locked"

MUT="$TMP/no-cron"
make_fixture "$MUT"
sed -i '/^    - cron: /d' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "workflow schedule without a cron line"

MUT="$TMP/pr-trigger"
make_fixture "$MUT"
sed -i 's/^  workflow_dispatch:/  pull_request:\n  workflow_dispatch:/' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "workflow with a pull_request trigger (main-only policy)"

MUT="$TMP/no-schedule"
make_fixture "$MUT"
sed -i 's/^  schedule:/  schedulex:/' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "workflow without the nightly schedule trigger"

MUT="$TMP/registry-uncovered"
make_fixture "$MUT"
python3 - "$MUT/.github/test-suite-registry.json" <<'PYEOF'
import json
import sys

path = sys.argv[1]
with open(path) as fh:
    registry = json.load(fh)
for row in registry["suites"]:
    if row["id"] == "fleet.rust":
        row["status"] = "uncovered"
        row["venue"] = None
with open(path, "w") as fh:
    json.dump(registry, fh, indent=2)
PYEOF
expect_fail "$MUT" "registry row fleet.rust not mapped"

MUT="$TMP/toolchain-drift"
make_fixture "$MUT"
sed -i 's/^channel = ".*"/channel = "1.85.0"/' "$MUT/pkgs/fleet/rust-toolchain.toml"
expect_fail "$MUT" "toolchain pin drifted from the workflow"

MUT="$TMP/no-root-rustup-preflight"
make_fixture "$MUT"
sed -i '/run: bash \.github\/scripts\/check-root-rustup-toolchain\.sh$/d' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "workflow without the root rustup provenance preflight"

MUT="$TMP/no-root-rustup-fixtures"
make_fixture "$MUT"
sed -i '/bash \.github\/scripts\/check-root-rustup-toolchain\.test\.sh$/d' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "workflow without root rustup provenance fixture tests"

# Argument contract (#23720): empty/extra/non-directory ROOT is usage.
for args in '"" extra' '"$GOOD" extra' '""' '"/nonexistent-be792"'; do
  set +e
  eval "bash \"$CHECK\" $args" >/dev/null 2>&1
  rc=$?
  set -e
  [ "$rc" -eq 2 ] || note_fail "bad arguments ($args) should exit 2, got $rc"
done
echo "ok: empty/extra/non-directory ROOT refused with exit 2"

# Misshapen registry fails named, never with a traceback (#23767).
MUT="$TMP/registry-misshapen"
make_fixture "$MUT"
printf '{"suites": "nope"}' >"$MUT/.github/test-suite-registry.json"
set +e
out="$(bash "$CHECK" "$MUT" 2>&1)"
rc=$?
set -e
[ "$rc" -ne 0 ] || note_fail "misshapen registry should fail"
case "$out" in *Traceback*) note_fail "misshapen registry leaked a traceback" ;; esac
case "$out" in *"suites must be a list"*) echo "ok: misshapen registry named" ;; *) note_fail "misshapen registry not named: $out" ;; esac

MUT="$TMP/registry-bad-json"
make_fixture "$MUT"
printf 'not json' >"$MUT/.github/test-suite-registry.json"
set +e
out="$(bash "$CHECK" "$MUT" 2>&1)"
rc=$?
set -e
[ "$rc" -ne 0 ] || note_fail "non-JSON registry should fail"
case "$out" in *Traceback*) note_fail "non-JSON registry leaked a traceback" ;; esac

# Duplicate toolchain channel lines fail instead of first-wins (#23767).
MUT="$TMP/toolchain-duplicate"
make_fixture "$MUT"
printf 'channel = "1.50"\n' >>"$MUT/pkgs/fleet/rust-toolchain.toml"
expect_fail "$MUT" "duplicate toolchain channel"

# Duplicate registry JSON keys fail instead of last-wins (#23870):
# a row/venue/top level that contradicts itself must not certify.
MUT="$TMP/registry-duplicate-row"
make_fixture "$MUT"
printf '%s' '{"suites":[{"id":"fleet.rust","status":"unmapped","status":"mapped","venue":{"workflow":"other.yml","workflow":".github/workflows/fleet-rust-tests.yml"}}]}' >"$MUT/.github/test-suite-registry.json"
expect_fail "$MUT" "registry with duplicate status/workflow keys"

MUT="$TMP/registry-duplicate-top"
make_fixture "$MUT"
printf '%s' '{"suites":[],"suites":[{"id":"fleet.rust","status":"mapped","venue":{"workflow":".github/workflows/fleet-rust-tests.yml"}}]}' >"$MUT/.github/test-suite-registry.json"
expect_fail "$MUT" "registry with duplicate top-level suites key"

# The locked command surviving only in a shell comment runs no
# tests and must fail (#23870).
MUT="$TMP/commented-cargo"
make_fixture "$MUT"
sed -i 's|run: cargo \(.*--workspace --all-targets --locked\)|run: echo hi # cargo \1|' "$MUT/.github/workflows/fleet-rust-tests.yml"
expect_fail "$MUT" "locked cargo command only in a comment"

# A ci-policy mention outside the tier table row (here an HTML
# comment after the row is deleted) must not certify the row (#23870).
MUT="$TMP/policy-comment-only"
make_fixture "$MUT"
sed -i '/^| fleet-rust-tests /d' "$MUT/.github/ci-policy.md"
printf '\n<!-- fleet-rust-tests -->\n' >>"$MUT/.github/ci-policy.md"
expect_fail "$MUT" "ci-policy tier row replaced by a comment mention"

# Symlink-decoy anchor (#24089): invoking through a symlink in a
# decoy tree (no required files) with no ROOT argument must judge
# the script's own (good) tree, not the symlink's tree.
SYM_GOOD="$TMP/symlink-good"
make_fixture "$SYM_GOOD"
cp "$CHECK" "$SYM_GOOD/.github/scripts/check-fleet-rust-tests.sh"
mkdir -p "$TMP/decoy/.github/scripts"
ln -s "$SYM_GOOD/.github/scripts/check-fleet-rust-tests.sh" \
  "$TMP/decoy/.github/scripts/check-fleet-rust-tests.sh"
if bash "$TMP/decoy/.github/scripts/check-fleet-rust-tests.sh" >/dev/null 2>&1; then
  echo "ok: symlinked invocation judges script tree, not decoy"
else
  note_fail "symlinked invocation should judge script tree, not decoy"
fi

# A newline in the invoked script path must not forge an annotation when
# readlink cannot resolve it.
mkdir -p "$TMP/fakebin"
printf '#!/bin/sh\nexit 1\n' >"$TMP/fakebin/readlink"
chmod +x "$TMP/fakebin/readlink"
forge_script="$TMP/"$'check\n::error::FORGED-rust-tests.sh'
cp "$CHECK" "$forge_script"
forge_out="$(PATH="$TMP/fakebin:/usr/bin:/bin" "$BASH" "$forge_script" 2>&1)" || forge_rc=$?
forge_rc=${forge_rc:-0}
if [ "$forge_rc" -ne 2 ] || printf '%s\n' "$forge_out" | grep -qx '::error::FORGED-rust-tests.sh'; then
  note_fail "newline BASH_SOURCE must not forge a workflow error"
else
  echo "ok: newline BASH_SOURCE diagnostic is escaped"
fi

if [ "$failures" -ne 0 ]; then
  echo "check-fleet-rust-tests.test: $failures failure(s)"
  exit 1
fi
echo "check-fleet-rust-tests.test: OK"
