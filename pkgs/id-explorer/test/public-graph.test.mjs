// Exercise the public Worker, its real account session and isolated D1/R2.
// No production bindings, network clients or test-only authentication routes.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";

import { descriptor, digest, pack } from "../graph/pack.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const origin = "https://id.test";
const api = origin + "/try/graph/api";

async function worker(t) {
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true,
    write: false, external: ["cloudflare:*", "node:*"],
  });
  const everyday = readFileSync(new URL("../starter/index.html", import.meta.url), "utf8");
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      serviceBindings: { STARTER: req => new Response(new URL(req.url).pathname === "/try/" ? everyday : '<html><body><div id="notice"></div><a href="/try/player/?app=irc">Chat</a></body></html>',
        {headers:{"content-type":"text/html"}}) },
      d1Databases: { GRAPH: "graph-test" },
      r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  return mf;
}

async function ok(pending) {
  const response = await pending;
  if (!response.ok) assert.fail(response.status + " " + await response.text());
  return response;
}

async function signIn(mf) {
  const auth = command => ok(mf.dispatchFetch(origin + "/try/store/auth", {
    method: "POST", body: JSON.stringify(command), headers: { origin, "content-type": "application/json" },
  }));
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const signature = Buffer.from(await crypto.subtle.sign(
    "Ed25519", keys.privateKey, Buffer.from(options.challenge),
  )).toString("hex");
  const session = await auth({ op: "finish", ticket, response: { id, signature } });
  return { actor: "u-" + id, cookie: session.headers.get("set-cookie").split(";")[0] };
}

