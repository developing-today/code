// Usage from pkgs/id after building both browser guests:
// node examples/roc-web-wasm/test/ordered-log.mjs
// No arguments. Optional ID_LOG_BASELINE points at prior compiled modules.
// Oracle: keep the first valid (writer,sequence) entry, then order by
// logical clock, ASCII writer and sequence. Time only the production calls.
// ABI contract (`../ABI.md`, `web_*` ABI v1): instantiates compiled
// browser guests via `WebWasmApp` (`../web/runtime.mjs`) and exercises
// deterministic UTF-8 event replay and snapshot/restore parity.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { WebWasmApp } from "../web/runtime.mjs";

if (process.argv.length !== 2) throw Error("usage: node ordered-log.mjs");

function reference(lines) {
  const seen = new Map();
  for (const line of lines) {
    const [writer, seq, clock] = line.split("\t");
    if (!clock) continue;
    const id = writer + "#" + seq;
    if (!seen.has(id)) seen.set(id, { line, writer, seq: +seq, clock: +clock });
  }
  return [...seen.values()].sort((a, b) =>
    a.clock - b.clock || (a.writer < b.writer ? -1 : a.writer > b.writer ? 1 : a.seq - b.seq)
  ).map(e => e.line);
}

function replicaPair(app, count) {
  const entry = (writer, seq, clock, text) => [
    writer, seq, clock, writer + "-" + seq, "create",
    app === "checklist" ? "tasks" : 1234, 60, 0, "", text,
  ].join("\t");
  const rows = (writer) => Array.from({ length: count }, (_, i) =>
    entry(writer, i + 1, 2 + Math.floor(i / 2), writer + " " + (i + 1)));
  const a = rows("alice");
  const b = rows("bob");
  // Two malformed collisions with changed clocks. Own first copy and
  // destination precedence must hold even when the rejected copy sorts first.
  const collision = entry("alice", 1, 1, "discard");
  return [
    { name: "alice", seq: count + 1, ops: [...a.slice().reverse(), collision, "invalid"] },
    { name: "bob", seq: count + 1, ops: [collision, ...b, ...a.slice(count - count / 4)] },
  ];
}

function time(fn) {
  const start = performance.now();
  fn();
  return +(performance.now() - start).toFixed(3);
}

async function exercise(bytes, app, count) {
  const guest = await WebWasmApp.instantiate(bytes);
  const replicas = replicaPair(app, count);
  const input = JSON.stringify({ ...JSON.parse(guest.snapshot()), current: "alice", replicas });
  const [alice, bob] = replicas.map(r => reference(r.ops));
  const expected = reference([...alice, ...bob]);
  const logs = () => JSON.parse(guest.snapshot()).replicas.map(r => r.ops);
  const bytesIn = Buffer.byteLength(input);
  if (count === 1024) assert.ok(bytesIn > 65536);
  const restoreMs = time(() => guest.restore(input));
  assert.equal(logs()?.[0]?.length, count, app + " restore at " + bytesIn + " bytes");
  assert.deepEqual(logs(), [alice, bob]);
  const mergeMs = time(() => guest.update(1, "sync bob alice"));
  assert.deepEqual(logs(), [expected, bob]);
  const replayMs = time(() => guest.update(1, "sync bob alice"));
  assert.deepEqual(logs(), [expected, bob]);
  assert.match(JSON.parse(guest.snapshot()).last_msg, /new=0 /);
  const allMs = time(() => guest.update(1, "syncall"));
  assert.deepEqual(logs(), [expected, expected]);
  const saved = guest.snapshot();
  const reopened = await WebWasmApp.instantiate(bytes);
  reopened.restore(saved);
  assert.equal(reopened.snapshot(), saved);
  return { app, unique: expected.length, bytesIn, bytesOut: Buffer.byteLength(saved), restoreMs, mergeMs, replayMs, allMs };
}

async function testRecovery(bytes, app, baseline) {
  const command = app === "checklist"
    ? id => "add " + id + " Buy groceries"
    : id => "add " + id + " 2026-12-01 10:00 30 Planning";
  const original = await WebWasmApp.instantiate(baseline ?? bytes);
  original.update(1, command("first"));
  const saved = original.snapshot();
  const upgraded = await WebWasmApp.instantiate(bytes);
  upgraded.restore(saved);
  assert.equal(upgraded.snapshot(), saved);
  const tooLarge = saved.padEnd(1048577, " ");
  upgraded.restore(tooLarge);
  upgraded.update(1, command("blocked"));
  assert.ok(upgraded.snapshot() === tooLarge, "oversized save must remain unchanged");
  upgraded.restore(saved);
  assert.equal(upgraded.snapshot(), saved);
  const stored = JSON.parse(saved);
  const savedOps = stored.replicas[0].ops;
  assert.equal(savedOps.length, 1);
  stored.replicas = [
    { name: "alice", seq: 1, ops: [] },
    { name: "bob", seq: 1, ops: savedOps },
  ];
  for (const sync of ["sync bob alice", "syncall"]) {
    const guest = await WebWasmApp.instantiate(bytes);
    guest.restore(JSON.stringify(stored));
    guest.update(1, sync);
    guest.update(1, command("second"));
    const [writer] = JSON.parse(guest.snapshot()).replicas;
    assert.equal(writer.seq, 3);
    assert.deepEqual(writer.ops.map(op => op.split("\t").slice(0, 4)), [
      ["alice", "1", "1", "first"],
      ["alice", "2", "2", "second"],
    ]);
  }
}

for (const app of ["checklist", "cal-shared"]) {
  const filename = app + "-web.wasm";
  const current = await readFile(new URL("../web/apps/" + filename, import.meta.url));
  const baseline = process.env.ID_LOG_BASELINE
    ? await readFile(join(process.env.ID_LOG_BASELINE, filename)) : null;
  await testRecovery(current, app, baseline);
  for (const count of [4, 64, 256, 1024]) {
    if (baseline && count <= 256) {
      console.log(JSON.stringify({ version: "baseline", ...await exercise(baseline, app, count) }));
    }
    console.log(JSON.stringify({ version: "current", ...await exercise(current, app, count) }));
  }
}
