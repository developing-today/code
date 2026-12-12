#!/usr/bin/env bash
set -euo pipefail

source_script="$(cd "$(dirname "$0")" && pwd)/just-recipes-root-check.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/work/scripts" "$tmp/elsewhere"
cp "$source_script" "$tmp/work/scripts/just-recipes-root-check.sh"
script="$tmp/work/scripts/just-recipes-root-check.sh"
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

cp "$tmp/pristine.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
printf '{"recipes":{},"aliases":{}}' >just-recipes.json
printf '{"recipes":{},"aliases":{}}' >"$FRESH"
check_fail 'both sides empty (#23811)'
cp "$tmp/pristine.json" just-recipes.json
printf '{"recipes":{},"aliases":{}}' >"$FRESH"
check_fail 'fresh side empty (#23811)'
printf '{"recipes":{},"aliases":{}}' >just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
check_fail 'committed side empty (#23811)'
cp "$tmp/pristine.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
jq '.recipes.run.doc = "decoy"' just-recipes.json >"$tmp/elsewhere/just-recipes.json"
if ! (cd "$tmp/elsewhere" && bash "$script" >"$tmp/output" 2>&1); then
  cat "$tmp/output"
  echo "unexpected failure: foreign-CWD in-sync fixture" >&2
  exit 1
fi
jq '.recipes.run.doc = "drifted"' just-recipes.json >"$tmp/drift.json"
mv "$tmp/drift.json" just-recipes.json
cp "$tmp/pristine.json" "$tmp/elsewhere/just-recipes.json"
if (cd "$tmp/elsewhere" && bash "$script" >"$tmp/output" 2>&1); then
  echo "unexpected success: foreign-CWD drifted fixture with matching decoy" >&2
  exit 1
fi
# #23804: vacuous / misshapen / FIFO committed file must fail by name.
cp "$tmp/pristine.json" just-recipes.json
printf '{"recipes":{},"aliases":{}}\n' >just-recipes.json
printf '{"recipes":{},"aliases":{}}\n' >"$FRESH"
check_fail 'vacuous empty recipes both sides'
printf '{}\n' >just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
check_fail 'misshapen committed JSON (no recipes object)'
rm just-recipes.json
mkfifo just-recipes.json
if timeout 5 bash "$script" >"$tmp/output" 2>&1; then
  echo "unexpected success: FIFO just-recipes.json" >&2
  exit 1
fi
grep -q 'not a regular file' "$tmp/output"
rm just-recipes.json
cp "$tmp/pristine.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
check_pass
# #24009: symlink-decoy regression. A symlinked checker must certify
# its real tree, not a decoy just-recipes.json beside the link.
mkdir -p "$tmp/decoy/scripts"
ln -s "$script" "$tmp/decoy/scripts/just-recipes-root-check.sh"
cp "$tmp/pristine.json" "$tmp/decoy/just-recipes.json"
cp "$tmp/pristine.json" "$FRESH"
jq '.recipes.run.doc = "drifted"' "$tmp/pristine.json" >just-recipes.json
if bash "$tmp/decoy/scripts/just-recipes-root-check.sh" >"$tmp/output" 2>&1; then
  echo "unexpected success: symlinked checker certified decoy tree (#24009)" >&2
  exit 1
fi
cp "$tmp/pristine.json" just-recipes.json
jq '.recipes.run.doc = "decoy-drift"' "$tmp/pristine.json" >"$tmp/decoy/just-recipes.json"
if ! bash "$tmp/decoy/scripts/just-recipes-root-check.sh" >"$tmp/output" 2>&1; then
  cat "$tmp/output"
  echo "unexpected failure: symlinked checker with in-sync real tree (#24009)" >&2
  exit 1
fi
# #24018: equal wrong-typed garbage on both sides must not certify
# (the projection copies these fields verbatim), duplicate keys must
# not last-win, and a wrong-typed fresh side fails by name.
printf '{"recipes":{"x":{"doc":123,"parameters":"nope","dependencies":42,"private":"yes"}},"aliases":{"y":{"target":7}}}\n' >just-recipes.json
cp just-recipes.json "$FRESH"
check_fail 'equal wrong-typed garbage both sides (#24018)'
printf '{"recipes":{"x":{"doc":null,"parameters":[],"dependencies":[]}},"recipes":{"x":{"doc":null,"parameters":[],"dependencies":[]}},"aliases":{}}\n' >just-recipes.json
cp just-recipes.json "$FRESH"
check_fail 'duplicate recipes key both sides (#24018)'
cp "$tmp/pristine.json" just-recipes.json
jq '.recipes.run.private = "yes"' just-recipes.json >"$FRESH"
check_fail 'wrong-typed private on fresh side (#24018)'
printf '{"recipes":{"x":"not-an-object"},"aliases":{}}\n' >just-recipes.json
cp just-recipes.json "$FRESH"
check_fail 'recipe value not an object (#24018)'
cp "$tmp/pristine.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
check_pass
# #24072: symlinked committed file certifying another tree's copy must
# fail even when content matches; failing mktemp must fail by name.
cp "$tmp/pristine.json" "$tmp/outside.json"
rm just-recipes.json
ln -s "$tmp/outside.json" just-recipes.json
cp "$tmp/pristine.json" "$FRESH"
check_fail 'symlinked committed just-recipes.json (#24072)'
grep -q 'not a regular file' "$tmp/output"
rm just-recipes.json
cp "$tmp/pristine.json" just-recipes.json
mkdir -p "$tmp/badbin"
printf '#!/bin/sh\nexit 1\n' >"$tmp/badbin/mktemp"
chmod +x "$tmp/badbin/mktemp"
if PATH="$tmp/badbin:$PATH" bash "$script" >"$tmp/output" 2>&1; then
  echo "unexpected success: failing mktemp (#24072)" >&2
  exit 1
fi
grep -q 'mktemp -d failed' "$tmp/output"
check_pass

echo 'just-recipes-root-check tests passed'
