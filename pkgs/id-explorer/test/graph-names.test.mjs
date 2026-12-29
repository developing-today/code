// Graph names against the real public Worker with isolated D1 and R2.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";
import { descriptor, digest, pack } from "../graph/pack.mjs";
import { createGraphReader, httpUpstream } from "../player/graph-read.mjs";
import { splitName, versionRank } from "../src/graph-names.mjs";
import { verifyPrimaryClaim } from "../src/namespace-registry.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const origin = "https://id.test", api = origin + "/try/graph/api";

async function worker(t) {
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true, write: false, external: ["cloudflare:*", "node:*"],
  });
  const options = { cf: {}, workers: [{
    name: "launchpad", modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
    serviceBindings: { STARTER: () => new Response("") },
    d1Databases: { GRAPH: "graph-names-test" }, r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
  }] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  return mf;
}
async function signIn(mf) {
  const auth = async command => {
    const response = await mf.dispatchFetch(origin + "/try/store/auth", {
      method: "POST", body: JSON.stringify(command), headers: { origin, "content-type": "application/json" } });
    assert.ok(response.ok, String(response.status));
    return response;
  };
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const signature = Buffer.from(await crypto.subtle.sign("Ed25519", keys.privateKey, Buffer.from(options.challenge))).toString("hex");
  const session = await auth({ op: "finish", ticket, response: { id, signature } });
  return { actor: "u-" + id, cookie: session.headers.get("set-cookie").split(";")[0] };
}
const art = text => {
  const content = new TextEncoder().encode(text);
  const file = { kind: "file", format: "text", label: "hat", hash: digest(content), size: content.length, sources: [] };
  return { content, file, id: descriptor(file) };
};

test("versions order by number and names stay inside one account", () => {
  const sorted = ["1.10", "2", "1.9.9", "", "1.2.0", "10.0.1"].sort((a, b) => versionRank(a) < versionRank(b) ? -1 : 1);
  assert.deepEqual(sorted, ["", "1.2.0", "1.9.9", "1.10", "2", "10.0.1"]);
  assert.equal(versionRank("1.0"), versionRank("1.0.0"));
  for (const bad of ["01", "1.0.0.0", "1.0-beta", "v1", "latest"]) assert.equal(versionRank(bad), null, bad);
  const me = "u-" + "a".repeat(64);
  assert.deepEqual(splitName(me + "/art/hero"), { namespace: me, path: "art/hero" });
  for (const bad of [me, me + "/", me + "/Art", me + "/../x", me + "/a//b", "g-art/x", "/x", null]) assert.equal(splitName(bad), null, String(bad));
});

