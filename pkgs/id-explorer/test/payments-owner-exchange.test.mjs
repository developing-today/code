import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { isExchangeOrder } from "../src/payments/currency-desk.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { verification } from "../src/payments/evidence.mjs";
import { issuanceTrace } from "../src/payments/issuance-trace.mjs";
import { authorizeOwnerExchange, isOwnerExchange } from "../src/payments/owner-exchange.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { createRecording, recordingObject } from "../src/payments/recording.mjs";
import { unitSettings } from "../src/payments/registered-unit.mjs";
import { commitment, hex, sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const currency = "unit-1", unit = "unit-2", purchase_id = commitment("purchase", "checkout");
const amount = "9007199254740993";

async function fixture(t) {
  const [owner, buyer, authority, other] = await Promise.all(Array.from({ length: 4 }, signer));
  const namespace = commitment("namespace", owner.id);
  const pin = { namespace, owner: owner.id, currency, provisional: unit };
  const rule = { ...pin, label: "Restricted", currencyLabel: "Standard", windows: { shop: 1000, cash: 0 },
    trusted: [], transferable: false };
  const policy = await verifyProvisionalPolicy({ record: rule,
    signature: await sign(owner.key, "provisional-policy", rule) }, pin);
  const storage = catalogDb();
  const db = catalogDb();
  t.after(() => { storage.close(); db.close(); });
  db.getAlarm = async () => 1;
  const registry = new CurrencyRegistry(storage, { namespace, operator: owner.id, platform: currency,
    treasury: () => null });
  const main = { namespace, unit: currency, kind: "platform", world: null, issuer: owner.id,
    label: rule.currencyLabel, transferable: true, platform_functions: true, revocation: "operator",
    accepts: [currency], provisional_policy: null, rate_type: "fixed", at: Date.now() };
  const restricted = { ...main, unit, kind: "provisional", label: rule.label, transferable: false,
    platform_functions: false, provisional_policy: policy.id, accepts: [] };
  for (const record of [main, restricted]) {
    await registry.register({ record, signature: await sign(owner.key, "currency-registration", record),
      issuerSignature: null });
  }
  async function control(name, action) {
    const record = { namespace, unit: name, previous: registry.head(name).head, action, rationale: "review",
      at: Date.now() };
    await registry.control({ record, signature: await sign(owner.key, "currency-control", record) });
  }

  // Use the real purchase-authority path and reconstruct the index from
  // graph bytes. Neither the buyer nor an unverified counter can supply it.
  const env = { LEDGER: { idFromName: id => id }, CURRENCY_REGISTRY: registry,
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER_UNITS: Object.fromEntries([unit, currency].map(id =>
      [id, unitSettings(registry, id, { authority: authority.id })])),
    PROVISIONAL_UNITS: { [unit]: { policy, confirmed: op => op.purchase_id === purchase_id } } };
  const ledger = new CurrencyLedger({ storage: db, id: unit }, env);
  await ledger.open(unit);
  const op = { kind: "purchase-issuance", from: "issuance", to: buyer.id, amount, method: "shop",
    purchase_id, policy_id: policy.id, actor: { mode: "direct", principal: owner.id, signer: owner.id } };
  const issue = await proposal(unit, "issue", [op], [owner]);
  const tx = await ledger.submit(issue);
  assert.equal(tx.status, "settled", tx.reason);
  const journal = db.sql.exec("SELECT event FROM ledger_log ORDER BY seq").toArray().map(r => JSON.parse(r.event));
  const checkpoint = await ledger.record("checkpoint", { ...ledger.tip(), at: tx.at, operator: owner.id,
    previous: null, issuance: ledger.account("issuance").available, revoked: "0", escrow: "0" });
  const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
  const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
    hash: digest(bytes), size: bytes.length, sources: [] });
  const name = "u-" + owner.id + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + journal.length;
  checkpoint.binding = { target, name, namespaceId: namespace, claimId: commitment("claim", namespace) };
  const object = recordingObject(await createRecording({ tx, proposal: issue, settlement: journal.at(-1),
    checkpoint, secret: authority.key }));
  const trace = await issuanceTrace({ unit, trueUnit: currency, operator: owner.id, authority: authority.id,
    journal, checkpoint, recordings: [object], resolve: n => n === name ? checkpoint : null,
    lookup: (_, id) => ({ ...verification(ledger, id), recording: object.id }), entitlements: () => [] });
  const live = { time: tx.at + rule.windows.shop };
  const options = { registry, policy, trace, now: () => live.time };
  const terms = { desk: currency, issuer: owner.id, buyer: buyer.id, give: { unit: currency, amount, funding: "issuance" },
    take: { unit, amount }, offer: null, idempotency_key: "owner-1", valid_until: live.time + 1000,
    purchase_id, issuance: object.id, policy_id: policy.id };
  const signed = async (record = terms, a = owner, b = buyer) => ({ record,
    issuerSignature: await sign(a.key, "currency-exchange", record),
    buyerSignature: await sign(b.key, "currency-exchange", record) });
  return { terms, signed, options, live, ledger, control, owner, buyer, other };
}

