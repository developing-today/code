import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { verifyPublicConversion } from "../src/payments/public-conversion.mjs";
import test from "node:test";
import { getGraphBlobRange } from "../src/graph.mjs";
import { resolveName } from "../src/graph-names.mjs";
import { NamespaceAuthority, operatorClaim } from "../src/namespace-registry.mjs";
import { CurrencyDesk } from "../src/payments/currency-desk.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { ExchangeDecision } from "../src/payments/exchange-decision.mjs";
import { ExchangeSettlement } from "../src/payments/exchange.mjs";
import { issuanceTrace } from "../src/payments/issuance-trace.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { authorizeOwnerExchange } from "../src/payments/owner-exchange.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { reversalOps } from "../src/payments/provisional-reversal.mjs";
import { verifyRecording } from "../src/payments/recording.mjs";
import { openRegisteredUnit, unitSettings } from "../src/payments/registered-unit.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { makeD1Adapter, makeR2Mock, makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "credits-p", trueUnit = "credits", windowMs = 7 * 86_400_000;
const purchase_id = commitment("conversion-fixture", "purchase"), amount = "30";
const holdId = (order, side) => "fx-" + side + "-" + order.id.split(".").at(-1);

// Repeated D1 positional parameters (?1) are named parameters in node:sqlite.
function graphDb(sqlite) {
  const d1 = makeD1Adapter(sqlite);
  return { ...d1, prepare(sql) {
    const order = [];
    const plain = sql.replace(/\?(\d+)/g, (_, n) => { order.push(Number(n) - 1); return "?"; });
    if (!order.length) return d1.prepare(sql);
    return { bind: (...args) => d1.prepare(plain).bind(...order.map(i => args[i])) };
  } };
}

