#!/usr/bin/env bash
set -euo pipefail

source_script="$(cd "$(dirname "$0")" && pwd)/just-recipes-check.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "just-recipes-check-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/work/scripts" "$tmp/elsewhere"
# Run a copy of the script inside the fixture tree (the build-sh-test.sh
# pattern): the script anchors to its own location (#6957), so the
# copy's tree is the fixture, not the real pkgs/id.
cp "$source_script" "$tmp/work/scripts/just-recipes-check.sh"
script="$tmp/work/scripts/just-recipes-check.sh"
printf '#!%s\n' "$(command -v bash)" >"$tmp/bin/just"
cat >>"$tmp/bin/just" <<'EOF'
cat "$FRESH"
EOF
chmod +x "$tmp/bin/just"
export PATH="$tmp/bin:$PATH" FRESH="$tmp/fresh.json"
cd "$tmp/work"
cat >just-recipes.json <<'EOF'
{"source":"old", "recipes":{"run":{"doc":"run", "private":false, "parameters":[{"name":"arg", "kind":"singular", "default":null, "export":false, "flag":false}], "dependencies":[{"recipe":"dep", "arguments":[["string", "a"]], "star":null}], "body":[["old"]]}}, "aliases":{"r":{"target":"run"}}}
EOF
cp just-recipes.json "$FRESH"
cp just-recipes.json "$tmp/pristine.json"
check_pass() { if ! bash "$script" >"$tmp/output" 2>&1; then
  cat "$tmp/output"
  exit 1
fi; }
check_fail() { if bash "$script" >"$tmp/output" 2>&1; then
  echo "unexpected success: $1" >&2
  exit 1
fi; }
check_usage_fail() {
  local label="$1"
  shift
  local status=0
  if bash "$script" "$@" >"$tmp/output" 2>&1; then
    echo "unexpected success: $label" >&2
    exit 1
  else
    status=$?
  fi
  if [[ $status -ne 2 ]]; then
    cat "$tmp/output"
    echo "unexpected exit status $status (expected 2): $label" >&2
    exit 1
  fi
  if ! grep -q "unexpected argument" "$tmp/output"; then
    cat "$tmp/output"
    echo "missing unexpected-argument message: $label" >&2
    exit 1
  fi
}
change() { jq "$1" just-recipes.json >"$FRESH"; }

check_pass
check_usage_fail 'extra positional argument' extra-arg-test
change '.source = "new" | .recipes.run.body = [["new"]]'
check_pass
change '.recipes.run.parameters[0].export = true'
check_fail 'parameter export'
change '.recipes.run.parameters[0].flag = true'
check_fail 'parameter flag'
change '.recipes.run.dependencies[0].arguments[0][1] = "b"'
check_fail 'dependency argument'
change '.recipes.run.dependencies[0].star = true'
check_fail 'dependency star'
change '.aliases.r.target = "dep"'
check_fail 'alias target'
printf '{' >"$FRESH"
check_fail 'invalid fresh JSON'
cp just-recipes.json "$FRESH"
printf '{' >just-recipes.json
check_fail 'invalid committed JSON'

# Regression (#6957): the verdict must follow the script's own tree,
# not the caller's CWD. Restore the pristine in-sync fixture, then
# invoke from a foreign directory holding a decoy just-recipes.json
# whose doc differs from the fresh dump: a CWD-relative check would
# fail here; the anchored check passes on the fixture.
cp "$tmp/pristine.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
jq '.recipes.run.doc = "decoy"' just-recipes.json >"$tmp/elsewhere/just-recipes.json"
if ! (cd "$tmp/elsewhere" && bash "$script" >"$tmp/output" 2>&1); then
  cat "$tmp/output"
  echo "unexpected failure: foreign-CWD in-sync fixture" >&2
  exit 1
fi
# The dangerous direction: drift the fixture and give the CWD a decoy
# that matches the fresh dump — a CWD-relative check would certify
# the drifted file; the anchored check must still fail.
jq '.recipes.run.doc = "drifted"' just-recipes.json >"$tmp/drift.json"
mv "$tmp/drift.json" just-recipes.json
cp "$tmp/pristine.json" "$tmp/elsewhere/just-recipes.json"
if (cd "$tmp/elsewhere" && bash "$script" >"$tmp/output" 2>&1); then
  echo "unexpected success: foreign-CWD drifted fixture with matching decoy" >&2
  exit 1
