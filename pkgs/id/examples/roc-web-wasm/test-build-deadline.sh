#!/usr/bin/env bash
# Exercise the actual catalog loop without a Roc installation.
# ABI reference: exercises `./build-apps.sh` for `roc-web-wasm` modules
# (`./platform.roc`, `./build-host.sh`: 14 `web_*` exports + linear `memory`,
# `web_abi_version() -> 1`), distinct from `../roc-world/ABI.md` (`plaza_*`).
set -euo pipefail
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
web="$root/examples/roc-web-wasm"
app="$root/apps/sample/web"
mkdir -p "$web/targets/wasm32" "$app"
touch "$web/targets/wasm32/host.wasm"
cp "$(dirname "$0")/build-apps.sh" "$web/"
# The caller's cache is populated. Each child, including a retry, must
# start with a different empty directory and leave the caller untouched.
export ROC_CACHE_DIR="$root/parent-cache"
mkdir "$ROC_CACHE_DIR"
echo parent >"$ROC_CACHE_DIR/marker"
export ID_WEB_BUILD_SECONDS=1
run() { bash "$web/build-apps.sh" sample; }
cat >"$app/build.sh" <<'EOF'
[[ -d $ROC_CACHE_DIR && ! -e $ROC_CACHE_DIR/marker ]] || exit 7
echo "$ROC_CACHE_DIR" >> cache-paths
touch "$ROC_CACHE_DIR/marker"
if [[ ! -f tried ]]; then
  touch tried
  echo partial > sample-web.wasm
  sleep 20
fi
[[ ! -e sample-web.wasm ]] || exit 3
echo clean > sample-web.wasm
EOF
run
grep -qx clean "$web/web/apps/sample-web.wasm"
[[ $(sort -u "$app/cache-paths" | wc -l) -eq 2 ]]
while IFS= read -r cache; do [[ ! -e $cache ]]; done <"$app/cache-paths"
grep -qx parent "$ROC_CACHE_DIR/marker"
rm "$web/web/apps/sample-web.wasm"
echo 'echo attempt >> attempts; exit 3' >"$app/build.sh"
if run; then exit 1; fi
[[ $(wc -l <"$app/attempts") -eq 1 ]]
echo 'echo attempt >> attempts; sleep 20' >"$app/build.sh"
if run; then exit 1; fi
[[ $(wc -l <"$app/attempts") -eq 3 ]]
[[ ! -e "$web/web/apps/sample-web.wasm" ]]
if ID_WEB_BUILD_SECONDS=0 run; then exit 1; fi
# Parallel builds: a failure leaves the other apps staged and is reported.
other="$root/apps/other/web"
mkdir -p "$other" "$root/apps/direct/web"
touch "$app/main.roc" "$other/main.roc" "$root/apps/direct/web/index.html"
echo 'sleep 1; echo ok > sample-web.wasm' >"$app/build.sh"
echo 'sleep 1; exit 3' >"$other/build.sh"
export ID_WEB_BUILD_SECONDS=30
if ID_WEB_BUILD_JOBS=2 bash "$web/build-apps.sh" sample other >"$root/par.log" 2>&1; then exit 1; fi
grep -qx ok "$web/web/apps/sample-web.wasm"
grep -q "Failed apps (1): other" "$root/par.log"
if ID_WEB_BUILD_JOBS=0 bash "$web/build-apps.sh" sample 2>/dev/null; then exit 1; fi
# Shards take every Nth app in C-locale order: other is shard 0, sample 1.
rm -f "$web/web/apps/sample-web.wasm"
bash "$web/build-apps.sh" --shard 1/2 >"$root/shard.log" 2>&1
grep -qx ok "$web/web/apps/sample-web.wasm"
! grep -q "Built other" "$root/shard.log"
if bash "$web/build-apps.sh" --shard 2/2 2>/dev/null; then exit 1; fi
# An unexplained compiler FileNotFound is retried once; other failures are not.
cat >"$app/build.sh" <<'EOS'
[[ -d $ROC_CACHE_DIR && ! -e $ROC_CACHE_DIR/marker ]] || exit 7
touch "$ROC_CACHE_DIR/marker"
if [[ ! -f flaked ]]; then
  touch flaked
  echo "The compiler stopped with the error FileNotFound but did not say why."
  exit 1
fi
echo ok > sample-web.wasm
EOS
rm -f "$web/web/apps/sample-web.wasm" "$app/flaked"
bash "$web/build-apps.sh" sample >/dev/null 2>&1
grep -qx ok "$web/web/apps/sample-web.wasm"
# Siblings can reuse cache data within their own attempt only.
for folder in "$app" "$other"; do
  cat >"$folder/build.sh" <<'EOS'
[[ -d $ROC_CACHE_DIR && ! -e $ROC_CACHE_DIR/marker ]] || exit 7
echo "$ROC_CACHE_DIR" > cache-path
touch "$ROC_CACHE_DIR/marker"
id=$(basename "$(dirname "$PWD")")
echo ok > "$id-web.wasm"
EOS
done
ID_WEB_BUILD_JOBS=2 bash "$web/build-apps.sh" sample other >"$root/cache.log"
[[ $(cat "$app/cache-path") != "$(cat "$other/cache-path")" ]]
[[ ! -e $(cat "$app/cache-path") && ! -e $(cat "$other/cache-path") ]]
grep -qx parent "$ROC_CACHE_DIR/marker"
# A successful build still shows its size warning.
cat >"$app/build.sh" <<'EOS'
echo "WASM size budget warning: sample is 5 bytes, over its 4-byte ceiling (default)" >&2
echo ok > sample-web.wasm
EOS
GITHUB_ACTIONS=true bash "$web/build-apps.sh" sample >"$root/warn.log" 2>&1
grep -q '^::warning::WASM size budget warning: sample is 5 bytes' "$root/warn.log"
# Missing scripts, empty bundles, and old bundles must not satisfy the gate.
rm "$other/build.sh"
if bash "$web/build-apps.sh" --shard 0/2 >"$root/missing.log" 2>&1; then exit 1; fi
grep -q 'Missing other/web/build.sh' "$root/missing.log"
echo 'touch other-web.wasm' >"$other/build.sh"
if bash "$web/build-apps.sh" --shard 0/2 >"$root/empty.log" 2>&1; then exit 1; fi
mkdir -p "$web/test"
cp "$(dirname "$0")/test/web-contract.mjs" "$web/test/"
echo 'export class WebWasmApp {}' >"$web/web/runtime.mjs"
touch "$web/web/app.mjs"
rm -f "$app/sample-web.wasm" "$other/other-web.wasm"
if node "$web/test/web-contract.mjs" --shard 1/2 >"$root/absent.log"; then exit 1; fi
grep -qx 'MISSING sample' "$root/absent.log"
node "$web/test/web-contract.mjs" --report >"$root/report.log"
grep -qx 'web contract: 0 passed, 0 failed, 2 without a built bundle' "$root/report.log"
echo "Catalog deadline checks passed"
