// Optional integration test. Build the Core Graph browser module first.
// No fixture binary, live graph or pre-authorized guest is substituted.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { descriptor, digest } from "../graph/pack.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { createWorker, encode } from "./owned-checklist-fixture.mjs";

const path = new URL("../../id/apps/core-graph/web/core-graph-web.wasm", import.meta.url);
const bytes = new Uint8Array(await readFile(path));
const buildSha256 = createHash("sha256").update(bytes).digest("hex");
const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const message = "café by the sea";
const data = encode(message), hash = digest(data);
const file = { kind: "file", label: "message", format: "text", hash, size: data.length, sources: [] };
for (const ref of [hash, descriptor(file)]) {
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app: "core-graph", publisher: "id-ci",
    route: "first-party", buildSha256, approval: buildSha256, expires: Date.now() + 180_000,
    abi: "id.roc-web-wasm/v1", libraries: [],
    priv: { askedFor: [{ op: "graph.get", ref }], canAskFor: [], noAdditional: true },
  });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, encode(record)));
  const input = { bytes, record, signature, seed: 13n, actions: [
    { op: "input", participant: 1, text: "inspect " + ref },
    { op: "effects" }, { op: "view" }, { op: "records" }, { op: "snapshot" },
  ] };
  let count = 0;
  const host = {
    authority: keys.publicKey, status: () => "active", grants: new Set([ref]), createWorker,
    budget: { source: "core-graph-isolation", timeMs: 15000 },
    publicGraph: { policy: "public-scalar", resolve: ({ object }) =>
      object === ref ? { visibility: "public", file } : null,
      local(key) { count++; assert.equal(key, hash); return data; } },
  };
  const run = await runIsolated(input, host);
  assert.equal(run.ok, true, run.reason);
  assert.equal(count, 1);
  assert.equal(run.events.length, 1);
  const { scalar, ...entry } = run.events[0];
  assert.deepEqual(entry, { id: "read1", ref, bytes: data });
  assert.match(scalar, /^content\/raw-blake3-256\.[a-f0-9]{64}$/);
  host.publicGraph.replayRef = run.journalRef;
  assert.ok(run.results[0].includes(message));
  assert.ok(!run.results[1].includes(message));
  const offline = await runIsolated({ ...input, replay: run.events }, host);
  assert.equal(offline.ok, true, offline.reason);
  assert.deepEqual(offline.results, run.results);
  assert.equal(offline.metering.bandwidthBytes, 0);
  assert.equal(count, 1);
  host.grants.clear();
  const denied = await runIsolated(input, host);
  assert.equal(denied.ok, false);
  assert.equal(count, 1);
  console.log("PASS Core Graph isolated read, offline replay and grant withdrawal", ref, run.metering.fuel);
}
