import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { CurrencyDesk, isExchangeOrder } from "../src/payments/currency-desk.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const at = 1_800_000_000_000, valid_until = at + 10_000;
const platform = "unit-1", desk = "unit-2", voucher = "unit-3";
const namespace = commitment("namespace", "operator"), world = commitment("world", "shop");
const give = { unit: desk, amount: "3", funding: "issuance" };
const take = { unit: platform, amount: "2" };
const open = { action: "open", desk, give, take, previous: null, at, valid_until };

async function fixture(t) {
  const [operator, issuer, buyer, seller, authority] = await Promise.all(Array.from({ length: 5 }, signer));
  const storage = catalogDb();
  t.after(() => storage.close());
  const live = { treasury: issuer.id, time: at };
  const now = () => live.time;
  const trust = { namespace, operator: operator.id, platform, now, treasury: w => w === world ? live.treasury : null };
  const registry = new CurrencyRegistry(storage, trust);
  const main = { namespace, unit: platform, kind: "platform", world: null, issuer: operator.id,
    label: "Units", transferable: true, platform_functions: true, revocation: "operator",
    accepts: [platform], provisional_policy: null, rate_type: "fixed", at };
  const token = { ...main, unit: desk, world, kind: "world", issuer: issuer.id, label: "Credits",
    platform_functions: false, revocation: "none", accepts: [platform, desk, voucher], rate_type: "market" };
  const restricted = { ...main, unit: voucher, kind: "provisional", transferable: false, platform_functions: false,
    provisional_policy: commitment("policy", "voucher"), accepts: [] };
  for (const record of [main, token, restricted]) {
    await registry.register({ record, signature: await sign(operator.key, "currency-registration", record),
      issuerSignature: record.kind === "world" ? await sign(issuer.key, "currency-issuer", record) : null });
  }
  async function control(action) {
    const record = { namespace, unit: platform, action, previous: registry.head(platform).head, rationale: "audit", at };
    await registry.control({ record, signature: await sign(operator.key, "currency-control", record) });
  }

  // The fixture funds each party by submitting a real issuance to a
  // separate SQLite LedgerCore. No desk table contains a balance.
  const ledgers = new Map();
  for (const { unit, issuer: key } of [main, token]) {
    const db = catalogDb();
    t.after(() => db.close());
    db.getAlarm = async () => 1;
    const ledger = new CurrencyLedger({ storage: db, id: unit }, {
      LEDGER: { idFromName: id => id }, LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
      LEDGER_UNITS: { [unit]: { issuer: key, operator: operator.id, authority: authority.id, transferable: true } },
    });
    await ledger.open(unit);
    ledgers.set(unit, ledger);
  }
  const ledger = unit => ledgers.get(unit);
  async function issue(unit, mint, to, amount) {
    const actor = { mode: "direct", principal: mint.id, signer: mint.id };
    const op = { kind: "issuance", from: "issuance", to: to.id, amount, actor };
    const result = await ledger(unit).submit(await proposal(unit, "fund-" + to.id, [op], [mint]));
    assert.equal(result.status, "settled", result.reason);
  }
  await issue(platform, operator, buyer, "100");
  await issue(platform, operator, issuer, "7");
  await issue(desk, issuer, buyer, "8");
  await issue(desk, issuer, seller, "30");

  const book = new CurrencyDesk(storage, { registry, ledger, now });
  const restart = () => new CurrencyDesk(storage, { registry: new CurrencyRegistry(storage, trust), ledger, now });
  const commit = async (record, by = issuer) =>
    book.commit({ record, signature: await sign(by.key, "currency-desk", record) });
  const signed = async (record, by = issuer, other = buyer) => ({ record,
    issuerSignature: await sign(by.key, "currency-exchange", record),
    buyerSignature: await sign(other.key, "currency-exchange", record) });
  const order = (id, amount = "6") => ({
    ...book.quote(id, amount), buyer: buyer.id, idempotency_key: "exchange-1",
  });
  return { book, storage, live, ledger, restart, commit, signed, order, issuer, buyer, seller, operator, control, registry };
}

