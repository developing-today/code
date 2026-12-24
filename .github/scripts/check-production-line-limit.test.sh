#!/usr/bin/env bash
# Contract tests for check-production-line-limit.sh (#1411): the guard
# passes on a compliant tree (grandfathered file aside), fails naming
# the offender on a violating tree, and does not count test code.
set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/check-production-line-limit.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

gen() { # gen <path> <production-lines> [test-lines]
  local path="$1" prod="$2" test_lines="${3:-0}"
  mkdir -p "$(dirname "$path")"
  {
    for i in $(seq 1 "$prod"); do echo "fn f$i() {}"; done
    if [ "$test_lines" -gt 0 ]; then
      echo "#[cfg(test)]"
      echo "mod tests {"
      for i in $(seq 1 "$test_lines"); do echo "fn t$i() {}"; done
      echo "}"
    fi
  } >"$path"
}

# Compliant tree: under-limit file + a file whose PRODUCTION part is
# under the limit even though the file is long (test module appended).
mkdir -p "$TMP/ok/pkgs/id/src/web"
gen "$TMP/ok/pkgs/id/src/small.rs" 100
gen "$TMP/ok/pkgs/id/src/long_with_tests.rs" 100 5000
gen "$TMP/ok/pkgs/id/src/boards.rs" 3000
# Grandfathered files pass with a warning naming their split issue:
# the fixture below gens a 3000-line file at a grandfathered path
# (pkgs/id/src/boards.rs, #8891) and greps for its GRANDFATHERED line.
bash "$SCRIPT" "$TMP/ok" >"$TMP/ok.out"
grep -q "production-line-guard: OK" "$TMP/ok.out"
echo "pass: compliant tree passes"
grep -q "GRANDFATHERED pkgs/id/src/boards.rs: 3000 production lines (limit 2500) - split tracked by #8891" "$TMP/ok.out"
echo "pass: grandfathered file passes with a warning naming its split issue"

