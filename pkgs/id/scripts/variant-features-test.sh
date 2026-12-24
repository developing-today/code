#!/usr/bin/env bash
# Boundary tests for variant-features.sh profile-source validation.
set -euo pipefail

source_script="$(cd "$(dirname "$0")" && pwd)/variant-features.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "variant-features-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/work/scripts" "$tmp/work/composition"
cp "$source_script" "$tmp/work/scripts/variant-features.sh"
script="$tmp/work/scripts/variant-features.sh"
profile="$tmp/work/composition/variants.toml"

check_out() { # expected, args...
  local expected="$1"
  shift
  local got
  got="$(bash "$script" "$@")"
  if [[ $got != "$expected" ]]; then
    echo "expected '$expected', got '$got' (args: $*)" >&2
    exit 1
  fi
}
check_fail() { # label, args...
  local label="$1"
  shift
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
# Unknown keys at every level (#23895): a typo'd key beside the real
# one must not be silently ignored.
printf '[variant.web]\nfeatures = ["web"]\nfeature = ["typo"]\n[root]\ndefault = ["web"]\n' >"$profile"
check_fail "unknown profile key" web
printf '[variant.web]\ndescription = "ok"\nfeatures = ["web"]\n[variant.lib]\nfeatures = ["x"]\nbogus = true\n[root]\ndefault = ["web"]\n' >"$profile"
check_fail "unknown key in unselected profile" web
printf '[variant.web]\nfeatures = ["web"]\n[root]\ndefault = ["web"]\ndefaults = ["typo"]\n' >"$profile"
check_fail "unknown root key" web
printf '[variant.web]\nfeatures = ["web"]\n[root]\ndefault = ["web"]\n[extra]\nanything = 1\n' >"$profile"
check_fail "unknown top-level table" web
printf '[variant.web]\ndescription = 42\nfeatures = ["web"]\n[root]\ndefault = ["web"]\n' >"$profile"
check_fail "non-string description" web
printf '[variant.web]\nfeatures = ["web"]\n[root]\ndefault = "web"\n' >"$profile"
check_fail "garbled root without minus-defaults" web
# The empty --minus-defaults output for lib is load-bearing (build.sh):
# it must keep succeeding with empty output.
cat >"$profile" <<'TOML'
[variant.web]
description = "web"
features = ["web", "sandbox-exec"]
[variant.lib]
description = "lib"
features = ["sandbox-exec"]
[root]
default = ["sandbox-exec"]
TOML
check_out "" lib --minus-defaults
check_out "web" web --minus-defaults
# A symlinked profile source certifies another tree's file.
mv "$profile" "$tmp/real-variants.toml"
ln -s "$tmp/real-variants.toml" "$profile"
check_fail "symlinked profile source" web
rm "$profile"
mv "$tmp/real-variants.toml" "$profile"
check_out "web,sandbox-exec" web

# Symlink anchor (#23949): invoking a symlinked copy must read the
# script tree's variants.toml, not the decoy tree's (absent here).
mkdir -p "$tmp/decoy/scripts"
ln -s "$script" "$tmp/decoy/scripts/variant-features.sh"
got="$(bash "$tmp/decoy/scripts/variant-features.sh" web)"
if [[ $got != "web,sandbox-exec" ]]; then
  echo "symlinked invocation must read the script tree profile, got '$got'" >&2
  exit 1
fi
echo "ok - symlinked invocation reads the script tree, not the decoy tree"

# Header contract (#24074): the documented caller pattern must name
# the empty --minus-defaults case and the non-empty guard, so the next
# caller does not copy `--features "$(...)"` unconditionally.
grep -q 'MAY BE EMPTY' "$source_script"
grep -q 'feature_flags' "$source_script"

# Empty mktemp output (#24252): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, never deriving
# root-anchored fixture paths from an empty tmp.
empty_mktemp_bin="$tmp/empty-mktemp-bin"
mkdir -p "$empty_mktemp_bin"
printf '#!/usr/bin/env bash\nexit 0\n' >"$empty_mktemp_bin/mktemp"
chmod +x "$empty_mktemp_bin/mktemp"
if PATH="$empty_mktemp_bin:$PATH" bash "$(dirname "$source_script")/variant-features-test.sh" \
  >"$tmp/empty-mktemp.out" 2>&1; then
  echo "FAIL: empty mktemp output unexpectedly succeeded" >&2
  exit 1
fi
if ! grep -q 'mktemp' "$tmp/empty-mktemp.out"; then
  cat "$tmp/empty-mktemp.out" >&2
  echo "FAIL: empty mktemp failure did not name mktemp" >&2
  exit 1
fi

echo "variant-features-test: PASS"
