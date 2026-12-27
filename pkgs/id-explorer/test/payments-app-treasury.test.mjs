import assert from "node:assert/strict";
import test from "node:test";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { verifyAppTransaction } from "../src/payments/app-policy.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { commitment, hex, sign } from "../src/payments/signing.mjs";

const unit = "platform", namespace = commitment("namespace", "studio"), world = commitment("world", "game");

async function fixture(t) {
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  ctx.id = unit;
  ctx.storage.getAlarm = async () => 1;
  const [operator, publisher, buyer, recipient, authority] = await Promise.all(Array.from({ length: 5 }, signer));
  const registry = new AppBindings(ctx.storage, { operator: operator.id,
    publisher: ns => ns === namespace ? publisher.id : null });
  let object;
  const env = {
    APP_BINDINGS: registry,
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER_UNITS: { [unit]: { authority: authority.id, issuer: operator.id, operator: operator.id,
      operator_capability: "admin", require_app_bindings: true, transferable: true } },
    LEDGER: { idFromName: id => id, get: () => ({ fetch: (url, init) => object.fetch(new Request(url, init)) }) },
  };
  const restart = () => { object = new CurrencyLedger(ctx, env); };
  restart();
  const ledger = cloudflareLedger(env, unit);
  const stored = key => {
    const row = ctx.storage.sql.exec("SELECT value FROM ledger_state WHERE key=?", key).toArray()[0];
    return row && JSON.parse(row.value);
  };
  const physical = key => stored("account:" + key.id);
  async function issue(nonce, to, amount) {
    const op = { kind: "issuance", from: "issuance", to: to.id, amount,
      actor: { mode: "direct", principal: operator.id, signer: operator.id } };
    assert.equal((await ledger.submit(await proposal(unit, nonce, [op], [operator]))).status, "settled");
  }
  await issue("fund-user", buyer, "40");

  async function application(name) {
    const app = commitment("app", name), path = ["game", name];
    async function bind(key) {
      const prior = registry.head(app);
      const record = { app, namespace, world, path, publisher: publisher.id, key: key.id,
        version: (prior?.version ?? 0) + 1, custody: "self-hosted", previous: prior?.id ?? null,
        action: prior ? "rotate" : "bind", at: Date.now() };
      return registry.commit({ record, signature: await sign(publisher.key, "app-binding", record) });
    }
    const first = await signer();
    await bind(first);
    async function authorize(kind, issuer, total) {
      const grant = { unit, id: name + "-" + kind, kinds: [kind], app, world, path,
        parent: null, delegate: app, issuer: issuer.id, depth: 0, valid_until: Date.now() + 300_000,
        per_tx: "10", total };
      return [{ grant, signature: await sign(issuer.key, "grant", grant) }];
    }
    // The grant and its counter belong to a stable identity. Every intent
    // still names and is signed by the actual app key acting at the time.
    const chains = { charge: await authorize("charge", buyer, "13"), grant: await authorize("grant", publisher, "10") };
    function payment(key, kind, nonce, amount, destination = recipient) {
      const chain = chains[kind], charge = kind === "charge";
      const from = charge ? buyer.id : key.id, to = charge ? key.id : destination.id;
      const actor = { mode: charge ? "delegated" : "app-self", signer: key.id, principal: from,
        capability_id: chain[0].grant.id, chain_hash: commitment("chain", chain) };
      return proposal(unit, nonce, [{ kind, amount, from, to, actor, path }], [key], { chains: [chain] });
    }
    const spent = kind => stored("spent:" + commitment("grant", chains[kind][0].grant));
    return { app, first, bind, payment, spent };
  }

  async function submit(request, expected = "settled") {
    const signed = await request;
    const tx = await ledger.submit(signed);
    assert.equal(tx.status, expected, tx.reason);
    if (expected === "failed") assert.deepEqual(tx.outputs, []);
    return { proposal: signed, tx };
  }
  async function historical(evidence) {
    const tx = await ledger.transaction(evidence.tx.tx_id);
    assert.deepEqual(tx, evidence.tx);
    assert.ok(await verifyAppTransaction(registry, { ...evidence, tx }, authority.id));
  }
  return { application, buyer, recipient, operator, issue, ledger, physical, submit, historical, restart };
}

