import assert from "node:assert/strict";
import test from "node:test";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { paymentAuthority, paymentTokenHash } from "../src/payments/authority.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";

const unit = "platform";
const direct = key => ({ mode: "direct", signer: key.id, principal: key.id });
const scopes = ["account", "statement", "hold-read", "submit", "after", "contest"];
const link = async (issuer, delegate, fields) => {
  const grant = { issuer: issuer.id, delegate: delegate.id, ...fields };
  return { grant, signature: await sign(issuer.key, "grant", grant) };
};
const pay = (from, to, amount) => ({
  kind: "transfer", from: from.id, to: to.id, amount, actor: direct(from),
});

async function fixture(t) {
  const { ctx, db, setExecHook } = makeSuperWorldCtx();
  t.after(() => db.close());
  const [admin, alice, bob, other, authority, library] = await Promise.all(Array.from({ length: 6 }, signer));
  const policy = { authority: authority.id, issuer: admin.id, operator: admin.id, operator_capability: "admin-1",
    admin_id: "operator-77", library: library.id, disabled_keys: [], revoked_grants: [],
    revocation: "operator", receipt_ms: 60_000 };
  const actor = { ...direct(admin), admin_id: policy.admin_id, capability_id: policy.operator_capability };
  let object, alarm = null;
  ctx.id = unit;
  ctx.storage.getAlarm = async () => alarm;
  ctx.storage.setAlarm = async at => { alarm = at; };
  const env = {
    PAYMENT_CALLERS: {}, LEDGER_UNITS: { [unit]: policy },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: id => id, get: () => ({ fetch: (url, init) => object.fetch(new Request(url, init)) }) },
  };
  const restart = () => { object = new CurrencyLedger(ctx, env); };
  restart();
  const ledger = cloudflareLedger(env, unit);
  for (const user of [admin, alice, bob, other]) {
    user.token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
    const expires = Date.now() + 300_000;
    const root = { unit, id: "access-" + user.id, kinds: scopes, path: ["payments"], depth: 0,
      parent: null, valid_until: expires };
    const credential = user === admin ?
      { role: "admin", scopes: [...scopes, "appeal"] } :
      { role: "library", scopes, chain: [await link(user, library, root)] };
    user.caller = { account: user.id, unit, expires, revoked: false, ...credential };
    env.PAYMENT_CALLERS[await paymentTokenHash(user.token)] = user.caller;
  }
  async function call(user, path, body, status = 200) {
    const headers = { "content-type": "application/json" };
    if (user) headers.authorization = "Bearer " + user.token;
    const response = await paymentAuthority(new Request("https://test.invalid/payments/" + unit + "/" + path, {
      method: body === undefined ? "GET" : "POST", headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    }), env);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    const text = await response.text();
    assert.equal(response.status, status, path + " " + text.slice(0, 500));
    for (const secret of [admin.token, alice.token, bob.token, other.token, env.LEDGER_SIGNER])
      assert.equal(text.includes(secret), false);
    return JSON.parse(text);
  }
  const submit = async (user, nonce, ops, keys = [user], options) =>
    call(user, "submit", await proposal(unit, nonce, ops, keys, options));
  const mint = (to, amount, nonce = "fund") => submit(admin, nonce, [
    { kind: "issuance", from: "issuance", to: to.id, amount, actor: direct(admin) },
  ]);
  const lookup = (tx, status) => call(null, "verify/" + encodeURIComponent(tx.tx_id), undefined, status);
  async function proof(user, action, tx, nonce, fields = {}) {
    const record = { unit, tx_id: tx.record.tx_id, account: user.id, idempotency_key: nonce,
      digest: tx.digest, valid_until: Date.now() + 300_000, ...fields };
    return { record, signature: await sign(user.key, action, record) };
  }
  return { admin, alice, bob, other, authority, library, actor, policy, ledger, restart, call, submit, mint, lookup,
    proof, setExecHook };
}

