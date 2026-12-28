// Native conformance oracle. Run from the Rust test with Node 24.
// Emits the observed page events and private journal references.
import { readFile } from "node:fs/promises";
import { exercisePages } from "./page-app-probe.mjs";
import assert from "node:assert/strict";
import { digest } from "../graph/pack.mjs";
import { graphPageSnapshot, pageReaders } from "../player/graph-pages.mjs";
import { createGraphStreamHost } from "../player/graph-stream.mjs";
import { journalRef, workerPolicy } from "../player/isolation/reads.mjs";

const ids = Array.from({ length: 5 }, (_, n) => digest(Uint8Array.of(n)));
const admission = { publisher: "host", app: "viewer", buildSha256: "a".repeat(64) };
const policy = workerPolicy(admission, "viewer-policy");
const budget = { source: "native-conformance", maxOpen: 1, maxObjectBytes: 1 << 20,
  inFlightBytes: 1 << 20, bandwidthBytes: 1 << 20, outputBytes: 1 << 20, effects: 8 };
const rows = [];
for (const query of ["links:" + ids[0], "names:owner/", "search:café"]) {
  const snapshot = graphPageSnapshot(query, ids, ids.length);
  const options = pageReaders({ maxPageSize: 2, resolve: () => snapshot,
    visible: (_, id) => id === snapshot.ref || ids.includes(id) });
  async function read(replay) {
    const host = createGraphStreamHost({ ...options, budget, policy, replay });
    let cursor = null;
    const events = [];
    do {
      const answer = await host.page("p" + events.length, { query, limit: 2, cursor, snapshot: snapshot.ref });
      cursor = answer.value.cursor;
      events.push(JSON.stringify(answer));
    } while (cursor);
    if (replay) assert.equal(host.metering().bandwidthBytes, 0);
    return { events, journal: host.finish() };
  }
  const { events, journal } = await read();
  assert.deepEqual((await read(journal)).events, events);
  if (process.env.ID_GRAPH_PAGES_WEB) {
    const wasm = await readFile(process.env.ID_GRAPH_PAGES_WEB);
    const result = await exercisePages({ wasm, ids, query, buildSha256: admission.buildSha256 });
    assert.equal(result.journalRef, journalRef(journal));
  }
  rows.push({ snapshot: snapshot.ref, events, receipt: journalRef(journal) });
}
process.stdout.write(JSON.stringify(rows));
