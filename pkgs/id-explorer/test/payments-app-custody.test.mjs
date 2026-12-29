import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { AppCustody, verifyHostSignature } from "../src/payments/app-custody.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const id = label => commitment("fixture", label);
const app = id("app"), namespace = id("namespace"), world = id("world");
const path = ["tools", "notes"], unit = "platform", epoch = 1_800_000_000_000;
const note = binding => ({ app, key: binding.key, binding: binding.id, build: "ab".repeat(32),
  subject: id("subject"), at: binding.at });
const registration = (publisher, at = epoch) => ({ action: "bind", app, namespace, world, path,
  version: 1, publisher, custody: "hosted", previous: null, at });

async function setup(t) {
  const db = catalogDb();
  t.after(() => db.close());
  const [publisher, operator, user] = await Promise.all([signer(), signer(), signer()]);
  const clock = { at: epoch, current: publisher.id };
  const now = () => clock.at;
  const registry = new AppBindings(db, { now, operator: operator.id,
    publisher: (ns, name) => ns === namespace && name === app ? clock.current : null });
  const stored = new Map();
  let tail = Promise.resolve();
  const vault = {
    get: async name => structuredClone(stored.get(name)),
    transaction(fn) {
      const result = tail.then(() => fn({ get: vault.get,
        put: async (name, item) => stored.set(name, structuredClone(item)) }));
      tail = result.catch(() => {});
      return result;
    },
  };
  const service = (authorize = () => true) => new AppCustody(db, registry, { now, vault, authorize });
  const approve = record => sign(publisher.key, "app-binding", record);
  async function control(action, signer) {
    const record = { action, previous: registry.head(app).id, app, at: ++clock.at, rationale: "review-12" };
    return registry.commit({ record, signature: await sign(signer.key, "app-binding", record) });
  }
  return { db, registry, publisher, operator, user, clock, service, stored, approve, control,
    bind: registration(publisher.id) };
}

test("#32555 hosted publication, scoped signing, rotation and attributable historical receipts", async t => {
  const { service, stored, bind, approve, clock, registry, operator, user, control, publisher } = await setup(t);
  const custody = service();
  const request = { app, version: 1, custody: "hosted" };
  const keys = await Promise.all([custody.prepare(request), custody.prepare(request)]);
  assert.equal(keys[0], keys[1]);
  await assert.rejects(custody.publish(bind, record => sign(operator.key, "app-binding", record)));
  assert.equal(registry.head(app), null);
  const first = await custody.publish(bind, approve);
  assert.equal(first.key, keys[0]);
  const [{ secret }] = stored.values();
  assert.equal(secret.extractable, false);
  await assert.rejects(crypto.subtle.exportKey("pkcs8", secret));
  const { signApp } = service();
  const key = first.key, ref = { app, world, key }, actor = { signer: key, principal: user.id, mode: "delegated" };
  const intent = op => ({ unit, valid_until: epoch + 100, ops: [op] });
  const call = { ...ref, unit, account: user.id };
  const signed = [
    ["app-record", note(first)], ["app-attestation", note(first)],
    ["currency-call", { ...call, kind: "balance.read", chain_hash: id("chain") }],
    ["currency-call", { ...call, kind: "quote", listing_id: id("listing") }],
    ["currency-call", { ...call, kind: "escrow.open", order_id: id("order"),
      idempotency_key: "repeat", valid_until: epoch + 100 }],
    ["proposal", intent({ kind: "transfer", proposal: ref, from: user.id, to: operator.id })],
    ["proposal", intent({ kind: "purchase", proposal: ref, from: user.id, to: operator.id })],
    ["intent", intent({ kind: "purchase", proposal: ref, path, actor, from: user.id, to: operator.id })],
    ["intent", intent({ kind: "charge", path, actor, from: user.id, to: key })],
    ["intent", intent({ kind: "grant", path, actor: { mode: "app-self", signer: key, principal: key },
      from: key, to: user.id })],
  ];
  for (const [domain, body] of signed) {
    const signature = await signApp(app, key, domain, body);
    assert.ok(await verifies(key, signature, domain, body));
  }
  const log = custody.log(app);
  assert.equal(log.length, signed.length);
  assert.equal(new Set(log.map(entry => entry.id)).size, log.length);
  assert.ok(!JSON.stringify(log).includes(id("subject")));
  assert.deepEqual(custody.log(app, log[0].seq, 1), [log[1]]);
  assert.deepEqual(custody.log(id("other")), []);
  assert.throws(() => custody.log(app, 0, 129));
  const rotated = await custody.publish({ ...bind, action: "rotate", version: 2,
    previous: first.id, at: ++clock.at }, approve);
  assert.notEqual(first.key, rotated.key);
  await assert.rejects(signApp(app, key, "app-attestation", note(first)));
  const last = await custody.sign(app, "app-record", note(rotated));
  assert.ok(await verifies(rotated.key, last, "app-record", note(rotated)));
  await control("suspend", operator);
  await assert.rejects(custody.sign(app, "app-record", note(rotated)));
  const again = await control("reinstate", operator);
  await assert.rejects(custody.sign(app, "app-record", note(rotated)));
  await custody.sign(app, "app-record", note(again));
  await control("revoke", publisher);
  await assert.rejects(custody.sign(app, "app-record", note(again)));
  for (const [index, entry] of log.entries()) {
    const [domain, body] = signed[index];
    assert.equal(entry.binding, first.id);
    assert.equal(entry.publisher, publisher.id);
    assert.equal(entry.payload, commitment(domain, body));
    assert.ok(await custody.verify(entry, body));
    assert.ok(await verifyHostSignature(entry, body, registry));
  }
  assert.equal(await custody.verify({ ...log[0], seq: 2 }, signed[0][1]), false);
  assert.equal(await custody.verify(log[0], { ...signed[0][1], subject: id("changed") }), false);
  assert.equal(await verifyHostSignature({ ...log[0], completed: clock.at }, signed[0][1], registry), false);
});

