#!/usr/bin/env bash
# Contract tests for .github/scripts/check-tofu-plan-safe.py
# Oracles:
#   - Strict argparse (#3352): unknown/abbreviated/valueless/stray args exit 2.
#   - Zero-destroy guard: delete and replace fail closed with exit 3.
#   - Fail-closed parser: malformed/empty/missing/unknown-action JSON exits 1.
#   - Privacy oracle: sensitive sentinel values never leak to stdout/stderr/outputs.
#   - Empty-plan gate: --require-empty fails with exit 4 on non-no-op changes.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GUARD="$SCRIPT_DIR/check-tofu-plan-safe.py"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

pass=0
fail=0

expect_rc() {
  local label="$1"
  local want="$2"
  shift 2
  set +e
  "$@" >"$TMP/out" 2>"$TMP/err"
  local got=$?
  set -e
  if [[ "$got" -eq "$want" ]]; then
    pass=$((pass + 1))
  else
    fail=$((fail + 1))
    printf 'FAIL [%s]: expected exit %s, got %s\n  stdout: %s\n  stderr: %s\n' \
      "$label" "$want" "$got" "$(cat "$TMP/out")" "$(cat "$TMP/err")" >&2
  fi
}

assert_contains() {
  local label="$1"
  local file="$2"
  local needle="$3"
  if grep -Fq "$needle" "$file"; then
    pass=$((pass + 1))
  else
    fail=$((fail + 1))
    printf 'FAIL [%s]: %s missing expected substring %q\n' "$label" "$file" "$needle" >&2
  fi
}

assert_not_contains() {
  local label="$1"
  local file="$2"
  local needle="$3"
  if grep -Fq "$needle" "$file"; then
    fail=$((fail + 1))
    printf 'FAIL [%s]: %s leaked forbidden substring %q\n' "$label" "$file" "$needle" >&2
  else
    pass=$((pass + 1))
  fi
}

# 1. Strict CLI argument contract (#3352)
expect_rc "no args" 2 python3 -I "$GUARD"
expect_rc "unknown flag" 2 python3 -I "$GUARD" --plan-json "$TMP/empty.json" --bogus
expect_rc "abbreviated flag" 2 python3 -I "$GUARD" --plan "$TMP/empty.json"
expect_rc "stray positional" 2 python3 -I "$GUARD" --plan-json "$TMP/empty.json" extra
expect_rc "valueless option" 2 python3 -I "$GUARD" --plan-json
expect_rc "empty option value" 2 python3 -I "$GUARD" --plan-json=""
expect_rc "empty environment" 2 python3 -I "$GUARD" --plan-json "$TMP/empty.json" --environment="   "

# 2. Fail-closed invalid inputs
expect_rc "missing file" 1 python3 -I "$GUARD" --plan-json "$TMP/does-not-exist.json"
printf '' >"$TMP/blank.json"
expect_rc "blank file" 1 python3 -I "$GUARD" --plan-json "$TMP/blank.json"
printf '{not json' >"$TMP/bad.json"
expect_rc "malformed json" 1 python3 -I "$GUARD" --plan-json "$TMP/bad.json"
printf '{}' >"$TMP/no-ver.json"
expect_rc "missing format_version" 1 python3 -I "$GUARD" --plan-json "$TMP/no-ver.json"
printf '{"format_version":"1.2","resource_changes":"bad"}' >"$TMP/bad-rc.json"
expect_rc "resource_changes wrong type" 1 python3 -I "$GUARD" --plan-json "$TMP/bad-rc.json"
printf '{"format_version":"1.2","resource_changes":[{"address":"a.b","change":{"actions":["nuke"]}}]}' >"$TMP/bad-act.json"
expect_rc "unknown action" 1 python3 -I "$GUARD" --plan-json "$TMP/bad-act.json"

# 3. Empty plan (all no-op / null)
cat >"$TMP/empty.json" <<'EOF'
{
  "format_version": "1.2",
  "resource_changes": [
    {"address": "cloudflare_zone.a", "type": "cloudflare_zone", "mode": "managed", "change": {"actions": ["no-op"]}}
  ]
}
EOF
expect_rc "empty plan safe" 0 python3 -I "$GUARD" --plan-json "$TMP/empty.json" --require-empty --environment production --summary-out "$TMP/empty-sum.json" --markdown-out "$TMP/empty-sum.md"
assert_contains "empty verdict" "$TMP/empty-sum.json" '"verdict": "empty"'

