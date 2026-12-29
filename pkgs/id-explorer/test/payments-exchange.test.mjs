import { NamespaceAuthority, graphRecord } from "../src/namespace-registry.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import assert from "node:assert/strict";
import test from "node:test";
import { CurrencyDesk } from "../src/payments/currency-desk.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { ExchangeDecision } from "../src/payments/exchange-decision.mjs";
import { ExchangeSettlement } from "../src/payments/exchange.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { unitSettings } from "../src/payments/registered-unit.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const goods = "world-credit", platform = "platform-credit";
const namespace = commitment("namespace", "operator"), world = commitment("world", "merchant");
const direct = who => ({ mode: "direct", signer: who.id, principal: who.id });
const hold = (order, side) => "fx-" + side + "-" + order.id.split(".").at(-1);

// Every participant has a separate SQL store and signing key. The two
// LedgerCore handles continue to address the same units after a restart.
async function fixture(t) {
  const [operator, treasury, buyer, coordinator, giveKey, takeKey] =
    await Promise.all(Array.from({ length: 6 }, signer));
  const catalog = catalogDb(), journal = catalogDb();
  t.after(() => { catalog.close(); journal.close(); });
  const registry = new CurrencyRegistry(catalog, {
    namespace, platform, operator: operator.id, treasury: name => name === world ? treasury.id : null });
  const authorities = { [goods]: giveKey, [platform]: takeKey };
  const units = {}, stores = new Map(), actors = new Map(), secrets = new Map();
  for (const unit of [platform, goods]) {
    const local = unit === goods;
    const record = { namespace, unit, kind: local ? "world" : "platform", world: local ? world : null,
      issuer: local ? treasury.id : operator.id, label: local ? "World credits" : "Platform credits",
      transferable: true, platform_functions: !local, revocation: local ? "none" : "operator",
      accepts: local ? [goods, platform] : [platform], provisional_policy: null, rate_type: "market", at: Date.now() };
    await registry.register({ record, signature: await sign(operator.key, "currency-registration", record),
      issuerSignature: local ? await sign(treasury.key, "currency-issuer", record) : null });
    units[unit] = unitSettings(registry, unit, { authority: authorities[unit].id, operator_capability: "admin" });
    const { ctx, db } = makeSuperWorldCtx();
    t.after(() => db.close());
    ctx.id = unit;
    ctx.storage.getAlarm = async () => 1;
    ctx.storage.setAlarm = async () => {};
    stores.set(unit, ctx);
    secrets.set(unit, hex(await crypto.subtle.exportKey("pkcs8", authorities[unit].key)));
  }
  const env = { LEDGER_UNITS: units, CURRENCY_REGISTRY: registry, LEDGER: {
    idFromName: name => name,
    get: name => ({ fetch: (url, init) => actors.get(name).fetch(new Request(url, init)) }),
  } };
  const give = cloudflareLedger(env, goods), take = cloudflareLedger(env, platform);
  const identity = new Map([operator, treasury, buyer].map(who => [who.id, who.key]));
  async function restart() {
    const authority = coordinator.id;
    const decisions = new ExchangeDecision(journal, { authority,
      sign: (domain, body) => sign(coordinator.key, domain, body), unitAuthority: unit => units[unit]?.authority });
    for (const [unit, ctx] of stores) {
      const ledger = new CurrencyLedger(ctx, { ...env, EXCHANGE: { authority, decisions },
        LEDGER_SIGNER: secrets.get(unit) });
      await ledger.open(unit);
      actors.set(unit, ledger);
    }
    const exchange = new ExchangeSettlement({ decisions, authority, ledger: unit => actors.get(unit),
      sign: (key, domain, body) => {
        assert.ok(identity.has(key));
        return sign(identity.get(key), domain, body);
      } });
    return { decisions, exchange };
  }

  async function fund(unit, amount) {
    const [ledger, who] = unit === goods ? [give, treasury] : [take, operator];
    const destination = unit === goods ? treasury.id : buyer.id;
    const submitted = await proposal(unit, "fund", [{ kind: "issuance", from: "issuance", to: destination,
      actor: direct(who), amount }], [who]);
    const result = await ledger.submit(submitted);
    assert.equal(result.status, "settled", result.reason);
  }

  const service = await restart();
  const market = () => new CurrencyDesk(catalog, { registry,
    ledger: unit => unit === goods ? give : take });
  async function authorize(funding) {
    if (funding === "balance") await fund(goods, "17");
    await fund(platform, "9");
    const desk = market();
    const at = Date.now();
    const offer = { action: "open", desk: goods, give: { unit: goods, amount: "13", funding },
      take: { unit: platform, amount: "5" }, previous: null, at, valid_until: at + 300_000 };
    const entry = await desk.commit({ record: offer, signature: await sign(treasury.key, "currency-desk", offer) });
    const record = { ...desk.quote(entry.id, "13"), buyer: buyer.id, idempotency_key: "order-1" };
    return desk.authorize({ record, issuerSignature: await sign(treasury.key, "currency-exchange", record),
      buyerSignature: await sign(buyer.key, "currency-exchange", record) });
  }

  async function checkDecision(decisions, order, proof, action) {
    assert.equal(proof.record.order, order.id);
    assert.equal(proof.record.action, action);
    assert.equal(proof.record.authority, coordinator.id);
    assert.ok(await verifies(coordinator.id, proof.signature, "exchange-decision", proof.record));
    assert.deepEqual(decisions.decision(order.id), proof);
    assert.equal(decisions.complete(order.id), true);
  }

  async function released(order, minted) {
    for (const [ledger, side, issuer, customer, issuance] of [
      [give, "give", minted ? "0" : "4", "13", minted ? "-13" : "-17"],
      [take, "take", "5", "4", "-9"],
    ]) {
      assert.equal((await ledger.account(treasury.id)).available, issuer);
      assert.equal((await ledger.account(buyer.id)).available, customer);
      assert.equal((await ledger.account("issuance")).available, issuance);
      assert.equal((await ledger.account("escrow")).held, "0");
      assert.equal((await ledger.account("fees")).available, "0");
      const row = await ledger.hold(hold(order, side));
      assert.equal(row.custodian, "escrow");
      assert.equal(row.amount, order.record[side].amount);
      assert.equal(row.remaining, "0");
      assert.equal(row.state, "closed");
      const settled = (await ledger.log(0, 100)).filter(event => event.record.state === "settled");
      const expected = minted && side === "give" ? 2 : 3;
      assert.equal(settled.length, expected);
      const prepared = await ledger.transaction(settled.at(-2).record.tx_id);
      assert.deepEqual(prepared.ops.map(op => op.kind), minted && side === "give" ? ["issuance", "hold"] : ["hold"]);
      const tx = await ledger.verify(settled.at(-1).record.tx_id);
      assert.ok(await verifies(authorities[ledger.unit].id, tx.signature, "outputs", tx.record));
      const { amount } = order.record[side];
      assert.deepEqual(tx.record.outputs, [
        { account: "escrow", balance: "held", kind: "release", amount: "-" + amount },
        { account: side === "give" ? buyer.id : treasury.id, balance: "available", kind: "release", amount },
      ]);
    }
  }
  return { ...service, registry, restart, catalog, fund, market, give, take, treasury, buyer, operator, authorize, actors,
    checkDecision, released };
}