test("#32555 self-hosted registration and rotation require exact proof of possession before approval", async t => {
  const { registry, db, approve, user, bind, clock } = await setup(t);
  const custody = new AppCustody(db, registry, { authorize: () => true });
  const fields = { ...bind, custody: "self-hosted", key: user.id };
  let called = false;
  const unexpected = () => { called = true; };
  const proof = record => sign(user.key, "app-possession", record);
  await assert.rejects(custody.publish({ ...fields, privateKey: "forbidden" }, unexpected, proof));
  await assert.rejects(custody.publish(fields, unexpected));
  await assert.rejects(custody.publish(fields, unexpected, approve));
  await assert.rejects(custody.publish(fields, unexpected, record => proof({ ...record, world: id("other") })));
  assert.equal(called, false);
  assert.equal(registry.head(app), null);
  const first = await custody.publish(fields, approve, proof);
  assert.equal(first.key, user.id);
  await assert.rejects(custody.sign(app, "app-record", note(first)));
  const signature = await sign(user.key, "app-record", note(first));
  assert.ok(await verifies(first.key, signature, "app-record", note(first)));
  const next = await signer();
  const rotate = { ...fields, action: "rotate", version: 2, previous: first.id, at: ++clock.at, key: next.id };
  const nextProof = record => sign(next.key, "app-possession", record);
  await assert.rejects(custody.publish(rotate, unexpected, proof));
  await assert.rejects(custody.publish(rotate, unexpected, record => nextProof({ ...record, previous: null })));
  assert.equal(called, false);
  assert.equal(registry.head(app).id, first.id);
  assert.equal((await custody.publish(rotate, approve, nextProof)).key, next.id);
  assert.deepEqual(custody.log(app), []);
  assert.deepEqual(db.sql.exec("SELECT * FROM app_wrapped_keys").toArray(), []);
});

test("#32555 custody refuses cross-scope, stale, ambiguous and unauthorized payloads", async t => {
  const { service, bind, approve, clock, user } = await setup(t);
  const custody = service();
  const first = await custody.publish(bind, approve);
  const body = note(first);
  for (const update of [{ key: user.id }, { app: id("app-2") }, { binding: id("binding-2") },
    { subject: "unknown" }, { at: epoch + 1 }, { at: epoch - 1 }, { build: "bad" }, { extra: 1 }])
    await assert.rejects(custody.sign(app, "app-attestation", { ...body, ...update }));
  let getter = false;
  await assert.rejects(custody.sign(app, "app-record", { ...body, get subject() { getter = true; } }));
  assert.equal(getter, false);
  await assert.rejects(custody.sign(app, "app-binding", body));
  await assert.rejects(custody.sign(app, "currency-call", { app, key: first.key, world: id("fake"),
    kind: "quote", unit, account: user.id, listing_id: id("listing") }));
  await assert.rejects(custody.sign(app, "intent", { unit, valid_until: epoch + 20, ops: [{
    actor: { mode: "delegated", signer: first.key, principal: user.id }, from: user.id,
    to: first.key, kind: "charge", path: ["other"] }] }));
  await assert.rejects(service(() => false).sign(app, "app-record", body));
  await assert.rejects(service(async () => true).sign(app, "app-record", body));
  clock.current = null;
  await assert.rejects(custody.sign(app, "app-record", body));
  assert.deepEqual(custody.log(app), []);
});

