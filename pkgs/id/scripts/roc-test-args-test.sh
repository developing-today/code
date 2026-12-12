#!/usr/bin/env bash
# Regression test for roc-test.sh argument contract (#10500).
# The script takes no positional arguments; extra args must be rejected
# before tool checks or test execution.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/roc-test.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "roc-test-args-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT

fail() {
  echo "roc-test-args-test: FAIL: $1" >&2
  exit 1
}

# Stub roc/cargo markers to prove no test execution happens if arg
# rejection is broken (rejection must occur before command checks).
mkdir -p "$tmp/bin" "$tmp/examples/roc-world" "$tmp/examples/roc-cap-demo" "$tmp/examples/roc-import-policy"
cat >"$tmp/bin/roc" <<'SH'
#!/usr/bin/env bash
echo "roc-ran $(pwd)" >>"$TRACE"
exit 0
SH
cat >"$tmp/bin/cargo" <<'SH'
#!/usr/bin/env bash
echo "cargo-ran" >>"$TRACE"
exit 0
SH
chmod +x "$tmp/bin/roc" "$tmp/bin/cargo"
cp "$script" "$tmp/roc-test.sh"

export TRACE="$tmp/trace"
PATH="$tmp/bin:$PATH"
if (cd "$tmp" && bash ./roc-test.sh unexpected >out 2>err); then
  fail "extra argument was accepted"
fi
[ ! -f "$TRACE" ] || fail "test/tool work ran despite extra argument"
grep -q 'Usage: roc-test.sh' "$tmp/err" || fail "usage not printed"
grep -q 'unaccounted argument' "$tmp/err" || fail "unaccounted argument not reported"

grep -Fq 'roc test packages/id-currency-quote/tests/package.roc' "$script" ||
  fail "captured-rate test package manifest is not wired into the Roc test suite"

# Regression (#23921): invoked through a symlink in another tree, the
# script must anchor to its own tree, not the symlink's. The fixture
# tree lacks the later parity scripts, so the run fails partway; the
# stub roc trace must still show the real tree as cwd.
mkdir -p "$tmp/real/scripts" "$tmp/wrong/scripts"
cp "$script" "$tmp/real/scripts/roc-test.sh"
ln -s "$tmp/real/scripts/roc-test.sh" "$tmp/wrong/scripts/roc-test.sh"
rm -f "$TRACE"
bash "$tmp/wrong/scripts/roc-test.sh" >"$tmp/out2" 2>&1 || true
grep -q "roc-ran $tmp/real" "$TRACE" ||
  fail "symlinked roc-test.sh anchored to the wrong tree: $(cat "$TRACE" 2>/dev/null)"
# Same anchor pattern in verify-midway.sh (#23921), which has no suite
# of its own: stub python3/node/roc record cwd; the apps loop then
# fails on missing build.sh fixtures, after the anchor is proven.
for tool in python3 node; do
  cat >"$tmp/bin/$tool" <<'SH'
#!/usr/bin/env bash
echo "tool-ran $(pwd)" >>"$TRACE"
exit 0
SH
  chmod +x "$tmp/bin/$tool"
done
cp "$(dirname "$script")/verify-midway.sh" "$tmp/real/scripts/verify-midway.sh"
ln -s "$tmp/real/scripts/verify-midway.sh" "$tmp/wrong/scripts/verify-midway.sh"
rm -f "$TRACE"
bash "$tmp/wrong/scripts/verify-midway.sh" >"$tmp/out3" 2>&1 || true
grep -q "tool-ran $tmp/real" "$TRACE" ||
  fail "symlinked verify-midway.sh anchored to the wrong tree: $(cat "$TRACE" 2>/dev/null)"

# Empty mktemp output (#24252): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, never deriving
# root-anchored fixture paths from an empty tmp.
empty_mktemp_bin="$tmp/empty-mktemp-bin"
mkdir -p "$empty_mktemp_bin"
printf '#!/usr/bin/env bash\nexit 0\n' >"$empty_mktemp_bin/mktemp"
chmod +x "$empty_mktemp_bin/mktemp"
if PATH="$empty_mktemp_bin:$PATH" bash "$(dirname "$script")/roc-test-args-test.sh" \
  >"$tmp/empty-mktemp.out" 2>&1; then
  echo "FAIL: empty mktemp output unexpectedly succeeded" >&2
  exit 1
fi
if ! grep -q 'mktemp' "$tmp/empty-mktemp.out"; then
  cat "$tmp/empty-mktemp.out" >&2
  echo "FAIL: empty mktemp failure did not name mktemp" >&2
  exit 1
fi

echo "roc-test-args tests passed"
