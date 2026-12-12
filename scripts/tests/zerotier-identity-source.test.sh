#!/usr/bin/env bash
# Exact CLI contract: no arguments. Tests the ZeroTier Clan identity source
# helper using a stub sops command; never reads or writes a real secret.
# Oracle: successful decryption writes the exact fixture atomically only when
# its identity prefix matches the preserved network ID. Missing source, missing
# network ID, mismatched identity, or failed decryption exits non-zero without
# replacing a target or invoking a fallback identity generator.
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "usage: $0" >&2
  exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" >/dev/null 2>&1 && pwd)"
HELPER="$SCRIPT_DIR/../zerotier-identity-source.sh"
if [[ ! -f "$HELPER" ]]; then
  echo "FAIL: helper not found: $HELPER" >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
mkdir -p "$TMP/bin" "$TMP/out"

cat >"$TMP/bin/sops" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
if [[ $# -ne 6 || "$1" != "decrypt" || "$2" != "--extract" || "$3" != '["data"]' || "$4" != "--output-type" || "$5" != "binary" ]]; then
  exit 64
fi
printf '%s\n' "$6" >>"$SOPS_CALL_LOG"
if [[ "${SOPS_STUB_MODE:-ok}" == "fail" ]]; then
  echo "stub sops failure" >&2
  exit 1
fi
printf '%s' "${SOPS_FIXTURE_IDENTITY:-abcdef1234:fixture-existing-identity-secret}"
STUB
chmod +x "$TMP/bin/sops"

printf '%s\n' 'encrypted-source-fixture' >"$TMP/source.sops"
printf '%s\n' 'abcdef1234567890' >"$TMP/network-id"
export SOPS_CALL_LOG="$TMP/sops-calls"
export PATH="$TMP/bin:$PATH"

pass() { printf 'PASS: %s\n' "$1"; }
fail() { printf 'FAIL: %s\n' "$1" >&2; exit 1; }

# Successful decrypt: byte identity with the stub fixture, preserved network
# prefix matches, and the helper emits no secret to stdout or stderr.
mkdir -p "$TMP/success"
if ! output="$(bash "$HELPER" "$TMP/source.sops" "$TMP/network-id" "$TMP/success" 2>"$TMP/success.stderr")"; then
  cat "$TMP/success.stderr" >&2
  fail "success case exited non-zero"
fi
[[ -z "$output" ]] || fail "success case wrote data to stdout"
[[ ! -s "$TMP/success.stderr" ]] || fail "success case wrote unexpected stderr"
printf '%s' 'abcdef1234:fixture-existing-identity-secret' | cmp -s - "$TMP/success/identity-secret" || fail "success output differs from decrypted fixture"
[[ "$(cat "$SOPS_CALL_LOG")" == "$TMP/source.sops" ]] || fail "sops was not called with the configured source"
pass "success preserves source bytes and validates network pairing without exposing them"

# A source that is absent must fail before invoking sops and preserve any
# existing target bytes rather than falling back to a newly generated identity.
: >"$SOPS_CALL_LOG"
printf '%s' 'prior-identity' >"$TMP/success/identity-secret"
if bash "$HELPER" "$TMP/missing.sops" "$TMP/network-id" "$TMP/success" >/dev/null 2>&1; then
  fail "missing source unexpectedly succeeded"
fi
[[ ! -s "$SOPS_CALL_LOG" ]] || fail "sops ran despite missing source"
printf '%s' 'prior-identity' | cmp -s - "$TMP/success/identity-secret" || fail "missing source changed existing output"
pass "missing source fails closed without replacing identity"

# The network ID is also required; no new network may be synthesized.
if bash "$HELPER" "$TMP/source.sops" "$TMP/missing-network-id" "$TMP/success" >/dev/null 2>&1; then
  fail "missing network ID unexpectedly succeeded"
fi
printf '%s' 'prior-identity' | cmp -s - "$TMP/success/identity-secret" || fail "missing network ID changed existing output"
pass "missing network ID fails closed"

# Even a decryptable identity must not be installed if it is not the existing
# controller identity for the preserved network.
if SOPS_FIXTURE_IDENTITY='deadbeef00:wrong-controller' bash "$HELPER" "$TMP/source.sops" "$TMP/network-id" "$TMP/success" >/dev/null 2>&1; then
  fail "mismatched controller identity unexpectedly succeeded"
fi
printf '%s' 'prior-identity' | cmp -s - "$TMP/success/identity-secret" || fail "mismatched identity changed existing output"
pass "mismatched controller identity fails closed"

# A decrypt failure must likewise preserve an existing output and clean the
# helper's temporary file.
: >"$SOPS_CALL_LOG"
if SOPS_STUB_MODE=fail bash "$HELPER" "$TMP/source.sops" "$TMP/network-id" "$TMP/success" >/dev/null 2>&1; then
  fail "decrypt failure unexpectedly succeeded"
fi
printf '%s' 'prior-identity' | cmp -s - "$TMP/success/identity-secret" || fail "decrypt failure changed existing output"
[[ "$(find "$TMP/success" -maxdepth 1 -name '.identity-secret.tmp.*' -print -quit)" == "" ]] || fail "decrypt failure left a temporary file"
pass "decrypt failure fails closed and preserves existing identity"

# The helper's own command line is strict and rejects an unaccounted argument.
if bash "$HELPER" "$TMP/source.sops" "$TMP/network-id" "$TMP/success" unexpected >/dev/null 2>&1; then
  fail "extra argument unexpectedly accepted"
fi
pass "unexpected argument is rejected"
