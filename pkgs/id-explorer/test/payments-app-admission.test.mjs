import assert from "node:assert/strict";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { Catalog } from "../src/catalog.mjs";
import { digest } from "../graph/pack.mjs";
import { createLaunchPolicy, verifyDecision } from "../player/isolation/launch.mjs";
import { standingJournal } from "../player/isolation/standing-journal.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { admitAppRelease, appGenesis } from "../src/payments/app-admission.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { AppCustody } from "../src/payments/app-custody.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

async function fixture(t, { askedFor = [], wants = "{}" } = {}) {
  const db = catalogDb();
  t.after(() => db.close());
  const [owner, operator, external] = await Promise.all([signer(), signer(), signer()]);
  const publisher = "u-" + owner.id;
  const catalog = new Catalog(db.sql, []);
  const authority = new NamespaceAuthority(db);
  const { genesis: { id: namespace } } = await authority.primary(publisher);
  const bytes = buildSyntheticRocWasmBytes({}, { wants });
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
    libraries: [], priv: { askedFor, canAskFor: [], noAdditional: true } });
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
  return { db, open, registry, owner, external, custody, graph, host, input, trusted, world };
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

const tick = { op: "tick", interval: 50, now: 400 };
async function walletApp(t, { duration = "default", decline = false } = {}) {
  const blob = new TextEncoder().encode("public fixture"), ref = digest(blob);
  const askedFor = [{ op: "graph.get", ref, namespace: "team-*", path: "shared/**", maxUses: 3 },
    { op: "time.tick", maxUses: 2 }];
  const wants = decline ? "{}" : JSON.stringify({ subscribe: ["time.tick:50"],
    requests: [{ cap: "graph.get", id: "picture", args: { ref } }] });
  const app = await fixture(t, { askedFor, wants });
  const { db, host, input } = app;
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const user = hex(await crypto.subtle.exportKey("raw", keys.publicKey));
  const provider = "account-service", prompts = [], decisions = [];
  host.grants = new Set(["time.tick", ref]);
  host.publicGraph = { policy: "inventory", resolve: () => ({ visibility: "public" }),
    scopeFor: () => ({ namespace: "team-one", path: "shared/album" }), local: () => blob };
  function wallet() {
    const stop = new AbortController();
    t.after(() => stop.abort());
    const journal = standingJournal({ storage: db, user, provider, keys,
      signal: stop.signal, active: id => id === user });
    const policy = createLaunchPolicy({ user, keys, journal,
      prompt(model) {
        prompts.push(model);
        return decline ? null : { selected: [ref, "time.tick"], uses: { [ref]: 1, "time.tick": 1 }, duration };
      },
      append(receipt) { decisions.push(receipt); return true; },
    });
    host.launchPolicy = policy;
    return { policy, close: () => stop.abort() };
  }
  const rows = () => db.sql.exec("SELECT id,data FROM wallet_launch_objects WHERE user=? AND provider=? ORDER BY rowid",
    user, provider).toArray().map(row => {
    const value = JSON.parse(row.data);
    assert.equal(graphRecord(value).id, row.id);
    return { id: row.id, ...value };
  });
  const run = (broker, actions = [{ op: "effects" }, tick]) => broker.release.run({ ...input, actions });
  return { ...app, wallet, keys, user, prompts, decisions, rows, run, ref };
}

