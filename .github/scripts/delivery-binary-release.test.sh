#!/usr/bin/env bash
# Unit & contract tests for .github/scripts/delivery-binary-release.sh (#28192, #3352).
# Zero network calls: uses temporary git repos, artifacts, and stub fleet/gh binaries.
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$DIR/../.." && pwd)"
SCRIPT="$DIR/delivery-binary-release.sh"
UNITS_JSON="$REPO_ROOT/deploy/units.json"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

# Build temp git repo with origin/main and commits C1, side S1.
mkdir -p "$TMP/origin.git" "$TMP/work"
git init --bare -b main "$TMP/origin.git" >/dev/null
git init -b main "$TMP/work" >/dev/null
git -C "$TMP/work" config user.email "test@example.invalid"
git -C "$TMP/work" config user.name "Test"
git -C "$TMP/work" remote add origin "$TMP/origin.git"
echo "v1" >"$TMP/work/f"
git -C "$TMP/work" add f
git -C "$TMP/work" commit -m "c1" >/dev/null
C1="$(git -C "$TMP/work" rev-parse HEAD)"
git -C "$TMP/work" push -u origin main >/dev/null 2>&1
git -C "$TMP/work" checkout -qb feat/side "$C1"
echo "side" >"$TMP/work/f"
git -C "$TMP/work" add f
git -C "$TMP/work" commit -m "side" >/dev/null
S1="$(git -C "$TMP/work" rev-parse HEAD)"
git -C "$TMP/work" checkout -q main
git -C "$TMP/work" fetch -q origin

# Real artifact + .sha256 sidecar.
ART="$TMP/mcpx-linux-amd64"
printf 'hello-mcpx-binary-bytes\n' >"$ART"
ART_HEX="$(sha256sum "$ART" | awk '{print $1}')"
ART_DIGEST="sha256:${ART_HEX}"
SHA_FILE="$TMP/mcpx-linux-amd64.sha256"
printf '%s  mcpx-linux-amd64\n' "$ART_HEX" >"$SHA_FILE"

BAD_SHA_FILE="$TMP/bad.sha256"
printf '0000000000000000000000000000000000000000000000000000000000000000  mcpx-linux-amd64\n' >"$BAD_SHA_FILE"

MULTI_SHA_FILE="$TMP/multi.sha256"
printf '%s  a\n%s  b\n' "$ART_HEX" "$ART_HEX" >"$MULTI_SHA_FILE"

ln -s "$ART" "$TMP/art-link"

CALL_LOG="$TMP/calls.log"
GH_STATE="$TMP/gh-release.json"

cat >"$TMP/stub-fleet" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "fleet \$*" >>"$CALL_LOG"
unit=""
sha=""
verb="\$1"
shift
while ((\$#)); do
  case "\$1" in
    --unit) unit="\$2"; shift 2 ;;
    --sha) sha="\$2"; shift 2 ;;
    *) shift ;;
  esac
done
if [[ \$verb == pre-release ]]; then
  cat <<JSON
{
  "schema": "fleet-release-result/v1",
  "noop": false,
  "dry_run": false,
  "kind": "unit-release",
  "sha": "\${sha}",
  "repo_tag": null,
  "unit_tags": {},
  "prerelease_tags": {"\${unit}": "\${unit}/v0.1.0-dev.1+\${sha:0:7}"},
  "skipped_unchanged": [],
  "already_released": {},
  "release_urls": {},
  "ledger_tip": "deadbeef",
  "attempts": 1,
  "tags_landed": true,
  "github_converged": true
}
JSON
else
  cat <<JSON
{
  "schema": "fleet-release-result/v1",
  "noop": false,
  "dry_run": false,
  "kind": "unit-release",
  "sha": "\${sha}",
  "repo_tag": null,
  "unit_tags": {"\${unit}": "\${unit}/v0.1.0"},
  "prerelease_tags": {},
  "skipped_unchanged": [],
  "already_released": {},
  "release_urls": {},
  "ledger_tip": "deadbeef",
  "attempts": 1,
  "tags_landed": true,
  "github_converged": true
}
JSON
fi
EOF
chmod +x "$TMP/stub-fleet"

cat >"$TMP/stub-gh" <<EOF
#!/usr/bin/env bash
set -euo pipefail
echo "gh \$*" >>"$CALL_LOG"
if [[ \$1 == api ]]; then
  if [[ -f "$GH_STATE" ]]; then
    cat "$GH_STATE"
    exit 0
  fi
  exit 1
fi
if [[ \$1 == release && \$2 == create ]]; then
  echo '{"assets":[]}' >"$GH_STATE"
  exit 0
