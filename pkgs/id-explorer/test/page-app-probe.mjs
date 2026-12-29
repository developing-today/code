// Shared conformance harness for the native cross-check and Chromium.
// The hash in the byte-for-byte comparison represents a common test
// admission. The browser run uses its own compiled WASM hash.
import { RunSession, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { createPageSession } from "../player/graph-page-session.mjs";
import { graphPageSnapshot } from "../player/graph-pages.mjs";

export async function exercisePages({ wasm, buildSha256, query, ids, replay }) {
  const snapshot = graphPageSnapshot(query, ids, 5);
  const app = await WebWasmApp.instantiate(wasm, 13n);
  const run = new RunSession({ appId: "viewer", guest: app, seed: 13n });
  run.start();
  run.input(JSON.stringify({ query, ref: snapshot.ref }));
  const session = createPageSession({
    admission: { publisher: "host", app: "viewer", buildSha256,
      allowed: [snapshot.ref], expires: Date.now() + 120_000 },
    policy: "viewer-policy", budget: { source: "page-test", maxOpen: 1, maxObjectBytes: 1 << 20,
      inFlightBytes: 1 << 20, bandwidthBytes: 1 << 20, outputBytes: 1 << 20, effects: 8 },
    maxPageSize: 2, active: ref => ref === snapshot.ref,
    visible: (_, ref) => ref === snapshot.ref || ids.includes(ref), resolve: () => snapshot,
    replay: replay?.events, replayRef: replay?.journalRef,
  });
  for (let i = 0; i < 3; i++) {
    if (await session.issue(run) !== 1) throw Error("missing page");
    if (!i) app.restore(app.snapshot());
  }
  if (await session.issue(run) || JSON.stringify(JSON.parse(app.view())) !== JSON.stringify(ids)) throw Error("wrong output");
  if (app.recordsRaw() !== "{}") throw Error("page IDs in public records");
  run.end();
  const check = await verifyRunTranscript(run.exportBundle(), {
    createGuest: () => WebWasmApp.instantiate(wasm, 13n), requireEffects: true, yieldAsync: false,
  });
  if (!check.ok) throw Error(JSON.stringify(check));
  const result = session.finish();
  if (replay && (replay.journalRef !== result.journalRef || result.metering.bandwidthBytes !== 0))
    throw Error("wrong replay");
  return result;
}