test("#32570 signed user grant links real scoped reads and clock attempts across rotation and wallet restarts", async t => {
  const f = await walletApp(t);
  const first = f.wallet(), session = await f.open();
  const result = await f.run(session);
  assert.ok(result.ok, result.reason);
  assert.equal(result.launchAttempts, undefined);
  assert.equal(f.prompts[0].recipient.app, f.graph.id);
  assert.equal(f.prompts[0].recipient.world, f.world);
  const [grant] = first.policy.list();
  assert.deepEqual(grant.scopeUses, { [f.ref]: 1, "time.tick": 1 });
  const [choice, usage] = f.rows();
  assert.equal(choice.id, grant.capability);
  assert.equal(usage.id, grant.lastRecord);
  const event = JSON.parse(choice.proof.record);
  assert.equal(event.decision, "narrow");
  assert.deepEqual(event.actor, { mode: "direct", principal: f.user, signer: f.user });
  assert.equal(event.capability.delegate, f.graph.id);
  assert.equal(event.capability.issuer, f.user);
  assert.equal(event.capability.depth, 0);
  assert.equal(event.capability.end, grant.expires);
  assert.deepEqual(event.capability.scopes, [
    { op: "graph.get", ref: f.ref, namespace: "team-*", path: "shared/**", maxUses: 1 },
    { op: "time.tick", maxUses: 1 },
  ]);
  assert.ok(await verifyDecision(f.keys.publicKey, { record: choice.proof.record,
    signature: Buffer.from(choice.proof.signature, "hex") }));
  assert.deepEqual(usage.event.actor, { mode: "delegated", signer: session.binding.key, principal: f.user,
    capability_id: choice.id, chain_hash: commitment("chain", [choice.id]) });
  assert.equal(usage.proof.body.subject, graphRecord(usage.event).id);
  assert.ok(await verifies(session.binding.key, usage.proof.signature, "app-record", usage.proof.body));
  assert.equal(usage.event.previous, null);
  assert.equal(usage.event.binding, session.binding.id);
  assert.equal(usage.event.sequence, 1);
  assert.ok(!JSON.stringify(usage).includes("public fixture"));
  assert.equal((await f.run(session, [tick, tick])).reason, "capability");
  assert.equal(f.rows().length, 2);
  assert.equal(first.policy.list()[0].uses, 1);
  grant.scopeUses[f.ref] = 100;
  first.close();

  const { app, namespace, publisher, world, path } = session.binding;
  const rotated = await f.custody.publish({ action: "rotate", app, namespace, publisher, world, path,
    version: 2, custody: "hosted", previous: session.binding.id, at: Date.now() }, f.trusted.signPublisher);
  assert.notEqual(rotated.key, session.binding.key);
  assert.equal((await f.run(session)).ok, false);
  const next = f.wallet();
  const [restored] = (await next.policy.saved()).grants;
  assert.equal(restored.scopeUses[f.ref], 1);
  const second = await f.open();
  assert.ok((await f.run(second, [tick])).ok);
  assert.equal(f.prompts.length, 1);
  const [updated] = next.policy.list();
  assert.equal(updated.capability, grant.capability);
  assert.equal(updated.uses, 2);
  assert.deepEqual(updated.scopeUses, { [f.ref]: 1, "time.tick": 2 });
  const latest = f.rows().at(-1);
  assert.equal(latest.event.actor.signer, rotated.key);
  assert.equal(latest.event.previous, usage.id);
  assert.equal(latest.event.sequence, 2);
  assert.ok(await verifies(rotated.key, latest.proof.signature, "app-record", latest.proof.body));
  assert.ok(await next.policy.revoke(updated.publisher, updated.app, updated.id));
  assert.deepEqual(next.policy.list(), []);
  const revoke = JSON.parse(f.rows().at(-1).proof.record);
  assert.equal(revoke.decision, "revoke");
  assert.equal(revoke.previous, grant.id);
  assert.equal(revoke.revokes, grant.capability);
  assert.equal(revoke.capability, null);
  assert.deepEqual((await f.wallet().policy.saved()).grants, []);
});

test("#32570 no grant, one-off, and explicit session choices cannot become restorable approval", async t => {
  for (const mode of ["deny", "once", "until-revoked"]) {
    const f = await walletApp(t, { duration: mode, decline: mode === "deny" });
    const start = f.wallet(), session = await f.open();
    const result = await f.run(session, mode === "deny" ? [{ op: "view" }] : [tick]);
    assert.ok(result.ok, result.reason);
    assert.equal(f.rows().length, mode === "deny" ? 1 : 2);
    if (mode === "deny") {
      assert.equal(JSON.parse(f.rows()[0].proof.record).capability, null);
      assert.equal(result.grant, "no-grant");
    } else {
      const { capability } = JSON.parse(f.rows()[0].proof.record);
      assert.equal(capability.once, mode === "once");
      assert.equal(capability.end === null, mode === "until-revoked");
    }
    start.close();
    assert.deepEqual((await f.wallet().policy.saved()).grants, []);
  }
});

test("#32570 usage commit failure withholds the result, new cache and restorable grant", async t => {
  const f = await walletApp(t);
  const { policy } = f.wallet(), session = await f.open();
  f.db.sql.exec(`CREATE TRIGGER reject_usage BEFORE INSERT ON wallet_launch_objects
    WHEN json_extract(NEW.data,'$.schema') = 'id.wallet.launch-usage/v1'
    BEGIN SELECT RAISE(ABORT,'full'); END`);
  const result = await f.run(session);
  assert.equal(result.ok, false);
  assert.equal(result.results, undefined);
  assert.equal(session.release.hasArtifact(), false);
  assert.equal(f.rows().length, 1);
  assert.deepEqual(policy.list(), []);
  assert.deepEqual((await f.wallet().policy.saved()).grants, []);
});

