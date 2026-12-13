#!/usr/bin/env bash
# Usage: bash scripts/roc-kit-hosts-test.sh (no arguments).
# Build a generated app against the three real hosts on a Linux x86-64 runner.
set -euo pipefail
if (( $# )); then
  printf 'Usage: roc-kit-hosts-test.sh (no arguments). Unexpected: %s\n' "$*" >&2
  exit 2
fi

cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/.."
source examples/roc-toolchain.sh
workspace=$(mktemp -d ./examples/roc-kit-check.XXXXXXXX)
[[ -n $workspace && -d $workspace ]]
trap 'rm -rf -- "$workspace"' EXIT
app="$workspace/field-notes"
python3 scripts/roc-kit.py new "$app"
"$ID_ROC_BIN" test "$app/core/main.roc"

for host in roc-web-wasm roc-world; do
  bash "examples/$host/build-host.sh"
done
for target in web program; do
  "$ID_ROC_BIN" build "$app/$target/main.roc" --target=wasm32 --wasm-memory=8454144 --output="$app/$target.wasm"
done

node --input-type=module - "$app" <<'JS'
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "./examples/roc-web-wasm/web/runtime.mjs";
const dir = process.argv[2];
// Oracles: Wasm validation for the world ABI, exact text, edit history,
// byte limits, actions and persistence at the browser host boundary.
assert.ok(WebAssembly.validate(await readFile(dir + "/program.wasm")));
const pad = await WebWasmApp.instantiate(await readFile(dir + "/web.wasm"));
const send = text => pad.update(1, text);
assert.equal(pad.records().app_id, "field-notes");
assert.deepEqual(JSON.parse(pad.view()).actions.map(a => a.action), ["undo", "redo", "example", "reset"]);
const line = "set " + "é".repeat(60);
send(line);
assert.equal(pad.snapshot(), line);
send("set another draft");
send("undo");
assert.equal(pad.snapshot(), line);
send(line + "é");
assert.equal(pad.records().ok, false);
assert.equal(pad.snapshot(), line);
send("redo");
assert.equal(pad.snapshot(), "set another draft");
send("reset");
pad.restore(line);
assert.equal(pad.snapshot(), line);
send("undo");
assert.equal(pad.records().ok, false);
console.log("World module validated and browser draft replay passed");
JS

bash examples/roc-stdio/build-host.sh
"$ID_ROC_BIN" build "$app/stdio/main.roc" --target=x64musl --output="$app/notes"
printf 'set Café on Main Street\nset Another draft\nundo\n' | "$app/notes" > "$app/transcript"
# Oracle: the first draft appears exactly twice and the second once.
[[ $(grep -Fxc "Café on Main Street" "$app/transcript") == 2 ]]
[[ $(grep -Fxc "Another draft" "$app/transcript") == 1 ]]
grep -Fx 'Edit undone.' "$app/transcript"
echo "Native transcript passed"
