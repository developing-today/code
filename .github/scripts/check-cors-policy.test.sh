#!/usr/bin/env bash
# Oracle: #24281 — dynamic CORS responses always emit Vary: Origin,
# never reflect unvalidated Origin headers or accept "null", and
# unauthenticated OPTIONS preflight stays allowed (preflight handling
# is part of the compliant fixtures, not something the check bans).
# Usage: check-cors-policy.test.sh (no arguments).
set -euo pipefail
[[ $# == 0 ]] || {
  echo 'No arguments accepted' >&2
  exit 2
}
BASE="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRIPT="$BASE/.github/scripts/check-cors-policy.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/src"

# The check passes on the current tree.
bash "$SCRIPT" "$BASE"

expect_pass() {
  if ! bash "$SCRIPT" "$TMP" >"$TMP/result" 2>&1; then
    echo "FAIL: $1 should pass"
    cat "$TMP/result"
    exit 1
  fi
}
expect_fail() {
  if bash "$SCRIPT" "$TMP" >"$TMP/result" 2>&1; then
    echo "FAIL: $1 should fail"
    exit 1
  fi
}

# Compliant: allow-listed origins only, Vary: Origin on the way out,
# unauthenticated preflight answered before the auth gates (mcpx form).
cat >"$TMP/src/a.go" <<'EOF'
package demo

func wrap(w ResponseWriter, r *Request) {
	origin := r.Header.Get("Origin")
	if origin == "" || !s.Origins.Allows(origin) {
		return
	}
	if r.Method == "OPTIONS" {
		h := w.Header()
		h.Set("Access-Control-Allow-Origin", origin)
		h.Add("Vary", "Origin")
		w.WriteHeader(204)
		return
	}
}
EOF
expect_pass 'allowlist + Vary + unauthenticated preflight'

# Compliant: exact comparison against one literal origin (console form).
cat >"$TMP/src/a.ts" <<'EOF'
const origin = req.headers.get("origin");
if (origin !== "https://example.com") return;
const headers = { "Access-Control-Allow-Origin": origin, Vary: "Origin" };
EOF
expect_pass 'exact literal origin comparison + Vary'
rm -f "$TMP/src/a.go" "$TMP/src/a.ts"

# Violation R1: the request Origin reflected with no allowlist.
cat >"$TMP/src/b.ts" <<'EOF'
const origin = req.headers.get("origin");
const headers = { "Access-Control-Allow-Origin": origin, Vary: "Origin" };
EOF
expect_fail 'reflected Origin without an allowlist (R1)'
rm -f "$TMP/src/b.ts"

# Violation R2: allowlist present but no Vary: Origin.
cat >"$TMP/src/c.go" <<'EOF'
package demo

func wrap(w ResponseWriter, r *Request) {
	origin := r.Header.Get("Origin")
	if !s.Origins.Allows(origin) {
		return
	}
	w.Header().Set("Access-Control-Allow-Origin", origin)
}
EOF
expect_fail 'dynamic Allow-Origin without Vary: Origin (R2)'
rm -f "$TMP/src/c.go"

# Violation R3: credentials combined with a wildcard.
cat >"$TMP/src/d.js" <<'EOF'
const CORS = {
  "access-control-allow-origin": "*",
  "access-control-allow-credentials": "true",
};
EOF
expect_fail 'credentialed wildcard (R3)'
rm -f "$TMP/src/d.js"

# Violation R4: Origin "null" accepted with no Sec-Fetch-Site guard.
cat >"$TMP/src/e.js" <<'EOF'
function sameOrigin(request) {
  const origin = request.headers.get("origin");
  return origin === "null";
}
EOF
expect_fail 'bare "null" Origin acceptance (R4)'
rm -f "$TMP/src/e.js"

# Compliant: "null" Origin accepted only behind a Sec-Fetch-Site
# same-origin guard (message-bridge form).
cat >"$TMP/src/f.js" <<'EOF'
function sameOriginPost(request, url) {
  const origin = request.headers.get("origin");
  if (origin === url.origin) return true;
  return (origin === null || origin === "null") &&
    request.headers.get("sec-fetch-site") === "same-origin";
}
EOF
expect_pass '"null" Origin behind a Sec-Fetch-Site guard'
rm -f "$TMP/src/f.js"

# Compliant: a literal public wildcard with no credentials (public
# discovery documents / token-authority endpoints reflect nothing).
cat >"$TMP/src/g.go" <<'EOF'
package demo

func jwks(w ResponseWriter) {
	w.Header().Set("Access-Control-Allow-Origin", "*")
}
EOF
expect_pass 'literal public wildcard, no credentials'
rm -f "$TMP/src/g.go"

# Bracket assignments use the same literal/dynamic and credentials rules.
cat >"$TMP/src/h.ts" <<'EOF'
headers["access-control-allow-origin"] = "*";
EOF
expect_pass 'literal wildcard in a header map'
echo 'headers["access-control-allow-credentials"] = "true";' >>"$TMP/src/h.ts"
expect_fail 'credentialed bracket wildcard (R3)'
cat >"$TMP/src/h.ts" <<'EOF'
headers["access-control-allow-origin"] = origin;
EOF
expect_fail 'unvalidated bracket reflection (R1)'
rm -f "$TMP/src/h.ts"

# An explicit rejection does not grant trust to an opaque origin.
cat >"$TMP/src/i.mjs" <<'EOF'
function handle(e) {
  if (!e.origin || e.origin === "null" || e.origin !== location.origin) return
}
function requireUrl(base) {
  if (base.protocol !== 'https:' || base.origin === 'null')
    throw Error('Invalid origin')
}
EOF
expect_pass 'reject opaque origins with return or throw'
echo 'function trusted(origin) { return origin === "null" }' >>"$TMP/src/i.mjs"
expect_fail 'a rejection cannot mask another acceptance (R4)'
cat >"$TMP/src/i.mjs" <<'EOF'
function trusted(origin) {
  if (origin === "null") return true
}
EOF
expect_fail 'positive return is still acceptance (R4)'
rm -f "$TMP/src/i.mjs"

echo 'check-cors-policy.test: all cases passed'