test("#32556 owner conversion opens exactly at the signed method boundary and cannot enter desk FX", async t => {
  const { terms, signed, options, live, ledger } = await fixture(t);
  const proof = await signed();
  live.time--;
  await assert.rejects(authorizeOwnerExchange(proof, options));
  live.time++;
  const order = await authorizeOwnerExchange(proof, options);
  assert.equal(order.id, commitment("currency-exchange", terms));
  assert.ok(order.current() && isOwnerExchange(order, { funded: true }));
  assert.equal(isExchangeOrder(order), false);
  assert.equal(isOwnerExchange({ ...order, current: order.current }), false);
  assert.equal(order.trace, options.trace);
  assert.equal(order.policy, options.policy);
  assert.throws(() => { order.record.take.amount = "1"; });
  assert.equal(ledger.account(terms.buyer).available, amount);
  const copy = JSON.parse(JSON.stringify(order));
  assert.deepEqual(Object.keys(copy), ["id", "record", "issuerSignature", "buyerSignature"]);
  assert.equal(isOwnerExchange(copy), false);
  const restored = await authorizeOwnerExchange(copy, { ...options, recovery: true });
  assert.equal(restored.id, order.id);
  assert.ok(isOwnerExchange(restored) && restored.current());
  assert.equal(isOwnerExchange(restored, { funded: true }), false);
  await assert.rejects(authorizeOwnerExchange({ ...copy, id: terms.policy_id }, options));
  live.time = terms.valid_until;
  assert.equal(restored.current(), false);
  assert.equal(order.current(), false);
  await assert.rejects(authorizeOwnerExchange(proof, options));
});

test("#32556 both signatures bind exact purchase, policy, holder, units and 1:1 integer amount", async t => {
  const { terms, signed, options, other, owner } = await fixture(t);
  const proof = await signed();
  for (const field of ["policy", "trace"])
    await assert.rejects(authorizeOwnerExchange(proof, { ...options, [field]: { ...options[field] } }));
  await assert.rejects(authorizeOwnerExchange(await signed(terms, other), options));
  await assert.rejects(authorizeOwnerExchange(await signed(terms, owner, other), options));
  await assert.rejects(authorizeOwnerExchange(await signed({ ...terms, buyer: other.id }, owner, other), options));
  await assert.rejects(authorizeOwnerExchange(await signed({ ...terms, issuer: other.id }, other), options));
  const { give, take } = terms;
  const excess = "9007199254740994";
  for (const patch of [{ give: { ...give, amount: "1" } }, { take: { ...take, unit: currency } },
    { give: { ...give, funding: "balance" } }, { offer: terms.issuance }, { policy_id: terms.issuance },
    { issuance: terms.policy_id }, { purchase_id: terms.issuance }, { method: "cash" },
    { give: { ...give, amount: excess }, take: { ...take, amount: excess } }])
    await assert.rejects(authorizeOwnerExchange(await signed({ ...terms, ...patch }), options));
  const smaller = { ...terms, give: { ...give, amount: "1" }, take: { ...take, amount: "1" } };
  await assert.rejects(authorizeOwnerExchange({ ...proof, record: smaller }, options));
  const inFlight = authorizeOwnerExchange(await signed(smaller), options);
  smaller.give.amount = "99";
  assert.equal((await inFlight).record.give.amount, "1");
});

test("#32556 recheck expiry across signature verification and keep both registry heads pinned", async t => {
  const { options, terms, signed, control, live } = await fixture(t);
  const proof = await signed();
  const pending = authorizeOwnerExchange(proof, options);
  const ready = live.time;
  live.time = terms.valid_until;
  await assert.rejects(pending);
  live.time = ready;
  for (const name of [currency, unit]) {
    const order = await authorizeOwnerExchange(proof, options);
    await control(name, "freeze");
    assert.equal(order.current(), false);
    await assert.rejects(authorizeOwnerExchange(proof, { ...options, recovery: true }));
    await control(name, "lift");
    assert.equal(order.current(), false);
  }
});