test("oracle: exchange mints directly into escrow and the two exact signed releases survive replay", async t => {
  const { authorize, exchange, decisions, restart, market, released, checkDecision } = await fixture(t);
  const order = await authorize("issuance");
  const proof = await exchange.settle(order);
  await checkDecision(decisions, order, proof, "release");
  await released(order, true);
  const restored = await restart();
  const recovered = await market().revalidate(structuredClone(order));
  assert.deepEqual(await restored.exchange.settle(recovered), proof);
  await checkDecision(restored.decisions, order, proof, "release");
  await released(order, true);
});

test("oracle: loss of seller funds after quote refunds the buyer and leaves no held balance", async t => {
  const { authorize, give, take, treasury, buyer, exchange, decisions, checkDecision, restart } = await fixture(t);
  const order = await authorize("balance");
  const other = await signer();
  const spend = await proposal(goods, "competing-spend", [{ kind: "transfer", actor: direct(treasury),
    from: treasury.id, to: other.id, amount: "6" }], [treasury, other]);
  assert.equal((await give.submit(spend)).status, "settled");
  assert.equal((await give.account(treasury.id)).available, "11");
  const proof = await exchange.settle(order);
  await checkDecision(decisions, order, proof, "refund");
  const restored = await restart();
  assert.deepEqual(await restored.exchange.settle(order), proof);
  assert.equal((await give.account(treasury.id)).available, "11");
  assert.equal((await give.account(buyer.id)).available, "0");
  assert.equal((await give.account(other.id)).available, "6");
  assert.equal((await take.account(treasury.id)).available, "0");
  assert.equal((await take.account(buyer.id)).available, "9");
  for (const ledger of [give, take]) assert.equal((await ledger.account("escrow")).held, "0");
  assert.equal((await take.hold(hold(order, "take"))).state, "closed");
  assert.equal(await give.hold(hold(order, "give")), null);
  const settled = (await take.log(0, 100)).filter(entry => entry.record.state === "settled");
  assert.equal(settled.length, 3);
  const refund = await take.transaction(settled.at(-1).record.tx_id);
  assert.deepEqual(refund.ops.map(op => [op.kind, op.to, op.amount]), [["refund", buyer.id, "5"]]);
});

