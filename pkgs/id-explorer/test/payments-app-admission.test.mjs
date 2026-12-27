import assert from "node:assert/strict";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { Catalog } from "../src/catalog.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { admitAppRelease, appGenesis } from "../src/payments/app-admission.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { AppCustody } from "../src/payments/app-custody.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

async function fixture(t) {
  const db = catalogDb();
  t.after(() => db.close());
  const [owner, operator, external] = await Promise.all([signer(), signer(), signer()]);
  const publisher = "u-" + owner.id;
  const catalog = new Catalog(db.sql, []);
  const authority = new NamespaceAuthority(db);
  const { genesis: { id: namespace } } = await authority.primary(publisher);
  const bytes = buildSyntheticRocWasmBytes({}, { wants: "{}" });
  const buildSha256 = hex(await crypto.subtle.digest("SHA-256", bytes));
  const { id: listing } = db.transactionSync(() => catalog.write({ id: publisher }, { op: "publish",
    listing: { namespace: publisher, name: "ledger-test", shards: 1 },
    bytes: bytes.slice().buffer, sha256: buildSha256, filename: "test.wasm" }));
  const world = commitment("world", "arcade");
  const path = ["world", "app"];
  const graph = appGenesis(namespace, world, listing);
  const registry = new AppBindings(db, { operator: operator.id, publisher: (ns, app) =>
    ns === namespace && app === graph.id ? owner.id : null });
  const wrappingKey = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false,
    ["wrapKey", "unwrapKey"]);
  const custody = new AppCustody(db, registry, { wrappingKey, authorize: b => b.app === graph.id });
  const signing = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const record = JSON.stringify({ schema: "id.roc.admission/v1", app: listing, publisher, buildSha256,
    expires: Date.now() + 60000, abi: "id.roc-web-wasm/v1", route: "reviewed", approval: "e".repeat(64),
    libraries: [], priv: { askedFor: [], canAskFor: [], noAdditional: true } });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", signing.privateKey,
    new TextEncoder().encode(record)));
  const input = { bytes, record, signature };
  const host = { authority: signing.publicKey, releaseSignal: new AbortController().signal,
    status: () => "active",
    createWorker() {
      const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
      const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
      thread.on("message", data => adapter.onmessage({ data }));
      thread.on("error", error => adapter.onerror(error));
      return adapter;
    } };
  const trusted = { registry, custody, world, signPublisher: data => sign(owner.key, "app-binding", data),
    namespaceOf: async (actor, id) => {
      assert.equal(actor, publisher);
      assert.equal(id, listing);
      return { namespace: (await authority.primary(actor)).genesis.id, signer: owner.id, path };
    } };
  async function open(options, release = input) {
    const admitted = await admitAppRelease(catalog, release, host, { ...trusted, ...options });
    t.after(admitted.release.disconnect);
    return admitted;
  }
  return { open, registry, owner, external, custody, graph, host, input, trusted, world };
}

test("#32555 a signed admission assigns one hosted identity, pins a real sandbox launch and gates ops", async t => {
  const { open, registry, custody, owner, graph, input, trusted } = await fixture(t);
  await assert.rejects(open({}, { ...input, bytes: Uint8Array.of(42) }));
  await assert.rejects(open({}, { ...input, signature: new Uint8Array(64) }));
  assert.equal(registry.head(graph.id), null);
  const session = await open();
  const { binding, release } = session;
  assert.equal(binding.version, 1);
  assert.equal(binding.app, graph.id);
  assert.equal(session.currency.app().binding_id, binding.id);
  assert.equal((await release.run(input)).ok, true);
  assert.equal((await open()).binding.id, binding.id);
  assert.equal(registry.history(graph.id).length, 1);
  assert.ok(await verifies(owner.id, binding.signature, "app-binding", binding.record));
  assert.equal(registry.provenance(binding.id).id, binding.id);
  const resource = commitment("resource", "op");
  const evidence = await session.record(resource);
  assert.ok(await verifies(binding.key, evidence.signature, evidence.domain, evidence.body));
  const ops = session.challenge("ops", resource);
  const secret = session.challenge("secrets", resource);
  const proof = await session.attest(ops.subject);
  await assert.rejects(secret.accept(proof));
  assert.equal((await ops.accept(proof)).binding, binding.id);
  await assert.rejects(ops.accept(proof));
  assert.equal(custody.log(graph.id).length, 2);
  const challenge = session.challenge("secrets", resource);
  const pending = await session.attest(challenge.subject);
  const record = { action: "revoke", app: graph.id, at: Date.now(), previous: binding.id, rationale: "retired" };
  await registry.commit({ record, signature: await trusted.signPublisher(record) });
  await assert.rejects(challenge.accept(pending));
  assert.throws(() => session.currency.app());
  await assert.rejects(session.record(resource));
  assert.equal((await release.run(input)).ok, false);
  assert.equal(release.hasArtifact(), false);
  await assert.rejects(open());
  assert.ok(await verifies(binding.key, evidence.signature, evidence.domain, evidence.body));
});

test("#32555 public-only identity cannot substitute a key, sign after disconnect or bypass fresh status", async t => {
  const { open, external, owner, custody, graph, host } = await fixture(t);
  const options = { selfHostedKey: external.id,
    signExternal: (app, key, domain, body) => sign(external.key, domain, body) };
  await assert.rejects(open({ ...options, signExternal: (a, k, d, b) => sign(owner.key, d, b) }));
  const session = await open(options);
  const target = commitment("action", "publish");
  const proof = await session.record(target);
  assert.equal(session.binding.key, external.id);
  assert.ok(await verifies(external.id, proof.signature, "app-record", proof.body));
  assert.equal(custody.log(graph.id).length, 0);
  await assert.rejects(open({ ...options, selfHostedKey: owner.id }));
  const wrong = await open({ ...options, signExternal: (a, k, d, b) => sign(owner.key, d, b) });
  await assert.rejects(wrong.record(target));
  host.status = () => "revoked";
  await assert.rejects(session.attest(target));
  host.status = () => "active";
  session.release.disconnect();
  await assert.rejects(session.record(target));
});
