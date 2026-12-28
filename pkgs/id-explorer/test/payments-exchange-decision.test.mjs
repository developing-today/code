import assert from "node:assert/strict";
import test from "node:test";
import { CurrencyDesk } from "../src/payments/currency-desk.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { ExchangeDecision } from "../src/payments/exchange-decision.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const id = value => commitment("fixture", value);
const namespace = id("operator"), world = id("game"), platform = "credits", unit = "game";
const give = { unit, amount: "13", funding: "balance" }, take = { unit: platform, amount: "5" };

async function fixture(t) {
  const db = catalogDb();
  t.after(() => db.close());
  const [operator, issuer, buyer, coordinator, left, right] = await Promise.all(Array.from({ length: 6 }, signer));
  const state = { at: 1_800_000_000_000, treasury: issuer.id, available: "100" };
  const now = () => state.at;
  const registry = new CurrencyRegistry(db, { namespace, platform, operator: operator.id,
    treasury: () => state.treasury, now });
  const main = { namespace, unit: platform, kind: "platform", world: null, issuer: operator.id, label: "Credits",
    transferable: true, platform_functions: true, revocation: "operator", accepts: [platform],
    provisional_policy: null, rate_type: "fixed", at: now() };
  for (const record of [main, { ...main, unit, world, kind: "world", issuer: issuer.id, label: "Game credits",
    platform_functions: false, revocation: "none" }]) {
    const signature = await sign(operator.key, "currency-registration", record);
    const issuerSignature = record.world ? await sign(issuer.key, "currency-issuer", record) : null;
    await registry.register({ record, signature, issuerSignature });
  }
  const desk = new CurrencyDesk(db, { registry, now, ledger: name => ({ unit: name,
    account: async key => ({ id: key, available: state.available }) }) });
  async function authorize(nonce, seller = issuer, payer = buyer) {
    const record = { desk: unit, issuer: seller.id, buyer: payer.id, give, take, offer: null,
      idempotency_key: nonce, valid_until: now() + 100 };
    return desk.authorize({ record, issuerSignature: await sign(seller.key, "currency-exchange", record),
      buyerSignature: await sign(payer.key, "currency-exchange", record) });
  }
  const authorities = { [unit]: left, [platform]: right };
  const produce = (domain, record) => sign(coordinator.key, domain, record);
  const start = (sign = produce) => new ExchangeDecision(db, { authority: coordinator.id, sign, now,
    unitAuthority: name => authorities[name]?.id });
  async function proof(order, side, action = null, fields = {}, by) {
    const lane = order.record[side].unit;
    const record = { order: order.id, unit: lane, side,
      hold_id: "fx-" + side + "-" + order.id.split(".").at(-1),
      tx_id: id([order.id, side, action]), authority: authorities[lane].id, ...(action && { action }), ...fields };
    const domain = action ? "exchange-applied" : "exchange-prepared";
    return { record, signature: await sign((by ?? authorities[lane]).key, domain, record) };
  }
  const both = order => Promise.all([proof(order, "give"), proof(order, "take")]);
  const order = await authorize("one");
  return { db, state, desk, start, produce, proof, both, authorize, order, issuer, buyer, coordinator, authorities };
}

test("#32557 cross-party nonce locks are atomic and a restored release needs an authenticated live order", async t => {
  const { start, order, authorize, buyer, desk, state, both } = await fixture(t);
  const first = start();
  const stored = structuredClone(order);
  await assert.rejects(first.begin(stored));
  await assert.rejects(first.begin(await desk.revalidate(stored)));
  assert.equal(await first.begin(order), order.id);
  assert.equal(await first.begin(order), order.id);
  const [c, d] = await Promise.all([signer(), signer()]);
  await assert.rejects(first.begin(await authorize("one", c, buyer)), /nonce-conflict/);
  await assert.rejects(first.begin(await authorize("one", buyer, d)), /nonce-conflict/);
  // The failed second lock above must not consume either new party's nonce.
  const other = await authorize("one", c, d);
  assert.equal(await first.begin(other), other.id);
  const resumed = start(), holds = await both(order);
  await assert.rejects(resumed.decide(order.id, holds, "release"));
  state.available = "0";
  await assert.rejects(desk.authorize(stored));
  await resumed.begin(await desk.revalidate(stored));
  const released = await resumed.decide(order.id, holds.reverse(), "release");
  assert.equal(released.record.action, "release");
  assert.deepEqual(first.decision(order.id), released);
  assert.deepEqual(await start().decide(order.id, [], "refund"), released);
});