test("oracle: a crash between releases cannot expose a partial trade or change the decision on expiry", async t => {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const { authorize, give, take, treasury, buyer, operator, exchange, decisions,
    checkDecision, actors, restart, released } = await fixture(t);
  const order = await authorize("balance");
  const id = await decisions.begin(order);
  const offered = await exchange.prepare(order, "give");
  const payment = await exchange.prepare(order, "take");
  assert.equal((await give.account("escrow")).held, "13");
  assert.equal((await take.account("escrow")).held, "5");
  const manual = await proposal(goods, "manual", [{ kind: "release", from: treasury.id, to: buyer.id,
    hold_id: hold(order, "give"), amount: "13", rationale: "manual",
    actor: { ...direct(operator), capability_id: "admin" } }], [operator]);
  const blocked = await give.submit(manual);
  assert.equal(blocked.status, "failed");
  assert.equal(blocked.reason, "exchange-unavailable");
  assert.deepEqual(blocked.outputs, []);
  assert.equal((await give.hold(hold(order, "give"))).state, "open");

  const proof = await decisions.decide(id, [offered, payment], "release");
  await exchange.apply(id, goods, "give");
  assert.equal(decisions.complete(id), false);
  // Establish the actual crash position from the two private actors.
  // No reader may see this split, even on newly constructed RPC handles.
  assert.equal(actors.get(goods).hold(hold(order, "give")).state, "closed");
  assert.equal(actors.get(platform).hold(hold(order, "take")).state, "open");
  async function inaccessible() {
    for (const ledger of [give, take]) {
      await assert.rejects(ledger.account(buyer.id));
      await assert.rejects(ledger.account(treasury.id));
      await assert.rejects(ledger.log(0, 100));
    }
  }
  await inaccessible();
  now = order.record.valid_until + 1;
  const restored = await restart();
  await inaccessible();
  assert.deepEqual(await restored.decisions.decide(id, [], "refund"), proof);
  await restored.exchange.apply(id, platform, "take");
  await checkDecision(restored.decisions, order, proof, "release");
  await released(order, false);
  assert.deepEqual(await restored.exchange.settle(order), proof);
  await released(order, false);
});

test("oracle: a freeze during second delivery leaves the release recoverable on lift", async t => {
  const { authorize, give, take, buyer, treasury, operator, registry, exchange, decisions,
    actors, checkDecision, released, restart } = await fixture(t);
  const order = await authorize("balance");
  const id = await decisions.begin(order);
  const prepared = [await exchange.prepare(order, "take"), await exchange.prepare(order, "give")];
  const proof = await decisions.decide(id, prepared, "release");
  await exchange.apply(id, goods, "give");
  async function control(action) {
    const record = { namespace, unit: platform, action, previous: registry.head(platform).head,
      rationale: "incident", at: Date.now() };
    return registry.control({ record, signature: await sign(operator.key, "currency-control", record) });
  }
  const actor = actors.get(platform);
  const schedule = actor.schedule.bind(actor);
  actor.schedule = async at => {
    actor.schedule = schedule;
    await control("freeze");
    await schedule(at);
  };
  await assert.rejects(exchange.apply(id, platform, "take"));
  assert.equal(registry.head(platform).status, "frozen");
  assert.equal(decisions.complete(id), false);
  assert.equal(actor.hold(hold(order, "take")).state, "open");
  await assert.rejects(give.account(buyer.id));
  await assert.rejects(take.account(treasury.id));
  const restored = await restart();
  await assert.rejects(restored.exchange.apply(id, platform, "take"));
  await control("lift");
  assert.deepEqual(await restored.exchange.settle(order), proof);
  await checkDecision(restored.decisions, order, proof, "release");
  await released(order, false);
});

