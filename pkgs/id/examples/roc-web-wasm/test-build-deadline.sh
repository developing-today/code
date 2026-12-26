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
export ID_WEB_BUILD_SECONDS=1
run() { bash "$web/build-apps.sh" sample; }
cat >"$app/build.sh" <<'EOF'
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
mkdir -p "$other"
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
# A successful build still shows its size warning.
cat >"$app/build.sh" <<'EOS'
echo "WASM size budget warning: sample is 5 bytes, over its 4-byte ceiling (default)" >&2
echo ok > sample-web.wasm
EOS
GITHUB_ACTIONS=true bash "$web/build-apps.sh" sample >"$root/warn.log" 2>&1
grep -q '^::warning::WASM size budget warning: sample is 5 bytes' "$root/warn.log"
echo "Catalog deadline checks passed"
