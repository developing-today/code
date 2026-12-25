import test from "node:test";
import assert from "node:assert/strict";
import { runServices, inspect } from "../src/run-evidence.mjs";
import { inspectReplay } from "../src/replay-library.mjs";
import { openEvidence } from "../player/replays/evidence.mjs";

test("archived receipts retrieve only the referenced signed bytes with no original URL or score lookup", async () => {
  const blobs = new Map();
  const storage = { get: () => null, transaction: callback => callback(storage), put() {} };
  const bucket = { put(path, bytes) { blobs.set(path.split("/").pop(), bytes); } };
  const api = runServices(storage, bucket, "https://test.invalid");
  const key = await api.runKey();
  const data = { header: { runId: "unique_session_1", format: "id.run/v1" }, frames: [] };
  const run = await api.publishRunEvidence({ kind: "run", data });
  const receipt = { format: "id.run.receipt/v1", runId: data.header.runId, objectId: run.id,
    replayUrl: "https://test.invalid/not-allowed" };
  const item = await api.publishRunEvidence({ kind: "receipt", data: receipt, previous: run.id });
  const selected = await inspectReplay(blobs.get(item.id), { inspect, pins: [key.publicKey] }, item.id);
  let reads = 0;
  const bundle = await openEvidence(selected, key, inspect, id => {
    reads++;
    assert.equal(id, run.id);
    return blobs.get(id);
  });
  assert.deepEqual(bundle.summary.receipt, receipt);
  assert.deepEqual(bundle.header, data.header);
  assert.equal(reads, 1);
  await assert.rejects(openEvidence(selected, key, inspect, () => selected.bytes), /mismatch/);
  await assert.rejects(openEvidence(selected, { ...key, publicKey: "0".repeat(64) }, inspect, () => {
    throw Error("unexpected fetch");
  }), /mismatch/);
});