test("oracle: an ordinary payment cannot reserve an exchange submission or delivery nonce", async t => {
  const { authorize, give, treasury, buyer, exchange, decisions, checkDecision, released } = await fixture(t);
  const order = await authorize("balance");
  await exchange.prepare(order, "give");
  const prefix = hold(order, "give");
  // Both parties consent to this otherwise valid transfer, but the
  // submission table is unit-wide and must protect the coordinator's lane.
  const transfer = { kind: "transfer", from: treasury.id, to: buyer.id, actor: direct(treasury), amount: "1" };
  const conflict = await proposal(goods, "other", [transfer], [treasury, buyer],
    { submission_id: prefix + "-release" });
  const mint = { kind: "issuance", from: "issuance", to: buyer.id, actor: direct(treasury), amount: "1" };
  const reserved = await proposal(goods, prefix + "-refund", [mint], [treasury], { submission_id: "normal" });
  for (const attempt of [conflict, reserved]) {
    const denied = await give.submit(attempt);
    assert.equal(denied.status, "failed");
    assert.deepEqual(denied.outputs, []);
  }
  assert.equal((await give.account(treasury.id)).available, "4");
  assert.equal((await give.account(buyer.id)).available, "0");
  await checkDecision(decisions, order, await exchange.settle(order), "release");
  await released(order, false);
});

test("oracle: a canceled paired reservation voids the unused issuance, leaving the treasury empty", async t => {
  const { authorize, decisions, exchange, take, give, treasury, buyer, checkDecision } = await fixture(t);
  const order = await authorize("issuance");
  const id = await decisions.begin(order);
  const prepared = [await exchange.prepare(order, "take"), await exchange.prepare(order, "give")];
  assert.equal((await give.account("issuance")).available, "-13");
  assert.equal((await give.account("escrow")).held, "13");
  const proof = await decisions.decide(id, prepared, "refund");
  await exchange.apply(id, goods, "give");
  await exchange.apply(id, platform, "take");
  await checkDecision(decisions, order, proof, "refund");
  assert.equal((await give.account("issuance")).available, "0");
  assert.equal((await give.account("escrow")).held, "0");
  assert.equal((await give.account(treasury.id)).available, "0");
  assert.equal((await give.account(buyer.id)).available, "0");
  assert.equal((await take.account(buyer.id)).available, "9");
  assert.equal((await take.account("escrow")).held, "0");
  const tx = await give.transaction((await give.log(0, 100)).at(-1).record.tx_id);
  assert.deepEqual(tx.outputs.map(({ account, amount }) => [account, amount]), [["escrow", "-13"], ["issuance", "13"]]);
});

// The desk, seller catalog and two units use their real signature and
// authorization paths. The exchange sees only a pinned listing, never
// a caller-supplied description or a floating quote.
async function listed(t) {
  const f = await fixture(t);
  await f.fund(goods, "17");
  await f.fund(platform, "9");
  const authority = new NamespaceAuthority(f.catalog);
  const { genesis, proof } = await authority.primary("u-" + f.treasury.id);
  await authority.primary("u-" + f.buyer.id);
  const at = Date.now(), valid_until = at + 120000;
  const give = { unit: goods, amount: "13", funding: "balance" };
  const take = { unit: platform, amount: "5" };
  const rate = { action: "open", desk: goods, give, take, previous: null, at, valid_until };
  const signAs = async (person, domain, record) =>
    ({ record, signature: await sign(person.key, domain, record) });
  const issue = await f.market().commit(await signAs(f.treasury, "currency-desk", rate));
  const object = f.market().object(issue.id);
  assert.equal(object.id, issue.id);
  const terms = graphRecord({ schema: "test.paired-terms/v1", offer: issue.id });
  const files = new Map([object, terms].map(row => [row.id, { ...row, classification: "private" }]));
  const open = () => {
    const listings = new MarketListings(f.catalog, {
      authority, registry: f.registry, ceiling: () => "private", readable: id => files.get(id),
      currency: id => desk.resolve(id),
    });
    const desk = new CurrencyDesk(f.catalog, { registry: f.registry, listings,
      ledger: unit => unit === goods ? f.give : f.take });
    return { desk, listings };
  };
  const { desk, listings } = open();
  const entry = { namespace: genesis.id, seller: f.treasury.id, era: proof.id, title: "World credits",
    objects: [issue.id], good: null, terms: terms.id, fulfilment: "instant-digital", purpose: "currency",
    classification: "private", unit: platform, amount: "5", nonce: "currency", at, valid_until };
  const publish = async patch => listings.publish(await signAs(f.treasury, "market-listing", { ...entry, ...patch }));
  const listing = await publish({});
  const quote = await desk.quoteListing(listing.id, f.buyer.id);
  const signed = async patch => {
    const record = { ...quote, idempotency_key: "pair-one", ...patch };
    return { record, issuerSignature: await sign(f.treasury.key, "currency-exchange", record),
      buyerSignature: await sign(f.buyer.key, "currency-exchange", record) };
  };
  const withdraw = async () => listings.revoke(await signAs(f.treasury, "market-revoke",
    { target: listing.id, actor: f.treasury.id, nonce: "withdraw", at: Date.now() }));
  return { ...f, open, listings, desk, quote, listing, publish, signed, withdraw, signAs, files, terms };
}

