import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { after, test } from "node:test";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { RunSession } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp, computeWasmSha256 } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { createReplayController, resolveReplayValidator, runReplayWorker } from "../player/replay-viewer.mjs";

const stage = mkdtempSync(join(tmpdir(), "replay-archive-"));
after(() => rmSync(stage, { recursive: true, force: true }));
mkdirSync(join(stage, "player/club"), { recursive: true });
mkdirSync(join(stage, "community"));
for (const file of ["runtime.mjs", "live-session.mjs", "run-replay.mjs"]) {
  cpSync(new URL("../../id/examples/roc-web-wasm/web/" + file, import.meta.url), join(stage, "player", file));
}
for (const file of ["player/replay-worker.mjs", "player/club/app-services.mjs", "player/club/score-proof.mjs", "community/target.mjs"]) {
  cpSync(new URL("../" + file, import.meta.url), join(stage, file));
}
const { checkArchivedRun, passiveView } = await import(pathToFileURL(join(stage, "player/replay-worker.mjs")));
const bytes = buildSyntheticRocWasmBytes();
const digest = await computeWasmSha256(bytes);
const guest = await WebWasmApp.instantiate(bytes, 17n);
const session = new RunSession({ appId: "sample", buildSha256: digest, seed: 17n, guest, checkpointStride: 1 });
session.start();
session.input("move");
session.end();
const bundle = session.exportBundle();
const header = bundle.header;
const changed = bytes.slice();
changed[Buffer.from(bytes).indexOf("IDW1:")] = 74;
const upgraded = await computeWasmSha256(changed);
const neverFetch = () => assert.fail("unexpected network");
const resolve = opts => resolveReplayValidator({ header, computeWasmSha256, fetchFn: neverFetch, ...opts });

test("Oracle: old content ID selects the original executable after upgrade, with exact checkpoints and local reuse", async () => {
  const original = await resolve({
    currentBytes: changed,
    fetchFn: async (url, init) => {
      assert.equal(url, "/try/validators/v1/sha256/" + digest + ".wasm");
      assert.equal(init.credentials, "omit");
      assert.equal(init.redirect, "error");
      assert.equal(init.referrerPolicy, "no-referrer");
      return new Response(bytes);
    },
  });
  assert.deepEqual(original, await resolve({ currentBytes: bytes }));
  const { verification, views } = await checkArchivedRun({ ...original, bundle });
  assert.equal(verification.verified, true);
  assert.equal(verification.finalStateHash, bundle.frames.at(-1).stateHash);
  assert.equal(views.length, bundle.frames.length);
  assert.notEqual(views[0], views.at(-1));
});

test("Oracle: local and graph alternatives may differ without changing a receipt or raising trust", async () => {
  const evidence = structuredClone(bundle);
  evidence.summary.receipt = { validatorSha256: digest, score: null };
  const before = JSON.stringify(evidence);
  const local = await resolve({ source: "file", file: new Blob([changed]) });
  const graph = await resolve({ source: "graph", id: upgraded, graph: async () => ({
    blobs: new Map([["a", bytes], ["b", changed]]),
  }) });
  assert.deepEqual(graph, local);
  const { verification } = await checkArchivedRun({ ...graph, bundle: evidence });
  assert.equal(verification.status, "diverged");
  assert.equal(verification.divergedAtSeq, 1);
  assert.notEqual(verification.expectedHash, verification.actualHash);
  assert.equal(verification.verified, false);
  assert.equal(JSON.stringify(evidence), before);
  // Append a valid custom section. Same machine, different content ID.
  const compatible = new Uint8Array([...bytes, 0, 2, 1, 97]);
  const match = await checkArchivedRun({ bundle, bytes: compatible, digest: await computeWasmSha256(compatible) });
  assert.equal(match.verification.status, "comparison");
  assert.equal(match.verification.verified, false);
});

test("Oracle: every one-digit ID mutation fails closed before compilation, as do missing and oversized artifacts", async () => {
  for (let k = 0; k < digest.length; ++k) {
    const id = digest.slice(0, k) + (digest[k] === "1" ? "0" : "1") + digest.slice(k + 1);
    await assert.rejects(resolve({ source: "archive", id, fetchFn: async () => new Response(bytes) }), /digest mismatch/);
  }
  await assert.rejects(resolve({ header: { buildSha256: "../ignored" } }), /Missing version/);
  await assert.rejects(resolve({ fetchFn: async () => new Response(null, { status: 404 }) }), /Missing validator/);
  await assert.rejects(resolve({ source: "file", file: { size: 17 << 20 } }), /16 MiB/);
  await assert.rejects(resolve({ source: "graph", graph: async () => ({ blobs: new Map() }) }), /Missing version/);
  await assert.rejects(checkArchivedRun({ bundle, bytes: changed, digest }), /digest mismatch/);
});

test("Oracle: no ambient imports, active media, or stale replay work survive isolation", async () => {
  // Minimal valid module importing a function from env.
  const imports = Uint8Array.from([0,97,115,109,1,0,0,0,1,4,1,96,0,0,2,9,1,3,101,110,118,1,102,0,0]);
  await assert.rejects(checkArchivedRun({ bundle, bytes: imports, digest: await computeWasmSha256(imports) }), /host imports/);
  assert.ok(passiveView('{"kind":"semantic","version":1,"root":{"kind":"image","src":"/side-effect"}}').startsWith(" "));
  let terminated = false;
  class HangingWorker {
    postMessage() {}
    terminate() { terminated = true; }
  }
  const states = [];
  const controller = createReplayController(bundle, { deps: {},
    simulate: signal => runReplayWorker({}, signal, HangingWorker),
    onState: state => states.push(state.verification?.status),
  });
  const pending = controller.verify();
  controller.close();
  await pending;
  assert.equal(terminated, true);
  assert.deepEqual(states, [undefined, "checking"]);
});
