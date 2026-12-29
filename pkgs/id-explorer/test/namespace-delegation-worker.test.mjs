// Oracle: an enrolled owner's signed publish grant survives a real workerd
// restart. Revocation fences even a pre-signed write but preserves history.
// Only the disposable test module below serves these fixture commands.
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphRecord, primaryGenesis, verifyActionReceipt, verifyPrimaryClaim } from "../src/namespace-registry.mjs";
import { signNamespaceAction, verifyNamespaceAction } from "../src/namespace-signatures.mjs";
import { ok, origin } from "./launchpad-fixture.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

async function fixture(t) {
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { PublisherAccounts } from "./src/identity.mjs";
      import { NamespaceDelegates } from "./src/namespace-delegates.mjs";
      import { descriptor, digest } from "./graph/pack.mjs";

      export class Catalog {
        constructor(state) {
          this.accounts = new PublisherAccounts(state.storage);
          const { sql, namespaces } = this.accounts;
          sql("CREATE TABLE IF NOT EXISTS fixture_keys(actor TEXT PRIMARY KEY, pub TEXT NOT NULL)");
          sql("CREATE TABLE IF NOT EXISTS fixture_objects(id TEXT PRIMARY KEY, file TEXT, body BLOB)");
          this.delegates = new NamespaceDelegates(namespaces, {
            key: actor => sql("SELECT pub FROM fixture_keys WHERE actor=?", actor)[0]?.pub,
            ceiling: () => "public",
            exists(id) {
              const row = sql("SELECT file,body FROM fixture_objects WHERE id=?", id)[0];
              if (!row) return false;
              const file = JSON.parse(row.file), bytes = new Uint8Array(row.body);
              return descriptor(file) === id && file.size === bytes.length && file.hash === digest(bytes);
            },
          });
        }

        async fetch(request) {
          if (new URL(request.url).pathname === "/try/store/auth") return this.accounts.handle(request);
          const { op, signed, text, namespace } = await request.json();
          if (op === "history") return Response.json(await this.delegates.history(namespace, "art/pic", "public"));
          const session = await this.accounts.sessionInfo(request);
          if (!session) return new Response(null, { status: 401 });
          const { sql, namespaces } = this.accounts;
          if (op === "enroll" || op === "primary") {
            // The test creates only device accounts. Device sign-in already
            // proved possession of the key encoded by this exact account ID.
            const actor = session.id;
            if (op === "enroll") sql("INSERT INTO fixture_keys VALUES(?,?)", actor, actor.slice(2));
            const { genesis, proof, claim } = await namespaces.primary(actor);
            const pin = sql("SELECT pub FROM fixture_keys WHERE actor=?", actor)[0].pub;
            return Response.json({ actor, namespace: genesis.id, era: proof.id, claim, pin });
          }
          if (op === "object") {
            const bytes = new TextEncoder().encode(text);
            const file = { kind: "file", format: "bytes", label: "picture", sources: [],
              hash: digest(bytes), size: bytes.length };
            const id = descriptor(file);
            sql("INSERT INTO fixture_objects VALUES(?,?,?)", id, JSON.stringify(file), bytes.buffer);
            return Response.json(id);
          }
          if (op !== "commit" || session.id !== signed.event.actor) return new Response(null, { status: 403 });
          try {
            return Response.json(await this.delegates.commit(signed));
          } catch (error) {
            if (error.message !== "Namespace action refused") throw error;
            return Response.json({ refused: true });
          }
        }
      }
      export default {
        fetch(request, env) { return env.STORE.get(env.STORE.idFromName("catalog")).fetch(request); },
      };
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-delegation-"));
  let runtime;
  t.after(async () => {
    try { await runtime?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  async function restart() {
    await runtime?.dispose();
    const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        name: "delegation-fixture", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "catalog.mjs", contents: outputFiles[0].text }],
        durableObjects: { STORE: { className: "Catalog", useSQLite: true } },
      }] };
    runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await runtime.ready;
  }
  async function send(user, body) {
    const response = await ok(runtime.dispatchFetch(origin + "/fixture", {
      method: "POST", headers: user ? { cookie: user.cookie } : {}, body: JSON.stringify(body),
    }));
    return response.json();
  }
  async function enroll() {
    const auth = body => ok(runtime.dispatchFetch(origin + "/try/store/auth", {
      method: "POST", headers: { origin, "content-type": "application/json" }, body: JSON.stringify(body),
    }));
    const { ticket, options } = await (await auth({ op: "key" })).json();
    const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
    const signature = Buffer.from(await crypto.subtle.sign("Ed25519", keys.privateKey,
      Buffer.from(options.challenge))).toString("hex");
    const session = await auth({ op: "finish", ticket, response: { id, signature } });
    const user = { cookie: session.headers.get("set-cookie").split(";")[0], keys, actor: "u-" + id };
    const primary = await send(user, { op: "enroll" });
    assert.equal(primary.actor, user.actor);
    assert.equal(primary.pin, id);
    const home = primary.claim.event.home;
    assert.ok(await verifyPrimaryClaim(primary.claim, home));
    assert.equal(primary.namespace, primaryGenesis(home, user.actor).id);
    assert.equal(primary.era, graphRecord(primary.claim).id);
    return { ...user, primary };
  }
  return { restart, send, enroll };
}

