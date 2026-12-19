#!/usr/bin/env bash
# fleet-two-secret-proof.test.sh — Pure mock unit tests for fleet-two-secret-proof.sh.
#
# Oracle: requirements in M4 / ORIGINAL_REQUEST §3:
#   - missing secrets => exit 0, JSON status="blocked-hands", ok=false, gh secret set instructions
#   - present mocked secrets => exit 0, JSON status="pass", ok=true, env -i isolation proven
#   - secret values NEVER appear in stdout, stderr, JSON, step-summary, or github-output
#   - unknown/duplicate/invalid flags => exit 2
#   - tampered SHA-256 (binary or API digest) => exit 1
#   - secrets boundary violation (200 on actions/secrets) => exit 1
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="${SCRIPT_DIR}/fleet-two-secret-proof.sh"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

PASS=0
FAIL=0
ok() {
  PASS=$((PASS + 1))
  printf 'PASS: %s\n' "$1"
}
bad() {
  FAIL=$((FAIL + 1))
  printf 'FAIL: %s\n' "$1" >&2
}

# Sentinel secret strings — MUST NEVER appear in any output!
SENTINEL_BWS="bws_SENTINEL_DO_NOT_LEAK_9f8e7d6c5b4a"
SENTINEL_OP="ops_SENTINEL_DO_NOT_LEAK_1a2b3c4d5e6f"
SENTINEL_VAL="secret_VALUE_MUST_NEVER_APPEAR_776655"

# Build a mock Fleet executable (served via mock curl).
MOCK_DIR="$TMP/mock"
mkdir -p "$MOCK_DIR/bin" "$MOCK_DIR/assets"

cat >"$MOCK_DIR/assets/fleet-x86_64-linux-musl" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
# Prove clean-room env -i: none of the ambient tokens may leak into Fleet.
for forbidden in GH_TOKEN GITHUB_TOKEN REPO_AUTOMATION_TOKEN CLOUDFLARE_API_TOKEN AWS_SECRET_ACCESS_KEY; do
  if [[ -n "${!forbidden:-}" ]]; then
    echo "FORBIDDEN_ENV_LEAK:${forbidden}" >&2
    exit 91
  fi
done
if [[ "${FLEET_GH_ORDER:-}" != "app:developing-today" ]]; then
  echo "WRONG_FLEET_GH_ORDER:${FLEET_GH_ORDER:-}" >&2
  exit 92
fi
if [[ -z "${BWS_ACCESS_TOKEN:-}" ]]; then
  echo "MISSING_BWS_ACCESS_TOKEN" >&2
  exit 93
fi
cmd="${1:-}"
sub="${2:-}"
path="${3:-}"
if [[ "$cmd" == "gh" && "$sub" == "api" ]]; then
  case "$path" in
    *"/releases?per_page=1")
      printf '[{"tag_name":"fleet-static-abc1234"}]\n'
      exit 0
      ;;
    *"/actions/secrets")
      if [[ "${MOCK_ALLOW_SECRETS_API:-0}" == "1" ]]; then
        printf '{"secrets":[]}\n'
        exit 0
      fi
      exit 1
      ;;
    "user")
      exit 1
      ;;
  esac
fi
exit 99
EOF
chmod +x "$MOCK_DIR/assets/fleet-x86_64-linux-musl"

GOOD_SHA="$(sha256sum "$MOCK_DIR/assets/fleet-x86_64-linux-musl" | awk '{print $1}')"
printf '%s  fleet-x86_64-linux-musl\n' "$GOOD_SHA" >"$MOCK_DIR/assets/fleet-x86_64-linux-musl.sha256"

# Also prepare a tampered binary file.
cp "$MOCK_DIR/assets/fleet-x86_64-linux-musl" "$MOCK_DIR/assets/fleet-tampered"
printf '# tampered\n' >>"$MOCK_DIR/assets/fleet-tampered"

# Mock curl: serves release list, release tag JSON, binary, and sidecar from disk.
cat >"$MOCK_DIR/bin/mock-curl" <<EOF
#!/usr/bin/env bash
set -euo pipefail
out=""
url=""
while [[ \$# -gt 0 ]]; do
  case "\$1" in
    -o) out="\$2"; shift 2 ;;
    -*) shift ;;
    *) url="\$1"; shift ;;
  esac