fi
if [[ \$1 == release && \$2 == upload ]]; then
  dig="\${MOCK_UPLOAD_API_DIGEST:-$ART_DIGEST}"
  cat >"$GH_STATE" <<JSON
{"assets":[
  {"name":"mcpx-linux-amd64","digest":"\${dig}"},
  {"name":"mcpx-linux-amd64.sha256","digest":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}
]}
JSON
  exit 0
fi
exit 1
EOF
chmod +x "$TMP/stub-gh"

base_args=(
  --unit mcpx
  --sha "$C1"
  --artifact-file "$ART"
  --sha256-file "$SHA_FILE"
  --units-json "$UNITS_JSON"
  --repo "developing-today/code"
  --repo-dir "$TMP/work"
  --fleet-bin "$TMP/stub-fleet"
  --gh-bin "$TMP/stub-gh"
  --now "2026-12-19T15:00:00Z"
)

expect_exit() {
  local expected="$1" desc="$2"
  shift 2
  local rc=0
  "$@" >"$TMP/last.out" 2>"$TMP/last.err" || rc=$?
  if [[ $rc -ne $expected ]]; then
    echo "STDOUT:"
    cat "$TMP/last.out" >&2
    echo "STDERR:"
    cat "$TMP/last.err" >&2
    fail "$desc: expected exit $expected, got $rc"
  fi
}

# 1. Strict #3352 arg rejection.
rm -f "$CALL_LOG"
expect_exit 2 "unknown flag" bash "$SCRIPT" "${base_args[@]}" --nope
expect_exit 2 "--opt=value syntax" bash "$SCRIPT" --unit=mcpx --sha "$C1" --artifact-file "$ART" --sha256-file "$SHA_FILE"
expect_exit 2 "duplicate flag" bash "$SCRIPT" "${base_args[@]}" --unit mcpx
expect_exit 2 "empty value" bash "$SCRIPT" "${base_args[@]}" --actor ""
expect_exit 2 "missing value" bash "$SCRIPT" "${base_args[@]}" --batch
expect_exit 2 "stray positional" bash "$SCRIPT" "${base_args[@]}" extra
expect_exit 2 "symlink artifact refused" bash "$SCRIPT" \
  --unit mcpx --sha "$C1" --artifact-file "$TMP/art-link" --sha256-file "$SHA_FILE" \
  --units-json "$UNITS_JSON" --dry-run
expect_exit 2 "no-latest with prerelease" bash "$SCRIPT" "${base_args[@]}" --channel prerelease --no-latest
expect_exit 2 "missing --repo without --no-github/--dry-run" bash "$SCRIPT" \
  --unit mcpx --sha "$C1" --artifact-file "$ART" --sha256-file "$SHA_FILE" \
  --units-json "$UNITS_JSON" --repo-dir "$TMP/work"
[[ ! -e $CALL_LOG ]] || fail "stub invoked during usage errors"

# 2. Digest mismatch against sidecar refused (exit 3).
expect_exit 3 "sidecar digest mismatch" bash "$SCRIPT" \
  --unit mcpx --sha "$C1" --artifact-file "$ART" --sha256-file "$BAD_SHA_FILE" \
  --units-json "$UNITS_JSON" --repo "developing-today/code" --repo-dir "$TMP/work" \
  --fleet-bin "$TMP/stub-fleet" --gh-bin "$TMP/stub-gh"
grep -q '"digest-mismatch"' "$TMP/last.out" || fail "expected digest-mismatch"
[[ ! -e $CALL_LOG ]] || fail "stub invoked on digest mismatch"

# 3. Digest mismatch against --expected-sha256 refused (exit 3).
expect_exit 3 "expected-sha256 mismatch" bash "$SCRIPT" "${base_args[@]}" \
  --expected-sha256 "1111111111111111111111111111111111111111111111111111111111111111"
grep -q '"digest-mismatch"' "$TMP/last.out" || fail "expected digest-mismatch"
[[ ! -e $CALL_LOG ]] || fail "stub invoked on expected-sha256 mismatch"

# 4. Malformed multi-line .sha256 sidecar refused (exit 3).
expect_exit 3 "multi-line sidecar" bash "$SCRIPT" \
  --unit mcpx --sha "$C1" --artifact-file "$ART" --sha256-file "$MULTI_SHA_FILE" \
  --units-json "$UNITS_JSON" --dry-run
grep -q '"digest-mismatch"' "$TMP/last.out" || fail "expected digest-mismatch for multi-line sidecar"

# 5. Production guard refuses non-main ref and unreachable commit.
expect_exit 3 "non-main ref" bash "$SCRIPT" "${base_args[@]}" --ref feat/side
grep -q '"not-on-main"' "$TMP/last.out" || fail "expected not-on-main"
expect_exit 3 "unreachable commit" bash "$SCRIPT" \
  --unit mcpx --sha "$S1" --artifact-file "$ART" --sha256-file "$SHA_FILE" \
  --units-json "$UNITS_JSON" --repo "developing-today/code" --repo-dir "$TMP/work" \
  --fleet-bin "$TMP/stub-fleet" --gh-bin "$TMP/stub-gh"
