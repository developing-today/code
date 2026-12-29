// Cross-language oracle for id-worlds::world_native::graph_reads. Send only
// test observations to the compiled Rust test, never a new graph format.
import assert from "node:assert/strict";
import { storeChunkedObject } from "../graph/chunks.mjs";
import { digest } from "../graph/pack.mjs";
import { createPullSource, pullResponse, webPull } from "../graph/read-pull.mjs";
import { createGraphStreamHost, READ_WINDOW } from "../player/graph-stream.mjs";
import { journalRef, workerPolicy } from "../player/isolation/reads.mjs";

const bytes = new Uint8Array(384 << 10).fill(83);
bytes.fill(105, 256 << 10);
const nodes = new Map(), chunks = new Map();
const store = {
  putNode(id, file, data) { nodes.set(id, data); },
  getNode: id => nodes.get(id),
  putChunk(hash, data) { chunks.set(hash, data); },
  getChunk: hash => chunks.get(hash),
  getFragment: (hash, offset, count) => chunks.get(hash).slice(offset, offset + count),
};
const sample = await storeChunkedObject([bytes], store, { maxBytes: bytes.length });
const empty = await storeChunkedObject([], store, { maxBytes: 0 });
const budget = { source: "native-conformance", maxObjectBytes: bytes.length, inFlightBytes: READ_WINDOW,
  maxOpen: 1, effects: 32, outputBytes: bytes.length, bandwidthBytes: 1 << 20 };

const policy = workerPolicy({ publisher: "probe", app: "fixture", buildSha256: "a".repeat(64) }, "worker-grant-v1");
async function observe(start, end, { id: object, file } = sample) {
  const source = createPullSource({
    authorize: id => id === object, lookup: () => ({ file, store }), maxObjectBytes: bytes.length,
  });
  const pull = webPull("https://id.test/internal/pull", (url, options) => pullResponse(new Request(url, options), source));
  const host = createGraphStreamHost({
    policy, authorize: binding => binding.object === object, budget, pull,
  });
  const range = host.open({ object, file, start, end });
  const frames = [];
  for (;;) {
    const event = await range.next("read0");
    frames.push(digest(new TextEncoder().encode(JSON.stringify(event))));
    if (event.value.done) break;
  }
  const journal = host.finish();
  assert.deepEqual(new Uint8Array(Buffer.concat(journal.map(e => e.bytes))), bytes.slice(start, end));
  return { frames, journal: journalRef(journal), bandwidth: host.metering().bandwidthBytes };
}
process.stdout.write(JSON.stringify({
  object: sample.id, full: await observe(0, bytes.length), range: await observe(7, 26),
  eof: await observe(bytes.length, bytes.length), point: await observe(7, 7), empty: await observe(0, 0, empty),
}));