test("any account can name any object, move the name and keep its history", async t => {
  const mf = await worker(t);
  const ann = await signIn(mf), bob = await signIn(mf);
  const get = (query, status = 200) => mf.dispatchFetch(api + "?" + new URLSearchParams(query)).then(async r => {
    const body = await r.json();
    assert.equal(r.status, status, JSON.stringify(body));
    return body;
  });
  const bind = async (who, message, status = 201) => {
    const response = await mf.dispatchFetch(api + "?names=1", { method: "POST", body: JSON.stringify(message),
      headers: { origin, "content-type": "application/json", ...(who ? { cookie: who.cookie } : {}) } });
    const body = await response.json();
    assert.equal(response.status, status, JSON.stringify(body));
    return body;
  };
  const [red, blue, green] = ["red hat", "blue hat", "green hat"].map(art);
  for (const { content, file, id } of [red, blue, green]) {
    const sent = await mf.dispatchFetch(api + "?room=connections", { method: "POST",
      body: pack({ objects: new Map([[id, file]]), blobs: new Map([[file.hash, content]]) }, true),
      headers: { origin, cookie: ann.cookie, "content-type": "application/octet-stream" } });
    assert.ok(sent.ok, await sent.text());
  }

  // Small files can be read by the hash of their bytes as well as by object ID.
  for (const ref of [red.id, red.file.hash]) {
    const response = await mf.dispatchFetch(api + "?blob=" + ref);
    assert.equal(await response.text(), "red hat");
    assert.equal(response.headers.get("etag"), `"${red.file.hash}"`);
  }

  const hat = ann.actor + "/art/hat";
  await get({ name: hat }, 404);
  await bind(null, { name: hat, target: red.id }, 401);
  await bind(bob, { name: hat, target: red.id }, 403);
  await bind(ann, { name: hat, target: digest(new Uint8Array([9])) }, 404);
  await bind(ann, { name: hat, target: red.id, version: "latest" }, 400);

  // Oracle: accounts are private until public use. A pre-registry name
  // migrates on first bind with its original sequence and content intact.
  const db = await mf.getD1Database("GRAPH");
  assert.equal((await db.prepare("SELECT count(*) AS n FROM graph_namespaces").first()).n, 0);
  await db.prepare("INSERT INTO graph_names(namespace,path,version,rank,target,created) VALUES(?,'old','','',?,1)")
    .bind(ann.actor, blue.id).run();
  const old = await get({ name: ann.actor + "/old" });
  const primary = await bind(ann, { name: hat, target: red.id });
  assert.equal((await get({ name: hat })).target, red.id);
  const stable = primary.namespaceId + "/art/hat";
  assert.equal((await get({ name: stable })).target, red.id);
  assert.equal((await get({ name: primary.namespaceId + "/old" })).seq, old.seq);
  await bind(bob, { name: stable, target: blue.id }, 403);
  assert.equal((await db.prepare("SELECT count(*) AS n FROM graph_namespaces").first()).n, 1);
  const record = await db.prepare("SELECT * FROM graph_namespaces WHERE owner=?").bind(ann.actor).first();
  assert.equal(record.id, primary.namespaceId);
  const genesis = await get({ id: record.id });
  assert.equal(descriptor(genesis.object), record.id);
  const claim = await (await mf.dispatchFetch(api + "?blob=" + primary.claimId)).json();
  assert.ok(await verifyPrimaryClaim(claim, record.home));
  assert.equal(claim.event.namespace, record.id);
  assert.equal(claim.event.actor, ann.actor);
  assert.equal(claim.event.raw, ann.actor);
  assert.equal(claim.event.normalized, ann.actor);
  assert.equal(claim.event.claimClass, "primary");
  assert.doesNotMatch(JSON.stringify(claim), /email|cookie|session|credential|secret/i);
  await assert.rejects(db.prepare("UPDATE graph_namespaces SET owner=? WHERE id=?").bind(bob.actor, record.id).run());
  await assert.rejects(db.prepare("DELETE FROM graph_namespaces WHERE id=?").bind(record.id).run());
  await bind(ann, { name: hat, target: blue.id, version: "1.9" });
  await bind(ann, { name: stable, target: green.id, version: "1.10" });
  // A fix to an old version, and even an unversioned move, does not displace 1.10.
  await bind(ann, { name: hat, target: red.id, version: "1.2" });
  await bind(ann, { name: hat, target: blue.id });
  const newest = await get({ name: hat });
  assert.deepEqual([newest.target, newest.version, newest.via], [green.id, "1.10", "newest"]);
  const pinned = await get({ name: hat, version: "1.9.0" });
  assert.deepEqual([pinned.target, pinned.via], [blue.id, "version"]);

  // Saying the same thing twice adds nothing.
  const again = await bind(ann, { name: hat, target: green.id, version: "1.10" });
  assert.equal(again.seq, newest.seq);
  const first = await get({ name: stable, history: "1", limit: "3" });
  const rest = await get({ name: hat, history: "1", limit: "3", before: String(first.next) });
  assert.deepEqual([...first.items, ...rest.items].map(b => b.version), [null, "1.2", "1.10", "1.9", null]);

  // Many names, from different accounts, for one object.
  await bind(bob, { name: bob.actor + "/favourites/hat", target: green.id });
  assert.deepEqual((await get({ names: green.id })).items.map(b => b.name), [bob.actor + "/favourites/hat", hat]);
  assert.deepEqual((await get({ names: blue.id })).items.map(b => b.name), [ann.actor + "/old"],
    "a name that moved on is not listed");

  // The same reader that serves apps, over HTTP, ends at exact bytes.
  const read = createGraphReader({ digest, descriptor, upstreams: [httpUpstream(api, (url, init) => mf.dispatchFetch(url, { headers: init.headers }))] });
  const value = await read({ name: hat });
  assert.deepEqual([value.data, value.ref, value.version], ["green hat", green.file.hash, "1.10"]);
  // Oracle: every previously legal path remains addressable by genesis ID,
  // including through graph.get when the longer namespace exceeds 512.
  const path = "a".repeat(63).concat("/").repeat(6) + "x".repeat(61);
  const longest = ann.actor + "/" + path, byId = primary.namespaceId + "/" + path;
  assert.equal(longest.length, 512);
  assert.equal(splitName(longest + "x"), null);
  assert.equal(splitName(byId + "x"), null);
  await bind(ann, { name: longest, target: red.id });
  assert.equal((await read({ name: byId })).ref, red.file.hash);
  assert.equal((await get({ name: byId, history: "1" })).items[0].name, longest);
  const unknown = ann.actor + "/art/nothing";
  assert.equal((await get({ name: unknown }, 404)).error, "Unknown graph name");
  // An absolute upstream outside the player's same-origin resolver is a peer.
  await assert.rejects(read({ name: unknown }), error => error.code === "unavailable");
  // Gallery searches by sprite name still work.
  await get({ room: "sprites", name: "hero/scout" });
});