done
# Verify anonymous curl did NOT receive any GitHub token.
if [[ -n "\${GH_TOKEN:-}\${GITHUB_TOKEN:-}\${BWS_ACCESS_TOKEN:-}\${OP_SERVICE_ACCOUNT_TOKEN:-}" ]]; then
  echo "AUTH_LEAK_INTO_ANON_CURL" >&2
  exit 88
fi
case "\$url" in
  *"/releases?per_page=100")
    payload='[{"tag_name":"fleet-static-abc1234","draft":false,"published_at":"2026-12-19T12:00:00Z","assets":[{"name":"fleet-x86_64-linux-musl","state":"uploaded"},{"name":"fleet-x86_64-linux-musl.sha256","state":"uploaded"}]}]'
    ;;
  *"/releases/tags/fleet-static-abc1234")
    digest="${GOOD_SHA}"
    if [[ "\${MOCK_BAD_API_DIGEST:-0}" == "1" ]]; then
      digest="0000000000000000000000000000000000000000000000000000000000000000"
    fi
    payload='{"tag_name":"fleet-static-abc1234","draft":false,"assets":[{"name":"fleet-x86_64-linux-musl","browser_download_url":"https://mock.local/bin","digest":"sha256:'"\$digest"'"},{"name":"fleet-x86_64-linux-musl.sha256","browser_download_url":"https://mock.local/sidecar"}]}'
    ;;
  "https://mock.local/bin")
    src="$MOCK_DIR/assets/fleet-x86_64-linux-musl"
    if [[ "\${MOCK_TAMPER_BIN:-0}" == "1" ]]; then
      src="$MOCK_DIR/assets/fleet-tampered"
    fi
    if [[ -n "\$out" ]]; then cp "\$src" "\$out"; else cat "\$src"; fi
    exit 0
    ;;
  "https://mock.local/sidecar")
    src="$MOCK_DIR/assets/fleet-x86_64-linux-musl.sha256"
    if [[ -n "\$out" ]]; then cp "\$src" "\$out"; else cat "\$src"; fi
    exit 0
    ;;
  *)
    echo "UNKNOWN_MOCK_URL:\$url" >&2
    exit 77
    ;;
esac
if [[ -n "\$out" ]]; then printf '%s\n' "\$payload" >"\$out"; else printf '%s\n' "\$payload"; fi
EOF
chmod +x "$MOCK_DIR/bin/mock-curl"

# Mock bws: returns 2 secrets including a sentinel value (must never be printed).
cat >"$MOCK_DIR/bin/mock-bws" <<EOF
#!/usr/bin/env bash
set -euo pipefail
if [[ "\${BWS_ACCESS_TOKEN:-}" != "$SENTINEL_BWS" ]]; then
  exit 1
fi
printf '[{"key":"github-app.developing-today-fleet.private-key","value":"%s"},{"key":"other","value":"v2"}]\n' "$SENTINEL_VAL"
EOF
chmod +x "$MOCK_DIR/bin/mock-bws"

# Mock op: validates OP_SERVICE_ACCOUNT_TOKEN and prints an opaque string.
cat >"$MOCK_DIR/bin/mock-op" <<EOF
#!/usr/bin/env bash
set -euo pipefail
if [[ "\${OP_SERVICE_ACCOUNT_TOKEN:-}" != "$SENTINEL_OP" ]]; then
  exit 1
fi
printf '{"user_type":"SERVICE_ACCOUNT","url":"https://my.1password.com"}\n'
EOF
chmod +x "$MOCK_DIR/bin/mock-op"