test("#32570 damaged graph evidence cannot supply an unverified count or restore a grant", async t => {
  const f = await walletApp(t);
  const wallet = f.wallet(), session = await f.open();
  assert.ok((await f.run(session)).ok);
  const id = wallet.policy.list()[0].lastRecord;
  wallet.close();
  const alter = () => f.db.sql.exec("UPDATE wallet_launch_objects SET data='{}' WHERE id=?", id);
  assert.throws(alter, /immutable launch evidence/);
  f.db.sql.exec("DROP TRIGGER wallet_launch_immutable_UPDATE");
  alter();
  const next = f.wallet();
  await assert.rejects(next.policy.saved(), /launch-evidence/);
  assert.equal((await f.run(await f.open())).ok, false);
  assert.deepEqual(next.policy.list(), []);
  assert.equal(f.prompts.length, 1);
});

test("#32570 invalid scope counts cannot produce an app signature or cache hit", async t => {
  for (const counts of [[["time.tick", 2]], [["other", 1]], [["time.tick", 1], ["time.tick", 1]]]) {
    const f = await walletApp(t);
    const create = f.host.createWorker;
    f.host.createWorker = () => {
      const worker = create(), send = worker.postMessage;
      worker.postMessage = (...args) => {
        const reply = worker.onmessage;
        worker.onmessage = ({ data }) => {
          if (data.ok) data.launchAttempts = counts;
          reply({ data });
        };
        send(...args);
      };
      return worker;
    };
    const { policy } = f.wallet(), session = await f.open();
    const result = await f.run(session);
    assert.equal(result.reason, "provenance");
    assert.equal(session.release.hasArtifact(), false);
    assert.equal(f.custody.log(f.graph.id).length, 0);
    assert.equal(f.rows().length, 1);
    assert.deepEqual(policy.list(), []);
  }
});

test("#32570 release withdrawal during app evidence signing prevents usage and delivery", async t => {
  const f = await walletApp(t);
  const { policy } = f.wallet();
  const signApp = f.custody.signApp;
  let release;
  f.custody.signApp = async (...args) => {
    const signature = await signApp(...args);
    release.disconnect();
    return signature;
  };
  const session = await f.open();
  release = session.release;
  const result = await f.run(session);
  assert.equal(result.ok, false);
  assert.equal(result.results, undefined);
  assert.equal(release.hasArtifact(), false);
  assert.equal(f.rows().length, 1);
  assert.deepEqual(policy.list(), []);
  assert.deepEqual((await f.wallet().policy.saved()).grants, []);
});

test("#32570 explicit wallet lifetime carries exact graph and clock grants and revokes across logins", async t => {
  const f = await walletApp(t, { duration: "wallet-until-revoked" });
  const first = f.wallet();
  assert.ok((await f.run(await f.open())).ok);
  assert.equal(f.prompts.length, 1);
  assert.equal(f.prompts[0].walletLifetime, true);
  const [grant] = first.policy.list();
  const event = JSON.parse(f.rows()[0].proof.record);
  assert.equal(event.walletLifetime, true);
  assert.equal(event.capability.once, false);
  assert.equal(event.capability.end, null);
  assert.deepEqual(event.capability.scopes.map(scope => scope.maxUses), [1, 1]);
  first.close();

  const second = f.wallet(), [saved] = (await second.policy.saved()).grants;
  assert.equal(saved.id, grant.id);
  assert.equal(saved.expiresInMs, null);
  assert.equal(saved.expires, null);
  const session = await f.open();
  assert.ok((await f.run(session)).ok);
  assert.equal((await f.run(session, [tick, tick])).reason, "capability");
  assert.equal(f.prompts.length, 1);
  assert.equal(second.policy.list()[0].uses, 2);
  second.close();

  const third = f.wallet();
  assert.ok(await third.policy.revokeSaved(saved.publisher, saved.app, saved.id));
  assert.equal(JSON.parse(f.rows().at(-1).proof.record).revokes, grant.capability);
  assert.deepEqual((await third.policy.saved()).grants, []);
  third.close();
  f.wallet();
  assert.ok((await f.run(await f.open())).ok);
  assert.equal(f.prompts.length, 2);
  assert.equal(f.prompts[1].reason, "withdrawn");
});
