import assert from "node:assert/strict";
import test from "node:test";
import { createRequire } from "node:module";
import { build } from "esbuild";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { defaultWeights, NamespaceWeights, readPublishedWeights, weightsPath } from "../src/namespace-weights.mjs";
import { fetchPublishedWeights } from "../src/namespace-ranking-reader.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { origin, worker } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const path = origin + weightsPath;
const vector = values => ({ schema:"id.namespace.weights/v1", kind:"text", values });
const base = vector(defaultWeights("text"));
const current = vector({ ...base.values, age:17, edits:0 });
const missing = "content/raw-blake3-256." + "5".repeat(64);

test("publication reads leave an unconfigured catalog empty and fail closed on a corrupt vector", async t => {
  const db = catalogDb();
  t.after(db.close);
  const authority = new NamespaceAuthority(db);
  const read = id => readPublishedWeights(new Request(path + id), authority);
  assert.equal(read(missing).status, 404);
  assert.deepEqual(authority.sql("SELECT name FROM sqlite_schema WHERE name LIKE 'ranking_%'"), []);
  const weights = new NamespaceWeights(authority, { operator:"5".repeat(64), userKey:()=>null });
  const id = (await weights.prepare(null,"text"))(null,"text").version;
  assert.deepEqual(await read(id).json(), base);
  authority.sql("INSERT INTO ranking_public_weights VALUES(?,?)", missing, JSON.stringify(base));
  const response = read(missing);
  assert.equal(response.status, 503);
  assert.equal(await response.text(), "");
  assert.equal(response.headers.get("cache-control"), "no-store");
});

test("the public worker advertises a by-version path and refuses aliases and extra selectors", async t => {
  const site = await worker(t);
  const discovery = await (await site.dispatchFetch(origin + "/.well-known/id-graph")).json();
  assert.equal(discovery.rankingWeights, path);
  for (const ref of ["", "latest", missing, missing.toUpperCase(), missing + "?reader=local", missing + "/extra"]) {
    const response = await site.dispatchFetch(path + ref);
    assert.equal(response.status, 404, ref);
    assert.equal(response.headers.get("cache-control"), "no-store");
    assert.equal(await response.text(), "");
  }
  for (const method of ["PUT", "DELETE", "POST"]) {
    const response = await site.dispatchFetch(path + missing, { method });
    assert.equal(response.status, 405);
    assert.equal(response.headers.get("allow"), "GET, HEAD");
  }
});

// Populate the real catalog in its constructor. There is no fixture route
// or alternate authentication mechanism in the production entry point.
test("GET and HEAD expose only the exact published vector across reader and operator updates", async t => {
  const { outputFiles } = await build({
    stdin: { resolveDir:process.cwd(), contents:`
      import { PublicLaunchpad } from "./src/public.ts";
      import { NamespaceWeights, signWeights } from "./src/namespace-weights.mjs";
      export { default } from "./src/public.ts";
      async function signer() {
        const pair = await crypto.subtle.generateKey("Ed25519",false,["sign","verify"]);
        const bytes = new Uint8Array(await crypto.subtle.exportKey("raw",pair.publicKey));
        return { key:pair.privateKey, pin:[...bytes].map(n=>n.toString(16).padStart(2,"0")).join("") };
      }
      export class PublishedCatalog extends PublicLaunchpad {
        constructor(state,env) {
          super(state,env);
          state.blockConcurrencyWhile(async () => {
            const issuer = await signer(), reader = await signer();
            const operator = issuer.pin, actor = "u-" + reader.pin;
            const weights = new NamespaceWeights(this.accounts.namespaces,
              { operator,userKey:id=>id===actor ? reader.pin : null });
            await weights.prepare(null,"text");
            await weights.commit(await signWeights(issuer.key,
              { operator,actor:"operator",kind:null,previous:null,values:{ age:17 } }));
            await weights.commit(await signWeights(reader.key,
              { operator,actor,kind:"text",previous:null,values:{ edits:0 } }));
            await weights.prepare(actor,"text");
          });
        }
        fetch(request) {
          for (const key of ["cookie","authorization","x-publisher","x-curator","x-explorer-curator"])
            if (request.headers.has(key)) throw Error("unexpected identity in public read");
          return super.fetch(request);
        }
      }` },
    format:"esm",bundle:true,write:false,external:["cloudflare:*","node:*"],
  });
  const options = { cf:{}, workers:[{ name:"publication",
    modules:[{ type:"ESModule", path:"worker.mjs", contents:outputFiles[0].text }],
    compatibilityDate:"2026-10-01",compatibilityFlags:["nodejs_compat"],
    durableObjects:{ STORE:{ className:"PublishedCatalog",useSQLite:true } },
  }] };
  const site = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(()=>site.dispose());
  for (const doc of [base,current,base]) {
    const version = graphRecord(doc).id;
    for (const headers of [{}, { cookie:"__Host-launchpad="+"3".repeat(64),
      authorization:"Bearer fixture", "x-publisher":"private", "x-curator":"1", "x-explorer-curator":"private" }]) {
      const response = await site.dispatchFetch(path+version,{ headers });
      assert.equal(response.status,200);
      assert.equal(response.headers.has("set-cookie"),false);
      assert.match(response.headers.get("cache-control"),/immutable/);
      const result = await response.json();
      assert.deepEqual(result,doc);
      assert.equal(graphRecord(result).id,version);
    }
    const recovered = await fetchPublishedWeights(origin, version, doc.kind, {
      fetcher: request => site.dispatchFetch(request.url, { method: request.method, headers: request.headers }),
    });
    assert.deepEqual(recovered, doc);
    const head = await site.dispatchFetch(path+version,{ method:"HEAD" });
    assert.equal(head.status,200);
    assert.equal(await head.text(),"");
  }
  assert.equal((await site.dispatchFetch(path+missing)).status,404);
});

test("a public vector must match the complete canonical schema, content ID and requested kind", async () => {
  const read = (doc, kind = "text", version = graphRecord(doc).id, body = JSON.stringify(doc)) =>
    fetchPublishedWeights(origin, version, kind, {
      fetcher: () => new Response(body, { headers: { "content-type": "application/json" } }),
    });
  const { age, ...incomplete } = base.values;
  await assert.rejects(read(vector(incomplete)));
  await assert.rejects(read({ ...base, actor: "private" }));
  await assert.rejects(read(base, "data"));
  await assert.rejects(read(base, "text", graphRecord(current).id));
  await assert.rejects(read(base, "text", graphRecord(base).id, JSON.stringify(base) + " "));
  await assert.rejects(read(base, "text", graphRecord(base).id, " ".repeat(4097)));
  for (const ref of ["latest", missing + "?reader=reader", missing + "/extra"])
    await assert.rejects(fetchPublishedWeights(origin, ref, "text", { fetcher: () => assert.fail() }),
      /Unable to verify ranking/);
});