# Wrapper so env -i curl test can toggle tamper flags only via a file flag.
# Note: since the script strips env with env -i for curl and fleet, use tiny
# wrapper scripts per scenario for tamper / api-digest / boundary tests.
make_curl_wrapper() {
  local name="$1"
  local mode="$2"
  cat >"$MOCK_DIR/bin/${name}" <<EOF
#!/usr/bin/env bash
set -euo pipefail
${mode}
exec "$MOCK_DIR/bin/mock-curl" "\$@"
EOF
  chmod +x "$MOCK_DIR/bin/${name}"
}
make_curl_wrapper mock-curl-tamper 'export MOCK_TAMPER_BIN=1'
make_curl_wrapper mock-curl-bad-digest 'export MOCK_BAD_API_DIGEST=1'

# Variant binary that violates the secrets boundary (returns 0 on actions/secrets).
cat >"$MOCK_DIR/assets/fleet-boundary-bad" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
case "${3:-}" in
  *"/releases?per_page=1") echo '[]'; exit 0 ;;
  *"/actions/secrets") echo '{"secrets":[]}'; exit 0 ;;
  *) exit 1 ;;
esac
EOF
chmod +x "$MOCK_DIR/assets/fleet-boundary-bad"
BAD_BOUNDARY_SHA="$(sha256sum "$MOCK_DIR/assets/fleet-boundary-bad" | awk '{print $1}')"
cat >"$MOCK_DIR/bin/mock-curl-boundary-bad" <<EOF
#!/usr/bin/env bash
set -euo pipefail
out=""
url=""
while [[ \$# -gt 0 ]]; do
  case "\$1" in
    -o) out="\$2"; shift 2 ;;
    -*) shift ;;
    *) url="\$1"; shift ;;
  esac
done
case "\$url" in
  *"/releases?per_page=100")
    payload='[{"tag_name":"fleet-static-abc1234","draft":false,"published_at":"2026-12-19T12:00:00Z","assets":[{"name":"fleet-x86_64-linux-musl","state":"uploaded"},{"name":"fleet-x86_64-linux-musl.sha256","state":"uploaded"}]}]'
    ;;
  *"/releases/tags/fleet-static-abc1234")
    payload='{"tag_name":"fleet-static-abc1234","draft":false,"assets":[{"name":"fleet-x86_64-linux-musl","browser_download_url":"https://mock.local/bin","digest":"sha256:${BAD_BOUNDARY_SHA}"},{"name":"fleet-x86_64-linux-musl.sha256","browser_download_url":"https://mock.local/sidecar"}]}'
    ;;
  "https://mock.local/bin")
    cp "$MOCK_DIR/assets/fleet-boundary-bad" "\$out"; exit 0 ;;
  "https://mock.local/sidecar")
    printf '%s  fleet-x86_64-linux-musl\n' "$BAD_BOUNDARY_SHA" >"\$out"; exit 0 ;;
esac
if [[ -n "\$out" ]]; then printf '%s\n' "\$payload" >"\$out"; else printf '%s\n' "\$payload"; fi
EOF
chmod +x "$MOCK_DIR/bin/mock-curl-boundary-bad"

assert_no_leaks() {
  local label="$1"
  shift
  for f in "$@"; do
    [[ -f "$f" ]] || continue
    for s in "$SENTINEL_BWS" "$SENTINEL_OP" "$SENTINEL_VAL"; do
      if grep -qF "$s" "$f"; then
        bad "${label}: sentinel secret leaked in ${f}"
        return 1
      fi
    done
  done
  ok "${label}: no secret value leaked"
}

# --- Test 1: --help exits 0 ---
if bash "$SCRIPT" --help >/dev/null; then
  ok "help flag exits 0"
else
  bad "help flag failed"
fi

# --- Test 2: unknown flag / duplicate flag / stray positional / bad repo => exit 2 ---
for desc_args in \
  "unknown flag|--bogus" \
  "stray positional|extra" \
  "invalid repo|--repo not-a-slug" \
  "duplicate repo|--repo a/b --repo c/d"; do
  desc="${desc_args%%|*}"
  raw="${desc_args#*|}"
  read -r -a argv <<<"$raw"
  set +e
  bash "$SCRIPT" "${argv[@]}" >/dev/null 2>&1
  rc=$?
  set -e
  if [[ "$rc" -eq 2 ]]; then
    ok "usage error (${desc}) exits 2"
  else
    bad "usage error (${desc}) expected exit 2, got ${rc}"
  fi