test("#32557 signed desk offers survive restart with exact rates, histories and immutable provenance", async t => {
  const { book, storage, commit, restart, issuer, order, signed, ledger, buyer } = await fixture(t);
  const first = await commit(open);
  assert.deepEqual(await commit(open), first);
  const graph = restart().provenance(first.id);
  assert.equal(descriptor(graph.file), first.id);
  assert.equal(digest(graph.bytes), graph.file.hash);
  const body = JSON.parse(new TextDecoder().decode(graph.bytes));
  assert.ok(await verifies(issuer.id, body.signature, "currency-desk", body.record));
  assert.deepEqual(restart().resolve(first.id), first);
  assert.throws(() => { first.record.give.amount = "1"; });
  assert.throws(() => book.quote(first.id, "5"), /fractional-exchange/);
  assert.equal(book.quote(first.id, "27021597764222979").take.amount, "18014398509481986");
  const terms = order(first.id);
  assert.deepEqual(terms.take, { unit: platform, amount: "4" });
  const proof = await signed(terms);
  const before = ledger(desk).account("issuance");
  const active = await book.authorize(proof);
  assert.equal(active.id, commitment("currency-exchange", terms));
  assert.ok(active.current());
  assert.ok(isExchangeOrder(active, { funded: true }));
  assert.throws(() => { active.record.take.unit = "another"; });
  const clone = JSON.parse(JSON.stringify(active));
  assert.equal(isExchangeOrder(clone), false);
  assert.equal(isExchangeOrder({ ...active, current: () => true }), false);
  const recovered = await restart().revalidate(clone);
  assert.ok(isExchangeOrder(recovered) && recovered.current());
  assert.equal(isExchangeOrder(recovered, { funded: true }), false);
  assert.equal(recovered.id, active.id);
  await assert.rejects(book.revalidate({ ...clone, id: first.id }));
  assert.deepEqual(ledger(desk).account("issuance"), before);
  assert.equal(ledger(platform).account(buyer.id).available, "100");

  const second = await commit({ ...open, previous: first.id, give: { ...give, amount: "1" } });
  assert.equal(active.current(), false);
  assert.equal(recovered.current(), false);
  await assert.rejects(book.authorize(proof));
  assert.equal(book.resolve(first.id), null);
  assert.throws(() => book.quote(second.id, String((1n << 128n) - 1n)), /bad-amount/);
  const close = { action: "close", desk, previous: second.id, at };
  const closed = await commit(close);
  assert.equal(restart().resolve(second.id), null);
  await assert.rejects(commit(open), /stale-desk-offer/);
  await assert.rejects(commit({ ...close, previous: first.id }), /stale-desk-offer/);
  const reopened = await commit({ ...open, previous: closed.id });
  assert.deepEqual(restart().head(desk, desk, platform), reopened);
  assert.deepEqual(book.history(desk, first.seq, 2), [second, closed]);
  assert.throws(() => storage.sql.exec("DELETE FROM currency_desk_events"));
  assert.throws(() => storage.sql.exec("UPDATE currency_desk_events SET data='{}'"));
});

test("#32557 world may quote on-hand units and private bilateral trades require funded parties", async t => {
  const { book, ledger, issuer, seller, buyer, commit, order, signed } = await fixture(t);
  const mint = await commit(open);
  const spend = await commit({ ...open, give: { unit: platform, amount: "1", funding: "balance" },
    take: { unit: desk, amount: "1" } });
  assert.equal(book.resolve(mint.id).id, mint.id);
  assert.ok((await book.authorize(await signed(order(spend.id, "7")))).current());
  await assert.rejects(book.authorize(await signed(order(spend.id, "8"))), /insufficient-funds/);
  await assert.rejects(book.authorize(await signed(order(mint.id, "153"))), /insufficient-funds/);
  assert.equal(ledger(platform).account(issuer.id).available, "7");

  const trade = { ...order(mint.id), offer: null, issuer: seller.id, give: { ...give, funding: "balance" } };
  const active = await book.authorize(await signed(trade, seller));
  assert.ok(active.current());
  assert.equal(ledger(desk).account(seller.id).available, "30");
  assert.equal(ledger(platform).account(buyer.id).available, "100");
  await assert.rejects(book.authorize(await signed({ ...trade, give }, seller)));
  await assert.rejects(book.authorize(await signed({ ...trade, issuer: issuer.id })), /insufficient-funds/);
  const huge = { ...trade, give: { ...trade.give, amount: "31" } };
  await assert.rejects(book.authorize(await signed(huge, seller)), /insufficient-funds/);
  const recovery = await book.revalidate(await signed(huge, seller));
  assert.equal(isExchangeOrder(recovery, { funded: true }), false);
});

