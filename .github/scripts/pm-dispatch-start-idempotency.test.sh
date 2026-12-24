#!/usr/bin/env bash
# Contract test for #21835. Oracle: every transient retry of one POST carries
# the same caller-supplied idempotency key, so the server can replay one receipt.
set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../actions/pm-dispatch-start" && pwd)/post-session.sh"
ACTION_YML="$(dirname "$SCRIPT")/action.yml"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/bin"

cat >"$TMP/bin/curl" <<'EOF'
#!/usr/bin/env bash
if [[ -n ${FAKE_CURL_ARGS:-} ]]; then printf '%s\n' "$*" >>"$FAKE_CURL_ARGS"; fi
for arg in "$@"; do
  if [[ "$arg" == *"audience=pm-dispatch"* ]]; then
    printf '{"value":"fresh-token"}'
    exit 0
  fi
done
n=$(($(cat "$FAKE_CURL_STATE" 2>/dev/null || echo 0) + 1))
echo "$n" >"$FAKE_CURL_STATE"
key=""
while (($#)); do
  if [[ "$1" == "-H" && "${2:-}" == Idempotency-Key:* ]]; then key="${2#Idempotency-Key: }"; fi
  if [[ "$1" == "-H" && "${2:-}" == Authorization:* && -n ${FAKE_CURL_AUTHS:-} ]]; then
    printf '%s\n' "${2#Authorization: Bearer }" >>"$FAKE_CURL_AUTHS"
  fi
  shift
done
printf '%s\n' "$key" >>"$FAKE_CURL_KEYS"
line="$(sed -n "${n}p" "$FAKE_CURL_SEQ")"
[[ -n "$line" ]] || line="500|sequence exhausted"
printf '%s\n%s' "${line#*|}" "${line%%|*}"
EOF
cat >"$TMP/bin/sleep" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
chmod +x "$TMP/bin/curl" "$TMP/bin/sleep"

printf '%s\n' '502|gateway retry' '201|{"task_id":7,"issue_number":9}' >"$TMP/seq"
response="$(PATH="$TMP/bin:$PATH" FAKE_CURL_SEQ="$TMP/seq" FAKE_CURL_STATE="$TMP/state" \
  FAKE_CURL_KEYS="$TMP/keys" OIDC_TOKEN=test-token PAYLOAD='{"repo":"developing-today/code"}' \
  IDEMPOTENCY_KEY=run-123-job-review bash "$SCRIPT")"
[[ $response == $'{"task_id":7,"issue_number":9}\n201' ]] || {
  echo "unexpected response: $response" >&2
  exit 1
}
[[ "$(cat "$TMP/state")" == 2 ]] || {
  echo "expected exactly two attempts" >&2
  exit 1
}
[[ "$(cat "$TMP/keys")" == $'run-123-job-review\nrun-123-job-review' ]] || {
  echo "retry did not reuse one idempotency key" >&2
  cat "$TMP/keys" >&2
  exit 1
}
echo "pass: transient retry reuses the same idempotency key"

# HTTP 530 (Cloudflare origin error 1033, #25767/#25773) is transient too:
# a 530 followed by a 201 must succeed in exactly two attempts, still
# carrying the one idempotency key on both attempts.
rm -f "$TMP/state" "$TMP/keys"
printf '%s\n' '530|error code: 1033' '201|{"task_id":11,"issue_number":13}' >"$TMP/seq"
response="$(PATH="$TMP/bin:$PATH" FAKE_CURL_SEQ="$TMP/seq" FAKE_CURL_STATE="$TMP/state" \
  FAKE_CURL_KEYS="$TMP/keys" OIDC_TOKEN=test-token PAYLOAD='{"repo":"developing-today/code"}' \
  IDEMPOTENCY_KEY=run-456-job-dispatch bash "$SCRIPT")"
[[ $response == $'{"task_id":11,"issue_number":13}\n201' ]] || {
  echo "unexpected 530-retry response: $response" >&2
  exit 1
}
[[ "$(cat "$TMP/state")" == 2 ]] || {
  echo "expected exactly two attempts after a 530" >&2
  exit 1
}
[[ "$(cat "$TMP/keys")" == $'run-456-job-dispatch\nrun-456-job-dispatch' ]] || {
  echo "530 retry did not reuse one idempotency key" >&2
  cat "$TMP/keys" >&2
  exit 1
}
echo "pass: HTTP 530 origin error is retried with the same idempotency key"

rm -f "$TMP/state"
if PATH="$TMP/bin:$PATH" FAKE_CURL_SEQ="$TMP/seq" FAKE_CURL_STATE="$TMP/state" \
  FAKE_CURL_KEYS="$TMP/keys" OIDC_TOKEN=test-token PAYLOAD='{}' IDEMPOTENCY_KEY=$'bad\nkey' \
  bash "$SCRIPT" >"$TMP/out" 2>"$TMP/err"; then
  echo "unsafe header key unexpectedly accepted" >&2
  exit 1
fi
[[ ! -e "$TMP/state" ]] || {
  echo "unsafe key reached curl" >&2
  exit 1
}
echo "pass: unsafe idempotency key is rejected before network access"

if bash "$SCRIPT" extra >"$TMP/out" 2>"$TMP/err"; then
  echo "unexpected argument accepted" >&2
  exit 1
fi
[[ "$(cat "$TMP/err")" == "usage: post-session.sh (no arguments)" ]] || {
  echo "unexpected usage response" >&2
  cat "$TMP/err" >&2
  exit 1
}
echo "pass: helper rejects unaccounted command-line arguments"

grep -Fq 'INPUT_IDEMPOTENCY_KEY: ${{ inputs['\''idempotency-key'\''] }}' "$ACTION_YML" || {
  echo "action does not wire the idempotency-key input" >&2
  exit 1
}
grep -Fq 'idempotency_key="$(python3 -c '\''import uuid; print(uuid.uuid4())'\'')"' "$ACTION_YML" || {
  echo "action does not generate a key when none is supplied" >&2
  exit 1
}
grep -Fq 'IDEMPOTENCY_KEY="$idempotency_key"' "$ACTION_YML" || {
  echo "action does not pass its stable key to the retry helper" >&2
  exit 1
}
echo "pass: action accepts or creates one key before calling the retry helper"