async function fixture(t) {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const [owner, authority, buyer, coordinator] = await Promise.all(Array.from({ length: 4 }, signer));
  const sqlite = new DatabaseSync(":memory:"), catalog = catalogDb(), journal = catalogDb();
  t.after(() => { sqlite.close(); catalog.close(); journal.close(); });
  const names = new NamespaceAuthority(catalog), actors = new Map();
  const { genesis, proof } = await names.primary("u-" + owner.id);
  const namespace = genesis.id;
  const registry = new CurrencyRegistry(catalog, { namespace, operator: owner.id,
    platform: trueUnit, treasury: () => null });
  const pin = { namespace, owner: owner.id, provisional: unit, currency: trueUnit };
  const policyRecord = { ...pin, label: "Pending credits", currencyLabel: "Credits", transferable: false,
    windows: { steam: windowMs }, trusted: [] };
  const policy = await verifyProvisionalPolicy({ record: policyRecord,
    signature: await sign(owner.key, "provisional-policy", policyRecord) }, pin);
  const service = { policy, reversed: id => id === purchase_id, commerce: () => false,
    confirmed: op => op.purchase_id === purchase_id && op.to === buyer.id && op.amount === amount };
  const decisions = new ExchangeDecision(journal, { authority: coordinator.id,
    sign: (domain, body) => sign(coordinator.key, domain, body),
    unitAuthority: name => [unit, trueUnit].includes(name) ? authority.id : null });
  const env = {
    CURRENCY_REGISTRY: registry, LEDGER_UNITS: {}, PROVISIONAL_UNITS: { [unit]: service },
    EXCHANGE: { authority: coordinator.id, decisions },
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER: { idFromName: name => name,
      get: name => ({ fetch: (url, init) => actors.get(name).fetch(new Request(url, init)) }) },
    GRAPH: graphDb(sqlite), GRAPH_BLOBS: makeR2Mock(),
    STORE: { idFromName: name => name,
      get: () => ({ fetch: (url, init) => operatorClaim(new Request(url, init), env, names) }) },
  };
  for (const name of [trueUnit, unit]) {
    const main = name === trueUnit;
    const record = { namespace, unit: name, issuer: owner.id, world: null, at: now,
      label: main ? policy.currencyLabel : policy.label, kind: main ? "platform" : "provisional",
      transferable: main, platform_functions: main, revocation: "operator", rate_type: "fixed",
      accepts: main ? [trueUnit] : [], provisional_policy: main ? null : policy.id };
    await registry.register({ record, signature: await sign(owner.key, "currency-registration", record),
      issuerSignature: null });
    env.LEDGER_UNITS[name] = unitSettings(registry, name, { authority: authority.id, operator_capability: "admin" });
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    ctx.id = name;
    ctx.storage.getAlarm = async () => 1;
    ctx.storage.setAlarm = async () => {};
    actors.set(name, new CurrencyLedger(ctx, env));
  }
  const ledger = await openRegisteredUnit(env, unit), currency = await openRegisteredUnit(env, trueUnit);
  const desk = new CurrencyDesk(catalog, { registry, ledger: name => cloudflareLedger(env, name) });
  const exchange = new ExchangeSettlement({ decisions, authority: coordinator.id, ledger: name => actors.get(name),
    sign(key, domain, body) {
      assert.ok(key === owner.id || key === buyer.id);
      return sign(key === owner.id ? owner.key : buyer.key, domain, body);
    } });
  const op = { kind: "purchase-issuance", from: "issuance", to: buyer.id, purchase_id, amount,
    method: "steam", policy_id: policy.id, actor: { mode: "direct", principal: owner.id, signer: owner.id } };
  const issued = await ledger.submit(await proposal(unit, "purchase", [op], [owner]));
  assert.equal(issued.status, "settled", issued.reason);

  async function object(id) {
    const row = sqlite.prepare("SELECT body FROM objects WHERE id=?").get(id);
    assert.ok(row);
    const { stream } = await getGraphBlobRange(env.GRAPH, env.GRAPH_BLOBS, id);
    return { id, file: JSON.parse(row.body), bytes: new Uint8Array(await new Response(stream).arrayBuffer()) };
  }
  async function resolve(name) {
    const binding = await resolveName(env.GRAPH, name, null, { check: (ok, why) => assert.ok(ok, why) });
    assert.equal(binding.namespaceId, namespace);
    assert.equal(binding.claimId, proof.id);
    const { bytes } = await object(binding.target);
    return { ...JSON.parse(new TextDecoder().decode(bytes)), binding };
  }
  const trust = { authority: authority.id, operator: owner.id, resolve,
    lookup: (name, tx) => cloudflareLedger(env, name).verify(tx) };
  async function trace(confirm = () => false) {
    const checkpoint = await ledger.checkpoint(), journal = await ledger.log(0, 100);
    const recordings = [];
    for (const { record } of journal) {
      if (record.state !== "settled") continue;
      const current = await ledger.verify(record.tx_id);
      recordings.push(await object(current.recording));
    }
    const index = await issuanceTrace({ ...trust, unit, trueUnit, checkpoint, journal,
      recordings, entitlements: () => [], exchange: confirm });
    assert.equal(index.tip, actors.get(unit).tip().tip);
    assert.equal(index.byPurchase(purchase_id).tx_id, issued.tx_id);
    service.trace = index;
    return index;
  }

  async function signed(idempotency_key) {
    const record = { desk: trueUnit, issuer: owner.id, buyer: buyer.id, offer: null, idempotency_key,
      give: { unit: trueUnit, amount, funding: "issuance" }, take: { unit, amount },
      purchase_id, issuance: service.trace.byPurchase(purchase_id).recording, policy_id: policy.id,
      valid_until: now + 300_000 };
    return { record, issuerSignature: await sign(owner.key, "currency-exchange", record),
      buyerSignature: await sign(buyer.key, "currency-exchange", record) };
  }
  const admit = (signed, recovery = false) => authorizeOwnerExchange(signed, {
    registry, policy, trace: service.trace, recovery });
  async function reverse() {
    const ops = reversalOps(service.trace, purchase_id, actors.get(unit).policy);
    return ledger.submit(await proposal(unit, "chargeback", ops, [owner]));
  }

  // Match the provisional sink posting to the independently published
  // release in the other unit. A local sink movement alone is insufficient.
  function confirm(order) {
    return async ({ leg, tx_id, recording }) => {
      const decision = decisions.decision(order.id);
      assert.ok(decisions.complete(order.id));
      assert.equal(decision.record.action, "release");
      assert.ok(await verifies(coordinator.id, decision.signature, "exchange-decision", decision.record));
      assert.equal(leg.exchange_id, order.id);
      assert.equal(leg.issuance, order.record.issuance);
      assert.equal(leg.purchase_id, purchase_id);
      assert.equal(leg.hold_id, holdId(order, "take"));
      assert.equal(leg.from, buyer.id);
      assert.equal(leg.to, "revoked");
      assert.equal(leg.amount, amount);
      assert.equal((await ledger.verify(tx_id)).recording, recording);
      const settled = (await currency.log(0, 100)).filter(row => row.record.state === "settled");
      assert.equal(settled.length, 2);
      const releaseId = settled.at(-1).record.tx_id;
      const release = await object((await currency.verify(releaseId)).recording);
      const report = await verifyRecording(release, { ...trust, unit: trueUnit, tx_id: releaseId });
      assert.equal(report.verified, true);
      const { record } = JSON.parse(new TextDecoder().decode(release.bytes));
      assert.equal(record.legs.length, 1);
      const [paid] = record.legs;
      return paid.kind === "release" && paid.hold_id === holdId(order, "give") &&
        paid.from === owner.id && paid.to === buyer.id && paid.amount === leg.amount;
    };
  }
  return { owner, buyer, ledger, currency, exchange, decisions, desk, registry, admit, signed, service,
    trace, confirm, reverse, object, resolve, deadline: offset => { now = issued.at + windowMs + offset; } };
}

