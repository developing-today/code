#!/usr/bin/env bash
# CORS policy check (#24281): dynamic CORS responses must rest on an
# exact Origin allowlist and always emit Vary: Origin; unvalidated
# Origin reflection, credentialed wildcards, and bare "null" Origin
# acceptance are forbidden.
#
# Usage: check-cors-policy.sh [ROOT]   (default: the repo root, i.e.
# the parent of this script's .github directory)
#
# Scope: production source files (Go, TS/TSX, JS/MJS/CJS, Rust) that
# set Access-Control-Allow-Origin. Documentation, tests, vendored or
# generated trees, and agent scratch are out of scope: the check
# governs middleware behaviour, not prose about it.
#
# Rules, per in-scope file:
#   R1 reflection — the header value is a variable/expression (the
#      request Origin echoed back, a configured origin, ...) and the
#      file carries no allowlist evidence (an Allows()/allowlist /
#      allowedOrigins check, an exact comparison of the Origin
#      against a literal origin string, or a literal origin as the
#      header value itself).
#   R2 Vary — the header value is dynamic (origin-dependent) and the
#      file never emits Vary: Origin, so a shared cache can serve one
#      origin's CORS answer to another.
#   R3 credentials — Access-Control-Allow-Credentials: true combined
#      with a wildcard, or with a dynamic value no allowlist vouches
#      for. Credentialed CORS behind an exact allowlist is the
#      standard pattern and passes.
#   R4 null origin — an Origin of "null" is accepted (compared equal)
#      in an Origin-handling file with no Sec-Fetch-Site guard;
#      "null" is sent by sandboxed frames and redirects and is not
#      an identity.
# A literal "Access-Control-Allow-Origin: *" on its own is a public
# response marker (public discovery documents, token-authority
# endpoints); it reflects nothing and is not flagged. Only the
# combinations above are defects.
set -uo pipefail

ROOT="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"
cd "$ROOT" || {
  echo "check-cors-policy: cannot cd to $ROOT" >&2
  exit 2
}

failures=0
checked=0

err() {
  printf '::error::%s: %s\n' "$1" "$2"
  failures=$((failures + 1))
}

null_comparison="(origin[[:space:]]*===?[[:space:]]*[\"']null[\"']|[\"']null[\"'][[:space:]]*===?[[:space:]]*[^[:space:]]*origin)"

# A bare return or throw on an opaque origin rejects it. Only recognize
# a direct disjunct of a simple JS guard, never an arbitrary expression.
# Keep looking for other uses in the same file.
has_null_acceptance() {
  case "$1" in
  *.js | *.mjs | *.cjs | *.ts | *.tsx) ;;
  *) return 0 ;;
  esac
  awk -v comparison="$null_comparison" '
    function rejects(line, next_line,    condition, n, terms, i) {
      if (line !~ /^[[:space:]]*if[[:space:]]*\(/) return 0
      if (line ~ /\)[[:space:]]*$/) line = line next_line
      if (line !~ /^[[:space:]]*if[[:space:]]*\([^()]*\)[[:space:]]*(return[[:space:]]*;?[[:space:]]*$|throw[[:space:]]+(new[[:space:]]+)?Error\(["\047][[:alnum:] .:-]+["\047]\);?[[:space:]]*$)/) return 0
      condition = line
      sub(/^[^(]*\(/, "", condition)
      sub(/\).*/, "", condition)
      gsub(/\?\./, ".", condition)
      if (condition ~ /[?&]/) return 0
      n = split(condition, terms, /\|\|/)
      for (i = 1; i <= n; i++) {
        if (terms[i] ~ /^[[:space:]]*[[:alnum:]_.]*origin[[:space:]]*===[[:space:]]*["\047]null["\047][[:space:]]*$/) return 1
      }
      return 0
    }
    tolower(prev) ~ comparison && !rejects(prev, $0) { unsafe = 1 }
    { prev = $0 }
    END { exit !(unsafe || (tolower(prev) ~ comparison && !rejects(prev, ""))) }
  ' "$1"
}