done

# --- Test 3: missing both secrets => exit 0, blocked-hands, ok=false, gh secret set instructions ---
out1="$TMP/t3.json"
sum1="$TMP/t3.md"
gho1="$TMP/t3.out"
set +e
env -u BWS_ACCESS_TOKEN -u OP_SERVICE_ACCOUNT_TOKEN \
  bash "$SCRIPT" \
  --repo developing-today/code \
  --curl-bin "$MOCK_DIR/bin/mock-curl" \
  --bws-bin "$MOCK_DIR/bin/mock-bws" \
  --op-bin "$MOCK_DIR/bin/mock-op" \
  --out-json "$out1" \
  --step-summary "$sum1" \
  --github-output "$gho1" \
  --now "2026-12-19T14:00:00Z" >"$TMP/t3.stdout" 2>"$TMP/t3.stderr"
rc=$?
set -e
if [[ "$rc" -eq 0 ]] && jq -e '.status == "blocked-hands" and .ok == false and .anonymous_download.ok == true and (.missing_secrets | length == 2) and (.remediation | any(contains("gh secret set BWS_ACCESS_TOKEN"))) and (.remediation | any(contains("gh secret set OP_SERVICE_ACCOUNT_TOKEN")))' "$out1" >/dev/null; then
  ok "missing both secrets => blocked-hands with remediation"
else
  bad "missing both secrets test failed (rc=${rc}): $(cat "$out1" 2>/dev/null || true)"
fi

# --- Test 4: missing only OP secret => blocked-hands, only OP listed, BWS never leaked ---
out2="$TMP/t4.json"
set +e
env -u OP_SERVICE_ACCOUNT_TOKEN \
  BWS_ACCESS_TOKEN="$SENTINEL_BWS" \
  bash "$SCRIPT" \
  --repo developing-today/code \
  --curl-bin "$MOCK_DIR/bin/mock-curl" \
  --bws-bin "$MOCK_DIR/bin/mock-bws" \
  --op-bin "$MOCK_DIR/bin/mock-op" \
  --out-json "$out2" \
  --now "2026-12-19T14:00:00Z" >"$TMP/t4.stdout" 2>"$TMP/t4.stderr"
rc=$?
set -e
if [[ "$rc" -eq 0 ]] && jq -e '.status == "blocked-hands" and .ok == false and .secrets.BWS_ACCESS_TOKEN == "present" and .secrets.OP_SERVICE_ACCOUNT_TOKEN == "missing" and .missing_secrets == ["OP_SERVICE_ACCOUNT_TOKEN"]' "$out2" >/dev/null; then
  ok "missing OP secret only => blocked-hands listing OP only"
else
  bad "missing OP secret test failed (rc=${rc})"
fi
assert_no_leaks "test4" "$out2" "$TMP/t4.stdout" "$TMP/t4.stderr"

# --- Test 5: both mocked secrets + ambient forbidden tokens => pass with env -i isolation ---
out3="$TMP/t5.json"
sum3="$TMP/t5.md"
gho3="$TMP/t5.out"
set +e
BWS_ACCESS_TOKEN="$SENTINEL_BWS" \
  OP_SERVICE_ACCOUNT_TOKEN="$SENTINEL_OP" \
  GH_TOKEN="ambient_gh_token_should_be_stripped" \
  GITHUB_TOKEN="ambient_github_token_should_be_stripped" \
  REPO_AUTOMATION_TOKEN="ambient_pat_should_be_stripped" \
  CLOUDFLARE_API_TOKEN="ambient_cf_should_be_stripped" \
  bash "$SCRIPT" \
  --repo developing-today/code \
  --curl-bin "$MOCK_DIR/bin/mock-curl" \
  --bws-bin "$MOCK_DIR/bin/mock-bws" \
  --op-bin "$MOCK_DIR/bin/mock-op" \
  --out-json "$out3" \
  --step-summary "$sum3" \
  --github-output "$gho3" \
  --now "2026-12-19T14:00:00Z" >"$TMP/t5.stdout" 2>"$TMP/t5.stderr"
