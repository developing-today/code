// Compare a real compiled Plaza guest in a separate process with a cold web
// guest. Both hosts are local fixtures; no browser, deployment, or user data.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { open } from "../examples/roc-web-wasm/test/continuation-fixtures.mjs";

const selected = "m1";
const save = JSON.stringify({
  form_id: "edit_task", action_id: "save_edit", values: { text: "Oat milk" },
});
const captures = app => ({
  snapshot: app.snapshot(), view: app.view(), records: app.records(),
});
const plaza = new URL("../apps/checklist/program/checklist.wasm", import.meta.url);
const web = new URL("../apps/checklist/web/checklist-web.wasm", import.meta.url);

async function produce() {
  const bytes = { plaza: await readFile(plaza) };
  const source = await open(bytes, "plaza", 0);
  for (const key of ["add m1 Milk", "select m1", "begin_edit"]) source.update(1, key);
  const checkpoint = captures(source);
  const packed = JSON.parse(checkpoint.snapshot);
  assert.equal(packed.selected_uid, selected);
  assert.equal(packed.editing, true);
  assert.match(checkpoint.view, /Edit selected task/);

  const accepted = await open(bytes, "plaza", 17);
  accepted.restore(checkpoint.snapshot);
  accepted.update(1, save);
  const cancelled = await open(bytes, "plaza", 18);
  cancelled.restore(checkpoint.snapshot);
  cancelled.update(1, "cancel_edit");
  const alternatives = { accepted: captures(accepted), cancelled: captures(cancelled) };
  assert.match(alternatives.accepted.view, /Oat milk/);
  assert.match(alternatives.cancelled.view, /Milk/);
  assert.doesNotMatch(alternatives.cancelled.view, /Oat milk/);
  assert.notEqual(alternatives.accepted.snapshot, alternatives.cancelled.snapshot);
  assert.equal(source.snapshot(), checkpoint.snapshot);
  process.stdout.write(JSON.stringify({ checkpoint, ...alternatives }));
}

async function compare() {
  // Record from a separate OS process. The web guest only sees the serialized
  // snapshot bytes, not the Plaza module instance or its in-memory state.
  const source = spawnSync(process.execPath, [fileURLToPath(import.meta.url), "--produce-plaza"], {
    encoding: "utf8", timeout: 20_000, maxBuffer: 1024 * 1024,
  });
  if (source.error) throw source.error;
  assert.equal(source.status, 0, source.stderr);
  const received = JSON.parse(source.stdout);
  const bytes = { web: await readFile(web) };

  const accepted = await open(bytes, "web", 91);
  const cancelled = await open(bytes, "web", 92);
  assert.notEqual(accepted.ex.memory, cancelled.ex.memory);
  for (const [app, command, expected] of [
    [accepted, save, received.accepted], [cancelled, "cancel_edit", received.cancelled],
  ]) {
    app.restore(received.checkpoint.snapshot);
    assert.deepEqual(captures(app), received.checkpoint);
    app.update(1, command);
    assert.deepEqual(captures(app), expected);
    assert.equal(JSON.parse(app.snapshot()).editing, false);
  }
  assert.match(accepted.view(), /Oat milk/);
  assert.match(cancelled.view(), /Milk/);
  assert.equal(JSON.parse(received.checkpoint.snapshot).editing, true);
  console.log("CHECKLIST_PLAZA_WEB_EDIT_HANDOFF_OK");
}

async function compareSnapshotLimit() {
  const bytes = { plaza: await readFile(plaza), web: await readFile(web) };
  const source = await open(bytes, "plaza", 0);
  for (const key of ["add m1 Milk", "select m1", "begin_edit"]) source.update(1, key);
  const original = source.snapshot();
  const limit = 1024 * 1024;
  const paddingBytes = limit - Buffer.byteLength(original);
  assert.ok(paddingBytes > 0);
  const atLimit = original + " ".repeat(paddingBytes);
  const overLimit = atLimit + " ";
  assert.equal(Buffer.byteLength(atLimit), limit);
  assert.equal(Buffer.byteLength(overLimit), limit + 1);
  const digest = value => createHash("sha256").update(value).digest("hex");

  for (const host of ["plaza", "web"]) {
    const accepted = await open(bytes, host, 17);
    accepted.restore(atLimit);
    assert.equal(accepted.snapshot(), original, host + " did not normalize the valid save");
    accepted.update(1, save);
    assert.match(accepted.view(), /Oat milk/);

    const preserved = await open(bytes, host, 18);
    preserved.restore(overLimit);
    assert.match(preserved.view(), /original retained read-only/);
    preserved.update(1, save);
    const readback = preserved.snapshot();
    assert.equal(Buffer.byteLength(readback), limit + 1);
    assert.equal(digest(readback), digest(overLimit), host + " altered the rejected bytes");
    assert.match(preserved.view(), /original retained read-only/);
  }
  assert.equal(source.snapshot(), original);
  console.log("CHECKLIST_BOTH_HOSTS_SNAPSHOT_LIMIT_OK");
}

if (process.argv.length === 2) {
  await compare();
  await compareSnapshotLimit();
}
else if (process.argv.length === 3 && process.argv[2] === "--produce-plaza") await produce();
else throw new Error("unexpected test arguments");
