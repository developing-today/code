// Optional integration test. Build apps/core-graph/web/core-graph-web.wasm
// first. All requests terminate in this process, including the graph API.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { DatabaseSync } from "node:sqlite";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphResponse, putChunkedPack } from "../src/graph.mjs";
import { makeD1Adapter, makeR2Mock } from "./e2e-teamwork/helpers/doubles.mjs";

const blob = new Uint8Array(), hash = digest(blob);
const file = { kind: "file", format: "text", label: "empty", sources: [], size: 0, hash };
const object = descriptor(file);
const scripts = new Map();
for (const name of ["sandbox.mjs", "worker.mjs"]) {
  const bundle = await build({ entryPoints: ["player/isolation/" + name], bundle: true,
    write: false, format: "esm" });
  scripts.set("/" + name, Buffer.from(bundle.outputFiles[0].contents));
}
const wasm = await readFile(new URL("../../id/apps/core-graph/web/core-graph-web.wasm", import.meta.url));
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
const db = new DatabaseSync(":memory:");
try {
  const env = { GRAPH: makeD1Adapter(db), GRAPH_BLOBS: makeR2Mock() };
  await putChunkedPack(env.GRAPH, env.GRAPH_BLOBS, [file], { blobs: new Map([[hash, blob]]) });
  const page = await browser.newPage({ viewport: { width: 390, height: 840 } });
  const requests = [], unexpected = [];
  await page.context().route("**/*", async route => {
    const request = route.request(), url = new URL(request.url());
    if (url.origin === "https://host.test") {
      if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html>" });
      if (scripts.has(url.pathname)) return route.fulfill({ contentType: "text/javascript", body: scripts.get(url.pathname) });
      if (url.pathname === "/core.wasm") return route.fulfill({ contentType: "application/wasm", body: wasm });
      if (url.pathname === "/try/graph/api") {
        const headers = request.headers(), ref = url.searchParams.get("blob");
        const response = await graphResponse(new Request(url, { headers }), env);
        requests.push([ref, headers.range, response.status, response.headers.get("content-length")]);
        return route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers),
          body: Buffer.from(await response.arrayBuffer()) });
      }
    }
    unexpected.push(url.pathname);
    return route.abort();
  });
  await page.goto("https://host.test/");
  for (const ref of [object, hash]) {
    const result = await page.evaluate(async ({ ref, file }) => {
      const { runIsolated } = await import("./sandbox.mjs");
      const bytes = new Uint8Array(await (await fetch("/core.wasm")).arrayBuffer());
      const buildSha256 = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
        n => n.toString(16).padStart(2, "0")).join("");
      const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
      const record = JSON.stringify({ schema: "id.roc.admission/v1", app: "core-graph", publisher: "probe",
        route: "first-party", approval: buildSha256, buildSha256, expires: Date.now() + 60000,
        abi: "id.roc-web-wasm/v1", libraries: [],
        priv: { askedFor: [{ op: "graph.get", ref }], canAskFor: [], noAdditional: true } });
      const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(record)));
      const input = { bytes, signature, record, actions: [
        { op: "input", participant: 1, text: "inspect " + ref },
        { op: "effects" }, { op: "view" }, { op: "records" }, { op: "snapshot" },
      ] };
      const host = { authority: keys.publicKey, status: () => "active", grants: new Set([ref]),
        publicGraph: { policy: "public-read", resolve: ({ object }) => object === ref ? { visibility: "public", file } : null } };
      const live = await runIsolated(input, host);
      if (!live.ok) throw Error(live.reason);
      const event = live.events[0];
      if (!event.scalar || event.error || event.ref !== ref || event.bytes.length) throw Error(event.error || "binding");
      host.publicGraph.replayRef = live.journalRef;
      host.budget = { bandwidthBytes: 0 };
      const again = await runIsolated({ ...input, replay: live.events }, host);
      if (!again.ok || again.metering.bandwidthBytes || again.journalRef !== live.journalRef)
        throw Error(again.reason || "replay");
      return { live: live.results, again: again.results };
    }, { ref, file });
    assert.deepEqual(result.again, result.live);
    assert.ok(result.live[0].includes("Graph text " + hash));
    assert.ok(!result.live[1].includes(hash) && !result.live[1].includes(object));
  }
  assert.deepEqual(requests, [object, hash].map(ref => [ref, undefined, 200, "0"]));
  assert.deepEqual(unexpected, []);
  console.log("PASS Core Graph empty reads by descriptor and content, public API and offline replay in Chromium");
} finally {
  db.close();
  await browser.close();
}