rc=$?
set -e
if [[ "$rc" -eq 0 ]] && jq -e '.status == "pass" and .ok == true and .bws.ok == true and .bws.secret_count == 2 and .op.ok == true and .fleet_app.order == "app:developing-today" and .fleet_app.releases_read_ok == true and .fleet_app.secrets_boundary_denied == true' "$out3" >/dev/null; then
  ok "present mocked secrets => pass under clean-room env -i"
else
  bad "present mocked secrets test failed (rc=${rc}): stderr=$(cat "$TMP/t5.stderr") json=$(cat "$out3" 2>/dev/null || true)"
fi
assert_no_leaks "test5" "$out3" "$sum3" "$gho3" "$TMP/t5.stdout" "$TMP/t5.stderr"

# --- Test 6: tampered binary SHA-256 => exit 1 ---
out4="$TMP/t6.json"
set +e
BWS_ACCESS_TOKEN="$SENTINEL_BWS" OP_SERVICE_ACCOUNT_TOKEN="$SENTINEL_OP" \
  bash "$SCRIPT" \
  --repo developing-today/code \
  --curl-bin "$MOCK_DIR/bin/mock-curl-tamper" \
  --bws-bin "$MOCK_DIR/bin/mock-bws" \
  --op-bin "$MOCK_DIR/bin/mock-op" \
  --out-json "$out4" >"$TMP/t6.stdout" 2>"$TMP/t6.stderr"
rc=$?
set -e
if [[ "$rc" -eq 1 ]] && jq -e '.status == "fail" and .ok == false' "$out4" >/dev/null; then
  ok "tampered binary SHA-256 => exit 1"
else
  bad "tampered binary test expected exit 1, got ${rc}"
fi
assert_no_leaks "test6" "$out4" "$TMP/t6.stdout" "$TMP/t6.stderr"

# --- Test 7: tampered GitHub API asset.digest => exit 1 ---
out5="$TMP/t7.json"
set +e
BWS_ACCESS_TOKEN="$SENTINEL_BWS" OP_SERVICE_ACCOUNT_TOKEN="$SENTINEL_OP" \
  bash "$SCRIPT" \
  --repo developing-today/code \
  --curl-bin "$MOCK_DIR/bin/mock-curl-bad-digest" \
  --bws-bin "$MOCK_DIR/bin/mock-bws" \
  --op-bin "$MOCK_DIR/bin/mock-op" \
  --out-json "$out5" >"$TMP/t7.stdout" 2>"$TMP/t7.stderr"
rc=$?
set -e
if [[ "$rc" -eq 1 ]] && jq -e '.status == "fail" and .ok == false' "$out5" >/dev/null; then
  ok "tampered GitHub API digest => exit 1"
else
  bad "tampered API digest test expected exit 1, got ${rc}"
fi

# --- Test 8: least-privilege boundary violation (secrets API returns 200) => exit 1 ---
out6="$TMP/t8.json"
set +e
BWS_ACCESS_TOKEN="$SENTINEL_BWS" OP_SERVICE_ACCOUNT_TOKEN="$SENTINEL_OP" \
  bash "$SCRIPT" \
  --repo developing-today/code \
  --curl-bin "$MOCK_DIR/bin/mock-curl-boundary-bad" \
  --bws-bin "$MOCK_DIR/bin/mock-bws" \
  --op-bin "$MOCK_DIR/bin/mock-op" \
  --out-json "$out6" >"$TMP/t8.stdout" 2>"$TMP/t8.stderr"
rc=$?
set -e
if [[ "$rc" -eq 1 ]] && grep -q 'boundary violated' "$TMP/t8.stderr"; then
  ok "secrets boundary violation => exit 1"
else
  bad "secrets boundary violation test expected exit 1, got ${rc} (stderr=$(cat "$TMP/t8.stderr"))"
fi
assert_no_leaks "test8" "$out6" "$TMP/t8.stdout" "$TMP/t8.stderr"

printf '\nSummary: %d passed, %d failed\n' "$PASS" "$FAIL"
[[ "$FAIL" -eq 0 ]]
