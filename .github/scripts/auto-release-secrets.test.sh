#!/usr/bin/env bash
# Contract tests for the desktop-commander-auto-release and
# mcpx-auto-release secret guards (#24226): uploading/promoting
# requires printable ASCII excluding space for all five deploy
# secrets, so an NBSP/BOM/ZWSP-only or -padded secret fails fast
# at the guard instead of passing an empty-only `test -n` check,
# being uploaded as a Worker secret, and failing obscurely
# downstream.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

fail() {
  echo "FAIL: $1" >&2
  exit 1
}

for wf in desktop-commander-auto-release.yml mcpx-auto-release.yml; do
  file="$SCRIPT_DIR/../workflows/$wf"
  for var in CLOUDFLARE_ACCOUNT_ID CLOUDFLARE_API_TOKEN \
    ACCESS_CLIENT_ID_VALUE ACCESS_CLIENT_SECRET_VALUE \
    MACHINE_BEARER_VALUE; do
    grep -qF "[[ \$$var =~ ^[!-~]+\$ ]]" "$file" \
      || fail "printable-ASCII guard for $var missing in $wf"
    if grep -qF -e "test -n \"\$$var\"" "$file"; then
      fail "empty-only test -n check for $var remains in $wf"
    fi
  done
  echo "pass: $wf carries printable-ASCII guards for all five secrets"
done

# The predicate itself: good values pass; empty, whitespace-only,
# NBSP/BOM/ZWSP-only or -padded, and newline-padded values reject.
# Oracle: these credentials are printable ASCII with no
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

echo "auto-release-secrets.test: all contract tests passed"
