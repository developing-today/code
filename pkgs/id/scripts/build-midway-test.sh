#!/usr/bin/env bash
# Boundary tests for build-midway.sh path anchoring (#23896): only
# <tree>/apps/<id>/{web,program,stdio} may build; traversal, foreign
# absolute apps/ paths, and symlink escapes are refused before the
# toolchain script is sourced.
set -euo pipefail

source_script="$(cd "$(dirname "$0")" && pwd)/build-midway.sh"
tmp="$(mktemp -d)"
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/tree/scripts" "$tmp/tree/apps/demo/web" \
  "$tmp/tree/examples/roc-web-wasm/targets/wasm32" \
  "$tmp/evil/apps/demo/web" "$tmp/evil/examples" "$tmp/bin"
cp "$source_script" "$tmp/tree/scripts/build-midway.sh"
script="$tmp/tree/scripts/build-midway.sh"
# Stub toolchain: records that it was sourced.
printf 'echo sourced >>"%s/sourced.log"\n' "$tmp" >"$tmp/tree/examples/roc-toolchain.sh"
printf 'echo evil-sourced >>"%s/sourced.log"\n' "$tmp" >"$tmp/evil/examples/roc-toolchain.sh"
touch "$tmp/tree/examples/roc-web-wasm/targets/wasm32/host.wasm"
# Stub size budget (#29516): web builds source it after optimizing.
printf 'wasm_size_budget() { :; }\n' >"$tmp/tree/examples/wasm-size-budget.sh"
touch "$tmp/tree/apps/demo/web/main.roc" "$tmp/evil/apps/demo/web/main.roc"
# Stub roc / wasm-opt / wasm-tools.
cat >"$tmp/bin/roc" <<'EOF'
#!/usr/bin/env bash
for arg in "$@"; do
  case "$arg" in --output=*) touch "${arg#--output=}" ;; esac
done
EOF
cat >"$tmp/bin/wasm-opt" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$@" >"$WASM_OPT_LOG"
prev=""
for arg in "$@"; do
  [[ $prev == -o ]] && touch "$arg"
  prev="$arg"
done
EOF
printf '#!/usr/bin/env bash\nexit 0\n' >"$tmp/bin/wasm-tools"
chmod +x "$tmp/bin/roc" "$tmp/bin/wasm-opt" "$tmp/bin/wasm-tools"
export WASM_OPT_LOG="$tmp/opt.log"
export ROC="$tmp/bin/roc" WASM_OPT="$tmp/bin/wasm-opt" WASM_TOOLS="$tmp/bin/wasm-tools"

check_fail() { # label, path
  if bash "$script" "$2" >"$tmp/output" 2>&1; then
    echo "unexpected success: $1" >&2
    exit 1
  fi
}
# Legitimate in-tree path builds and sources this tree's toolchain.
bash "$script" "$tmp/tree/apps/demo/web"
grep -qx sourced "$tmp/sourced.log"
[[ -f $tmp/tree/apps/demo/web/demo-web.wasm ]]
# Only the affected web guests use the restricted size profile (#34959).
grep -Fxq -- '-Os' "$WASM_OPT_LOG"
grep -Fxq -- '--all-features' "$WASM_OPT_LOG"
for app in boids-flock brass-lantern-if core-arena dragon-inn-door drive-time \
  fifteen-puzzle file-explorer fillomino lounge pet-feeding-calc power-cost \
  race-pace-splits whiteboard; do
  mkdir -p "$tmp/tree/apps/$app/web"
  touch "$tmp/tree/apps/$app/web/main.roc"
  bash "$script" "$tmp/tree/apps/$app/web"
  printf '%s\n' -Oz --enable-simd --enable-bulk-memory --enable-sign-ext \
    --enable-nontrapping-float-to-int --enable-multivalue --enable-mutable-globals \
    "$app-web.wasm" -o "$app-web.wasm.opt" | diff -u - "$WASM_OPT_LOG"
done
mkdir -p "$tmp/tree/apps/core-arena/program" "$tmp/tree/examples/roc-world/targets/wasm32"
touch "$tmp/tree/apps/core-arena/program/main.roc" "$tmp/tree/examples/roc-world/targets/wasm32/host.wasm"
bash "$script" "$tmp/tree/apps/core-arena/program"
grep -Fxq -- '-Os' "$WASM_OPT_LOG"
grep -Fxq -- '--all-features' "$WASM_OPT_LOG"
# Foreign absolute apps/ path: refused, evil toolchain never sourced.
check_fail "foreign absolute path" "$tmp/evil/apps/demo/web"
# Traversal spellings of a foreign tree.
check_fail "dotdot traversal" "$tmp/tree/apps/demo/../../..//evil/apps/demo/web"
check_fail "relative traversal" "../evil/apps/demo/web"
# Symlink inside the tree pointing out of it.
ln -s "$tmp/evil/apps/demo/web" "$tmp/tree/apps/escape-web"
mkdir -p "$tmp/tree/apps/escape"
ln -s "$tmp/evil/apps/demo/web" "$tmp/tree/apps/escape/web"
check_fail "symlink escape" "$tmp/tree/apps/escape/web"
# Wrong shapes inside the tree.
check_fail "missing host" "$tmp/tree/apps/demo"
mkdir -p "$tmp/tree/apps/demo/bogus"
check_fail "unknown host" "$tmp/tree/apps/demo/bogus"
check_fail "nonexistent" "$tmp/tree/apps/nope/web"
if grep -q evil-sourced "$tmp/sourced.log"; then
  echo "evil toolchain was sourced" >&2
  exit 1
fi
# #24011: symlinked script file must anchor to its real tree, not
# the decoy tree beside the link (pwd -P alone did not save it).
mkdir -p "$tmp/evil/scripts" "$tmp/evil/examples/roc-web-wasm/targets/wasm32"
touch "$tmp/evil/examples/roc-web-wasm/targets/wasm32/host.wasm"
ln -s "$script" "$tmp/evil/scripts/build-midway.sh"
rm -f "$tmp/sourced.log"
bash "$tmp/evil/scripts/build-midway.sh" "$tmp/tree/apps/demo/web"
grep -qx sourced "$tmp/sourced.log"
if grep -q evil-sourced "$tmp/sourced.log"; then
  echo "evil toolchain was sourced via symlinked script (#24011)" >&2
  exit 1
fi
# And the decoy app path via the symlinked script is still refused.
if bash "$tmp/evil/scripts/build-midway.sh" "$tmp/evil/apps/demo/web" >"$tmp/output" 2>&1; then
  echo "unexpected success: decoy app via symlinked script (#24011)" >&2
  exit 1
fi
if grep -q evil-sourced "$tmp/sourced.log"; then
  echo "evil toolchain was sourced via symlinked script (#24011)" >&2
  exit 1
fi
echo "build-midway-test: PASS"
