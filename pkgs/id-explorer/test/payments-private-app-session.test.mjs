import assert from "node:assert/strict";
import test from "node:test";
import { MessageChannel } from "node:worker_threads";
import { fixture } from "./connected-listing-fixture.mjs";
import { identityFixture } from "./release-identity-fixture.mjs";
import { openApp, publisherApp } from "./payments-private-app-fixture.mjs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { owner, sha } from "./release-fixture.mjs";
import { signer } from "./payments/conformance.mjs";
import { sign, verifies } from "../src/payments/signing.mjs";
import { verifyAppAction } from "../src/payments/app-actions.mjs";
import { controlPublisherApp } from "../src/payments/private-app-session.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";

async function setup(t) {
  const f = await identityFixture(t, await fixture(t, "reviewed", true));
  const resource = f.demo.id;
  const receipts = new Map();
  const actions = {
    allow: action => action.app === f.id && action.resource === resource && action.reader === owner,
    commit(id, receipt) {
      assert.equal(graphRecord(receipt).id, id);
      receipts.set(id, receipt);
      return true;
    },
  };
  let count = 10;
  async function session(account) {
    const request = new Request("https://id.test", { headers: { cookie: "__Host-launchpad=" + (++count).toString(16).repeat(64) } });
    const hash = await f.accounts.session(request);
    f.db.sql.exec("INSERT INTO web_sessions VALUES(?,?,?)", hash, account, Date.now() + 60_000);
    return { request, hash };
  }
  return { ...f, resource, actions, sessionFor: session, records: receipts,
    logout: hash => f.db.sql.exec("DELETE FROM web_sessions WHERE hash=?", hash),
    publish: options => publisherApp(t, f, { actions, ...options }) };
}

test("#32555 admission authenticates the publisher through the binding transaction", async t => {
  const f = await setup(t);
  await assert.rejects(f.publish({ request: new Request("https://id.test") }));
  const other = await f.sessionFor("u-" + "2".repeat(64));
  await assert.rejects(f.publish({ request: other.request }));
  await assert.rejects(f.publish({ admission: { ...f.trusted, currentPublisher: () => false } }));
  assert.equal(f.registry.head(f.id), null);
  assert.equal(f.db.sql.exec("SELECT * FROM app_wrapped_keys").toArray().length, 0);
  const commit = f.registry.commit.bind(f.registry);
  f.registry.commit = (...args) => { f.logout(f.session); return commit(...args); };
  await assert.rejects(f.publish());
  assert.equal(f.registry.head(f.id), null);
});

test("#32555 private admission signs once and authorizes only the connected host's scoped actions", async t => {
  const f = await setup(t);
  const app = await f.publish(), head = f.registry.head(f.id);
  assert.equal(app.binding, head.id);
  assert.ok(await verifies(f.keyHex, head.signature, "app-binding", head.record));
  assert.equal(f.registry.provenance(app.binding).id, app.binding);
  assert.equal((await f.publish()).binding, app.binding);
  assert.equal(f.registry.history(f.id).length, 1);
  const viewer = await f.sessionFor(owner);
  const { port1, port2 } = new MessageChannel();
  const unopened = app.serve(port1, viewer.request);
  t.after(() => { unopened.disconnect(); port2.close(); });
  await assert.rejects(unopened.act("ops", f.resource));
  const { service, release } = await openApp(t, f, app, viewer.request);
  assert.ok((await release.run({ actions: [{ op: "view" }] })).ok);
  for (const name of ["act", "currency", "challenge", "key", "rotate", "control", "signPublisher"]) {
    assert.ok(!(name in release));
  }
  f.logout(f.session);
  await assert.rejects(app.rotate());
  await assert.rejects(app.control("revoke", app.binding, "stop"));
  await assert.rejects(service.act("ops", f.manifest.id));
  await assert.rejects(service.act("export-key", f.resource));
  await assert.rejects(service.act("secrets", "arbitrary-text"));
  assert.equal(f.custody.log(f.id).length, 0);
  for (const purpose of ["record", "attest", "ops", "secrets"]) {
    const id = await service.act(purpose, f.resource);
    const receipt = f.records.get(id);
    assert.equal(receipt.action.reader, owner);
    assert.equal(receipt.action.manifest, f.manifest.id);
    assert.equal(receipt.action.binding, app.binding);
    assert.ok(await verifyAppAction(f.registry, id, receipt));
    assert.ok(!JSON.stringify(receipt).includes(viewer.hash));
    const changed = structuredClone(receipt);
    changed.action.resource = f.manifest.id;
    assert.equal(await verifyAppAction(f.registry, graphRecord(changed).id, changed), false);
    if (receipt.statement) {
      const wrong = structuredClone(receipt);
      wrong.statement.nonce = "0".repeat(64);
      assert.equal(await verifyAppAction(f.registry, graphRecord(wrong).id, wrong), false);
    }
  }
  assert.equal(f.custody.log(f.id).length, 4);
  f.logout(viewer.hash);
  await assert.rejects(service.act("ops", f.resource));
  await f.transition("revoke");
  assert.ok(service.signal.aborted);
  for (const [id, receipt] of f.records) assert.ok(await verifyAppAction(f.registry, id, receipt));
});

