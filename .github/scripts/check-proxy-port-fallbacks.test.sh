#!/usr/bin/env bash
# Contract tests for check-proxy-port-fallbacks.sh (#23690).
# The guard must refuse a missing/misshapen guarded file and any
# argument instead of passing vacuously, and must catch a hardcoded
# proxy port in localhost/IPv6-loopback spelling as well as 127.0.0.1.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

# Fixture tree shaped like the repo: the script anchors to its own
# location, so copy it into the fixture and guard fixture files.
mkdir -p "$TMP/.github/scripts" "$TMP/home/common" "$TMP/.opencode"
cp "$SCRIPT_DIR/check-proxy-port-fallbacks.sh" "$TMP/.github/scripts/"
CHECK="$TMP/.github/scripts/check-proxy-port-fallbacks.sh"
printf '{ }\n' >"$TMP/home/common/default.nix"
printf '{ "provider": {} }\n' >"$TMP/.opencode/opencode.jsonc"

expect_pass() { # expect_pass <label> [args...]
  local label=$1
  shift
  if bash "$CHECK" "$@" >/dev/null 2>&1; then
    echo "ok: $label"
  else
    note_fail "$label should pass"
  fi
}

expect_fail() { # expect_fail <label> [args...]
  local label=$1
  shift
  if bash "$CHECK" "$@" >/dev/null 2>&1; then
    note_fail "$label should fail"
  else
    echo "ok: $label"
  fi
}

expect_pass "a clean config passes"
expect_fail "an unexpected argument is refused" extra-arg

# Newline-forging (#24235): a newline-bearing argument must be
# %q-quoted, never echoed raw where it would forge a ::error::
# workflow-command line.
forge_status=0
forge_output="$(bash "$CHECK" $'x\n::error::FORGED' 2>&1)" || forge_status=$?
if [ "$forge_status" -eq 2 ] && ! printf '%s\n' "$forge_output" | grep -qx '::error::FORGED'; then
  echo "ok: a newline-bearing argument cannot forge log lines"
else
  note_fail "a newline-bearing argument forged a log line (status $forge_status, output: $forge_output)"
fi

rm "$TMP/.opencode/opencode.jsonc"
expect_fail "a missing opencode.jsonc fails instead of passing vacuously"
mkdir "$TMP/.opencode/opencode.jsonc"
expect_fail "a directory in place of opencode.jsonc fails"
rmdir "$TMP/.opencode/opencode.jsonc"
mkfifo "$TMP/.opencode/opencode.jsonc"
expect_fail "a FIFO in place of opencode.jsonc fails instead of hanging"
rm "$TMP/.opencode/opencode.jsonc"

printf '{ "baseURL": "http://127.0.0.1:18744/v1" }\n' >"$TMP/.opencode/opencode.jsonc"
expect_fail "a literal 127.0.0.1 proxy port fails"
printf '{ "baseURL": "http://localhost:18744/v1" }\n' >"$TMP/.opencode/opencode.jsonc"
expect_fail "a literal localhost proxy port fails"
printf '{ "baseURL": "http://[::1]:18744/v1" }\n' >"$TMP/.opencode/opencode.jsonc"
expect_fail "a literal [::1] proxy port fails"
printf '{ "baseURL": "http://LOCALHOST:18744/v1" }\n' >"$TMP/.opencode/opencode.jsonc"
expect_fail "a literal LOCALHOST proxy port fails (case-insensitive DNS)"
printf '{ "baseURL": "http://localhost.:18744/v1" }\n' >"$TMP/.opencode/opencode.jsonc"
expect_fail "a literal localhost. proxy port fails (trailing-dot FQDN)"
printf '{ "baseURL": "http://127.000.0.1:18744/v1" }\n' >"$TMP/.opencode/opencode.jsonc"
expect_fail "a literal 127.000.0.1 proxy port fails (zero-padded octet)"
# #23980: equivalent loopback spellings a URL parser normalizes to the
# same literal must fail too.
for host in '0x7f000001:18744' '2130706433:18744' '0x7f.0.0.1:18744' \
  '0177.0.0.1:18744' '127.1:18744' '127.0.0.1.:18744' \
  '[0:0:0:0:0:0:0:1]:18744' '[0::1]:18744' '[::ffff:127.0.0.1]:18744' \
  '127.0.0.1:018744'; do
  printf '{ "baseURL": "http://%s/v1" }\n' "$host" >"$TMP/.opencode/opencode.jsonc"
  expect_fail "a literal $host proxy port fails (equivalent spelling)"
done
printf '{ "baseURL": "http://127.0.0.1:187440/v1" }\n' >"$TMP/.opencode/opencode.jsonc"
expect_pass "a longer port starting with a guarded one is not a match"
printf '{ "baseURL": "http://localhost.example.com:18744/v1" }\n' >"$TMP/.opencode/opencode.jsonc"
expect_pass "a non-loopback host merely starting with localhost is not a match"
printf '{ "provider": {} }\n' >"$TMP/.opencode/opencode.jsonc"

rm "$TMP/home/common/default.nix"
expect_fail "a missing home/common/default.nix fails"

# Symlink anchor (#23967): invoking a symlinked copy must guard the
# script's own tree ($TMP, restored clean), not the decoy tree.
printf '{ }\n' >"$TMP/home/common/default.nix"
mkdir -p "$TMP/decoy/.github/scripts"
ln -s "$CHECK" "$TMP/decoy/.github/scripts/check-proxy-port-fallbacks.sh"
if bash "$TMP/decoy/.github/scripts/check-proxy-port-fallbacks.sh" >/dev/null 2>&1; then
  echo "ok: symlinked invocation guards the script tree, not the decoy tree"
else
  note_fail "symlinked invocation should guard the script tree"
fi

if [ "$failures" -ne 0 ]; then
  echo "check-proxy-port-fallbacks.test: $failures failure(s)"
  exit 1
fi
echo "check-proxy-port-fallbacks.test: OK"