test("public graph in workerd preserves publisher, reply direction, pages and pack identity", async t => {
  const mf = await worker(t);
  const { actor, cookie } = await signIn(mf);
  // Oracle: only public hosts acquire the shared reader. Explicit targets
  // survive site navigation, and personal session responses stay same-origin.
  const page = async path => (await ok(mf.dispatchFetch(origin+path))).text();
  // Oracle: actual Everyday links have public destinations. Launcher tabs
  // escape the iframe and calculator tabs stay on their hash-only routes.
  const starter = await page("/try/?dns=here");
  assert.doesNotMatch(starter, /href="\/(files|obsidian|apps)|Full workspace/);
  assert.match(starter, /Open Launchpad ↗/);
  assert.match(starter, /href="#recipe-scaler"/);
  const links = [...starter.matchAll(/<a\b[^>]*href="([^"]+)"[^>]*>/g)];
  const targets = links.map(([,href]) => new URL(href.replaceAll("&amp;", "&"),origin));
  for (const app of ["file-explorer","obsidian"]) {
    assert.ok(targets.some(url=>url.pathname==="/try/player/" &&
      url.searchParams.get("app")===app && url.searchParams.get("dns")==="here"));
  }
  assert.ok(targets.some(url=>url.pathname==="/try/graph/" && url.searchParams.get("dns")==="here"));
  const storeLinks = links.filter((_,i)=>targets[i].pathname==="/try/store/");
  assert.equal(storeLinks.length,2);
  for (const [tag] of storeLinks) {
    assert.match(tag,/target="_blank"/);
    assert.match(tag,/rel="noopener noreferrer"/);
  }
  assert.match(await page("/try/store/"), /graph-links/);
  assert.match(await page("/try/player/?app=irc"), /community\/panel.mjs/);
  assert.match(await page("/try/graph/"), /data-graph-room="connections"/);
  assert.match(await page("/try/platforms/?dns=here"), /dns=here/);
  assert.equal((await mf.dispatchFetch(api)).headers.get("access-control-allow-origin"), "*");
  assert.equal((await mf.dispatchFetch(api,{headers:{cookie}})).headers.has("access-control-allow-origin"), false);
  const get = async (params, headers = {}) =>
    (await ok(mf.dispatchFetch(api + "?" + new URLSearchParams(params), { headers }))).json();
  const post = (message, headers = {}) => mf.dispatchFetch(api, {
    method: "POST", body: JSON.stringify(message),
    headers: { origin, cookie, "content-type": "application/json", ...headers },
  });
  const publish = async message => (await ok(post(message))).json();
  const message = { room: "chat", text: "Hello 🌿", nonce: crypto.randomUUID() };

  // Oracle: only the signed-in account at the correct origin can publish.
  const guest = await post(message, { cookie: "", "x-explorer-curator": actor, "x-id-viewer": actor });
  assert.ok([401, 403].includes(guest.status));
  assert.equal((await post(message, { origin: "https://other.test" })).status, 403);
  // A stale composer cannot publish using a different tab's new account.
  const stale = await post(message, { "x-id-viewer": actor+"-previous" });
  assert.equal(stale.status,409);
  assert.match((await stale.json()).error,/Account changed/);
  assert.deepEqual((await get({ room: "chat" })).items, []);
  const parent = await (await ok(post(message, { "x-id-viewer": actor }))).json();
  // Clients without the extra precondition retain their existing contract.
  assert.equal((await publish(message)).id, parent.id);
  const text = "long reply 🌿 ".repeat(400);
  const reply = await publish({ room: "chat", text, replyTo: parent.id, nonce: crypto.randomUUID() });

  // Oracle: replay is invisible, and authenticated and anonymous readers
  // see the same two messages with one stable descending cursor.
  const first = await get({ room: "chat", limit: 1 }, { cookie });
  assert.equal(first.viewer, actor);
  assert.equal(first.items.length, 1);
  const [latest] = first.items;
  assert.equal(latest.id, reply.id);
  assert.equal(latest.replyTo, parent.id);
  assert.equal(latest.text, undefined);
  assert.equal(first.next, latest.seq);
  const second = await get({ room: "chat", limit: 1, before: first.next });
  assert.equal(second.viewer, null);
  assert.equal(second.next, null);
  assert.deepEqual(second.items.map(item => item.id), [parent.id]);
  assert.equal(second.items[0].text, message.text);
  assert.equal(second.items[0].actor, actor);
  assert.deepEqual((await get({ room: "forum" })).items, []);

  // Oracle: canonical descriptor, bytes and both indexes agree.
  const stored = await get({ id: reply.id });
  assert.equal(descriptor(stored.object), reply.id);
  const bytes = await ok(mf.dispatchFetch(api + "?blob=" + encodeURIComponent(reply.id)));
  assert.equal(await bytes.text(), text);
  assert.equal(stored.object.hash, digest(new TextEncoder().encode(text)));
  const incoming = await get({ node: parent.id, direction: "in" });
  const outgoing = await get({ node: reply.id, direction: "out" });
  assert.equal(incoming.items.length, 1);
  assert.deepEqual(outgoing.items.map(item => item.id), [incoming.items[0].id]);
  const edge = incoming.items[0];
  assert.equal(descriptor(edge.object), edge.id);
  assert.deepEqual([edge.object.from, edge.object.relation, edge.object.to], [reply.id, "reply", parent.id]);
  assert.deepEqual((await get({ node: parent.id, direction: "out" })).items, []);

  // Oracle: room events form a forest. A thread page has exactly its
  // immediate children, even when the parent has fallen off the timeline.
  const add = async (text,replyTo)=>publish({room:"chat",text,replyTo,nonce:crypto.randomUUID()});
  const nested=await add("Grandchild",reply.id);
  const other=await add("Another topic");
  const last=await add("Later reply",parent.id);
  const topics=await get({room:"chat",topics:1});
  assert.deepEqual(topics.items.map(x=>[x.id,x.hasReplies]),[[other.id,false],[parent.id,true]]);
  const branch=await get({room:"chat",thread:parent.id,limit:1});
  assert.equal(branch.parent.id,parent.id);
  assert.deepEqual(branch.items.map(x=>x.id),[last.id]);
  const earlier=await get({room:"chat",thread:parent.id,limit:1,before:branch.next});
  assert.equal(earlier.next,null);
  assert.deepEqual(earlier.items.map(x=>[x.id,x.hasReplies]),[[reply.id,true]]);
  const sub=await get({room:"chat",thread:reply.id});
  assert.equal(sub.parent.replyTo,parent.id);
  assert.equal(sub.parent.text,undefined);
  assert.deepEqual(sub.items.map(x=>x.id),[nested.id]);
  const fresh=await get({room:"chat",after:latest.seq,limit:2});
  assert.deepEqual(fresh.items.map(x=>x.id),[nested.id,other.id]);
  assert.equal(fresh.next,fresh.items[1].seq);
  const next=await get({room:"chat",after:fresh.next,limit:2});
  assert.deepEqual(next.items.map(x=>x.id),[last.id]);
  assert.equal(next.next,null);
  assert.equal((await get({room:"chat",thread:parent.id,after:latest.seq})).items[0].id,last.id);
  for (const [params,code] of [
    [{room:"forum",thread:parent.id},404], [{room:"chat",thread:edge.id},404],
    [{room:"chat",thread:parent.id,topics:1},400], [{room:"chat",thread:"abc"},400],
    [{room:"chat",topics:0},400], [{room:"chat",after:1,before:2},400],
    [{room:"chat",after:0},400], [{node:parent.id,topics:1},400],
  ]) assert.equal((await mf.dispatchFetch(api+"?"+new URLSearchParams(params))).status,code);
  assert.equal((await mf.dispatchFetch(api+"?room=chat&room=forum")).status,400);

  // Oracle: metadata and full packs share one ID. A corrupt transfer
  // cannot hydrate references. The successful retry round-trips byte for byte.
  const payload = Uint8Array.from({ length: 8193 }, (_, i) => i % 256);
  const file = { kind: "file", format: "bytes", hash: digest(payload), size: payload.length,
    label: "sample", sources: [] };
  const state = {
    objects: new Map([[descriptor(file), file]]),
    blobs: new Map([[file.hash, payload]]),
  };
  const refs = pack(state), full = pack(state, true);
  const upload = body => mf.dispatchFetch(api + "?room=connections", {
    method: "POST", body, headers: { origin, cookie, "content-type": "application/octet-stream" },
  });
  const packId = digest(refs);
  const download = mode => mf.dispatchFetch(api + "?" + new URLSearchParams({ pack: packId, full: mode }));
  const read = async mode => new Uint8Array(await (await ok(download(mode))).arrayBuffer());
  assert.equal((await (await ok(upload(refs))).json()).id, packId);
  assert.deepEqual(await read(0), refs);
  const damaged = full.slice();
  damaged[damaged.length - 1] ^= 1;
  const rejected = await upload(damaged);
  assert.ok(rejected.status >= 400 && rejected.status < 500);
  assert.equal((await download(1)).ok, false);
  assert.equal((await (await ok(upload(full))).json()).id, packId);
  assert.deepEqual(await read(1), full);
  // Oracle: v2 symmetric adjacency and properties are discoverable even
  // through a second collection sharing an already published blob.
  const alias={...file,label:"alternate"};
  const [from,to]=[descriptor(file),descriptor(alias)].sort();
  const link={kind:"link",from,to,undirected:true,note:"",relation:"alias"};
  const prop={kind:"property",key:"rank",subject:descriptor(link),value:42};
  for (const obj of [alias,link,prop]) state.objects.set(descriptor(obj),obj);
  const more=await (await ok(upload(pack(state)))).json();
  for (const node of [from,to]) for (const direction of ["in","out"])
    assert.deepEqual((await get({node,direction})).items.map(x=>x.id),[descriptor(link)]);
  assert.deepEqual((await get({subject:descriptor(link)})).items[0].object,prop);
  assert.equal((await get({hash:file.hash})).items.length,2);
  assert.equal((await get({member:descriptor(file)})).items.length,2);
  const upgraded=await ok(mf.dispatchFetch(api+"?pack="+encodeURIComponent(more.id)+"&full=1"));
  assert.deepEqual(new Uint8Array(await upgraded.arrayBuffer()),pack(state,true));
  assert.deepEqual(await read(0), refs);
});
