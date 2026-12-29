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

test("#32537 Class A evidence is append-only across timeout, retry, rollback and restart", async t => {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const { alice, bob, other, authority, policy, ledger, mint, submit, call, lookup, proof, restart, setExecHook } =
    await fixture(t);
  await mint(alice, "13");
  const sale = await submit(alice, "sale", [pay(alice, bob, "8")], [alice, bob]);
  const initial = await lookup(sale);
  assert.deepEqual(initial.receipts.map(item => item.state), ["pending", "pending"]);
  const wrong = await proof(alice, "after", initial, "sign", { digest: commitment("outputs", {}) });
  await call(alice, "after", wrong, 400);
  await call(other, "after", await proof(other, "after", initial, "foreign"), 400);
  const aliceProof = await proof(alice, "after", initial, "sign");
  await call(bob, "after", aliceProof, 403);
  await call(alice, "after", { ...aliceProof, signature: "0".repeat(128) }, 400);
  await call(alice, "after", await proof(alice, "after", initial, "sale"), 400);
  setExecHook(sql => { if (sql.startsWith("INSERT INTO ledger_evidence")) throw Error("storage fault"); });
  await call(alice, "after", aliceProof, 503);
  setExecHook(null);
  restart();
  assert.deepEqual(await lookup(sale), initial);
  const event = await call(alice, "after", aliceProof);
  assert.deepEqual(await call(alice, "after", aliceProof), event);
  assert.equal(event.record.detail.late, false);
  assert.ok(await verifies(authority.id, event.signature, "event", event.record));
  assert.ok(await verifies(alice.id, event.record.detail.signature, "after", event.record.detail.record));
  assert.equal((await submit(alice, "sign", [pay(alice, bob, "1")], [alice, bob])).reason, "idempotency-conflict");
  now += policy.receipt_ms;
  assert.deepEqual((await lookup(sale)).receipts.map(item => item.state), ["signed", "absent"]);
  assert.equal((await call(bob, "account")).available, "8");
  const lateProof = await proof(bob, "after", initial, "sign");
  const late = await call(bob, "after", lateProof);
  assert.equal(late.record.detail.late, true);
  restart();
  assert.deepEqual(await call(bob, "after", lateProof), late);
  const result = await lookup(sale);
  assert.deepEqual(result.record, initial.record);
  assert.deepEqual(result.receipts.map(item => item.state), ["signed", "signed"]);
  assert.equal(result.receipts[1].evidence.hash, late.hash);
  assert.equal((await ledger.log()).filter(item => item.record.state === "after").length, 2);
});

test("#32537 escrow terms stay private and phase B needs a specific next-intent commitment", async t => {
  const { alice, bob, other, admin, actor, mint, submit, call, lookup, proof } = await fixture(t);
  await mint(alice, "8");
  const hold = { kind: "hold", from: alice.id, to: bob.id, amount: "7", actor: direct(alice),
    custodian: "escrow", hold_id: "h1", conditions: "private-order-conditions", expires: Date.now() + 150_000,
    on_expiry: "refund" };
  const receipt = await submit(alice, "reserve", [hold]);
  const result = await lookup(receipt);
  assert.equal(result.policy.class, "B");
  assert.equal(JSON.stringify(result).includes(hold.conditions), false);
  assert.equal((await call(alice, "hold/h1")).conditions, hold.conditions);
  assert.equal((await call(bob, "hold/h1")).remaining, "7");
  await call(other, "hold/h1", undefined, 404);
  await call(admin, "hold/h1", undefined, 404);
  await call(alice, "after", await proof(alice, "after", result, "phase"), 400);
  const release = await proposal(unit, "confirm", [{ kind: "release", from: alice.id, to: bob.id, amount: "7",
    actor: { ...direct(admin), capability_id: actor.capability_id }, rationale: "delivery", hold_id: "h1" }], [admin]);
  const next_intent = commitment("intent", release.intent);
  const signature = await proof(alice, "after", result, "phase", { next_intent });
  const event = await call(alice, "after", signature);
  assert.equal(event.record.detail.record.next_intent, next_intent);
  await call(alice, "submit", release, 403);
  assert.equal((await call(admin, "submit", release)).status, "settled");
  assert.equal((await call(alice, "hold/h1")).remaining, "0");
  assert.equal((await call(bob, "account")).available, "7");
});

