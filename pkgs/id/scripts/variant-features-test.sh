#!/usr/bin/env bash
# Boundary tests for variant-features.sh profile-source validation.
set -euo pipefail

source_script="$(cd "$(dirname "$0")" && pwd)/variant-features.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/work/scripts" "$tmp/work/composition"
cp "$source_script" "$tmp/work/scripts/variant-features.sh"
script="$tmp/work/scripts/variant-features.sh"
profile="$tmp/work/composition/variants.toml"

check_out() { # expected, args...
  local expected="$1"; shift
  local got
  got="$(bash "$script" "$@")"
  if [[ $got != "$expected" ]]; then
    echo "expected '$expected', got '$got' (args: $*)" >&2
    exit 1
  fi
}
check_fail() { # label, args...
  local label="$1"; shift
  if bash "$script" "$@" >"$tmp/output" 2>&1; then
    echo "unexpected success: $label" >&2
    exit 1
  fi
  if grep -q "Traceback" "$tmp/output"; then
    cat "$tmp/output"
    echo "traceback leaked: $label" >&2
    exit 1
  fi
}

cat >"$profile" <<'TOML'
[variant.web]
features = ["web", "sandbox-exec", "ssh"]
[variant.lib]
features = ["sandbox-exec"]
[root]
default = ["sandbox-exec"]
TOML
check_out "web,sandbox-exec,ssh" web
check_out "web,ssh" web --minus-defaults
check_out "sandbox-exec" lib
check_fail "unknown variant" nope
check_fail "bad option" web --bogus

printf '[variant.web]\nfeatures = "serve"\n' >"$profile"
check_fail "string features" web
printf '[variant.web]\nfeatures = ["serve", 42]\n' >"$profile"
check_fail "non-string feature" web
printf '[variant.web]\nfeatures = ["a,b", "c d"]\n' >"$profile"
check_fail "comma/space feature" web
printf '[variant.web]\nfeatures = []\n' >"$profile"
check_fail "empty features" web
printf '[variant.web]\nfeatures = ["serve", "serve"]\n' >"$profile"
check_fail "duplicate features" web
printf 'variant = "web"\n' >"$profile"
check_fail "variant not a table" web
printf 'not toml [[[\n' >"$profile"
check_fail "malformed toml" web
printf '[variant.web]\nfeatures = ["web"]\n[root]\ndefault = "web"\n' >"$profile"
check_fail "string root default" web --minus-defaults

echo "variant-features-test: PASS"
