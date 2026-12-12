#!/usr/bin/env bash
# Contract tests for the cf-worker-versions-release,
# message-bridge-deploy, and pm-service-deploy secret ready-gates
# (#24225): ready=true requires printable ASCII excluding space for
# both CLOUDFLARE_API_TOKEN and CLOUDFLARE_ACCOUNT_ID, so an
# NBSP/BOM/ZWSP-only or -padded secret takes the clear
# "secrets not set; skipping" path instead of passing an
# empty-only check and failing obscurely downstream.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GUARD='if [[ $CLOUDFLARE_API_TOKEN =~ ^[!-~]+$ ]] && [[ $CLOUDFLARE_ACCOUNT_ID =~ ^[!-~]+$ ]]; then'

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

for wf in cf-worker-versions-release.yml message-bridge-deploy.yml \
  pm-service-deploy.yml; do
  file="$SCRIPT_DIR/../workflows/$wf"
  grep -qF "$GUARD" "$file" \
    || fail "printable-ASCII ready-gate guard missing in $wf"
  if grep -qF -e '[ -n "$CLOUDFLARE_API_TOKEN" ]' "$file"; then
    fail "empty-only CLOUDFLARE_API_TOKEN check remains in $wf"
  fi
  if grep -qF -e '[ -n "$CLOUDFLARE_ACCOUNT_ID" ]' "$file"; then
    fail "empty-only CLOUDFLARE_ACCOUNT_ID check remains in $wf"
  fi
  echo "pass: $wf carries the printable-ASCII ready-gate guard"
done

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

echo "deploy-ready-gate-secrets.test: all contract tests passed"
