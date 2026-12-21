// Oracle: native smoke requires a clean exit and a structured host refusal before
// any snapshot. These process-boundary tests do not claim Godot runtime evidence.
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import vm from "node:vm";

const source = await readFile(new URL("./godot-sketch-presenter-runner.mjs", import.meta.url), "utf8");
const start = source.indexOf("function nativeScene() {");
const end = source.indexOf("// Same-origin API/WS proxy", start);
assert.ok(start >= 0 && end > start, "process-boundary function must exist");

function nativeResult(output, { code = 0, timeout = false } = {}) {
  const child = new EventEmitter();
  child.stdout = new EventEmitter();
  child.stderr = new EventEmitter();
  child.pid = 123;
  let expire;
  const context = {
    expectedFailure: true, exportRoot: "/private/export", process: { env: {}, kill() {} },
    setTimeout(callback) { expire = callback; return 1; }, clearTimeout() {},
    spawn() {
      queueMicrotask(() => {
        child.stdout.emit("data", output);
        if (timeout) expire();
        child.emit("close", code);
      });
      return child;
    },
  };
  return vm.runInNewContext(`${source.slice(start, end)}\nnativeScene()`, context);
}

const refused = 'ID_GODOT_REFUSAL {"reason":"host-error","snapshot_received":false}\n';

test("oracle: clean refusal before snapshot satisfies negative native smoke", async () => {
  const result = await nativeResult(refused);
  assert.equal(result.expected_failure, true);
  assert.equal(result.snapshot_received, false);
  assert.equal("refusal" in result, false, "untrusted host text must not enter receipts");
});

test("oracle: snapshot admission invalidates a later refusal", async () => {
  await assert.rejects(nativeResult(refused.replace("false", "true")), /before snapshot admission/);
});

test("oracle: timeout and failed exit never count as a host refusal", async () => {
  await assert.rejects(nativeResult(refused, { timeout: true }), /before snapshot admission/);
  await assert.rejects(nativeResult(refused, { code: 1 }), /before snapshot admission/);
});

test("oracle: missing, malformed and legacy free-text refusals fail closed", async () => {
  for (const output of ["", "ID_GODOT_REFUSAL join-denied\n", 'ID_GODOT_REFUSAL {"reason":"host-error"}\n']) {
    await assert.rejects(nativeResult(output), /before snapshot admission/);
  }
});

test("oracle: drawn result or import crash invalidates negative native smoke", async () => {
  await assert.rejects(nativeResult(`${refused}ID_GODOT_RESULT {}\n`), /unexpectedly produced/);
  await assert.rejects(nativeResult(`${refused}SCRIPT ERROR\n`), /runtime\/import failure/);
});