test("#32555 withdrawal during signing and failed audit writes withhold signatures", async t => {
  const { service, db, bind, approve, clock } = await setup(t);
  let calls = 0;
  const custody = service(() => {
    if (++calls === 3) clock.current = null;
    return true;
  });
  const first = await custody.publish(bind, approve);
  await assert.rejects(custody.sign(app, "app-record", note(first)));
  const [entry] = custody.log(app);
  assert.equal(entry.state, "withheld");
  assert.equal(entry.signature, null);
  assert.ok(entry.signatureId);
  assert.equal(await custody.verify(entry, note(first)), false);
  clock.current = bind.publisher;
  assert.throws(() => db.sql.exec("UPDATE app_sign_attempts SET record='x'"));
  assert.throws(() => db.sql.exec("DELETE FROM app_sign_results"));
  db.sql.exec("CREATE TRIGGER reject_finish BEFORE INSERT ON app_sign_results BEGIN SELECT RAISE(ABORT,'full'); END");
  await assert.rejects(custody.sign(app, "app-record", note(first)));
  assert.equal(custody.log(app).at(-1).state, "pending");
  db.sql.exec("CREATE TRIGGER reject_start BEFORE INSERT ON app_sign_attempts BEGIN SELECT RAISE(ABORT,'full'); END");
  await assert.rejects(custody.sign(app, "app-record", note(first)));
  assert.equal(custody.log(app).length, 2);
});

test("#32555 workerd reopens only with the original wrapping key and retains its audit", async t => {
  const [operator, publisher] = await Promise.all([signer(), signer()]);
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { AppCustody } from "./src/payments/app-custody.mjs";
      import { AppBindings } from "./src/payments/app-bindings.mjs";
      export class PrivateCustody {
        constructor(state, env) { this.storage = state.storage; this.env = env; }
        async fetch(request) {
          try {
            const { op, data } = await request.json();
            const now = () => 1800000000000;
            const registry = new AppBindings(this.storage, { operator: this.env.OPERATOR,
              publisher: () => this.env.PUBLISHER, now });
            const wrappingKey = await crypto.subtle.importKey("raw",
              Uint8Array.from(this.env.MASTER.match(/../g), b => parseInt(b, 16)), "AES-GCM",
              false, ["wrapKey", "unwrapKey"]);
            const service = new AppCustody(this.storage, registry, { wrappingKey, now, authorize: () => true });
            if (op === "prepare") return Response.json(await service.prepare(data));
            if (op === "register") return Response.json(await registry.commit(data));
            if (op === "log") return Response.json(service.log(data));
            if (op === "sign") {
              const signature = await service.signApp(data.app, data.key, "app-attestation", data);
              const log = service.log(data.app);
              return Response.json({ signature, log, verified: await service.verify(log.at(-1), data) });
            }
            throw Error("Unknown fixture operation");
          } catch (error) { return new Response(error.name + ": " + error.message, { status: 403 }); }
        }
      }
      export default { fetch(req, env) { return env.HOST.get(env.HOST.idFromName("keys")).fetch(req); } };
    ` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:*"],
  });
  const path = await mkdtemp(join(tmpdir(), "id-custody-"));
  const master = hex(crypto.getRandomValues(new Uint8Array(32)));
  let worker;
  t.after(async () => {
    try { await worker?.dispose(); } finally { await rm(path, { recursive: true, force: true }); }
  });
  async function start(secret) {
    await worker?.dispose();
    const options = { cf: {}, resourcePersistencePath: path, isolatedResourcePersistencePath: path,
      durableObjectsPersist: path, workers: [{
        name: "payment-custody", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
        modules: [{ type: "ESModule", path: "custody.mjs", contents: outputFiles[0].text }],
        bindings: { MASTER: secret, PUBLISHER: publisher.id, OPERATOR: operator.id },
        durableObjects: { HOST: { className: "PrivateCustody", useSQLite: true } },
      }] };
    worker = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
    await worker.ready;
  }
  async function call(op, data, status = 200) {
    const response = await worker.dispatchFetch("https://test.invalid/", {
      method: "POST", body: JSON.stringify({ op, data }),
    });
    const raw = await response.text();
    assert.ok(!raw.includes(master));
    assert.equal(response.status, status, op + " returned " + raw);
    if (status === 200) return JSON.parse(raw);
  }
  await start(master);
  const key = await call("prepare", { app, version: 1, custody: "hosted" });
  const record = { ...registration(publisher.id), key };
  const binding = await call("register", { record, signature: await sign(publisher.key, "app-binding", record) });
  const body = note(binding);
  const first = await call("sign", body);
  assert.ok(first.verified && await verifies(key, first.signature, "app-attestation", body));
  assert.equal(first.log.length, 1);
  await start(hex(crypto.getRandomValues(new Uint8Array(32))));
  await call("sign", body, 403);
  assert.deepEqual(await call("log", app), first.log);
  await start(master);
  const second = await call("sign", body);
  assert.ok(second.verified);
  assert.equal(second.signature, first.signature);
  assert.equal(second.log.length, 2);
  assert.deepEqual(second.log[0], first.log[0]);
  assert.notEqual(second.log[1].id, first.log[0].id);
});