test("#32557 rejects operator desk, foreign mint, provisional FX, altered terms and missing signatures", async t => {
  const { book, commit, signed, order, operator, seller, buyer, issuer } = await fixture(t);
  await assert.rejects(commit(open, operator));
  await assert.rejects(commit({ ...open, desk: platform }, operator));
  await assert.rejects(commit({ ...open, give: { ...give, unit: platform }, take: { ...take, unit: desk } }));
  await assert.rejects(commit({ ...open, take: { ...take, unit: voucher } }));
  await assert.rejects(commit({ ...open, give: { ...give, unit: voucher, funding: "balance" } }));
  await assert.rejects(commit({ ...open, at: at + 1 }));
  await assert.rejects(commit({ ...open, take: { ...take, amount: "01" } }));
  const active = await commit(open);
  const terms = order(active.id);
  for (const changes of [{ valid_until: valid_until + 1 }, { take }, { give: { ...terms.give, funding: "balance" } },
    { offer: null }, { desk: platform }, { offer: commitment("missing", 3) }, { memo: "private" }])
    await assert.rejects(book.authorize(await signed({ ...terms, ...changes })));
  await assert.rejects(book.authorize(await signed(terms, seller)));
  await assert.rejects(book.authorize(await signed(terms, issuer, seller)));
  await assert.rejects(book.authorize(await signed({ ...terms, issuer: seller.id }, seller)));
  const p2p = { ...terms, offer: null, issuer: operator.id, give: { ...give, funding: "balance" } };
  await assert.rejects(book.revalidate(await signed(p2p, operator)));
  await assert.rejects(book.revalidate(await signed({ ...p2p, issuer: buyer.id }, buyer)));
  const proof = await signed(terms);
  await assert.rejects(book.authorize({ ...proof, buyerSignature: null }));
  await assert.rejects(book.authorize({ ...proof, record: { ...terms, idempotency_key: "other" } }));
  const changed = { ...proof.record, give: { ...proof.record.give } };
  const pending = book.authorize({ ...proof, record: changed });
  changed.give.amount = "99";
  assert.equal((await pending).record.give.amount, "6");
});

test("#32557 issuer withdrawal, currency suspension and expiry invalidate live checks", async t => {
  const { book, live, ledger, registry, storage, commit, signed, order, control, issuer } = await fixture(t);
  const active = await commit(open);
  const proof = await signed(order(active.id));
  const admitted = await book.authorize(proof);
  live.treasury = null;
  assert.equal(book.resolve(active.id), null);
  assert.equal(admitted.current(), false);
  await assert.rejects(book.revalidate(proof));
  live.treasury = issuer.id;
  await control("freeze");
  assert.equal(admitted.current(), false);
  await assert.rejects(book.authorize(proof));
  await control("lift");
  assert.equal(admitted.current(), false);
  const fresh = await book.authorize(proof);
  assert.ok(fresh.current());
  const racing = new CurrencyDesk(storage, { registry, now: () => live.time, ledger: unit => ({
    unit, async account(id) {
      live.time = valid_until;
      return ledger(unit).account(id);
    },
  }) });
  await assert.rejects(racing.authorize(proof), /stale-exchange/);
  assert.equal(fresh.current(), false);
  assert.equal(book.resolve(active.id), null);
  await assert.rejects(book.revalidate(proof));
});
