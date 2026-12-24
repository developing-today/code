#!/usr/bin/env bash
# Self-test for prod-lines-check.sh: proves the guard passes a clean
# tree and fails on each violation shape (new over-limit file,
# grandfather growth, broken/empty scan). Runs inside the
# prod-lines-check just recipe, so CI continuously proves the guard
# fails, not just that it passes.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/prod-lines-check.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "prod-lines-check-test: mktemp -d failed" >&2
  exit 1
fi
out="$(mktemp)" || out=""
if [[ -z $out || ! -f $out ]]; then
  echo "prod-lines-check-test: mktemp failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp" "$out"' EXIT

# A small production file: 3 production lines + a test module.
write_small() {
  mkdir -p "$tmp/$1"
  {
    echo "pub fn f() {}"
    echo "pub fn g() {}"
    echo "pub fn h() {}"
    echo "#[cfg(test)]"
    echo "mod tests { }"
  } >"$tmp/$1/lib.rs"
}

reset_tree() {
  rm -rf "$tmp"
  mkdir -p "$tmp"
}

check_pass() {
  if ! PROD_LINES_ROOT="$tmp" PROD_LINES_LIMIT="$1" bash "$script" >"$out" 2>&1; then
    cat "$out"
    echo "unexpected failure: $2" >&2
    exit 1
  fi
}

check_fail() {
  if PROD_LINES_ROOT="$tmp" PROD_LINES_LIMIT="$1" bash "$script" >"$out" 2>&1; then
    echo "unexpected success: $2" >&2
    exit 1
  fi
  if ! grep -q "$3" "$out"; then
    cat "$out"
    echo "failure did not name '$3': $2" >&2
    exit 1
  fi
}

check_usage_fail() {
  local label="$1"
  shift
  local status=0
  if bash "$script" "$@" >"$out" 2>&1; then
    echo "unexpected success: $label" >&2
    exit 1
  else
    status=$?
  fi
  if [[ $status -ne 2 ]]; then
    cat "$out"
    echo "unexpected exit status $status (expected 2): $label" >&2
    exit 1
  fi
  if ! grep -q "unexpected argument" "$out"; then
    cat "$out"
    echo "missing unexpected-argument message: $label" >&2
    exit 1
  fi
}

# Extra positional arguments must be rejected before any scan work.
check_usage_fail 'extra positional argument' extra-arg-test

# Clean tree: one small file, integration tests, vendored code and the
# module-gated encryption, world-session and cli test modules are all out of
# scope and must not trip a limit of 3. Both the pre-split `src/...` layout
# and the post-split `crates/<crate>/src/...` layout are covered: the guard
# normalizes the crate prefix before matching (#10603).
reset_tree
write_small src
mkdir -p "$tmp/tests" "$tmp/vendor/dep" "$tmp/src/encryption" "$tmp/src/web" "$tmp/src/world_session"
mkdir -p "$tmp/crates/id-groups/src/encryption" "$tmp/crates/id-worlds/src/world_session" "$tmp/crates/id-cli/src/cli"
printf 'line1\nline2\nline3\nline4\n' >"$tmp/tests/big_integration.rs"
printf 'line1\nline2\nline3\nline4\n' >"$tmp/vendor/dep/big_vendor.rs"
printf 'line1\nline2\nline3\nline4\n' >"$tmp/src/encryption/tests.rs"
printf 'line1\nline2\nline3\nline4\n' >"$tmp/src/world_session/tests.rs"
printf 'line1\nline2\nline3\nline4\n' >"$tmp/crates/id-groups/src/encryption/tests.rs"
printf 'line1\nline2\nline3\nline4\n' >"$tmp/crates/id-worlds/src/world_session/tests.rs"
printf 'line1\nline2\nline3\nline4\n' >"$tmp/crates/id-cli/src/cli/tests.rs"
printf 'line1\nline2\nline3\n#[cfg(test)]\nmod tests { }\n' >"$tmp/src/web/markdown.rs"
check_pass 3 'clean tree passes'