test("#32865 rotation keeps one physical treasury, historical signatures and both cumulative limits", async t => {
  const { application, buyer, recipient, ledger, physical, submit, historical, restart } = await fixture(t);
  const { first, bind, payment, spent } = await application("shop");
  const other = await application("arcade");
  const oldCharge = await submit(payment(first, "charge", "charge-1", "9"));
  const oldGrant = await submit(payment(first, "grant", "grant-1", "2"));
  await submit(other.payment(other.first, "charge", "arcade-sale", "3"));
  assert.equal(physical(first).available, "7");
  const stale = await payment(first, "grant", "stale", "1");
  const current = await signer();
  const binding = await bind(current);
  restart();
  assert.equal((await ledger.account(current.id)).available, "7");
  assert.equal(physical(current), undefined);
  await submit(stale, "failed");
  await submit(payment(first, "charge", "old-charge", "1"), "failed");
  // The two public keys cannot form an apparent payment to the same wallet.
  await submit(payment(current, "grant", "alias", "1", first), "failed");
  assert.equal(spent("charge"), "9");
  assert.equal(spent("grant"), "2");
  const newCharge = await submit(payment(current, "charge", "charge-2", "4"));
  assert.equal((await ledger.account(current.id)).available, "11");
  // More than the new key received, so an isolated second wallet cannot pass.
  const newGrant = await submit(payment(current, "grant", "grant-2", "8"));
  for (const [evidence, amount] of [[newCharge, "4"], [newGrant, "-8"]]) {
    assert.equal(evidence.tx.ops[0].actor.signer, current.id);
    assert.equal(evidence.tx.app_bindings[0].binding_id, binding.id);
    assert.deepEqual(evidence.tx.outputs.filter(line => line.account === first.id), [
      { account: first.id, balance: "available", kind: evidence.tx.ops[0].kind, amount },
    ]);
    assert.equal(evidence.tx.outputs.some(line => line.account === current.id), false);
  }
  assert.equal(newCharge.tx.ops[0].to, current.id);
  assert.equal(newGrant.tx.ops[0].from, current.id);
  for (const kind of ["charge", "grant"]) {
    const result = await submit(payment(current, kind, "over-" + kind, "1"), "failed");
    assert.equal(result.tx.reason, "cumulative-cap");
  }
  restart();
  assert.equal(spent("charge"), "13");
  assert.equal(spent("grant"), "10");
  assert.equal((await ledger.account(current.id)).available, "3");
  assert.equal(physical(first).id, first.id);
  assert.equal(physical(first).available, "3");
  assert.equal(physical(current), undefined);
  assert.equal(physical(other.first).available, "3");
  assert.equal(physical(buyer).available, "24");
  assert.equal(physical(recipient).available, "10");
  for (const original of [oldCharge, oldGrant, newCharge, newGrant]) await historical(original);
});

test("#32865 an already funded key cannot alias a different account into an app treasury", async t => {
  const { application, buyer, issue, ledger, physical, submit, historical, restart } = await fixture(t);
  const { first, bind, payment, spent } = await application("market");
  const funded = await signer();
  await issue("fund-ordinary", funded, "17");
  const original = await submit(payment(first, "charge", "purchase", "6"));
  const before = [physical(first), physical(funded), physical(buyer)];
  assert.deepEqual(before.map(row => row.available), ["6", "17", "34"]);
  await bind(funded);
  restart();
  await assert.rejects(ledger.account(funded.id));
  await submit(payment(funded, "grant", "conflict-debit", "1"), "failed");
  await submit(payment(funded, "charge", "conflict-credit", "1"), "failed");
  assert.deepEqual([physical(first), physical(funded), physical(buyer)], before);
  assert.equal(spent("charge"), "6");
  assert.equal(spent("grant"), undefined);
  await historical(original);
});

test("#32865 a current signer can read the historical statement and a reversal posts to the same wallet", async t => {
  const { application, ledger, submit, buyer, operator, physical } = await fixture(t);
  const { first, bind, payment } = await application("booth");
  await submit(payment(first, "charge", "first-sale", "4"));
  const second = await signer();
  await bind(second);
  const { tx } = await submit(payment(second, "charge", "second-sale", "6"));
  const last = await signer();
  await bind(last);
  const lines = (await ledger.statement(last.id)).items;
  assert.deepEqual(lines.map(item => item.outputs[0].amount), ["4", "6"]);
  assert.deepEqual(lines.map(item => item.ops[0].actor.signer), [first.id, second.id]);
  assert.ok(lines.every(item => item.outputs[0].account === first.id));
  const reversal = { kind: "reversal", reversal_of: tx.tx_id, from: second.id, to: buyer.id, amount: "6",
    rationale: "duplicate", actor: { mode: "direct", principal: operator.id, signer: operator.id,
      capability_id: "admin", admin_id: operator.id } };
  const undo = await submit(proposal(unit, "undo", [reversal], [operator]));
  assert.equal(undo.tx.obligations, undefined);
  assert.equal((await ledger.account(last.id)).available, "4");
  assert.equal(physical(first).available, "4");
  assert.equal(physical(last), undefined);
  assert.equal(physical(buyer).available, "36");
  assert.equal((await ledger.transaction(tx.tx_id)).reversed_by, undo.tx.tx_id);
});