test("workerd enforces signed namespace delegation across two SQLite restarts", async t => {
  const { restart, send, enroll } = await fixture(t);
  await restart();
  const owner = await enroll(), publisher = await enroll();
  const { namespace, era } = owner.primary;
  const history = () => send(null, { op: "history", namespace });
  const targets = [];
  for (const text of ["original", "revised", "later"]) {
    const id = await send(publisher, { op: "object", text });
    const bytes = new TextEncoder().encode(text);
    assert.equal(id, descriptor({ kind: "file", format: "bytes", label: "picture", sources: [],
      hash: digest(bytes), size: bytes.length }));
    targets.push(id);
  }
  function sign(user, grant, fields) {
    return signNamespaceAction(user.keys.privateKey, { schema: "id.namespace.action/v1",
      namespace, owner: owner.actor, era, actor: user.actor, grant, at: Date.now(),
      nonce: crypto.randomUUID(), ...fields });
  }
  async function commit(user, signed) {
    assert.ok(await verifyNamespaceAction(user.keys.publicKey, signed));
    const committed = await send(user, { op: "commit", signed });
    const { id, event, receipt, chain } = committed;
    assert.deepEqual(event, signed.event);
    assert.deepEqual(committed.signed, signed);
    assert.deepEqual(chain, event.grant ? [event.grant] : []);
    assert.ok(await verifyActionReceipt(receipt, owner.primary.claim.event.home));
    assert.equal(receipt.event.key, user.primary.pin);
    assert.equal(receipt.event.action, graphRecord({ schema: "id.namespace.signed/v1", signed }).id);
    assert.equal(receipt.event.chain, graphRecord({ schema: "id.namespace.chain/v1", ids: chain }).id);
    assert.equal(id, graphRecord({ schema: "id.namespace.authorization-record/v1", signed, receipt, chain }).id);
    return committed;
  }
  async function issue() {
    const start = Date.now();
    const grant = await commit(owner, await sign(owner, null, { operation: "grant", at: start,
      area: { namespace, role: "publish", prefix: "art", start, recipient: publisher.actor } }));
    assert.ok(grant.event.area.end > start);
    return grant;
  }
  const grant = await issue();
  const publish = (target, path = "art/pic") => sign(publisher, grant.id,
    { operation: "publish", path, version: "", target });
  const refused = async signed => {
    const result = await send(publisher, { op: "commit", signed });
    assert.deepEqual(result, { refused: true });
  };
  await refused(await publish(targets[0], "artist/pic"));
  await refused(await publish(digest(new Uint8Array([1]))));
  const original = await publish(targets[0]);
  await refused({ ...original, signature: "0".repeat(128) });
  const first = await commit(publisher, original);
  await restart();
  for (const user of [owner, publisher]) assert.deepEqual(await send(user, { op: "primary" }), user.primary);
  const second = await commit(publisher, await publish(targets[1]));
  const records = async () => (await history()).map(({ seq, ...row }) => row);
  assert.deepEqual(await records(), [second, first]);

  const pending = await publish(targets[2]);
  const revoke = await commit(owner, await sign(owner, null, { operation: "revoke", target: grant.id }));
  assert.notEqual(revoke.id, grant.id);
  await refused(pending);
  await refused(await publish(targets[2]));
  assert.deepEqual(await records(), [second, first]);
  await restart();
  await refused(await publish(targets[2]));
  // Positive control for the refusal. The same publisher and target are
  // still usable through fresh authority, without reviving the old grant.
  const replacement = await issue();
  await commit(publisher, await sign(publisher, replacement.id, {
    operation: "publish", path: "art/after", version: "", target: targets[2],
  }));
  await refused(await publish(targets[2]));
  assert.deepEqual(await records(), [second, first]);
  t.diagnostic(JSON.stringify({ namespace, grant: grant.id, revoke: revoke.id, retained: [second.id, first.id], restarts: 2 }));
});