test("signed seller listing exchanges the quoted pair and recovers after both hosts restart", async t => {
  const f = await listed(t);
  const { desk, listings, buyer, listing, quote, signed, exchange } = f;
  assert.deepEqual((await listings.page(null)).listings, []);
  const found = await listings.page(buyer.id, { query: "World credits" });
  assert.deepEqual(found.listings.map(item => item.id), [listing.id]);
  assert.equal(quote.listing, listing.id);
  assert.equal(quote.offer, listing.record.objects[0]);
  assert.equal(quote.give.amount, "13");
  assert.equal(quote.take.amount, "5");
  const order = await desk.authorize(await signed({}));
  assert.equal(order.current(), true);
  const proof = await exchange.settle(order);
  await f.checkDecision(f.decisions, order, proof, "release");
  await f.released(order, false);
  const restored = await f.restart();
  const recovered = await f.open().desk.revalidate(structuredClone(order));
  assert.deepEqual(await restored.exchange.settle(recovered), proof);
  await f.released(order, false);
});

test("a catalog exchange rejects ordinary checkout, substituted amounts, expired authority and hidden terms", async t => {
  const { desk, listings, market, signed, quote, listing, publish, treasury, buyer, files, terms, signAs } =
    await listed(t);
  await assert.rejects(publish({ amount: "7", nonce: "price" }));
  await assert.rejects(publish({ objects: [quote.offer, terms.id], nonce: "extra" }));
  await assert.rejects(listings.offer(await signAs(treasury, "market-offer", {
    listing: listing.id, namespace: listing.record.namespace, seller: treasury.id, buyer: buyer.id, actor: treasury.id,
    unit: platform, amount: "5", nonce: "single", at: Date.now(), valid_until: quote.valid_until,
  })));
  await assert.rejects(desk.authorize(await signed({ give: { ...quote.give, amount: "26" },
    take: { ...quote.take, amount: "10" } })));
  await assert.rejects(desk.authorize(await signed({ offer: null })));
  const original = await signed({});
  await assert.rejects(market().authorize(original));
  const order = await desk.authorize(original);
  files.delete(terms.id);
  assert.equal(order.current(), false);
  await assert.rejects(desk.quoteListing(listing.id, buyer.id));
  await assert.rejects(desk.revalidate(original));
});

test("withdrawal after both holds bars release and refunds both parties in their original units", async t => {
  const { desk, signed, withdraw, exchange, decisions, checkDecision, give, take, treasury, buyer, restart } = await listed(t);
  const order = await desk.authorize(await signed({}));
  const id = await decisions.begin(order);
  const proofs = [await exchange.prepare(order, "take"), await exchange.prepare(order, "give")];
  await withdraw();
  assert.equal(order.current(), false);
  await assert.rejects(decisions.decide(id, proofs, "release"));
  const restored = await restart();
  const proof = await restored.exchange.recoverListing(id);
  await checkDecision(restored.decisions, order, proof, "refund");
  assert.deepEqual(await restored.exchange.recoverListing(id), proof);
  assert.equal((await give.account(treasury.id)).available, "17");
  assert.equal((await take.account(buyer.id)).available, "9");
  for (const ledger of [give, take]) assert.equal((await ledger.account("escrow")).held, "0");
});

test("a committed listed exchange survives partial delivery, restart and subsequent delisting", async t => {
  const { desk, signed, withdraw, exchange, decisions, restart, released } = await listed(t);
  const order = await desk.authorize(await signed({}));
  await assert.rejects(exchange.recoverListing(order.id));
  const id = await decisions.begin(order);
  const receipts = [await exchange.prepare(order, "take"), await exchange.prepare(order, "give")];
  const decision = await decisions.decide(id, receipts, "release");
  await exchange.apply(id, platform, "take");
  assert.equal(decisions.complete(id), false);
  await withdraw();
  assert.equal(order.current(), false);
  const restored = await restart();
  assert.deepEqual(await restored.exchange.recoverListing(id), decision);
  await released(order, false);
  assert.deepEqual(await restored.exchange.recoverListing(id), decision);
  await released(order, false);
});

test("listed recovery cannot finalize an ordinary desk order", async t => {
  const { authorize, exchange, decisions } = await fixture(t);
  const order = await authorize("balance");
  await decisions.begin(order);
  await assert.rejects(exchange.recoverListing(order.id));
  assert.equal(decisions.decision(order.id), null);
});