grep -q '"not-on-main"' "$TMP/last.out" || fail "expected not-on-main for side commit"
[[ ! -e $CALL_LOG ]] || fail "stub invoked on production guard refusal"

# 6. --dry-run validates locally without calling fleet/gh.
rm -f "$CALL_LOG"
expect_exit 0 "dry-run" bash "$SCRIPT" "${base_args[@]}" --dry-run
grep -q '"status": "dry-run"' "$TMP/last.out" || fail "expected dry-run"
grep -q '"install_performed": false' "$TMP/last.out" || fail "expected install_performed false"
[[ ! -e $CALL_LOG ]] || fail "dry-run must not call fleet or gh"

# 7. Happy path: release-asset + live_verify=null + create release + upload + verify API digest.
rm -f "$CALL_LOG" "$GH_STATE"
expect_exit 0 "happy path upload" bash "$SCRIPT" "${base_args[@]}" \
  --evidence-out "$TMP/ev.json" --github-output "$TMP/gh.out"
grep -q '"status": "ok"' "$TMP/last.out" || fail "expected ok"
grep -q '"upload_action": "uploaded"' "$TMP/last.out" || fail "expected upload_action uploaded"
grep -q '"install_performed": false' "$TMP/last.out" || fail "expected install_performed false"
python3 - "$TMP/ev.json" "$ART_DIGEST" "$C1" <<'PY'
import json, sys
ev = json.load(open(sys.argv[1]))
assert ev["schema"] == "fleet-release-evidence/v1"
assert ev["destination"]["class"] == "release-asset"
assert ev["live_verify"] is None
assert ev["artifact_digest"] == sys.argv[2]
assert ev["sha"] == sys.argv[3]
PY
grep -q 'gh release create mcpx/v0.1.0' "$CALL_LOG" || fail "expected gh release create"
grep -q 'gh release upload mcpx/v0.1.0' "$CALL_LOG" || fail "expected gh release upload"
grep -q '^tag=mcpx/v0.1.0$' "$TMP/gh.out" || fail "missing tag in github-output"

# 8. Idempotent re-run skips upload when matching asset + sidecar already exist.
rm -f "$CALL_LOG"
expect_exit 0 "idempotent already-present" bash "$SCRIPT" "${base_args[@]}"
grep -q '"upload_action": "already-present"' "$TMP/last.out" || fail "expected already-present"
if grep -q 'gh release upload' "$CALL_LOG"; then
  fail "must not re-upload identical asset"
fi

# 9. Clobber refusal when existing release tag carries a DIFFERENT digest (exit 3).
rm -f "$CALL_LOG"
cat >"$GH_STATE" <<'JSON'
{"assets":[
  {"name":"mcpx-linux-amd64","digest":"sha256:9999999999999999999999999999999999999999999999999999999999999999"}
]}
JSON
expect_exit 3 "refuse clobber on digest conflict" bash "$SCRIPT" "${base_args[@]}"
grep -q '"asset-digest-conflict"' "$TMP/last.out" || fail "expected asset-digest-conflict"
if grep -q 'gh release upload' "$CALL_LOG"; then
  fail "must never clobber existing asset with different digest"
fi

# 10. Post-upload API digest mismatch fails visibly (exit 1).
rm -f "$CALL_LOG" "$GH_STATE"
MOCK_UPLOAD_API_DIGEST="sha256:8888888888888888888888888888888888888888888888888888888888888888" \
  expect_exit 1 "post-upload digest mismatch" bash "$SCRIPT" "${base_args[@]}"

# 11. Prerelease channel invokes `fleet pre-release` and passes `--prerelease` to `gh release create`.
rm -f "$CALL_LOG" "$GH_STATE"
expect_exit 0 "prerelease channel" bash "$SCRIPT" \
  --unit mcpx --sha "$S1" --artifact-file "$ART" --sha256-file "$SHA_FILE" \
  --channel prerelease --ref feat/side \
  --units-json "$UNITS_JSON" --repo "developing-today/code" --repo-dir "$TMP/work" \
  --fleet-bin "$TMP/stub-fleet" --gh-bin "$TMP/stub-gh"
grep -q '^fleet pre-release ' "$CALL_LOG" || fail "expected fleet pre-release"
grep -q 'gh release create .*--prerelease' "$CALL_LOG" || fail "expected --prerelease flag on gh release create"

echo "delivery-binary-release tests passed (11 cases)"