# A test module gated with extra conditions (#[cfg(all(test, ...))],
# the world_compile.rs shape, #16632) is a test boundary too: lines
# after it are test code, not production. A production cfg gate
# (#[cfg(feature = ...)]) is NOT a boundary and keeps counting.
reset_tree
write_small src
printf 'pub fn a() {}\npub fn b() {}\npub fn c() {}\n#[cfg(all(test, feature = "sandbox"))]\nmod tests { }\nmod tests2 { }\nmod tests3 { }\n' >"$tmp/src/gated.rs"
check_pass 3 'cfg(all(test, ...)) module is a test boundary'
reset_tree
write_small src
printf 'pub fn a() {}\n#[cfg(feature = "sandbox")]\npub fn b() {}\npub fn c() {}\npub fn d() {}\n' >"$tmp/src/feature_gated.rs"
check_fail 3 'cfg(feature) attribute is not a test boundary' 'src/feature_gated.rs has 5 production lines (limit 3)'

# New over-limit production file fails and is named with its count — in the
# pre-split layout and under a crate.
reset_tree
write_small src
for i in 1 2 3 4 5; do echo "pub fn f$i() {}"; done >"$tmp/src/grown.rs"
check_fail 3 'new over-limit file fails' 'src/grown.rs has 5 production lines (limit 3)'
reset_tree
write_small crates/x/src
for i in 1 2 3 4 5; do echo "pub fn f$i() {}"; done >"$tmp/crates/x/src/grown.rs"
check_fail 3 'new over-limit crate file fails' 'crates/x/src/grown.rs has 5 production lines (limit 3)'

# A grandfathered crate file at its allowance passes; one line more fails,
# and the allowance is reported against the real crate path.
reset_tree
mkdir -p "$tmp/crates/id-directory/src"
awk 'BEGIN { for (i = 0; i < 2610; i++) print "x" }' >"$tmp/crates/id-directory/src/directory.rs"
check_pass 2500 'grandfather at allowance passes'
printf 'one more line\n' >>"$tmp/crates/id-directory/src/directory.rs"
check_fail 2500 'grandfather growth fails' 'grandfathered file grew: 2611 production lines (allowance 2610'

# A malformed limit must be refused, not silently disable the guard:
# a non-integer limit makes the -gt comparison error, which the elif
# treats as false, so every file used to pass (#23642).
reset_tree
write_small src
check_pass 003 'leading-zero limit is decimal'
for bad_limit in abc 10x -1 0 99999999999999999999999; do
  check_fail "$bad_limit" "malformed limit refused: $bad_limit" 'PROD_LINES_LIMIT must be a positive integer'
done

# Empty scan is a broken scan, not a pass.
reset_tree
mkdir -p "$tmp/empty"
if PROD_LINES_ROOT="$tmp/empty" bash "$script" >"$out" 2>&1; then
  echo "unexpected success: empty scan passed" >&2
  exit 1
fi

# Boundary (#23761): FIFO .rs refused by name, a symlinked src dir
# hiding .rs files refused, explicitly-empty seam env refused.
reset_tree
write_small src
mkfifo "$tmp/src/fifo.rs"
check_fail 2500 'FIFO .rs refused' 'src/fifo.rs is not a regular file'
reset_tree
write_small src
mkdir -p "$tmp/elsewhere"
printf 'pub fn hidden() {}\n' >"$tmp/elsewhere/hidden.rs"
ln -s "$tmp/elsewhere" "$tmp/src/linked"
check_fail 2500 'symlinked src dir refused' 'symlinked directory src/linked contains .rs files'
reset_tree
write_small src
if PROD_LINES_ROOT='' bash "$script" >"$out" 2>&1; then
  echo "unexpected success: empty PROD_LINES_ROOT defaulted" >&2
  exit 1