test("oracle: the last reversible instant admits chargeback and excludes the owner's exchange", async t => {
  const { buyer, ledger, currency, trace, reverse, deadline, signed, admit } = await fixture(t);
  await trace();
  deadline(-1);
  await assert.rejects(admit(await signed("early")));
  const tx = await reverse();
  assert.equal(tx.status, "settled", tx.reason);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal((await currency.account("issuance")).available, "0");
  const index = await trace();
  assert.equal(index.plan(purchase_id).revoked, amount);
  assert.equal(index.plan(purchase_id).exchanged, "0");
  deadline(0);
  await assert.rejects(admit(await signed("withdrawn")));
});

test("oracle: the signed owner exchange requires a current trace, paired holds and an exact true-unit release", async t => {
  const { buyer, owner, ledger, currency, exchange, decisions, desk, registry, trace, confirm,
    reverse, deadline, signed, admit } = await fixture(t);
  const original = await trace();
  assert.equal((await ledger.account(buyer.id)).available, amount);
  assert.equal((await currency.account(buyer.id)).available, "0");
  assert.equal(registry.accepts(trueUnit, unit), false);
  assert.equal(registry.resolve(unit).transferable, false);
  deadline(0);
  const input = await signed("stale");
  const stale = await admit(input);
  assert.deepEqual(desk.history(trueUnit), []);
  // Even correctly signed bilateral terms cannot create an operator desk.
  const { desk: name, issuer, buyer: holder, give: sell, take: buy, offer, idempotency_key, valid_until } = input.record;
  const terms = { desk: name, issuer, buyer: holder, give: sell, take: buy, offer, idempotency_key, valid_until };
  await assert.rejects(desk.authorize({ record: terms,
    issuerSignature: await sign(owner.key, "currency-exchange", terms),
    buyerSignature: await sign(buyer.key, "currency-exchange", terms) }));

  // The rejected chargeback advances the signed journal without changing
  // the balance. Checking funds in place of the exact tip would miss this.
  const late = await reverse();
  assert.equal(late.status, "failed");
  assert.equal(late.reason, "bad-reversal-trace");
  const after = await ledger.log(0, 100);
  assert.notEqual(after.at(-1).hash, original.tip);
  await assert.rejects(exchange.prepare(stale, "give"));
  assert.equal((await currency.account("issuance")).available, "0");
  assert.equal((await currency.account("escrow")).held, "0");
  await assert.rejects(exchange.prepare(stale, "take"));
  assert.deepEqual(await ledger.log(0, 100), after);
  assert.equal((await ledger.account("escrow")).held, "0");
  assert.equal((await ledger.account(buyer.id)).available, amount);
  if (!decisions.decision(stale.id)) {
    await decisions.begin(stale);
    await decisions.decide(stale.id, [], "refund");
  }
  await exchange.apply(stale.id, unit, "take");
  await exchange.apply(stale.id, trueUnit, "give");
  assert.ok(decisions.complete(stale.id));

  await trace();
  const order = await admit(await signed("fresh"));
  const take = await exchange.prepare(order, "take");
  const held = (await trace()).plan(purchase_id);
  assert.deepEqual(held.held, [{ account: buyer.id, hold_id: holdId(order, "take"), amount }]);
  assert.deepEqual(held.balances, []);
  assert.equal((await ledger.account("escrow")).held, amount);
  assert.equal((await currency.account("issuance")).available, "0");
  await assert.rejects(admit(await signed("already-held")));
  const resumed = await admit(structuredClone(order), true);
  const give = await exchange.prepare(resumed, "give");
  assert.equal((await currency.account("escrow")).held, amount);
  const decision = await decisions.decide(order.id, [take, give], "release");
  await exchange.apply(order.id, unit, "take");
  await assert.rejects(ledger.account(buyer.id));
  await assert.rejects(currency.account(buyer.id));
  await exchange.apply(order.id, trueUnit, "give");
  assert.equal(decisions.complete(order.id), true);
  await currency.checkpoint();
  await assert.rejects(trace(), /issuance evidence/);
  const final = (await trace(confirm(order))).plan(purchase_id);
  assert.equal(final.exchanged, amount);
  assert.equal(final.revoked, "0");
  assert.deepEqual(final.held, []);
  assert.deepEqual(final.balances, []);
  await assert.rejects(admit(await signed("already-exchanged")));
  await assert.rejects(reverse());
  assert.deepEqual(await exchange.settle(resumed), decision);
  for (const [book, available, sink] of [[ledger, "0", amount], [currency, amount, "0"]]) {
    assert.equal((await book.account(buyer.id)).available, available);
    assert.equal((await book.account(owner.id)).available, "0");
    assert.equal((await book.account("issuance")).available, "-" + amount);
    assert.equal((await book.account("escrow")).held, "0");
    assert.equal((await book.account("revoked")).available, sink);
  }
});

