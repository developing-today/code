import test from "node:test";
import assert from "node:assert/strict";
import { digest, evidencePath, evidenceResponse, inspect, keysPath, playerKeysPath, replayRoutes, runEnvironment, runServices } from "../src/run-evidence.mjs";

const issuer = "https://example.com";
const actor = { id: "u-" + "1".repeat(64) };
const raw = s => new TextEncoder().encode(s);
const fixture = '{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":"ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c","payload":"e30=","signature":"51e27e2fbe2dbb19c96e090ad3f74fa90f967947bd2d17723c86658f91811c6a4830c3ed14636cd4477772d8b10495a99aa89929c154031e64d68c9b6f7bfd08"}';
function setup() {
  const secrets = new Map();
  const blobs = new Map();
  const storage = {
    get: key => secrets.get(key), put: (key, value) => secrets.set(key, value),
    transaction: callback => callback(storage),
  };
  const bucket = {
    put(key, bytes, options) {
      assert.equal(options.onlyIf.etagDoesNotMatch, "*");
      if (!blobs.has(key)) blobs.set(key, { key, bytes, customMetadata: options.customMetadata });
    },
    get(key) { if (blobs.has(key)) return new Response(blobs.get(key).bytes); },
    head: key => blobs.get(key) ?? null,
    list({ prefix, cursor, limit, delimiter }) {
      const keys = [...blobs.keys()].sort().filter(key => key.startsWith(prefix) &&
        (!cursor || key > cursor) && (!delimiter || !key.slice(prefix.length).includes(delimiter)));
      const objects = keys.slice(0, limit).map(key => blobs.get(key));
      return { objects, truncated: keys.length > limit, cursor: objects.at(-1)?.key };
    },
  };
  const env = { PACKAGES: bucket, ...runServices(storage, bucket, issuer) };
  const handle = (path, options, who = actor) =>
    evidenceResponse(new Request(issuer + path, options), env, who, () => true);
  return { env, handle, storage, bucket, blobs };
}

test("key survives cold start, signature is domain separated and downloadable evidence is immutable", async () => {
  const { env, handle, storage, bucket } = setup();
  const proof = await env.signRunReceipt("score");
  const cold = runServices(storage, bucket, issuer);
  assert.equal(await cold.verifyRunReceipt("score", proof), true);
  assert.equal(await cold.verifyRunReceipt("changed", proof), false);
  const registry = await (await handle(keysPath)).json();
  assert.deepEqual(Object.keys(registry.keys[0]).sort(), ["algorithm", "keyId", "publicKey"]);
  assert.equal(registry.keys[0].keyId, proof.keyId);
  const player = await handle(playerKeysPath);
  assert.equal(player.status, 200);
  assert.equal(player.headers.get("cache-control"), "private, no-store");
  assert.deepEqual(await player.json(), registry);
  assert.equal((await handle(playerKeysPath, { method: "POST" })).status, 405);
  const publicKey = await crypto.subtle.importKey("raw", Buffer.from(registry.keys[0].publicKey, "hex"), "Ed25519", false, ["verify"]);
  assert.equal(await crypto.subtle.verify("Ed25519", publicKey, Buffer.from(proof.signature, "hex"), raw("score")), false);
  const saved = await env.publishRunEvidence({ kind: "run", data: { text: "🛟" } });
  const response = await handle(saved.href);
  assert.equal(response.headers.get("x-id-trust"), "official");
  const bytes = new Uint8Array(await response.arrayBuffer());
  assert.equal(await digest(bytes), saved.id);
  const doc = JSON.parse(new TextDecoder().decode(bytes));
  assert.equal(JSON.parse(Buffer.from(doc.payload, "base64")).text, "🛟");
  assert.equal((await (await handle(evidencePath)).json()).objects.length, 1);
});

test("Iroh fixture and invalid evidence are retained only through explicit deposits", async () => {
  const { handle, env, blobs } = setup();
  const foreign = JSON.parse(fixture);
  assert.equal(await digest(raw(fixture)), "18ee18c005fdf486188adf97a43f31bdf55a9f60aeeab08d4cb351806a6f7a86");
  assert.equal(await inspect(raw(fixture), { publicKey: foreign.issuer }), "official");
  const headers = { origin: issuer, "x-id-viewer": actor.id, "content-type": "application/json" };
  for (const [trust, doc] of [
    ["foreign", foreign], ["unsigned", { ...foreign, issuer: null, signature: null }],
    ["invalid", { ...foreign, payload: "W10=" }], ["invalid", { ...foreign, signature: "bad" }],
  ]) {
    const body = JSON.stringify(doc);
    const path = evidencePath + await digest(raw(body));
    const put = { method: "PUT", headers, body };
    assert.equal((await handle(path, put, null)).status, 401);
    assert.equal((await handle(path, { ...put, headers: {} })).status, 403);
    assert.equal((await handle(path, { ...put, body: body + " " })).status, 409);
    assert.equal((await (await handle(path, put)).json()).trust, trust);
    assert.equal((await handle(path)).status, 404);
    const shown = await handle(path + "?includeUntrusted=1");
    assert.match(shown.headers.get("x-id-warning"), /UNTRUSTED/);
    assert.equal(await shown.text(), body);
  }
  assert.equal(blobs.size, 4);
  assert.equal((await (await handle(evidencePath)).json()).objects.length, 0);
  assert.equal((await (await handle(evidencePath + "?includeUntrusted=1")).json()).objects.length, 4);
  for (const bad of [fixture + " ", fixture.replace("{", '{"kind":"run",'), fixture.replace("e30=", "..")])
    assert.equal(await inspect(raw(bad), await env.runKey()), null);
});