while IFS= read -r -d '' file; do
  # R4 is independent of the header: accepting an Origin of "null" as
  # an identity is a defect in any Origin-handling file.
  if grep -qiE "$null_comparison" "$file" &&
    ! grep -qi 'sec-fetch-site' "$file" &&
    has_null_acceptance "$file"; then
    err "$file" 'Origin "null" accepted without a Sec-Fetch-Site guard (R4)'
  fi

  grep -qi 'access-control-allow-origin' "$file" || continue
  checked=$((checked + 1))

  # Normalize the header lines (quotes stripped) so the value checks
  # do not depend on each language's quoting style.
  # Recognize a complete bracket assignment of a literal wildcard.
  # Keep concatenations and expressions dynamic. Feed the normalized
  # value to both the dynamic and credentialed-wildcard rules.
  acao_lines="$(grep -i 'access-control-allow-origin' "$file" |
    sed -E "s/\\][[:space:]]*=[[:space:]]*['\"]\\*['\"][[:space:]]*;?[[:space:]]*$/ : */" |
    tr -d "\"'")"

  # Dynamic = an Allow-Origin line whose value is neither the literal
  # wildcard nor a literal origin string (Go:
  # Set("Access-Control-Allow-Origin", origin); TS/JS object or
  # header-map entries: "access-control-allow-origin": origin).
  dynamic=0
  if printf '%s\n' "$acao_lines" |
    grep -qivE 'access-control-allow-origin[[:space:]]*[:,][[:space:]]*(\*|https?://)'; then
    dynamic=1
  fi
  wildcard=0
  if printf '%s\n' "$acao_lines" |
    grep -qiE 'access-control-allow-origin[[:space:]]*[:,][[:space:]]*\*'; then
    wildcard=1
  fi
  # Allowlist evidence: an allowlist check, an exact comparison of
  # the Origin against a literal origin, or a literal origin value.
  allowlisted=0
  if grep -qE 'Allows\(|allowlist|allow-list|allowedOrigins|ALLOWED_ORIGINS|allowed_origins' "$file" ||
    grep -qE "(===?|!==?)[[:space:]]*[\"']https?://" "$file" ||
    printf '%s\n' "$acao_lines" | grep -qiE 'access-control-allow-origin[[:space:]]*[:,][[:space:]]*https?://'; then
    allowlisted=1
  fi

  if [ "$dynamic" -eq 1 ]; then
    if [ "$allowlisted" -eq 0 ]; then
      err "$file" 'dynamic Access-Control-Allow-Origin without an exact Origin allowlist (R1: unvalidated Origin reflection)'
    fi
    if ! grep -i 'vary' "$file" | grep -qi 'origin'; then
      err "$file" 'dynamic Access-Control-Allow-Origin without Vary: Origin (R2: cacheable cross-origin answer)'
    fi
  fi

  creds="$(grep -i 'access-control-allow-credentials' "$file" |
    sed -E 's/\][[:space:]]*=[[:space:]]*/: /' | tr -d "\"'")"
  if printf '%s\n' "$creds" | grep -qiE 'access-control-allow-credentials[[:space:]]*[:,][[:space:]]*true' &&
    { [ "$wildcard" -eq 1 ] || { [ "$dynamic" -eq 1 ] && [ "$allowlisted" -eq 0 ]; }; }; then
    err "$file" 'Access-Control-Allow-Credentials: true combined with a wildcard or unallowlisted dynamic Allow-Origin (R3)'
  fi
done < <(find . -type f \( -name '*.go' -o -name '*.ts' -o -name '*.tsx' \
  -o -name '*.js' -o -name '*.mjs' -o -name '*.cjs' -o -name '*.rs' \) \
  -not -path './doc/*' -not -path './thoughts/*' -not -path './.agents/*' \
  -not -path '*/node_modules/*' -not -path './pkgs/fleet/rendered/*' \
  -not -path '*/docs/*' -not -path '*/test/*' -not -path '*/tests/*' \
  -not -name '*_test.go' -not -name '*.test.*' -print0)

echo "cors-policy: checked $checked file(s) setting Access-Control-Allow-Origin, $failures violation(s)"
if [ "$failures" -gt 0 ]; then
  echo 'cors-policy: FAILED'
  exit 1
fi
echo 'cors-policy: OK'
