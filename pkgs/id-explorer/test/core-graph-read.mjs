// Cross-host oracle used by the native test. Only the real shipped app
// is accepted. The caller supplies its compiled WebAssembly path.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { createGraphReader } from "../player/graph-read.mjs";

const wasm = await readFile(process.env.ID_GRAPH_CORE_WEB);
const bytes = new TextEncoder().encode("café"), hash = digest(bytes);
const file = { format: "text", kind: "file", label: "text", size: bytes.length, sources: [], hash };
const object = descriptor(file);
const rows = {};
for (const ref of [object, hash]) {
  const app = await WebWasmApp.instantiate(wasm, 13n);
  app.update(1, "inspect " + ref);
  const pending = app.snapshot();
  const requests = app.wants().requests;
  assert.deepEqual(requests, [{ id: "read1", cap: "graph.get", args: { ref } }]);
  const read = createGraphReader({ digest, descriptor, objects: new Map(),
    upstreams: [{ object: async id => id === ref && bytes, describe: async id => id === object && file }] });
  const value = await read(requests[0].args);
  const answer = { cap: "result", id: requests[0].id, ok: true, value };
  app.sendHostEvent(answer);
  assert.match(app.view(), /café/);
  assert.doesNotMatch(app.recordsRaw(), /café/);
  assert.doesNotMatch(app.snapshot(), /café/);
  assert.deepEqual(app.wants().requests, []);
  const offline = await WebWasmApp.instantiate(wasm, 13n);
  offline.restore(pending);
  offline.sendHostEvent(answer);
  assert.equal(offline.view(), app.view());
  assert.equal(offline.snapshot(), app.snapshot());
  rows[ref] = { event: JSON.stringify(answer), view: app.view(), snapshot: app.snapshot(), records: app.recordsRaw() };
}
process.stdout.write(JSON.stringify(rows));
