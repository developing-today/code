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
// Oracle: run identical events through independent browser and world ABIs.
// Compare visible results, semantic actions and canonical saves after each event.
const { instance } = await WebAssembly.instantiate(await readFile(dir + "/program.wasm"), {});
const world = instance.exports;
let model = world.plaza_init(0n);
const pad = await WebWasmApp.instantiate(await readFile(dir + "/web.wasm"));
const read = ptr => new TextDecoder().decode(
  new Uint8Array(world.memory.buffer, ptr, world.plaza_out_len())
);
function apply(text, transition) {
  const bytes = new TextEncoder().encode(text);
  const size = Math.max(bytes.length, 1);
  const ptr = world.plaza_alloc(size);
  try {
    new Uint8Array(world.memory.buffer, ptr, bytes.length).set(bytes);
    model = transition(ptr, bytes.length);
  } finally {
    world.plaza_free(ptr, size);
  }
  assert.deepEqual(JSON.parse(read(world.plaza_records(model))), pad.records());
  assert.deepEqual(JSON.parse(read(world.plaza_view(model))), JSON.parse(pad.view()));
  assert.equal(read(world.plaza_snapshot(model)), pad.snapshot());
}
function send(text) {
  pad.update(1, text);
  apply(text, (ptr, n) => world.plaza_update(model, 1, ptr, n));
}
assert.equal(pad.records().app_id, "field-notes");
assert.deepEqual(JSON.parse(pad.view()).actions.map(a => a.action), ["undo", "redo", "example", "help", "reset"]);
const line = "set " + "é".repeat(60);
send(line);
assert.equal(pad.snapshot(), line);
assert.equal(pad.records().input.value, "é".repeat(60));
send("re\nset");
assert.equal(pad.records().ok, false);
assert.equal(pad.snapshot(), line);
send("?");
assert.equal(pad.records().ok, true);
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
apply(line, world.plaza_restore);
assert.equal(pad.snapshot(), line);
send("undo");
assert.equal(pad.records().ok, false);
console.log("World and browser edit, undo, rejection and restore transcripts agree");
JS

bash examples/roc-stdio/build-host.sh
"$ID_ROC_BIN" build "$app/stdio/main.roc" --target=x64musl --output="$app/notes"
printf 'set Café on Main Street\nset Another draft\nundo\n' | "$app/notes" > "$app/transcript"
# Oracle: the first draft appears exactly twice and the second once.
[[ $(grep -Fxc "Café on Main Street" "$app/transcript") == 2 ]]
[[ $(grep -Fxc "Another draft" "$app/transcript") == 1 ]]
grep -Fx 'Edit undone.' "$app/transcript"
echo "Native transcript passed"
