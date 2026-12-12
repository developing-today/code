#!/usr/bin/env bash
# Contract tests for the pm-console-edge-cf-release secret checks
# (#24087): both the upload and promote steps must require printable
# ASCII excluding space for CLOUDFLARE_API_TOKEN and
# CLOUDFLARE_ACCOUNT_ID, so an NBSP/BOM/ZWSP-only or -padded secret
# fails closed at the named check instead of passing an empty-only
# test and failing obscurely in cf/curl downstream.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORKFLOW="$SCRIPT_DIR/../workflows/pm-console-edge-cf-release.yml"

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

# Both steps carry the printable-ASCII guard for both values, and no
# empty-only secret check remains in the workflow.
guard_count="$(grep -cF '[[ ! $CLOUDFLARE_API_TOKEN =~ ^[!-~]+$ ]] || [[ ! $CLOUDFLARE_ACCOUNT_ID =~ ^[!-~]+$ ]]' "$WORKFLOW" || true)"
[ "$guard_count" -eq 2 ] || fail "expected 2 printable-ASCII secret guards, found $guard_count"
if grep -qF '[ -z "$CLOUDFLARE_API_TOKEN" ]' "$WORKFLOW"; then
  fail "empty-only CLOUDFLARE_API_TOKEN check remains"
fi
echo "pass: both secret steps carry the printable-ASCII guard"

# The predicate itself: good values pass; empty, whitespace-only,
# NBSP/BOM/ZWSP-only or -padded, and newline-padded values reject.
# Oracle: Cloudflare tokens/account ids are printable ASCII with no
# whitespace; anything else is a paste artifact, not a credential.
accepts() { [[ $1 =~ ^[!-~]+$ ]]; }

for good in 'tok-123_ABC.xyz' '0123456789abcdef0123456789abcdef' 'a'; do
  accepts "$good" || fail "good value rejected: $good"
done
echo "pass: printable-ASCII values accepted"

nbsp=$'\xc2\xa0'
bom=$'\xef\xbb\xbf'
zwsp=$'\xe2\x80\x8b'
for bad in '' ' ' "$nbsp" "$bom" "$zwsp" "${nbsp}tok123" "tok123${nbsp}" \
  "${bom}tok123" "tok123${zwsp}" 'tok 123' $'tok123\n' $'tok123\r' $'\ttok123'; do
  if accepts "$bad"; then
    fail "malformed value accepted: $(printf '%s' "$bad" | od -An -tx1)"
  fi
done
echo "pass: empty/whitespace/NBSP/BOM/ZWSP/newline-padded values rejected"

echo "pm-console-edge-cf-release-secrets.test: all contract tests passed"