test("#32555 an operator suspension stops the host, retaining publisher appeal and revocation", async t => {
  const f = await setup(t), app = await f.publish();
  const { service } = await openApp(t, f, app);
  await assert.rejects(app.control("suspend", app.binding, "denied"));
  const suspension = await f.transition("suspend");
  assert.ok(service.signal.aborted);
  await assert.rejects(service.act("secrets", f.resource));
  await assert.rejects(app.rotate());
  await assert.rejects(app.control("appeal", app.binding, "stale"));
  const appeal = await app.control("appeal", suspension.id, "review");
  assert.equal(appeal.status, "suspended");
  await assert.rejects(f.publish());
  await f.transition("reinstate");
  const next = await f.publish();
  const fresh = await openApp(t, f, next);
  await fresh.service.act("ops", f.resource);
  const revoked = await next.control("revoke", next.binding, "stop");
  assert.equal(revoked.status, "revoked");
  assert.ok(fresh.service.signal.aborted);
  await assert.rejects(fresh.service.act("ops", f.resource));
  await assert.rejects(f.publish());
  assert.equal(f.records.size, 1);
});

test("#32555 only current app policy and live signed admission can commit a host action", async t => {
  const f = await setup(t), app = await f.publish();
  const { service } = await openApp(t, f, app);
  let checks = 0;
  f.actions.allow = () => ++checks === 1;
  await assert.rejects(service.act("secrets", f.resource));
  assert.equal(checks, 2);
  f.actions.allow = () => true;
  f.actions.commit = () => false;
  await assert.rejects(service.act("ops", f.resource));
  f.status.packet = await f.reissue({ approval: "2".repeat(64) });
  await assert.rejects(service.act("record", f.resource));
  assert.equal(f.records.size, 0);
});

test("#32555 external possession, rotation and withdrawal retain signed historical evidence only", async t => {
  const f = await setup(t), [one, two] = await Promise.all([signer(), signer()]);
  const external = async (app, key, domain, body) =>
    sign(key === one.id ? one.key : two.key, domain, body);
  const admission = { ...f.trusted, selfHostedKey: one.id, signExternal: external };
  await assert.rejects(f.publish({ admission: { ...admission,
    signExternal: (a, k, d, b) => sign(two.key, d, b) } }));
  const app = await f.publish({ admission });
  const { service } = await openApp(t, f, app);
  const id = await service.act("ops", f.resource);
  await assert.rejects(app.rotate(one.id));
  const rotated = await app.rotate(two.id);
  assert.ok(service.signal.aborted);
  assert.equal(rotated.key, two.id);
  assert.equal(rotated.app, f.id);
  assert.equal(rotated.record.previous, app.binding);
  assert.ok(await verifyAppAction(f.registry, id, f.records.get(id)));
  await assert.rejects(f.publish({ admission }));
  const next = await f.publish({ admission: { ...admission, selfHostedKey: two.id,
    async signExternal(...args) {
      const value = await external(...args);
      await f.transition("suspend");
      return value;
    },
  } });
  const fresh = await openApp(t, f, next);
  await assert.rejects(fresh.service.act("secrets", f.resource));
  assert.equal(f.records.size, 1);
  assert.equal(f.custody.log(f.id).length, 0);
  assert.equal(f.db.sql.exec("SELECT * FROM app_wrapped_keys").toArray().length, 0);
});

test("#32555 a different eligible viewer receives an independent, policy-limited identity", async t => {
  const f = await setup(t), actor = "u-" + "3".repeat(64);
  const viewer = await f.sessionFor(actor);
  const archive = { ...f.archive };
  for (const method of ["admission", "buildEvidence", "status"]) {
    archive[method] = (reader, ...args) => reader === actor ? f.archive[method](owner, ...args) : null;
  }
  const policy = { ...f.policy, eligible: id => id === actor,
    evidenceAllowed: id => id === actor,
    sourceAllowed: (id, resource) => id === actor && f.host.sourceAllowed(resource) };
  const readers = { storage: f.db, home: f.host.home, authority: f.host.authority,
    pins: f.host.pins, archive, policy };
  const app = await f.publish({ readers });
  const context = { ...f, runtime: { ...f.runtime, reader: actor } };
  const { service } = await openApp(t, context, app, viewer.request);
  await assert.rejects(service.act("ops", f.resource));
  f.actions.allow = action => action.reader === actor && action.purpose === "ops";
  const id = await service.act("ops", f.resource);
  assert.equal(f.records.get(id).action.reader, actor);
  await assert.rejects(service.act("secrets", f.resource));
  await assert.rejects(f.publish({ request: viewer.request }));
  assert.equal(f.records.size, 1);
});

