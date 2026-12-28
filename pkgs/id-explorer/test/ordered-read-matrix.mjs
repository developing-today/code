// One vector across a JS host, Chromium's public IndexedDB and workerd SQLite.
// Each phase reopens the reader. No deployed Worker, identity or public route.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { publicOrderedCache } from "../graph/ordered-cache.mjs";
import { capacity, expectations, probe } from "./ordered-read-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

async function harness(contents, external = []) {
  const { outputFiles } = await build({ stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)),
    contents }, external, bundle: true, format: "esm", platform: "browser", write: false });
  return outputFiles[0].text;
}

async function check(run) {
  for (const [phase, expected] of Object.entries(expectations)) {
    assert.deepEqual(await run(phase), expected, phase);
  }
}

test("ordered read matrix on a disconnected host", async () => {
  let cache = new Map();
  const store = {
    get: key => structuredClone(cache.get(key)),
    async transaction(job) {
      const next = structuredClone(cache);
      const result = await job({ get: key => next.get(key), put: (k, v) => next.set(k, v), delete: k => next.delete(k) });
      cache = next;
      return result;
    },
  };
  await check(phase => probe(publicOrderedCache({ store, scope: "anonymous-v1", bytes: capacity(phase) }), phase));
});

test("ordered read matrix across IndexedDB page reloads", async t => {
  const js = await harness(`
    import { browserObjects } from "./player/graph-read.mjs";
    import { publicOrderedCache } from "./graph/ordered-cache.mjs";
    import { capacity, probe } from "./test/ordered-read-fixture.mjs";
    export const run = phase => probe(publicOrderedCache({
      store: browserObjects(), scope: "anonymous-v1", bytes: capacity(phase),
    }), phase);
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
    import { publicOrderedCache } from "./graph/ordered-cache.mjs";
    import { capacity, probe } from "./test/ordered-read-fixture.mjs";
    export class TestStore {
      constructor(state) { this.store = state.storage; }
      async fetch(request) {
        const phase = new URL(request.url).pathname.slice(1);
        const cache = publicOrderedCache({ store: this.store, scope: "anonymous-v1", bytes: capacity(phase) });
        return Response.json(await probe(cache, phase));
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

test("IndexedDB adopts prior public entries once and rolls back interrupted eviction", async t => {
  const js = await harness(`
    import { browserObjects } from "./player/graph-read.mjs";
    import { publicOrderedCache } from "./graph/ordered-cache.mjs";
    import { orderedKey } from "./graph/ordered-reads.mjs";
    import { digest } from "./graph/pack.mjs";
    export async function run() {
      const raw = browserObjects(), scope = "anonymous-v1";
      const a = new Uint8Array(320).fill(6), b = new Uint8Array(320).fill(7);
      const key = value => orderedKey(scope, "public", digest(value));
      const other = orderedKey(scope, "private", digest(a));
      await raw.set(other, a);
      await raw.set(key(a), a);
      const failures = [];
      const interrupted = {
        get: raw.get,
        transaction: job => raw.transaction(tx => job({ ...tx, async put(k, v) {
          await tx.put(k, v);
          if (k === key(b)) throw Error("interrupted after data write");
        } })),
      };
      const cache = store => publicOrderedCache({ store, scope, bytes: 600 });
      try { await cache(interrupted).set(key(b), b); } catch (err) { failures.push(err.message); }
      const result = [(await raw.get(key(a)))?.[0], !await raw.get(key(b))];
      const first = cache(raw), otherTab = cache(browserObjects());
      const keep = first.keep([digest(a)]);
      a[0] = 42;
      await keep;
      try { await otherTab.set(key(b), b); } catch (err) { failures.push(err.message); }
      a[0] = 6;
      result.push((await otherTab.get(key(a)))?.[0], !await otherTab.get(other));
      await first.remove(digest(a));
      await otherTab.set(key(b), b);
      return [failures, ...result, (await raw.get(other))?.[0], (await first.get(key(b)))?.[0]];
    }
  `);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await page.route("https://host.test/**", route => route.fulfill(route.request().url().endsWith(".mjs")
    ? { contentType: "text/javascript", body: js }
    : { contentType: "text/html", body: "<!doctype html>" }));
  await page.goto("https://host.test/");
  const result = await page.evaluate(async () => (await import("./run.mjs")).run());
  assert.deepEqual(result, [["interrupted after data write", "quota"], 6, true, 6, true, 6, 7]);
});

test("the hosted player retires only a confirmed name miss, even after an offline reload", async t => {
  const js = await harness(`
    export { browserGraphReader } from "./graph/browser-ordered.mjs";
    export { browserObjects, localGraphFields, resolveGraphRead, verifyLocalGraph } from "./player/graph-read.mjs";
    export { createLocalRunStore } from "./player/replay-viewer.mjs";
    export * as api from "../id/examples/roc-web-wasm/web/live-session.mjs";
    export function guest(name) {
      let data = null;
      return {
        reset() { data = null; }, update() {},
        sendHostEvent(event) { data = event.value.data; },
        wants: () => ({ requests: data ? [] : [{ id: "art", cap: "graph.get", args: { name } }] }),
        snapshot: () => JSON.stringify({ data }), records: () => ({ data }),
      };
    }
  `, ["./runtime.mjs", "./renderer.mjs", "./live-session.mjs"]);
  const { digest } = await import("../graph/pack.mjs");
  const bytes = new TextEncoder().encode("saved drawing"), ref = digest(bytes);
  const name = "u-" + "d".repeat(64) + "/drawing";
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage();
  let mode = "online", lookups = 0, downloads = 0;
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://host.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html>" });
    if (url.pathname === "/run.mjs") return route.fulfill({ contentType: "text/javascript", body: js });
    if (url.pathname !== "/try/graph/api") return route.abort();
    if (url.searchParams.get("blob") === ref) {
      downloads++;
      return route.fulfill({ body: Buffer.from(bytes) });
    }
    if (url.searchParams.get("name") !== name) return route.abort();
    lookups++;
    if (mode === "offline") return route.abort();
    if (mode === "page") return route.fulfill({ status: 404, body: "Gateway page" });
    if (mode === "missing") return route.fulfill({ status: 404, json: { error: "Unknown graph name" } });
    return route.fulfill({ json: { name, target: ref, version: "1.0", via: "newest", seq: 37 } });
  });
  const ask = async offline => {
    await page.goto("https://host.test/");
    return page.evaluate(async ({ name, offline }) => {
      const { browserGraphReader } = await import("./run.mjs");
      const read = browserGraphReader({ offline });
      const one = () => read({ name }).then(v => [v.data, v.via], e => e.code);
      return Promise.all([one(), one()]);
    }, { name, offline });
  };
  const fresh = ["saved drawing", "newest"], kept = ["saved drawing", "kept"];
  const unresolved = ["unavailable", "unavailable"];
  assert.deepEqual(await ask(true), unresolved);
  assert.deepEqual([lookups, downloads], [0, 0]);
  assert.deepEqual(await ask(false), [fresh, fresh]);
  assert.deepEqual([lookups, downloads], [1, 1]);
  for (mode of ["offline", "page"]) assert.deepEqual(await ask(false), [kept, kept]);
  assert.deepEqual(await ask(true), [kept, kept]);
  // Record a warm, disconnected answer in the profile store. Retire the
  // anonymous name, reload and verify with only that run's saved frames.
  const runId = await page.evaluate(async name => {
    const { api, guest, browserGraphReader, localGraphFields, resolveGraphRead, createLocalRunStore } = await import("./run.mjs");
    const run = new api.RunSession({ appId: "art", guest: guest(name), clock: () => 100 });
    run.start();
    const [call] = run.issueEffects(r => r.cap === "graph.get");
    let binding;
    const value = await browserGraphReader({ offline: true })(call.request.args, row => { binding = row; });
    resolveGraphRead(run, call, value, binding, api);
    run.end();
    const record = { runId: run.runId, ...run.exportBundle(), ...localGraphFields(run) };
    if (!(await createLocalRunStore().putRun(record)).stored) throw Error("run was not saved");
    return run.runId;
  }, name);
  mode = "missing";
  assert.deepEqual(await ask(false), ["not_found", "not_found"]);
  // The confirmed miss retires the binding. It is not a durable negative.
  assert.deepEqual(await ask(true), unresolved);
  assert.deepEqual([lookups, downloads], [4, 1]);
  assert.equal(await page.evaluate(async ref => {
    const { browserGraphReader } = await import("./run.mjs");
    return (await browserGraphReader({ offline: true })({ ref })).data;
  }, ref), "saved drawing");
  assert.deepEqual(await page.evaluate(async ({ runId, name }) => {
    const { api, guest, verifyLocalGraph, createLocalRunStore } = await import("./run.mjs");
    const saved = await createLocalRunStore().getRun(runId);
    verifyLocalGraph(saved, api);
    const { header, frames, summary } = saved;
    const replay = await api.verifyRunTranscript({ format: "id.run/v1", header, frames, summary },
      { createGuest: () => guest(name), requireEffects: true, yieldAsync: false, yieldStride: 1 });
    return [replay.ok, saved.graphBindings[0].binding];
  }, { runId, name }), [true, { target: ref, version: "1.0", via: "kept", seq: 37 }]);
  assert.deepEqual([lookups, downloads], [4, 1]);
  // Upgrade an older origin without discarding its existing offline copy.
  await page.evaluate(async ({ name, ref }) => {
    const { browserObjects } = await import("./run.mjs");
    await browserObjects().set("name:" + name + "@", { binding: { target: ref, version: "1.0" } });
  }, { name, ref });
  assert.deepEqual(await ask(true), [kept, kept]);
  assert.deepEqual(await ask(false), ["not_found", "not_found"]);
  assert.deepEqual(await ask(true), unresolved);
  assert.deepEqual([lookups, downloads], [5, 1]);
});
