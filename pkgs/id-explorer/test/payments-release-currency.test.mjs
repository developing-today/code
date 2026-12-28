import assert from "node:assert/strict";
import test from "node:test";
import { fixture } from "./connected-listing-fixture.mjs";
import { identityFixture } from "./release-identity-fixture.mjs";
import { owner } from "./release-fixture.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { verifyAppTransaction } from "../src/payments/app-policy.mjs";
import { paymentTokenHash } from "../src/payments/authority.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { releaseCurrency } from "../src/payments/release-currency.mjs";
import { commitment, hex, sign } from "../src/payments/signing.mjs";

const unit = "platform", refused = /Currency request denied/;
const charge = key => ({ unit, amount: "3", idempotency_key: key, valid_until: Date.now() + 45_000 });
const link = async (user, grant) => [{ grant, signature: await sign(user.key, "grant", grant) }];

async function setup(t) {
  const f = await identityFixture(t, await fixture(t, "reviewed", true));
  const broker = await f.admit(), { binding, release: appRelease } = broker;
  const { service, release } = await f.open({ appRelease });
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  ctx.id = unit;
  ctx.storage.getAlarm = async () => 1;
  const [operator, user, authority, library] = await Promise.all(Array.from({ length: 4 }, signer));
  const expires = Date.now() + 180_000;
  const policy = { authority: authority.id, issuer: operator.id, operator: operator.id,
    operator_capability: "admin", library: library.id, require_app_bindings: true,
    transferable: true, revoked_grants: [] };
  const scopes = ["submit", "account"];
  const chain = await link(user, { unit, id: "session", issuer: user.id, delegate: library.id,
    path: ["payments"], parent: null, depth: 0, kinds: scopes, valid_until: expires });
  const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
  const calls = [];
  const env = {
    APP_BINDINGS: f.registry,
    PAYMENT_CALLERS: { [await paymentTokenHash(token)]: { role: "library", account: user.id,
      unit, scopes, chain, revoked: false, expires } },
    LEDGER_UNITS: { [unit]: policy },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: name => name, get: () => ({ fetch(url, init) {
      const message = JSON.parse(init.body);
      if (message.op === "submit") calls.push(message.value);
      return actor.fetch(new Request(url, init));
    } }) },
  };
  const actor = new CurrencyLedger(ctx, env);
  const ledger = cloudflareLedger(env, unit);
  const issue = { kind: "issuance", from: "issuance", to: user.id, amount: "30",
    actor: { mode: "direct", signer: operator.id, principal: operator.id } };
  assert.equal((await ledger.submit(await proposal(unit, "issue", [issue], [operator]))).status, "settled");
  const { app, world, path } = binding;
  const scope = { unit, app, world, path: [...path], parent: null, depth: 0,
    issuer: user.id, delegate: app, valid_until: expires };
  const grants = new Map();
  const wallet = { account: user.id };
  const host = { env, policy: () => policy, walletFor: reader => reader === owner ? wallet.account : null,
    token: ({ account }) => account === user.id ? token : null,
    capability: ({ kind }) => grants.get(kind),
    app: () => assert.fail("host-selected app"),
    user: () => assert.fail("host-selected user"),
    signApp: () => assert.fail("alternate signer") };
  const api = await releaseCurrency(service, broker, host);
  const spend = await link(user, { ...scope, id: "shop", kinds: ["charge"], per_tx: "4", total: "5" });
  return { ...f, broker, service, release, host, user, operator, authority, ledger, api,
    calls, grants, wallet, spend, scope, binding };
}

test("a connected app uses its admitted key and a separate wallet grant on the ledger", async t => {
  const f = await setup(t);
  const { api, grants, user, ledger, binding, calls } = f;
  assert.deepEqual(Object.keys(api).sort(), ["balance", "charge", "escrow", "grant", "purchase", "quote", "transfer"]);
  assert.deepEqual(Object.keys(api.balance), ["read"]);
  assert.ok((await f.release.run({ actions: [{ op: "view" }] })).ok);
  await assert.rejects(api.charge(charge("no-grant")), refused);
  grants.set("charge", f.spend);
  assert.equal(await api.charge(charge("shop")), "success");
  await assert.rejects(api.charge(charge("over-cap")), refused);
  assert.equal((await ledger.account(user.id)).available, "27");
  assert.equal((await ledger.account(binding.key)).available, "3");
  const lookup = { unit, account: user.id };
  await assert.rejects(api.balance.read(lookup), refused);
  grants.set("balance.read", await link(user, { ...f.scope, id: "read", kinds: ["balance.read"] }));
  assert.deepEqual(await api.balance.read(lookup), { unit, available: "27", held: "0" });
  // The rejected over-cap attempt may also have a log entry. Select
  // the settled debit by its signed submission rather than log position.
  const submission = calls.find(p => p.intent.idempotency_key === "shop");
  const intentHash = commitment("intent", submission.intent);
  const tx = await ledger.transaction(commitment("transaction", {
    unit, caller: user.id, nonce: "shop", intentHash,
  }));
  assert.equal(tx.status, "settled");
  assert.equal(tx.app_bindings[0].binding_id, binding.id);
  const evidence = { tx, proposal: submission };
  await f.transition("revoke");
  assert.ok(f.service.signal.aborted);
  await assert.rejects(api.balance.read(lookup), refused);
  assert.equal(await verifyAppTransaction(f.registry, evidence, f.authority.id), true);
});

test("the reader, active wallet and original service must still match", async t => {
  const f = await setup(t);
  const other = await f.admit();
  const waiting = f.pair({ appRelease: f.broker.release });
  await assert.rejects(releaseCurrency(waiting.service, f.broker, f.host));
  waiting.service.disconnect();
  await assert.rejects(releaseCurrency(f.service, other, f.host));
  await assert.rejects(releaseCurrency(f.service, { ...f.broker }, f.host));
  await assert.rejects(releaseCurrency((await f.open()).service, f.broker, f.host));
  f.grants.set("charge", f.spend);
  f.wallet.account = f.operator.id;
  await assert.rejects(f.api.charge(charge("switched")), refused);
  f.wallet.account = f.user.id;
  f.db.sql.exec("DELETE FROM web_sessions WHERE hash=?", f.session);
  await assert.rejects(f.api.charge(charge("signed-out")), refused);
  assert.ok(f.service.signal.aborted);
  assert.equal((await f.ledger.account(f.user.id)).available, "30");
});

test("a disconnect while the wallet is resolving a capability prevents submission", async t => {
  const f = await setup(t);
  const api = await releaseCurrency(f.service, f.broker, {
    ...f.host, capability() { f.service.disconnect(); return f.spend; },
  });
  await assert.rejects(api.charge(charge("cancelled")), refused);
  assert.equal((await f.ledger.account(f.user.id)).available, "30");
  assert.equal(f.registry.resolve(f.id).id, f.binding.id);
});