test("#32915 a provider stop beats the owner's exchange after the method window", async t => {
  const { ledger, currency, exchange, deadline, trace, signed, admit, service, buyer } = await fixture(t);
  await trace();
  deadline(1);
  const order = await admit(await signed("after-window"));
  let pinned;
  service.exchangeable = id => { pinned = id; return false; };
  await assert.rejects(exchange.prepare(order, "take"));
  assert.equal(pinned, purchase_id);
  assert.equal((await ledger.account(buyer.id)).available, amount);
  assert.equal((await ledger.account("escrow")).held, "0");
  assert.equal((await currency.account("issuance")).available, "0");
});

test("public evidence binds purchased issuance, exact conversion and the opposing release", async t => {
  const { ledger, currency, exchange, deadline, trace, signed, admit, service, object, resolve } = await fixture(t);
  const source = (await trace()).byPurchase(purchase_id);
  deadline(0);
  const order = await admit(await signed("pair"));
  await exchange.settle(order);
  await ledger.checkpoint();
  await currency.checkpoint();
  const entries = async book => (await book.log(0, 100)).filter(e => e.record.state === "settled")
    .map(e => e.record.tx_id);
  const takes = await entries(ledger), gives = await entries(currency);
  const inputs = {
    policy: service.policy, issuance: source.tx_id, conversion: takes.at(-1), release: gives.at(-1),
    resolveName: async path => (await resolve(path)).binding,
    readBlob: async id => (await object(id)).bytes,
    lookup: (name, tx) => (name === unit ? ledger : currency).verify(tx),
  };
  const report = await verifyPublicConversion(inputs);
  assert.equal(report.verified, true, JSON.stringify(report));
  assert.equal(report.pair, "verified");
  assert.equal((await verifyPublicConversion({ ...inputs, release: gives[0] })).pair, "broken");
  assert.equal((await verifyPublicConversion({ ...inputs, conversion: takes[0] })).pair, "broken");
  assert.equal((await verifyPublicConversion({ ...inputs, policy: { ...service.policy } })).verified, false);
  const unavailable = await verifyPublicConversion({ ...inputs, lookup: (name, tx) =>
    name === trueUnit ? null : inputs.lookup(name, tx) });
  assert.equal(unavailable.pair, "missing");
  assert.equal(unavailable.conversion.verified, true);
  assert.equal(unavailable.release.verified, false);
});
