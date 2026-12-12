#!/usr/bin/env bash
# Contract tests for the fleet-hosted-kv-nonprod and
# decision-events-worker-release secret guards (#24151): deploying
# requires printable ASCII excluding space for
# CLOUDFLARE_API_TOKEN (and CLOUDFLARE_ACCOUNT_ID in kv-nonprod;
# the release workflow already hex-validates the account id), so an
# NBSP/BOM/ZWSP-only or -padded secret takes the clear
# "not configured" error path instead of passing an empty-only
# check and failing obscurely downstream.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
KV="$SCRIPT_DIR/../workflows/fleet-hosted-kv-nonprod.yml"
REL="$SCRIPT_DIR/../workflows/decision-events-worker-release.yml"

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

grep -qF 'if ! [[ $CLOUDFLARE_API_TOKEN =~ ^[!-~]+$ && $CLOUDFLARE_ACCOUNT_ID =~ ^[!-~]+$ ]]; then' "$KV" \
  || fail "printable-ASCII guard missing in fleet-hosted-kv-nonprod.yml"
if grep -qF -e '-z "$CLOUDFLARE_API_TOKEN"' "$KV"; then
  fail "empty-only CLOUDFLARE_API_TOKEN check remains in fleet-hosted-kv-nonprod.yml"
fi
grep -qF '|| ! $CLOUDFLARE_API_TOKEN =~ ^[!-~]+$ ]]; then' "$REL" \
  || fail "printable-ASCII token guard missing in decision-events-worker-release.yml (verify step)"
grep -qF 'if [[ ! $CLOUDFLARE_API_TOKEN =~ ^[!-~]+$ ]]; then' "$REL" \
  || fail "printable-ASCII token guard missing in decision-events-worker-release.yml (upload step)"
if grep -qF -e '-z "$CLOUDFLARE_API_TOKEN"' "$REL"; then
  fail "empty-only CLOUDFLARE_API_TOKEN check remains in decision-events-worker-release.yml"
fi
grep -qF '^[0-9a-fA-F]{32}$' "$REL" \
  || fail "hex account-id validation lost in decision-events-worker-release.yml"
echo "pass: both workflows carry the printable-ASCII guard"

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

echo "kv-nonprod-decision-release-secrets.test: all contract tests passed"
