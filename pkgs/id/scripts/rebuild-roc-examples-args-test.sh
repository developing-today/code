#!/usr/bin/env bash
# Regression test for rebuild-roc-examples.sh argument contract (#10499).
# The script takes no positional arguments; extra args must be rejected
# before any rebuild work begins.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/rebuild-roc-examples.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "rebuild-roc-examples-args-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT

fail() {
  echo "rebuild-roc-examples-args-test: FAIL: $1" >&2
  exit 1
}

mkdir -p "$tmp/examples/lounge"
cat >"$tmp/examples/lounge/build.sh" <<'SH'
#!/usr/bin/env bash
echo "rebuilt" >"$MARKER"
SH
chmod +x "$tmp/examples/lounge/build.sh"
cp "$script" "$tmp/rebuild-roc-examples.sh"

# Rejection must happen before cd/rebuild work. Run from outside the
# pkgs/id tree with a marker path that would be written if a rebuild ran.
export MARKER="$tmp/marker"
if (cd "$tmp" && bash ./rebuild-roc-examples.sh unexpected >out 2>err); then
  fail "extra argument was accepted"
fi
[ ! -f "$MARKER" ] || fail "rebuild work ran despite extra argument"
grep -q 'Usage: rebuild-roc-examples.sh' "$tmp/err" || fail "usage not printed"
grep -q 'unaccounted argument' "$tmp/err" || fail "unaccounted argument not reported"

# Regression (#23921): invoked through a symlink in another tree, the
# rebuild must run the script's own tree's examples, not the decoy's.
mkdir -p "$tmp/real/scripts" "$tmp/wrong/scripts" "$tmp/wrong/examples/lounge"
cp "$script" "$tmp/real/scripts/rebuild-roc-examples.sh"
ln -s "$tmp/real/scripts/rebuild-roc-examples.sh" \
  "$tmp/wrong/scripts/rebuild-roc-examples.sh"
for example in examples/lounge examples/roc-chat examples/roc-counter \
  examples/roc-grid examples/roc-burrow examples/roc-mind-map \
  examples/roc-screen examples/roc-text-counter examples/territory \
  apps/tic-tac-toe/program apps/space-invaders/program \
  apps/checkers/program apps/loomdeep/program; do
  mkdir -p "$tmp/real/$example"
  printf '#!/usr/bin/env bash\necho "real %s" >>"$MARKER"\n' "$example" \
    >"$tmp/real/$example/build.sh"
done
printf '#!/usr/bin/env bash\necho wrong >>"$MARKER"\n' \
  >"$tmp/wrong/examples/lounge/build.sh"
rm -f "$MARKER"
if ! bash "$tmp/wrong/scripts/rebuild-roc-examples.sh" >"$tmp/out2" 2>&1; then
  cat "$tmp/out2"
  fail "symlinked rebuild-roc-examples.sh failed on its own tree"
fi
grep -q '^real examples/lounge$' "$MARKER" ||
  fail "symlinked rebuild did not run the real tree: $(cat "$MARKER")"
if grep -q '^wrong$' "$MARKER"; then
  fail "symlinked rebuild ran the decoy tree"
fi

# Empty mktemp output (#24252): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, never deriving
# root-anchored fixture paths from an empty tmp.
empty_mktemp_bin="$tmp/empty-mktemp-bin"
mkdir -p "$empty_mktemp_bin"
printf '#!/usr/bin/env bash\nexit 0\n' >"$empty_mktemp_bin/mktemp"
chmod +x "$empty_mktemp_bin/mktemp"
if PATH="$empty_mktemp_bin:$PATH" bash "$(dirname "$script")/rebuild-roc-examples-args-test.sh" \
  >"$tmp/empty-mktemp.out" 2>&1; then
  echo "FAIL: empty mktemp output unexpectedly succeeded" >&2
  exit 1
fi
if ! grep -q 'mktemp' "$tmp/empty-mktemp.out"; then
  cat "$tmp/empty-mktemp.out" >&2
  echo "FAIL: empty mktemp failure did not name mktemp" >&2
  exit 1
fi

echo "rebuild-roc-examples-args tests passed"