test("#32537 attributed instruments are operator-only, and contested in the signed log without rewriting", async t => {
  const { admin, alice, bob, actor, ledger, call, proof, mint, submit, lookup, restart } = await fixture(t);
  await mint(alice, "15");
  const freeze = { kind: "freeze", from: alice.id, actor, rationale: "manual-review" };
  await call(alice, "submit", await proposal(unit, "impersonate", [{ ...freeze, actor: direct(alice) }], [alice]), 403);
  await call(admin, "submit", await proposal(unit, "unattributed", [
    { ...freeze, actor: { ...actor, admin_id: "someone-else" } },
  ], [admin]), 403);
  const blocked = await submit(admin, "freeze", [freeze]);
  assert.equal(blocked.status, "settled");
  assert.equal(blocked.instruments[0].admin_id, actor.admin_id);
  assert.equal((await call(alice, "account")).frozen_by, blocked.tx_id);
  assert.equal((await submit(alice, "blocked", [pay(alice, bob, "1")], [alice, bob])).reason, "frozen");
  await mint(alice, "3", "credit");
  assert.equal((await call(alice, "account")).available, "18");
  const revocation = { kind: "revocation", from: alice.id, to: "revoked", amount: "5", actor };
  assert.equal((await submit(admin, "unlinked", [revocation])).reason, "bad-freeze-link");
  const revoked = await submit(admin, "revoke", [{ ...revocation, freeze_id: blocked.tx_id }]);
  assert.equal(revoked.status, "settled");
  assert.equal((await ledger.account("revoked")).available, "5");
  assert.equal((await call(alice, "account")).available, "13");
  const receipt = await lookup(revoked);
  assert.equal(receipt.record.instruments[0].freeze_id, blocked.tx_id);
  assert.equal(receipt.receipts[0].state, "not-expected");
  await call(alice, "after", await proof(alice, "after", receipt, "not-allowed"), 400);
  const contest = (user, tx, nonce) => proof(user, "contest", tx, nonce, { rationale: "misidentified" });
  await call(bob, "contest", await contest(bob, receipt, "stranger"), 400);
  const appeal = await call(alice, "contest", await contest(alice, receipt, "contest"));
  assert.equal((await lookup(revoked)).receipts[0].contested, true);
  const decision = (user, tx, nonce, contest_id) => proof(user, "appeal", tx, nonce,
    { contest_id, decision: "upheld", rationale: "identity-verified", admin_id: actor.admin_id,
      capability_id: actor.capability_id });
  await call(alice, "appeal", await decision(alice, receipt, "self", appeal.hash), 403);
  const frozen = await lookup(blocked);
  await call(admin, "appeal", await decision(admin, frozen, "misbound", appeal.hash), 400);
  const challenge = await call(alice, "contest", await contest(alice, frozen, "challenge"));
  const upheld = await decision(admin, frozen, "lift", challenge.hash);
  const ruling = await call(admin, "appeal", upheld);
  restart();
  assert.equal((await call(alice, "account")).frozen_by, undefined);
  assert.deepEqual((await lookup(blocked)).record, frozen.record);
  assert.deepEqual((await lookup(blocked)).appeals, [ruling]);
  assert.equal((await ledger.account("revoked")).available, "5");
  const again = await submit(admin, "freeze-again", [freeze]);
  assert.deepEqual(await call(admin, "appeal", upheld), ruling);
  assert.equal((await call(alice, "account")).frozen_by, again.tx_id);
  const log = await ledger.log(0, 100);
  for (const [i, event] of log.entries()) {
    assert.equal(event.record.previous, log[i - 1]?.hash ?? null);
    assert.equal(commitment("entry", { record: event.record, signature: event.signature }), event.hash);
  }
});

test("#32537 unreachable compensation carries a signed obligation without a fictitious credit", async t => {
  const { admin, alice, bob, other, authority, actor, mint, submit, call, lookup } = await fixture(t);
  await mint(alice, "12");
  const sale = await submit(alice, "sale", [pay(alice, bob, "12")], [alice, bob]);
  const original = await lookup(sale);
  await submit(bob, "spend", [pay(bob, other, "12")], [bob, other]);
  const reversal = { kind: "reversal", reversal_of: sale.tx_id, from: bob.id, to: alice.id,
    amount: "12", actor, rationale: "review" };
  const result = await submit(admin, "undo", [reversal]);
  const receipt = await lookup(result);
  assert.deepEqual(receipt.record.outputs, []);
  assert.deepEqual(receipt.record.obligations, [
    { reversal_of: sale.tx_id, from: bob.id, to: alice.id, amount: "12", reason: "unreachable" },
  ]);
  assert.ok(await verifies(authority.id, receipt.signature, "outputs", receipt.record));
  assert.equal((await call(alice, "account")).available, "0");
  assert.equal((await call(other, "account")).available, "12");
  assert.deepEqual((await lookup(sale)).record, original.record);
  assert.equal((await lookup(sale)).reversed_by, result.tx_id);
  assert.equal((await submit(admin, "twice", [reversal])).reason, "bad-reversal");
});

test("#32537 a separate issuer needs explicit issuance authority and cannot use it for anything else", async t => {
  const { alice, other: issuer, policy, call, ledger } = await fixture(t);
  policy.issuer = issuer.id;
  const libraryCaller = structuredClone(issuer.caller);
  issuer.caller.role = "admin";
  delete issuer.caller.chain;
  const mint = { kind: "issuance", from: "issuance", to: alice.id, amount: "10", actor: direct(issuer) };
  const signed = await proposal(unit, "issue", [mint], [issuer]);
  await call(issuer, "submit", signed, 403);
  policy.issuance_capability = "issuance-1";
  await call(issuer, "submit", signed, 403);
  issuer.caller.capability_id = "different";
  await call(issuer, "submit", signed, 403);
  issuer.caller.capability_id = policy.issuance_capability;
  policy.revoked_grants.push(policy.issuance_capability);
  await call(issuer, "submit", signed, 403);
  policy.revoked_grants.length = 0;
  await call(issuer, "account", undefined, 403);
  await call(issuer, "statement", undefined, 403);
  const mixed = await proposal(unit, "mixed", [mint, pay(alice, issuer, "1")], [issuer, alice]);
  await call(issuer, "submit", mixed, 403);
  assert.deepEqual(await ledger.log(), []);
  assert.equal((await call(issuer, "submit", signed)).status, "settled");
  assert.equal((await call(alice, "account")).available, "10");
  delete issuer.caller.capability_id;
  Object.assign(issuer.caller, libraryCaller);
  assert.equal((await call(issuer, "account")).id, issuer.id);
  assert.equal((await call(issuer, "statement")).items.length, 1);
  await call(issuer, "submit", signed, 403);
});