test("#32537 only a live scoped payment caller can act, even with a valid bearer", async t => {
  const { alice, admin, bob, library, other, call, policy, ledger, mint } = await fixture(t);
  await call(null, "account", undefined, 401);
  await call({ token: "idp_" + "0".repeat(64) }, "statement", undefined, 401);
  const initial = structuredClone(alice.caller);
  for (const [field, value, status] of [
    ["role", "user", 403], ["role", "admin", 403], ["account", bob.id, 403], ["unit", "foreign", 403],
    ["expires", Date.now(), 401], ["revoked", true, 401], ["revoked", undefined, 401],
    ["scopes", ["submit"], 403], ["chain", [], 403], ["chain", bob.caller.chain, 403],
  ]) {
    alice.caller[field] = value;
    await call(alice, "statement", undefined, status);
    Object.assign(alice.caller, initial);
  }
  policy.revoked_grants.push(initial.chain[0].grant.id, policy.operator_capability);
  await call(alice, "account", undefined, 403);
  await call(admin, "account", undefined, 403);
  policy.revoked_grants.length = 0;
  const parent = await link(alice, other, { ...initial.chain[0].grant, kinds: ["account"], depth: 1,
    delegate: other.id });
  const child = { ...parent.grant, issuer: other.id, delegate: library.id,
    id: "child", parent: commitment("grant", parent.grant), depth: 0 };
  alice.caller.chain = [parent, await link(other, library, child)];
  assert.equal((await call(alice, "account")).id, alice.id);
  alice.caller.chain[1] = await link(other, library, { ...child, kinds: ["account", "statement"] });
  await call(alice, "statement", undefined, 403);
  alice.caller.chain = [await link(alice, library, { ...initial.chain[0].grant, per_tx: "1", total: "1" })];
  await call(alice, "account", undefined, 403);
  alice.caller.chain = initial.chain;
  await call(alice, "statement?account=" + bob.id, undefined, 400);
  await call(admin, "statement/" + alice.id, undefined, 404);
  await call(alice, "statement?limit=1&limit=2", undefined, 400);
  await call(alice, "submit", { data: "x".repeat(121 << 10) }, 413);
  await call(alice, "submit", { intent: { unit, caller: alice.id } }, 400);
  await call(alice, "submit", await proposal(unit, "alien", [pay(bob, other, "1")], [bob, other]), 403);
  assert.deepEqual(await ledger.log(), []);
  assert.equal((await mint(alice, "7")).status, "settled");
  assert.equal((await call(alice, "account")).available, "7");
});

test("#32537 authority verifies before signing and only exposes private legs to their owner", async t => {
  const { alice, bob, other, admin, authority, ledger, mint, submit, call, lookup } = await fixture(t);
  await mint(alice, "50");
  const op = pay(alice, bob, "7");
  const failed = await submit(alice, "pay", [op]);
  assert.equal(failed.reason, "transfer-consent");
  assert.equal((await ledger.transaction(failed.tx_id)).reason, "transfer-consent");
  await lookup(failed, 404);
  assert.deepEqual((await call(bob, "statement")).items, []);
  const intent = await proposal(unit, "pay", [op], [alice, bob]);
  const [sale, replay] = await Promise.all([call(alice, "submit", intent), call(alice, "submit", intent)]);
  assert.deepEqual(replay, sale);
  const result = await lookup(sale);
  assert.ok(await verifies(authority.id, result.signature, "outputs", result.record));
  assert.equal(result.digest, commitment("outputs", result.record));
  assert.equal(result.record.ops, undefined);
  assert.equal(result.record.receipt.class, "A");
  assert.equal((await call(bob, "account")).available, "7");
  assert.equal((await submit(alice, "pay", [pay(alice, bob, "2")], [alice, bob])).reason, "idempotency-conflict");
  const late = await submit(alice, "late", [op], [alice, bob], { valid_until: 1 });
  assert.equal(late.reason, "expired");
  const page = await call(alice, "statement?limit=1");
  assert.equal(page.items[0].ops[0].kind, "issuance");
  const next = await call(alice, "statement?after=" + page.next);
  assert.deepEqual(next.items.map(item => item.tx_id), [sale.tx_id, late.tx_id]);
  assert.equal(next.next, null);
  assert.deepEqual(next.items[0].counterparties, [bob.id]);
  assert.deepEqual((await call(bob, "statement")).items.map(item => item.counterparties), [[alice.id]]);
  assert.deepEqual((await call(other, "statement")).items, []);
  assert.deepEqual((await call(admin, "statement")).items.map(row => row.ops[0].kind), ["issuance"]);
});