printf '{"format_version":"1.2","resource_changes":null}' >"$TMP/null-rc.json"
expect_rc "null resource_changes empty" 0 python3 -I "$GUARD" --plan-json "$TMP/null-rc.json" --require-empty

# 4. Safe plan (create + update + read + forget) with secret redaction sentinel
SENTINEL="SUPER_SECRET_SENTINEL_9f8a7b6c"
cat >"$TMP/safe.json" <<EOF
{
  "format_version": "1.2",
  "variables": {"api_token": {"value": "$SENTINEL"}},
  "prior_state": {"secret": "$SENTINEL"},
  "planned_values": {"secret": "$SENTINEL"},
  "output_changes": {"tok": {"after": "$SENTINEL"}},
  "resource_changes": [
    {
      "address": "cloudflare_dns_record.rec1",
      "type": "cloudflare_dns_record",
      "mode": "managed",
      "change": {
        "actions": ["create"],
        "importing": {"id": "z1/r1"},
        "before": {"content": "$SENTINEL"},
        "after": {"content": "$SENTINEL"},
        "after_unknown": {"id": "$SENTINEL"},
        "before_sensitive": {"content": "$SENTINEL"},
        "after_sensitive": {"content": "$SENTINEL"}
      }
    },
    {
      "address": "cloudflare_zone_setting.ssl",
      "type": "cloudflare_zone_setting",
      "mode": "managed",
      "change": {"actions": ["update"], "after": {"value": "$SENTINEL"}}
    },
    {
      "address": "data.cloudflare_zone.existing",
      "type": "cloudflare_zone",
      "mode": "data",
      "change": {"actions": ["read"]}
    },
    {
      "address": "cloudflare_dns_record.legacy",
      "type": "cloudflare_dns_record",
      "mode": "managed",
      "change": {"actions": ["forget"]}
    }
  ]
}
EOF
expect_rc "safe plan passes" 0 python3 -I "$GUARD" --plan-json "$TMP/safe.json" --environment staging --summary-out "$TMP/safe-sum.json" --markdown-out "$TMP/safe-sum.md"
assert_contains "safe verdict" "$TMP/safe-sum.json" '"verdict": "safe"'
assert_contains "safe importing true" "$TMP/safe-sum.json" '"importing": true'
assert_not_contains "no sentinel stdout" "$TMP/out" "$SENTINEL"
assert_not_contains "no sentinel stderr" "$TMP/err" "$SENTINEL"
assert_not_contains "no sentinel summary json" "$TMP/safe-sum.json" "$SENTINEL"
assert_not_contains "no sentinel summary md" "$TMP/safe-sum.md" "$SENTINEL"

expect_rc "safe plan blocked by --require-empty" 4 python3 -I "$GUARD" --plan-json "$TMP/safe.json" --require-empty

# 5. Destructive plans: delete, delete-before-create, create-before-delete
for pair in 'delete:["delete"]' 'del-create:["delete","create"]' 'create-del:["create","delete"]'; do
  label="${pair%%:*}"
  actions="${pair#*:}"
  cat >"$TMP/${label}.json" <<EOF
{
  "format_version": "1.2",
  "resource_changes": [
    {
      "address": "cloudflare_dns_record.danger",
      "type": "cloudflare_dns_record",
      "mode": "managed",
      "change": {"actions": $actions, "before": {"content": "$SENTINEL"}}
    }
  ]
}
EOF
  expect_rc "blocks $label" 3 python3 -I "$GUARD" --plan-json "$TMP/${label}.json" --summary-out "$TMP/${label}-sum.json" --markdown-out "$TMP/${label}-sum.md"
  assert_contains "blocked verdict $label" "$TMP/${label}-sum.json" '"verdict": "blocked-destroy"'
  assert_not_contains "no sentinel on block $label" "$TMP/${label}-sum.json" "$SENTINEL"
  assert_not_contains "no sentinel stderr $label" "$TMP/err" "$SENTINEL"

  expect_rc "allows $label with flag" 0 python3 -I "$GUARD" --plan-json "$TMP/${label}.json" --allow-destroy --summary-out "$TMP/${label}-ok.json"
  assert_contains "allowed verdict $label" "$TMP/${label}-ok.json" '"verdict": "allowed-destroy"'
done

# 6. Delete takes precedence over --require-empty when --allow-destroy is false
expect_rc "delete beats require-empty" 3 python3 -I "$GUARD" --plan-json "$TMP/delete.json" --require-empty

printf 'check-tofu-plan-safe.test.sh: %d passed, %d failed\n' "$pass" "$fail"
[[ "$fail" -eq 0 ]]
