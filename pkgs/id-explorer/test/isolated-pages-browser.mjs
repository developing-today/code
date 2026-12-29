// Exercise the actual two bundled isolation entrypoints in a browser.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { build } from "esbuild";
import { digest } from "../graph/pack.mjs";
import { graphPageSnapshot } from "../player/graph-pages.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const staged = process.env.ID_STAGED_ISOLATION;
const scripts = new Map();
for (const name of ["sandbox.mjs", "worker.mjs"]) {
  const script = staged ? await readFile(join(staged, name)) :
    (await build({ entryPoints: ["player/isolation/" + name], bundle: true,
      write: false, format: "esm" })).outputFiles[0].contents;
  scripts.set("/" + name, Buffer.from(script));
}
const ids = [1, 2, 3].map(x => digest(Uint8Array.of(x)));
const query = "names:art", { ref } = graphPageSnapshot(query, ids, 3);
const wants = JSON.stringify({ requests: [
  { cap: "graph.get", id: "page1", args: { ref, query, limit: 2, cursor: null } },
] });
const module = [...buildSyntheticRocWasmBytes({}, { wants })];
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage();
  const unexpected = [];
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin === "https://host.test") {
      if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html>" });
      if (scripts.has(url.pathname)) return route.fulfill({ contentType: "text/javascript", body: scripts.get(url.pathname) });
    }
    unexpected.push(url.pathname);
    return route.abort();
  });
  await page.goto("https://host.test/");
  const got = await page.evaluate(async ({ ref, query, ids, module }) => {
    const { graphPageSnapshot, runIsolated } = await import("./sandbox.mjs");
    const held = graphPageSnapshot(query, ids, 3);
    const bytes = new Uint8Array(module);
    const buildSha256 = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
      n => n.toString(16).padStart(2, "0")).join("");
    const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const record = JSON.stringify({ schema: "id.roc.admission/v1", app: "page", publisher: "probe",
      route: "first-party", approval: buildSha256, buildSha256, expires: Date.now() + 60000,
      abi: "id.roc-web-wasm/v1", libraries: [],
      priv: { askedFor: [{ op: "graph.get", ref }], canAskFor: [], noAdditional: true } });
    const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(record)));
    const input = { bytes, signature, record, actions: [{ op: "effects" }] };
    const host = { authority: keys.publicKey, status: () => "active", grants: new Set([ref]),
      publicGraph: { policy: "art", resolve: () => ({ visibility: "public" }),
        pages: { maxPageSize: 2, resolve: () => held, visible: (_, id) => id === ref || ids.includes(id) } } };
    const run = await runIsolated(input, host);
    if (!run.ok) throw Error(run.reason);
    host.publicGraph.replayRef = run.journalRef;
    const again = await runIsolated({ ...input, replay: run.events }, host);
    if (!again.ok || again.metering.bandwidthBytes !== 0) throw Error(again.reason || "transfer");
    return JSON.parse(new TextDecoder().decode(again.events[0].bytes));
  }, { ref, ids, query, module });
  assert.deepEqual(got, { items: ids.slice(0, 2), next: "2" });
  assert.deepEqual(unexpected, []);
  console.log("PASS bundled page projection and offline replay");
} finally { await browser.close(); }