# A grandfathered file that MOVED keeps its exemption only when the
# key names its current path (#8894). The fixture takes its key from
# the script's own list, the deepest path still grandfathered, so it
# survives splits: fixtures pinned to directory.rs (#8591), then to
# fleet-queue's turso_queue.rs (#8589), turned this test red when
# those files were split and left the list.
moved_entry="$(grep -oE '^ *\["[^"]+"\]="#[0-9]+"' "$SCRIPT" | sed -E 's/^ *\["([^"]+)"\]="(#[0-9]+)"/\1 \2/' | awk '{ print gsub("/", "/", $1), $0 }' | sort -rn | head -n 1 | cut -d' ' -f2-)"
moved_key="${moved_entry% *}"
moved_issue="${moved_entry##* }"
[ -n "$moved_key" ] && [ -n "$moved_issue" ] || {
  echo "FAIL: no grandfather entry to build the moved-path fixture from" >&2
  exit 1
}
mkdir -p "$TMP/moved/$(dirname "$moved_key")"
gen "$TMP/moved/$moved_key" 3000
bash "$SCRIPT" "$TMP/moved" >"$TMP/moved.out"
grep -q "production-line-guard: OK" "$TMP/moved.out"
grep -qF "GRANDFATHERED $moved_key: 3000 production lines (limit 2500) - split tracked by $moved_issue" "$TMP/moved.out"
echo "pass: grandfather entry matches the file at its nested crate path"

# Violating tree: one synthetic over-limit production file.
mkdir -p "$TMP/bad/pkgs/id/src"
gen "$TMP/bad/pkgs/id/src/huge.rs" 2501
if bash "$SCRIPT" "$TMP/bad" >"$TMP/bad.out" 2>&1; then
  echo "FAIL: guard accepted an over-limit file" >&2
  exit 1
fi
grep -q "OVER LIMIT pkgs/id/src/huge.rs: 2501 production lines" "$TMP/bad.out"
echo "pass: violating tree fails and names the offender with its count"

# Production code AFTER an early out-of-line test-module declaration
# still counts (Codex finding on PR #4709): a file that declares
# #[cfg(test)] mod tests; at the top and then runs 2,501 production
# lines must fail, not be truncated at the declaration.
mkdir -p "$TMP/early/pkgs/id/src"
{
  echo "#[cfg(test)]"
  echo "mod tests;"
  for i in $(seq 1 2501); do echo "fn p$i() {}"; done
} >"$TMP/early/pkgs/id/src/early.rs"
if bash "$SCRIPT" "$TMP/early" >"$TMP/early.out" 2>&1; then
  echo "FAIL: guard truncated counting at an out-of-line test declaration" >&2
  exit 1
fi
grep -q "OVER LIMIT pkgs/id/src/early.rs: 2501 production lines" "$TMP/early.out"
echo "pass: production after an out-of-line test declaration is counted"

# Production code after a test item whose braces balance on one line
# still counts (Codex finding on PR #4709): #[cfg(test)] fn helper() {}
# excludes only the helper; skipping must not swallow what follows.
mkdir -p "$TMP/sameline/pkgs/id/src"
{
  echo "#[cfg(test)] fn inline_helper() {}"
  echo "#[cfg(test)]"
  echo "fn helper() {}"
  for i in $(seq 1 2501); do echo "fn p$i() {}"; done
} >"$TMP/sameline/pkgs/id/src/sameline.rs"
if bash "$SCRIPT" "$TMP/sameline" >"$TMP/sameline.out" 2>&1; then
  echo "FAIL: guard kept skipping after a one-line test item" >&2
  exit 1
fi
grep -q "OVER LIMIT pkgs/id/src/sameline.rs: 2501 production lines" "$TMP/sameline.out"
echo "pass: production after a one-line test item is counted"

# Items gated by a compound cfg predicate that requires test —
# #[cfg(all(test, feature = "world"))] — are test code (Codex finding
# on PR #4709): a 3,000-line module under that gate must not count.
mkdir -p "$TMP/compound/pkgs/id/src"
{
  for i in $(seq 1 100); do echo "fn f$i() {}"; done
  echo '#[cfg(all(test, feature = "world"))]'
  echo "mod world_only_tests {"
  for i in $(seq 1 3000); do echo "fn t$i() {}"; done
  echo "}"
} >"$TMP/compound/pkgs/id/src/compound.rs"
bash "$SCRIPT" "$TMP/compound" >"$TMP/compound.out"
grep -q "production-line-guard: OK" "$TMP/compound.out"
echo "pass: compound cfg(all(test, ...)) module is excluded"

# Control: a module gated WITHOUT test — #[cfg(all(feature = "world"))]
# — is production: the same shape must fail the guard.
mkdir -p "$TMP/prodcfg/pkgs/id/src"
{
  echo '#[cfg(all(feature = "world"))]'
  echo "mod world_prod {"
  for i in $(seq 1 2501); do echo "fn p$i() {}"; done
  echo "}"
} >"$TMP/prodcfg/pkgs/id/src/prodcfg.rs"
if bash "$SCRIPT" "$TMP/prodcfg" >"$TMP/prodcfg.out" 2>&1; then
  echo "FAIL: guard excluded a non-test compound cfg module" >&2
  exit 1
fi
grep -q "OVER LIMIT pkgs/id/src/prodcfg.rs" "$TMP/prodcfg.out"
echo "pass: compound cfg without test stays production"

# Braces inside literals and comments do not move the skip region
# (Codex finding on PR #4709): a test module that builds a malformed
# JSON string containing "{" must end at its real closing brace, and
# the production code after it must count.
mkdir -p "$TMP/litbrace/pkgs/id/src"
{
  echo "#[cfg(test)]"
  echo "mod tests {"
  echo "  fn t() {"
  echo '    let s = "{\"author\":\"tor";'
  echo '    let u = "}";'
  echo '    let c = '"'"'}'"'"';'
  echo '    let e = '"'"'\u{1F600}'"'"';'
  echo "    // } closes nothing"
  echo "  }"
  echo "}"
  for i in $(seq 1 2501); do echo "fn p$i() {}"; done
} >"$TMP/litbrace/pkgs/id/src/litbrace.rs"
if bash "$SCRIPT" "$TMP/litbrace" >"$TMP/litbrace.out" 2>&1; then
  echo "FAIL: guard let a brace inside a string stretch the test skip region" >&2
  exit 1
fi
grep -q "OVER LIMIT pkgs/id/src/litbrace.rs: 2501 production lines" "$TMP/litbrace.out"
echo "pass: braces in literals/comments do not move the skip region"

# A test declaration with a trailing comment still terminates the
# item (Codex finding on PR #4709): mod tests; // rationale excludes
# only its own line, in both the stacked and the same-line attribute
# forms; the production after it counts in full.
mkdir -p "$TMP/commented/pkgs/id/src"
{
  echo "#[cfg(test)] mod same_line_tests; // declared inline"
  echo "#[cfg(test)]"
  echo "mod tests; // rationale"
  for i in $(seq 1 2501); do echo "fn p$i() {}"; done
} >"$TMP/commented/pkgs/id/src/commented.rs"
if bash "$SCRIPT" "$TMP/commented" >"$TMP/commented.out" 2>&1; then
  echo "FAIL: guard kept skipping after a commented test declaration" >&2
  exit 1
fi
grep -q "OVER LIMIT pkgs/id/src/commented.rs: 2501 production lines" "$TMP/commented.out"
echo "pass: commented test declarations terminate the item"

# Test code is out of scope: tests/ trees and tests.rs modules.
mkdir -p "$TMP/tests/pkgs/id/tests" "$TMP/tests/pkgs/id/src/encryption"
gen "$TMP/tests/pkgs/id/tests/cli_integration.rs" 4000
gen "$TMP/tests/pkgs/id/src/encryption/tests.rs" 4000
gen "$TMP/tests/pkgs/id/src/small.rs" 10
bash "$SCRIPT" "$TMP/tests" >"$TMP/tests.out"
grep -q "checked 1 production" "$TMP/tests.out"
echo "pass: test files are not counted"

# Build output is out of scope (#6960): an over-limit generated file
# under a target/ directory (any depth) is not counted, and does not
# mask a real over-limit source file in the same tree.
mkdir -p "$TMP/target/pkgs/demo/src" "$TMP/target/pkgs/demo/target/debug/build/gen-abc/out"
gen "$TMP/target/pkgs/demo/src/lib.rs" 10
gen "$TMP/target/pkgs/demo/target/debug/build/gen-abc/out/generated.rs" 2600
bash "$SCRIPT" "$TMP/target" >"$TMP/target.out"
grep -q "checked 1 production" "$TMP/target.out"
echo "pass: over-limit build output under target/ is not counted"

mkdir -p "$TMP/targetmask/pkgs/demo/src" "$TMP/targetmask/pkgs/demo/target/release/build/gen-x/out"
gen "$TMP/targetmask/pkgs/demo/src/huge.rs" 2600
gen "$TMP/targetmask/pkgs/demo/target/release/build/gen-x/out/generated.rs" 2600
if bash "$SCRIPT" "$TMP/targetmask" >"$TMP/targetmask.out" 2>&1; then
  echo "FAIL: guard passed a tree with an over-limit source file" >&2
  exit 1
fi
grep -q "OVER LIMIT pkgs/demo/src/huge.rs" "$TMP/targetmask.out"
if grep -q "generated.rs" "$TMP/targetmask.out"; then
  echo "FAIL: guard reported build output under target/" >&2
  exit 1
fi
echo "pass: target/ exclusion does not mask over-limit sources"

# pm-stack TypeScript (#12671): every line of a production .ts file
# under a src/ directory counts against the same limit, and the
# guard names the offender. Oracle: the fixture's line counts.
gen_ts() { # gen_ts <path> <lines>
  mkdir -p "$(dirname "$1")"
  for i in $(seq 1 "$2"); do echo "export const v$i = $i;"; done >"$1"
}
gen "$TMP/ts/pkgs/id/src/small.rs" 10
gen_ts "$TMP/ts/pm-stack/demo/src/small.ts" 100
gen_ts "$TMP/ts/pm-stack/demo/src/views/huge.ts" 2501
if bash "$SCRIPT" "$TMP/ts" >"$TMP/ts.out" 2>&1; then
  echo "FAIL: guard accepted an over-limit TypeScript file" >&2
  exit 1
fi
grep -q "OVER LIMIT pm-stack/demo/src/views/huge.ts: 2501 production lines" "$TMP/ts.out"
grep -q "checked 1 production .rs files and 2 production .ts files" "$TMP/ts.out"
echo "pass: an over-limit pm-stack TypeScript file fails and is named"

# Out-of-scope TypeScript is not counted: tests, declarations,
# test directories, dependencies, build output, and files outside a
# src/ directory. Oracle: only the one in-scope file is checked.
gen "$TMP/tsskip/pkgs/id/src/small.rs" 10
gen_ts "$TMP/tsskip/pm-stack/demo/src/ok.ts" 10
gen_ts "$TMP/tsskip/pm-stack/demo/src/big.test.ts" 3000
gen_ts "$TMP/tsskip/pm-stack/demo/src/big.d.ts" 3000
gen_ts "$TMP/tsskip/pm-stack/demo/src/__tests__/big.ts" 3000
gen_ts "$TMP/tsskip/pm-stack/demo/test/src/big.ts" 3000
gen_ts "$TMP/tsskip/pm-stack/demo/node_modules/dep/src/big.ts" 3000
gen_ts "$TMP/tsskip/pm-stack/demo/dist/src/big.ts" 3000
gen_ts "$TMP/tsskip/pm-stack/demo/scripts/big.ts" 3000
bash "$SCRIPT" "$TMP/tsskip" >"$TMP/tsskip.out"
grep -q "production-line-guard: OK" "$TMP/tsskip.out"
grep -q "checked 1 production .rs files and 1 production .ts files" "$TMP/tsskip.out"
echo "pass: TypeScript tests, declarations, dependencies and build output are not counted"

# Every grandfather key in the guard must name a file that exists
# in this repo (#8894): when pkgs/id's world files moved under
# crates/id-worlds, the stale pkgs/id/src/ keys silently stopped
# matching and main went red. A key naming a missing file is a bug,
# not an exemption.
REPO_ROOT="$(cd "$(dirname "$SCRIPT")/../.." && pwd)"
stale_keys=0
while IFS= read -r key; do
  if [ ! -f "$REPO_ROOT/$key" ]; then
    echo "FAIL: grandfathered path does not exist in the repo: $key" >&2
    stale_keys=1
  fi
done < <(grep -oE '^[[:space:]]*\["[^"]+"\]' "$SCRIPT" | sed -E 's/.*\["([^"]+)"\].*/\1/')
[ "$stale_keys" -eq 0 ]
echo "pass: every grandfather entry names an existing file"

# Boundary contract (#23696): a bogus or empty tree must not pass
# vacuously, and the command line is exactly the one optional ROOT.
mkdir -p "$TMP/empty/pkgs"
for args in "$TMP/does-not-exist" "$TMP/empty" "$TMP/ok extra-arg" "--help"; do
  # shellcheck disable=SC2086 # deliberate word-splitting of the arg list
  if bash "$SCRIPT" $args >"$TMP/boundary.out" 2>&1; then
    echo "FAIL: guard accepted boundary args: [$args]" >&2
    cat "$TMP/boundary.out" >&2
    exit 1
  fi
done
if bash "$SCRIPT" "" >"$TMP/boundary.out" 2>&1; then
  echo "FAIL: guard accepted an empty ROOT" >&2
  exit 1
fi
echo "pass: bogus/empty roots and malformed command lines fail closed"

# Non-regular sources (#23752): a symlinked over-limit .rs and a FIFO
# .ts must fail closed, not be silently skipped by the -type f scans.
gen "$TMP/link/pkgs/id/src/small.rs" 10
gen "$TMP/link-target.rs" 3000
ln -s "$TMP/link-target.rs" "$TMP/link/pkgs/id/src/big.rs"
if bash "$SCRIPT" "$TMP/link" >"$TMP/link.out" 2>&1; then
  echo "FAIL: guard accepted a symlinked over-limit .rs" >&2
  exit 1
fi
grep -q "non-regular production source file" "$TMP/link.out"
gen "$TMP/fifo/pkgs/id/src/small.rs" 10
mkdir -p "$TMP/fifo/pm-stack/demo/src"
mkfifo "$TMP/fifo/pm-stack/demo/src/big.ts"
if timeout 10 bash "$SCRIPT" "$TMP/fifo" >"$TMP/fifo.out" 2>&1; then
  echo "FAIL: guard accepted a FIFO .ts" >&2
  exit 1
fi
grep -q "non-regular production source file" "$TMP/fifo.out"
echo "pass: symlinked/FIFO production sources fail closed"

# Symlink anchor (#23967): invoking a symlinked copy with no ROOT must
# scan the script's own tree, not the decoy tree (no pkgs/ there).
mkdir -p "$TMP/real/.github/scripts" "$TMP/decoy/.github/scripts"
cp "$SCRIPT" "$TMP/real/.github/scripts/check-production-line-limit.sh"
gen "$TMP/real/pkgs/demo/src/lib.rs" 3
ln -s "$TMP/real/.github/scripts/check-production-line-limit.sh" "$TMP/decoy/.github/scripts/check-production-line-limit.sh"
bash "$TMP/decoy/.github/scripts/check-production-line-limit.sh" >/dev/null
echo "pass: symlinked invocation scans the script tree, not the decoy tree"

# Newline forging (#24244): a newline-bearing ROOT or source path
# must not emit a forged OK verdict line; values are %q-quoted.
if bash "$SCRIPT" "$(printf '/nonexistent\nproduction-line-guard: OK')" >"$TMP/nl.out" 2>&1; then
  echo "FAIL: newline ROOT accepted" >&2
  exit 1
fi
if grep -qx 'production-line-guard: OK' "$TMP/nl.out"; then
  echo "FAIL: newline ROOT forged an OK verdict line" >&2
  exit 1
fi
grep -qF '\nproduction-line-guard: OK' "$TMP/nl.out"
gen "$TMP/nlroot/pkgs/id/src/small.rs" 10
mkdir -p "$TMP/nlroot/pkgs/id/$(printf 'evil\nproduction-line-guard: OK')"
ln -s "$TMP/link-target.rs" "$TMP/nlroot/pkgs/id/$(printf 'evil\nproduction-line-guard: OK')/big.rs"
if bash "$SCRIPT" "$TMP/nlroot" >"$TMP/nl.out" 2>&1; then
  echo "FAIL: newline non-regular source accepted" >&2
  exit 1
fi
if grep -qx 'production-line-guard: OK' "$TMP/nl.out"; then
  echo "FAIL: newline source path forged an OK verdict line" >&2
  exit 1
fi
echo "pass: newline ROOT/source paths cannot forge an OK verdict line"

echo "check-production-line-limit.test.sh: all contract tests passed"