test("Oracle: only the exact configured secure origin has catalog signing capabilities", async () => {
  const { storage, bucket } = setup();
  const official = "https://id-launchpad.developing-today.workers.dev";
  const origins = [official, issuer, issuer + ":8443", "http://localhost:8080", "http://127.0.0.1:9123", "http://[::1]"];
  const invalid = [undefined, "", "null", "http://example.com", "http://localhost.evil", "https://user@example.com",
    "https://EXAMPLE.com", issuer + ":443", issuer + "/", issuer + "/path", issuer + "?a", issuer + "#hash"];
  const ids = new Set();
  for (const configured of [...origins, ...invalid]) {
    const env = { PACKAGES: bucket, RUN_SERVICES: runServices(storage, bucket, configured) };
    for (const origin of [...origins, configured]) {
      const scoped = runEnvironment(env, origin);
      const expected = origins.includes(configured) && configured === origin;
      for (const name of ["runKey", "signRunReceipt", "verifyRunReceipt", "publishRunEvidence"])
        assert.equal(typeof scoped[name] === "function", expected, configured + " at " + origin);
      assert.ok(!("RUN_SERVICES" in scoped));
      if (!origins.includes(origin)) continue;
      const response = await evidenceResponse(new Request(origin + keysPath), scoped);
      assert.equal(response.status, expected ? 200 : 503);
      if (expected) {
        const registry = await response.json();
        assert.equal(registry.issuer, origin);
        ids.add(registry.keys[0].keyId);
      }
    }
  }
  assert.equal(ids.size, origins.length);
  const production = runServices(storage, bucket, official);
  assert.equal((await production.runKey()).publicKey, storage.get("id.run.signer/v1").publicKey);
  const published = await production.publishRunEvidence({ kind: "run", data: {} });
  const external = { PACKAGES: bucket, ...runServices(storage, bucket, issuer) };
  assert.equal((await evidenceResponse(new Request(issuer + published.href), external)).status, 404);
});

test("Resuming HTTP inventory includes each visible ID once across both storage prefixes", async () => {
  const { env, handle, blobs, bucket } = setup();
  const { keyId } = await env.runKey();
  const id = i => i.toString(16).padStart(64, "0");
  function put(i, trust, folder = "") {
    const key = "replay-objects/v1/" + folder + id(i);
    blobs.set(key, { key, customMetadata: { keyId, trust } });
  }
  for (let i = 0; i < 105; i++) put(i, "official");
  for (let i = 105; i < 220; i++) put(i, "unsigned", "quarantine/");
  put(1, "unsigned", "quarantine/");
  put(220, "official", "quarantine/");
  put(221, "official", "private/");
  async function walk(include) {
    const args = new URLSearchParams();
    if (include) args.set("includeUntrusted", "1");
    const rows = [];
    for (let n = 0; n < 10; n++) {
      const { objects, cursor } = await (await handle(evidencePath + "?" + args)).json();
      assert.ok(objects.length <= 100);
      rows.push(...objects);
      if (cursor === null) return rows;
      assert.notEqual(cursor, args.get("cursor"));
      args.set("cursor", cursor);
    }
    assert.fail("inventory did not terminate");
  }
  const visible = await walk(false);
  assert.deepEqual(visible.map(r => r.id), Array.from({ length: 105 }, (_, i) => id(i)));
  const inspected = await walk(true);
  assert.deepEqual(inspected.slice(0, 105), visible);
  assert.deepEqual(inspected.map(r => r.id), Array.from({ length: 221 }, (_, i) => id(i)));
  assert.ok(inspected.slice(105).every(r => r.warning && r.trust !== "official"));
  bucket.list = () => ({ objects: [], truncated: true, cursor: "loop" });
  assert.equal((await handle(evidencePath + "?cursor=loop")).status, 502);
});

test("Replay routes stay on the configured issuer and never export another site's relay", () => {
  const official = "https://id-launchpad.developing-today.workers.dev";
  const routes = replayRoutes(official, official);
  assert.equal(routes.inventory, official + evidencePath);
  assert.equal(routes.keys, official + keysPath);
  assert.equal(routes.providers[0].relay, "https://relay.security.cab/");
  assert.match(routes.providers[0].endpoint, /^[a-f0-9]{64}$/);
  assert.ok(routes.providers[0].services.includes("replay:arcade"));
  assert.deepEqual(replayRoutes(issuer, issuer).providers, []);
  assert.equal(replayRoutes(official, issuer), undefined);
  assert.equal(replayRoutes(issuer, official), undefined);
  assert.equal(replayRoutes(issuer, undefined), undefined);
  assert.equal(replayRoutes("http://example.com", "http://example.com"), undefined);
});