# Slow 502s outlive the pre-minted OIDC token (runs 51634442508 /
# 51641388718 ended 401 "oidc: token expired"): a 401 token-expired
# response retries with a re-minted token, same idempotency key.
rm -f "$TMP/state" "$TMP/keys" "$TMP/auths" "$TMP/args"
printf '%s\n' '401|{"error":"oidc: token expired"}' '201|{"task_id":17,"issue_number":19}' >"$TMP/seq"
response="$(PATH="$TMP/bin:$PATH" FAKE_CURL_SEQ="$TMP/seq" FAKE_CURL_STATE="$TMP/state" \
  FAKE_CURL_KEYS="$TMP/keys" FAKE_CURL_AUTHS="$TMP/auths" FAKE_CURL_ARGS="$TMP/args" \
  ACTIONS_ID_TOKEN_REQUEST_URL='https://example.invalid/token?x=1' \
  ACTIONS_ID_TOKEN_REQUEST_TOKEN=request-token \
  OIDC_TOKEN=stale-token PAYLOAD='{}' \
  IDEMPOTENCY_KEY=run-789-job-dispatch bash "$SCRIPT")"
[[ $response == $'{"task_id":17,"issue_number":19}\n201' ]] || {
  echo "unexpected 401-retry response: $response" >&2
  exit 1
}
[[ "$(cat "$TMP/auths")" == $'stale-token\nfresh-token' ]] || {
  echo "401 retry did not re-mint the OIDC token" >&2
  cat "$TMP/auths" >&2
  exit 1
}
[[ "$(cat "$TMP/keys")" == $'run-789-job-dispatch\nrun-789-job-dispatch' ]] || {
  echo "401 retry did not reuse one idempotency key" >&2
  cat "$TMP/keys" >&2
  exit 1
}
grep -Fq -- '--connect-timeout 10 --max-time 30' "$TMP/args" || {
  echo "OIDC re-mint curl is not time-bounded" >&2
  cat "$TMP/args" >&2
  exit 1
}
echo "pass: HTTP 401 token-expired retries with a re-minted token"
echo "pass: OIDC re-mint curl is connect/total time-bounded"

# Each attempt is time-bounded (#28781): an unbounded curl let one slow
# 502 hold the step ~110s and expire the OIDC token mid-retry.
rm -f "$TMP/state" "$TMP/keys" "$TMP/args"
printf '%s\n' '201|{"task_id":23,"issue_number":29}' >"$TMP/seq"
response="$(PATH="$TMP/bin:$PATH" FAKE_CURL_SEQ="$TMP/seq" FAKE_CURL_STATE="$TMP/state" \
  FAKE_CURL_KEYS="$TMP/keys" FAKE_CURL_ARGS="$TMP/args" OIDC_TOKEN=test-token \
  PAYLOAD='{}' IDEMPOTENCY_KEY=run-999-job-dispatch bash "$SCRIPT")"
grep -Fq -- '--connect-timeout 10 --max-time 60' "$TMP/args" || {
  echo "post-session curl attempt is not time-bounded" >&2
  cat "$TMP/args" >&2
  exit 1
}
echo "pass: each pm-dispatch attempt is connect/total time-bounded"