fi
# Boundary regressions (#23824): vacuous empty set, duplicate keys,
# and a FIFO committed registry must all fail closed.
cp "$tmp/pristine.json" just-recipes.json
printf '{"recipes":{},"aliases":{}}' >just-recipes.json
cp just-recipes.json "$FRESH"
check_fail 'vacuous empty recipe set'
printf '{"recipes":{"run":{"doc":"evil","parameters":[],"dependencies":[],"private":false}},"recipes":{},"aliases":{}}' >just-recipes.json
printf '{"recipes":{},"aliases":{}}' >"$FRESH"
check_fail 'duplicate recipes key last-wins'
rm just-recipes.json
mkfifo just-recipes.json
if timeout 5 bash "$script" >"$tmp/output" 2>&1; then
  echo 'unexpected success: FIFO just-recipes.json' >&2
  exit 1
fi
rm just-recipes.json
cp "$tmp/pristine.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
check_pass
# Regression (#23893): the fresh dump gets the same duplicate-key /
# single-document validation as the committed side. A fresh dump whose
# second "recipes" object last-wins to the committed projection, or
# with a trailing second JSON value, must fail closed — jq alone
# projects both without error.
# Build a duplicate-key dump: evil first object, pristine second.
python3 -I - "$tmp/pristine.json" "$FRESH" <<'PY'
import sys
pristine = open(sys.argv[1]).read().strip()
assert pristine.startswith("{")
with open(sys.argv[2], "w") as fh:
    fh.write('{"recipes":{},"aliases":{},' + pristine[1:])
PY
check_fail 'duplicate keys in fresh dump'
cat "$tmp/pristine.json" >"$FRESH"
printf '{"recipes":{},"aliases":{}}\n' >>"$FRESH"
check_fail 'multiple JSON values in fresh dump'
cp "$tmp/pristine.json" "$FRESH"
check_pass
# Regression (#23923): wrong-typed projected fields must fail closed
# even when both sides carry identical garbage (the projection would
# otherwise compare equal and certify), and on either side alone.
printf '{"recipes":{"build":{"doc":123,"parameters":"nope","dependencies":{"x":1},"private":"yes"}},"aliases":{"b":{"target":42}}}' >just-recipes.json
cp just-recipes.json "$FRESH"
check_fail 'equal wrong-typed garbage on both sides'
cp "$tmp/pristine.json" "$FRESH"
check_fail 'wrong-typed garbage committed side'
cp "$tmp/pristine.json" just-recipes.json
printf '{"recipes":{"run":{"doc":"run","parameters":[],"dependencies":[{"recipe":7}],"private":false}},"aliases":{}}' >"$FRESH"
check_fail 'wrong-typed dependency recipe fresh side'
printf '{"recipes":{"run":{}},"aliases":{}}' >just-recipes.json
cp just-recipes.json "$FRESH"
check_fail 'recipe missing projected fields on both sides'
cp "$tmp/pristine.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
# Regression (#23921): invoked through a symlink in a decoy tree, the
# check must certify the script's own tree, not the symlink's.
cp "$tmp/pristine.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
mkdir -p "$tmp/elsewhere/scripts"
ln -sf "$script" "$tmp/elsewhere/scripts/just-recipes-check.sh"
jq '.recipes.run.doc = "decoy"' just-recipes.json >"$tmp/elsewhere/just-recipes.json"
if ! bash "$tmp/elsewhere/scripts/just-recipes-check.sh" >"$tmp/output" 2>&1; then
  cat "$tmp/output"
  echo "unexpected failure: symlinked invocation, in-sync own tree, decoy symlink tree" >&2
  exit 1
fi
jq '.recipes.run.doc = "drifted"' just-recipes.json >"$tmp/drift.json"
mv "$tmp/drift.json" just-recipes.json
cp "$tmp/pristine.json" "$tmp/elsewhere/just-recipes.json"
if bash "$tmp/elsewhere/scripts/just-recipes-check.sh" >"$tmp/output" 2>&1; then
  echo "unexpected success: symlinked invocation certified decoy over drifted own tree" >&2
  exit 1
fi
cp "$tmp/pristine.json" just-recipes.json
check_pass
# Empty mktemp output (#24252): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, never deriving
# root-anchored fixture paths from an empty tmp.
empty_mktemp_bin="$tmp/empty-mktemp-bin"
mkdir -p "$empty_mktemp_bin"
printf '#!/usr/bin/env bash\nexit 0\n' >"$empty_mktemp_bin/mktemp"
chmod +x "$empty_mktemp_bin/mktemp"
if PATH="$empty_mktemp_bin:$PATH" bash "$(dirname "$source_script")/just-recipes-check-test.sh" \
  >"$tmp/empty-mktemp.out" 2>&1; then
  echo "FAIL: empty mktemp output unexpectedly succeeded" >&2
  exit 1
fi
if ! grep -q 'mktemp' "$tmp/empty-mktemp.out"; then
  cat "$tmp/empty-mktemp.out" >&2
  echo "FAIL: empty mktemp failure did not name mktemp" >&2
  exit 1
fi

echo 'just-recipes-check tests passed' 
