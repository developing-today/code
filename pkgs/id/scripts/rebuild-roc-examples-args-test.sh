#!/usr/bin/env bash
# Regression test for rebuild-roc-examples.sh argument contract (#10499).
# The script takes no positional arguments; extra args must be rejected
# before any rebuild work begins.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/rebuild-roc-examples.sh"
tmp="$(mktemp -d)"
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
  apps/checkers/program; do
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

echo "rebuild-roc-examples-args tests passed"