test("#32557 release binds two exact signed hold receipts and stays hidden until both ledgers apply", async t => {
  const { db, start, proof, both, order, coordinator, buyer } = await fixture(t);
  const service = start(), key = await service.begin(order), [a, b] = await both(order);
  assert.equal(service.complete(key), false);
  for (const invalid of [[], [a], [a, a], [a, { ...b, signature: a.signature }],
    [a, await proof(order, "take", null, { hold_id: a.record.hold_id })],
    [a, await proof(order, "take", null, { order: id("elsewhere") })],
    [a, await proof(order, "take", null, { unit })],
    [a, await proof(order, "take", null, { tx_id: a.record.tx_id })],
    [a, await proof(order, "take", null, { authority: buyer.id }, buyer)]])
    await assert.rejects(service.decide(key, invalid, "release"));
  assert.equal(service.decision(key), null);
  await assert.rejects(service.acknowledge(await proof(order, "give", "release")));
  const pending = service.decide(key, [a, b], "release");
  b.record.order = id("tamper");
  const final = await pending;
  assert.ok(await verifies(coordinator.id, final.signature, "exchange-decision", final.record));
  assert.throws(() => { final.record.action = "refund"; });
  assert.equal(service.complete(key), false);
  await assert.rejects(service.acknowledge(await proof(order, "give", "release", { tx_id: null })));
  await assert.rejects(service.acknowledge(await proof(order, "give", "refund")));
  const ack = await proof(order, "give", "release");
  assert.equal(await service.acknowledge(ack), false);
  assert.equal(await service.acknowledge(ack), false);
  await assert.rejects(service.acknowledge(await proof(order, "give", "release", { tx_id: id("duplicate") })));
  const restarted = start();
  assert.equal(restarted.complete(key), false);
  const other = await proof(order, "take", "release");
  await assert.rejects(restarted.acknowledge({ ...other, signature: ack.signature }));
  assert.equal(await restarted.acknowledge(other), true);
  assert.equal(service.complete(key), true);
  assert.equal(start().complete(key), true);
  assert.throws(() => db.sql.exec("DELETE FROM exchange_decisions"));
  assert.throws(() => db.sql.exec("UPDATE exchange_applied SET proof='{}'"));
});

test("#32557 startup, partial holds and timeout permit refunds without inventing acknowledgments", async t => {
  const { start, proof, order, state, authorize } = await fixture(t);
  const first = start(), key = await first.begin(order);
  const held = await proof(order, "give");
  const restarted = start();
  assert.equal((await restarted.decide(key, [held], "refund")).record.action, "refund");
  const none = (o, side) => proof(o, side, "refund", { tx_id: null });
  await assert.rejects(restarted.acknowledge(await none(order, "give")));
  await assert.rejects(restarted.acknowledge(await proof(order, "give", "release")));
  assert.equal(await restarted.acknowledge(await none(order, "take")), false);
  assert.equal(await start().acknowledge(await proof(order, "give", "refund")), true);
  const empty = await authorize("empty");
  await first.begin(empty);
  await assert.rejects(first.decide(empty.id));
  state.at = empty.record.valid_until;
  assert.equal((await start().decide(empty.id)).record.action, "refund");
  assert.equal(await first.acknowledge(await none(empty, "give")), false);
  assert.equal(await first.acknowledge(await none(empty, "take")), true);
});

test("#32557 interruption, authority withdrawal and expiry while signing cannot release stale holds", async t => {
  const { order, start, produce, state, both, issuer, authorities } = await fixture(t);
  const failed = start(async () => { throw Error("interrupted"); });
  const key = await failed.begin(order), holds = await both(order);
  await assert.rejects(failed.decide(key, holds, "release"), /interrupted/);
  assert.equal(start().decision(key), null);
  const withdraw = start((domain, record) => {
    state.treasury = null;
    return produce(domain, record);
  });
  await withdraw.begin(order);
  await assert.rejects(withdraw.decide(key, holds, "release"));
  state.treasury = issuer.id;
  const prior = authorities[unit];
  const change = start((domain, record) => {
    authorities[unit] = issuer;
    return produce(domain, record);
  });
  await change.begin(order);
  await assert.rejects(change.decide(key, holds, "release"));
  assert.equal(change.decision(key), null);
  authorities[unit] = prior;
  const expire = start((domain, record) => {
    state.at = order.record.valid_until;
    return produce(domain, record);
  });
  await expire.begin(order);
  const decision = await expire.decide(key, holds, "release");
  assert.equal(decision.record.action, "refund");
  assert.equal(decision.record.at, order.record.valid_until);
});

test("#32557 conflicting release and refund can only return the one committed decision", async t => {
  const { start, order, produce, both, db } = await fixture(t);
  const signing = Promise.withResolvers(), finish = Promise.withResolvers();
  const one = start(async (domain, record) => {
    signing.resolve();
    await finish.promise;
    return produce(domain, record);
  });
  const key = await one.begin(order);
  const pending = one.decide(key, await both(order), "release");
  await signing.promise;
  const two = start();
  assert.equal(two.decision(key), null);
  const won = await two.decide(key, [], "refund");
  finish.resolve();
  assert.equal(won.record.action, "refund");
  assert.deepEqual(await pending, won);
  assert.deepEqual(start().decision(key), won);
  assert.equal(db.sql.exec("SELECT count(*) AS n FROM exchange_decisions").toArray()[0].n, 1);
});
