// One vector across a JS host, Chromium's public IndexedDB and workerd SQLite.
// Each phase reopens the reader. No deployed Worker, identity or public route.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { expectations, probe } from "./ordered-read-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

async function harness(contents) {
  const { outputFiles } = await build({ stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)),
    contents }, bundle: true, format: "esm", platform: "browser", write: false });
  return outputFiles[0].text;
}

async function check(run) {
  for (const [phase, expected] of Object.entries(expectations)) {
    assert.deepEqual(await run(phase), expected, phase);
  }
}

test("ordered read matrix on a disconnected host", async () => {
  const cache = new Map();
  await check(phase => probe(cache, phase));
});

test("ordered read matrix across IndexedDB page reloads", async t => {
  const js = await harness(`
    import { browserObjects } from "./player/graph-read.mjs";
    import { probe } from "./test/ordered-read-fixture.mjs";
    export const run = phase => probe(browserObjects(), phase);
  `);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await page.route("**/*", route => {
    const url = route.request().url();
    if (url === "https://host.test/") return route.fulfill({ contentType: "text/html", body: "<!doctype html>" });
    if (url === "https://host.test/run.mjs") return route.fulfill({ contentType: "text/javascript", body: js });
    return route.abort();
  });
  await check(async phase => {
    await page.goto("https://host.test/");
    return page.evaluate(async phase => (await import("./run.mjs")).run(phase), phase);
  });
});

test("ordered read matrix across workerd SQLite requests", async t => {
  const contents = await harness(`
    import { probe } from "./test/ordered-read-fixture.mjs";
    export class TestStore {
      constructor(state) {
        this.cache = { get: key => state.storage.get(key), set: (key, value) => state.storage.put(key, value) };
      }
      async fetch(request) {
        return Response.json(await probe(this.cache, new URL(request.url).pathname.slice(1)));
      }
    }
    export default { fetch(request, env) {
      return env.STORE.get(env.STORE.idFromName("anonymous")).fetch(request);
    } };
  `);
  const options = { workers: [{ name: "read-check", compatibilityDate: "2026-10-01",
    modules: [{ type: "ESModule", path: "read.mjs", contents }],
    durableObjects: { STORE: { className: "TestStore", useSQLite: true } },
  }] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  await check(async phase => {
    const response = await mf.dispatchFetch("https://host.test/" + phase);
    assert.equal(response.status, 200);
    return response.json();
  });
});

test("direct Worker peers exchange one verified batch, recheck access and refuse redirects", async t => {
  const shared = `
    import { digest, descriptor } from "./graph/pack.mjs";
    const bytes = new TextEncoder().encode("portable drawing");
    const file = { kind: "file", format: "text", label: "example", size: bytes.length,
      sources: [], hash: digest(bytes) };
    const object = descriptor(file);
  `;
  const sender = await harness(shared + `
    import { orderedPeer } from "./src/ordered-peer.mjs";
    export default { fetch(request) {
      const path = new URL(request.url).pathname;
      if (path === "/redirect") return Response.redirect("https://other.invalid/", 307);
      let live = true;
      return orderedPeer({
        node: "home", policy: "public", maxHops: 2,
        session: () => path === "/unknown" ? null : { node: "client", current: () => live },
        authorize: (_, row) => row.args.ref === object && path !== "/withheld",
        resolve(_, args, route) {
          if (args.ref !== object || route.left !== 2 || route.visited.join(",") !== "client")
            throw Error("path mismatch");
          return { status: "ok", object, file };
        },
        source() {
          if (path === "/withdraw") live = false;
          return bytes;
        },
      })(request);
    } };
  `);
  const receiver = await harness(shared + `
    import { orderedHttp, orderedReads } from "./graph/ordered-reads.mjs";
    export default { async fetch(request, env) {
      const path = new URL(request.url).pathname;
      let calls = 0, http = null;
      const peer = orderedHttp({ id: "home", forward: true, endpoint: "https://peer.internal" + path,
        async transport(url, init) {
          calls++;
          if (path === "/cycle") {
            const body = JSON.parse(init.body);
            body.path.visited.push("home");
            init.body = JSON.stringify(body);
          }
          const res = await env.PEER.fetch(new Request(url, init));
          http = res.status;
          return res;
        } });
      const read = orderedReads({ node: "client", scope: "anon", policy: "public", cache: new Map(),
        current: () => true, authorize: () => true, authority: () => "home", verify: () => true,
        upstreams: [peer], canForward: () => true });
      const [a, b] = await Promise.all([read({ ref: object }), read({ ref: object })]);
      return Response.json([a.status, b.status, a.value?.data ?? null, calls, http]);
    } };
  `);
  const mod = (name, contents) => ({ name, compatibilityDate: "2026-10-01",
    modules: [{ type: "ESModule", path: name + ".mjs", contents }] });
  const options = { workers: [{ ...mod("client", receiver), serviceBindings: { PEER: "home" } }, mod("home", sender)] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const read = async path => (await mf.dispatchFetch("https://client.test/" + path)).json();
  assert.deepEqual(await read("ok"), ["ok", "ok", "portable drawing", 1, 200]);
  for (const path of ["unknown", "cycle", "redirect"])
    assert.deepEqual(await read(path), ["unavailable", "unavailable", null, 1, path === "redirect" ? 307 : 403]);
  for (const path of ["withdraw", "withheld"])
    assert.deepEqual(await read(path), ["denied-by-classification", "denied-by-classification", null, 1, 200]);
});