fi
grep -q 'PROD_LINES_ROOT must not be empty' "$out" || {
  cat "$out" >&2
  exit 1
}
if PROD_LINES_ROOT="$tmp" PROD_LINES_LIMIT='' bash "$script" >"$out" 2>&1; then
  echo "unexpected success: empty PROD_LINES_LIMIT defaulted" >&2
  exit 1
fi
grep -q 'PROD_LINES_LIMIT must not be empty' "$out" || {
  cat "$out" >&2
  exit 1
}
echo "pass: explicitly-empty seam env refused"

# Failed find (#23799): a find that errors mid-scan (unreadable subtree)
# must refuse, not pass on the partial listing. Stub find prints one
# real file then exits 1, for both the symlink and .rs listings.
reset_tree
write_small src
mkdir -p "$tmp/stubbin"
{
  echo '#!/bin/sh'
  echo "printf '%s\\0' \"$tmp/src/lib.rs\""
  echo 'echo "find: permission denied" >&2'
  echo 'exit 1'
} >"$tmp/stubbin/find"
chmod +x "$tmp/stubbin/find"
if PATH="$tmp/stubbin:$PATH" PROD_LINES_ROOT="$tmp" bash "$script" >"$out" 2>&1; then
  echo "unexpected success: failed find passed on a partial scan" >&2
  exit 1
fi
grep -q 'refusing to certify a partial scan' "$out" || {
  cat "$out" >&2
  exit 1
}
echo "pass: failed find refused, not a partial-scan pass"

# A Fleet checkout path must not hide production sources. Nested build
# outputs, even those under src, still do not count as production files.
reset_tree
write_small target/pkgs/id/src
write_small target/pkgs/id/src/target
PROD_LINES_ROOT="$tmp/target/pkgs/id" bash "$script" >"$out" 2>&1
grep -q '1 production files scanned' "$out" || {
  cat "$out" >&2
  exit 1
}
if PROD_LINES_ROOT="$tmp/target/pkgs/id" PROD_LINES_LIMIT=2 bash "$script" >"$out" 2>&1; then
  echo 'unexpected success under a target ancestor' >&2
  exit 1
fi
grep -Fq 'src/lib.rs has 3 production lines' "$out" || {
  cat "$out" >&2
  exit 1
}
echo 'pass: checkout ancestors do not hide production files'

# Symlink anchor (#23949): invoking a symlinked copy with no seam env
# must scan the script's own package tree (one small file), not the
# decoy tree (empty scan).
mkdir -p "$tmp/real/scripts" "$tmp/decoy/scripts"
cp "$script" "$tmp/real/scripts/prod-lines-check.sh"
printf 'pub fn f() {}\n' >"$tmp/real/lib.rs"
ln -s "$tmp/real/scripts/prod-lines-check.sh" "$tmp/decoy/scripts/prod-lines-check.sh"
if ! bash "$tmp/decoy/scripts/prod-lines-check.sh" >"$out" 2>&1; then
  cat "$out" >&2
  echo "symlinked invocation must scan the script tree" >&2
  exit 1
fi
echo "pass: symlinked invocation scans the script tree, not the decoy tree"

# Empty mktemp output (#24253): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, never deriving
# root-anchored fixture paths from an empty tmp.
empty_mktemp_bin="$tmp/empty-mktemp-bin"
mkdir -p "$empty_mktemp_bin"
printf '#!/usr/bin/env bash\nexit 0\n' >"$empty_mktemp_bin/mktemp"
chmod +x "$empty_mktemp_bin/mktemp"
if PATH="$empty_mktemp_bin:$PATH" bash "$(dirname "$script")/prod-lines-check-test.sh" \
  >"$tmp/empty-mktemp.out" 2>&1; then
  echo "FAIL: empty mktemp output unexpectedly succeeded" >&2
  exit 1
fi
if ! grep -q 'mktemp' "$tmp/empty-mktemp.out"; then
  cat "$tmp/empty-mktemp.out" >&2
  echo "FAIL: empty mktemp failure did not name mktemp" >&2
  exit 1
fi

echo "prod-lines-check tests passed"