test("#32555 a returning publisher can appeal and revoke without reactivating a suspended app", async t => {
  const f = await setup(t), app = await f.publish();
  const suspension = await f.transition("suspend");
  f.logout(f.session);
  app.disconnect();
  const viewer = await f.sessionFor(owner);
  const options = { request: viewer.request, accounts: f.accounts, admission: f.trusted };
  await assert.rejects(f.publish({ request: viewer.request }));
  const appeal = { listing: f.app, action: "appeal", previous: suspension.id, rationale: "review" };
  await assert.rejects(controlPublisherApp({ ...appeal, listing: "other" }, options));
  await assert.rejects(controlPublisherApp(appeal, { ...options, request: f.request }));
  await assert.rejects(controlPublisherApp({ ...appeal, action: "reinstate" }, options));
  const pending = await controlPublisherApp(appeal, options);
  assert.equal(pending.status, "suspended");
  const stop = { ...appeal, action: "revoke", previous: pending.id };
  await assert.rejects(controlPublisherApp(stop, { ...options, admission: { ...f.trusted,
    async signPublisher(record) {
      const signature = await f.trusted.signPublisher(record);
      f.logout(viewer.hash);
      return signature;
    },
  } }));
  assert.equal(f.registry.head(f.id).id, pending.id);
  const returned = await f.sessionFor(owner);
  const result = await controlPublisherApp(stop, { ...options, request: returned.request });
  assert.equal(result.status, "revoked");
  assert.ok(await verifies(f.keyHex, result.signature, "app-binding", result.record));
  assert.equal(f.registry.resolve(f.id), null);
});

test("#32555 remote withdrawal during an external signature prevents a secret handoff", async t => {
  const f = await setup(t), external = await signer();
  const remote = new AbortController();
  const app = await f.publish({ admission: { ...f.trusted, selfHostedKey: external.id,
    async signExternal(app, key, domain, body) {
      const signature = await sign(external.key, domain, body);
      if (domain === "app-attestation") remote.abort("withdrawn");
      return signature;
    },
  } });
  const { service } = await openApp(t, f, app, f.request, remote.signal);
  await assert.rejects(service.act("secrets", f.resource));
  assert.equal(f.records.size, 0);
  assert.ok(service.signal.aborted);
});

for (const route of ["reviewed", "first-party", "service-roc"]) {
  test("#32555 " + route + " requires the live namespace owner and the signed publication scope", async t => {
    const f = await identityFixture(t, await fixture(t, route, true));
    const scope = f.trusted.namespaceOf(owner, f.app);
    for (const change of [{ signer: "a".repeat(64) }, { path: ["apps", "other"] }]) {
      await assert.rejects(publisherApp(t, f, { admission: {
        ...f.trusted, namespaceOf: () => ({ ...scope, ...change }),
      } }));
      assert.equal(f.registry.head(f.id), null);
    }
    assert.equal(f.db.sql.exec("SELECT * FROM app_wrapped_keys").toArray().length, 0);
    const app = await publisherApp(t, f);
    const { release, service } = await openApp(t, f, app);
    assert.equal(release.route, route);
    assert.ok((await release.run({ actions: [{ op: "view" }] })).ok);
    const { era } = f.row.event;
    f.db.sql.exec(`INSERT INTO namespace_eras(namespace,prior,owner,era,reason,started)
      VALUES(?,?,?,?,?,?)`, f.query.namespace, era, "u-" + "4".repeat(64), f.demo.id, "transfer", Date.now());
    await assert.rejects(app.rotate());
    assert.ok(service.signal.aborted);
    await assert.rejects(publisherApp(t, f));
    assert.equal(f.registry.history(f.id).length, 1);
    assert.equal(f.registry.provenance(app.binding).id, app.binding);
  });
}

if (process.env.ID_OWNED_PLAYER) test("#32555 admitted Checklist signs a connected action with its real catalog build", async t => {
  const directory = process.env.ID_OWNED_PLAYER;
  const catalog = JSON.parse(await readFile(join(directory, "catalog.json"), "utf8"));
  const bytes = new Uint8Array(await readFile(join(directory, "apps/checklist-web.wasm")));
  const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
  const [row] = catalog.filter(item => item.id === "checklist" && !item.service);
  assert.equal(sha(bytes), row.wasmSha256);
  const actions = [{ op: "input", participant: 1, text: "add one Milk" },
    { op: "touch", participant: 1, text: "check one" }];
  const f = await identityFixture(t, await fixture(t, "first-party", true, {
    checklist: true, bytes, source, actions,
  }));
  const accepted = new Map();
  const app = await publisherApp(t, f, { actions: {
    allow: item => item.app === f.id && item.build === row.wasmSha256 && item.purpose === "ops" &&
      item.resource === f.demo.id,
    commit(id, receipt) { accepted.set(id, receipt); return true; },
  } });
  const { release, service } = await openApp(t, f, app);
  const result = await release.run({ actions });
  assert.ok(result.ok && result.metering.fuel > 0);
  assert.ok((await release.checkDemo(f.demo.id)).summary.replayed);
  const id = await service.act("ops", f.demo.id);
  assert.equal(accepted.get(id).proof.body.build, row.wasmSha256);
  await app.control("revoke", app.binding, "withdrawn");
  await assert.rejects(service.act("ops", f.demo.id));
  assert.ok(await verifyAppAction(f.registry, id, accepted.get(id)));
  assert.equal(accepted.size, 1);
});
