import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { escrowAudit, isEscrowAudit } from "../src/payments/escrow-audit.mjs";
import { escrowTermsObject, verifyEscrowTerms } from "../src/payments/escrow-terms.mjs";
import { receiptPolicy } from "../src/payments/evidence.mjs";
import { MarketEntitlements } from "../src/payments/market-entitlements.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { MarketOrders } from "../src/payments/market-orders.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { createRecording, recordingObject } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const id = x => commitment("escrow-test", x);
const unit = "credits";
const signed = async (who, domain, record) => ({ record, signature: await sign(who.key, domain, record) });

// Independently construct signed vectors, including a self-consistent bad
// checkpoint or misdirected payout. Authenticity alone cannot prove the sum.
async function history({ purchases = false } = {}) {
  const [operator, authority, buyer, seller] = await Promise.all(Array.from({ length: 4 }, signer));
  const journal = [], recordings = [], checkpoints = new Map(), receipts = new Map();
  const clock = { at: Date.now() };
  const now = () => clock.at;
  let checkpoint, escrow = 0n, issuance = 0n;
  async function post(ops, signer, lines, fields = {}, poolOverride) {
    const actor = { mode: "direct", signer: signer.id, principal: signer.id };
    const at = now(), common = { unit, authority: authority.id, at };
    const request = await proposal(unit, "tx-" + journal.length, ops.map(op => ({ ...op, actor })), [signer],
      { valid_until: at + 300_000 });
    const { intent } = request, intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit, caller: intent.caller,
      nonce: intent.idempotency_key, intentHash: intent_hash });
    const outputs = lines.map(([account, amount, balance = "available", kind = ops[0].kind]) => {
      if (account === "escrow") escrow += BigInt(amount);
      if (account === "issuance") issuance += BigInt(amount);
      return { account, amount: String(amount), balance, kind };
    });
    const receipt = receiptPolicy(intent.ops, at, {});
    const proof = await signed(authority, "outputs", { ...common, tx_id, intent_hash, submission_id: intent.submission_id,
      status: "settled", reason: null, outputs, receipt, ...fields });
    async function append(state, detail) {
      const event = await signed(authority, "event", { ...common, tx_id, seq: journal.length + 1,
        previous: journal.at(-1)?.hash ?? null, state, detail });
      event.hash = commitment("entry", event);
      journal.push(event);
      return event;
    }
    await append("proposed", { submission_id: intent.submission_id, intent_hash,
      proposal_hash: commitment("proposal", request) });
    await append("authorized", { actors: [actor] });
    const settlement = await append("settled", { reason: null, result_hash: commitment("result", proof) });
    checkpoint = await signed(authority, "checkpoint", { ...common, operator: operator.id, count: journal.length,
      tip: settlement.hash, previous: checkpoint?.binding.target ?? null, issuance: String(issuance),
      escrow: poolOverride ?? String(escrow), revoked: "0" });
    const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
    const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
      hash: digest(bytes), size: bytes.length, sources: [] });
    const name = "u-" + operator.id + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + journal.length;
    checkpoint.binding = { target, name, namespaceId: id("root"), claimId: id("proof") };
    checkpoints.set(name, checkpoint);
    const tx = { ...proof.record, signature: proof.signature, ops: intent.ops };
    const entry = await createRecording({ tx, proposal: request, settlement, checkpoint, secret: authority.key });
    const object = recordingObject(entry);
    recordings.push(object);
    receipts.set(tx_id, { ...proof, digest: entry.record.digest, recording: object.id, policy: receipt,
      receipts: receipt.parties.map(account => ({ account, state: "pending", evidence: null, contested: false })),
      contests: [], appeals: [], reversed_by: null });
    return { tx_id, index: 0, unit, leg: entry.record.legs[0] };
  }
  let provisional;
  const input = () => ({ journal, recordings, checkpoint, unit, provisional, operator: operator.id, authority: authority.id,
    resolve: name => checkpoints.get(name), lookup: (name, tx) => name === unit ? receipts.get(tx) : null });
  if (purchases) {
    const pin = { namespace: id("root"), owner: operator.id, provisional: unit, currency: "main" };
    const terms = { ...pin, label: "Pending", currencyLabel: "Main", transferable: false,
      trusted: [{ recipient: seller.id, purposes: ["gear"] }], windows: { steam: 86_400_000 } };
    provisional = { policy: await verifyProvisionalPolicy(await signed(operator, "provisional-policy", terms), pin) };
    for (const purchase_id of [id("one"), id("two")]) {
      await post([{ kind: "purchase-issuance", from: "issuance", to: buyer.id, amount: "250",
        purchase_id, method: "steam", policy_id: provisional.policy.id }], operator,
      [["issuance", -250], [buyer.id, 250]]);
    }
  } else {
    await post([{ kind: "issuance", from: "issuance", to: buyer.id, amount: "500" }], operator,
      [["issuance", -500], [buyer.id, 500]]);
  }
  return { post, input, operator, authority, buyer, seller, now, clock };
}

async function market(t) {
  const h = await history();
  const { operator, buyer, seller, authority, now, post, input } = h;
  const db = catalogDb();
  t.after(() => db.close());
  const names = new NamespaceAuthority(db);
  const { genesis, proof } = await names.primary("u-" + seller.id);
  const namespace = (await names.primary("u-" + operator.id)).genesis.id;
  const registry = new CurrencyRegistry(db, { namespace, operator: operator.id, platform: unit, treasury: () => null, now });
  const at = now(), valid_until = at + 60_000, confirmation_ms = 30 * 86_400_000;
  const currency = await registry.register({ ...await signed(operator, "currency-registration", {
    namespace, unit, issuer: operator.id, world: null, at, label: "Credits", kind: "platform",
    transferable: true, platform_functions: true, revocation: "operator", rate_type: "fixed",
    accepts: [unit], provisional_policy: null,
  }), issuerSignature: null });
  const record = { buyer: null, seller: seller.id, unit, amount: "100", deliver_by: at + 180_000,
    expires: at + 90_000, on_expiry: "release", confirmation_ms,
    milestones: [{ name: "first", amount: "40" }, { name: "last", amount: "60" }] };
  const agreement = { record, sellerSignature: await sign(seller.key, "escrow-terms", record), buyerSignature: null };
  const terms = escrowTermsObject(agreement), item = graphRecord({ schema: "test.item/v1" });
  const listings = new MarketListings(db, { authority: names, registry, now, ceiling: () => "public",
    readable: key => ({ ...[terms, item].find(row => row.id === key), classification: "public" }) });
  const offerFields = { namespace: genesis.id, seller: seller.id, unit, amount: "100", at, valid_until };
  const listing = await listings.publish(await signed(seller, "market-listing", {
    ...offerFields, era: proof.id, title: "Digital item", objects: [item.id], good: null, terms: terms.id,
    fulfilment: "digital-on-delivery", purpose: "gear", classification: "public", nonce: "listing",
  }));
  const offer = await listings.offer(await signed(seller, "market-offer", {
    ...offerFields, listing: listing.id, buyer: buyer.id, actor: seller.id, nonce: "offer",
  }));
  const fees = { bps: 250, flat: "3" };
  const orders = new MarketOrders(db, { operator: operator.id, now, fees: () => fees,
    active: order => listings.active(order), authorize: () => true });
  const order = await orders.open(offer, await signed(buyer, "market-accept",
    { offer: offer.id, actor: buyer.id, nonce: "accept", at, fees }));
  const event = async (action, evidence) => orders.commit(await signed(operator, "market-order",
    { order: order.id, previous: orders.head(order.id).head, action, actor: operator.id, evidence, at: now() }));
  const escrow = await verifyEscrowTerms(order, agreement, { registry, confirmationMs: () => confirmation_ms });
  const { hold_id, expires, on_expiry } = escrow;
  const context = { currency_id: currency.id, registry_head: currency.head, market: { order: order.id,
    listing: listing.id, buyer: buyer.id, seller: seller.id, amount: "100", fee: "5", fees, purpose: "gear" },
    escrow: { agreement: escrow.id, terms: order.terms, hold_id, expires, on_expiry,
      milestone: null, reason: null, evidence: null } };
  const link = { hold_id, from: buyer.id, order_id: order.id, listing_id: listing.id };
  const { tx_id } = await post([{ ...link, kind: "hold", custodian: "escrow", to: seller.id, amount: "100",
    conditions: escrow.id, expires, on_expiry }], buyer, [[buyer.id, -100], ["escrow", 100, "held"]], context);
  await event("fund", tx_id);
  const state = { audit: null };
  const grants = new MarketEntitlements(db, { orders, registry, operator: operator.id, authority: authority.id,
    sign: (domain, body) => sign(operator.key, domain, body), lookup: input().lookup, escrow: () => state.audit,
    revoked: () => false, eligible: row => row.object === item.id });
  async function pay(milestone, amount, fee, reason = "delivery", kind = "release") {
    const to = kind === "release" ? seller.id : buyer.id;
    const lines = [["escrow", -amount, "held"], [to, amount - fee]];
    if (kind === "release") lines.push(["fees", fee, "available", "fee"]);
    const evidence = reason === "expiry" ? escrow.id : id(reason === "decision" ? "decision" : milestone);
    return post([{ ...link, kind, to, amount: String(amount), fee: String(fee) }], operator, lines,
      { ...context, escrow: { ...context.escrow, reason, evidence, milestone } });
  }
  return { ...h, escrow, order, event, grants, state, pay };
}

test("signed milestones reconcile with the pool, and only a complete audited order can issue a grant", async t => {
  const { input, order, event, pay, state, grants, escrow } = await market(t);
  const first = await pay("first", 40, 4);
  const partial = state.audit = await escrowAudit(input());
  assert.equal(isEscrowAudit(partial), true);
  assert.equal(partial.pooled, "60");
  assert.equal(partial.open, 1);
  assert.equal(partial.order(order.id).fee, "4");
  assert.equal(partial.hold(escrow.hold_id).remaining, "60");
  assert.deepEqual(await grants.entitlements(first), []);
  await assert.rejects(grants.issue(order.id));
  await event("deliver", id("delivery"));
  const last = await pay("last", 60, 1);
  await event("complete", last.tx_id);
  await assert.rejects(grants.issue(order.id));
  const final = await escrowAudit(input());
  state.audit = { ...final };
  await assert.rejects(grants.issue(order.id));
  state.audit = final;
  assert.equal(final.pooled, "0");
  assert.equal(final.open, 0);
  const row = final.order(order.id);
  assert.equal(row.state, "closed");
  assert.equal(row.released, "100");
  assert.equal(row.fee, "5");
  assert.deepEqual(row.entries.map(e => e.reason), [null, "delivery", "delivery"]);
  assert.throws(() => { row.entries[1].amount = "60"; });
  assert.equal(partial.pooled, "60");
  await assert.rejects(grants.entitlements(last));
  await grants.issue(order.id);
  const ids = grants.ids(order.id);
  assert.deepEqual(await grants.entitlements(last), ids);
  assert.deepEqual(await grants.entitlements(first), []);
  assert.equal(await grants.authorize(ids[0], { operation: "use", buyer: order.buyer, object: order.objects[0] }), true);
});

test("an expiry release never adds fees or a digital delivery that did not happen", async t => {
  const { input, order, pay, state, event, clock, grants, escrow } = await market(t);
  clock.at = escrow.expires;
  await pay("first", 40, 0, "expiry");
  const last = await pay("last", 60, 0, "expiry");
  await event("resolve", last.tx_id);
  state.audit = await escrowAudit(input());
  assert.equal(state.audit.order(order.id).fee, "0");
  assert.deepEqual(await grants.entitlements(last), []);
  await assert.rejects(grants.issue(order.id));
});

test("a named dispute split reconciles the principal and grants nothing on a mixed close", async t => {
  const { input, order, pay, state, event, grants } = await market(t);
  await event("deliver", id("delivery"));
  await pay("first", 40, 4, "decision");
  await pay("last", 10, 0, "decision");
  const last = await pay("last", 50, 0, "decision", "refund");
  state.audit = await escrowAudit(input());
  const row = state.audit.order(order.id);
  assert.equal(row.released, "50");
  assert.equal(row.refunded, "50");
  assert.equal(row.remaining, "0");
  await event("complete", last.tx_id);
  await assert.rejects(grants.issue(order.id));
});

test("a late poll cannot collect the waived expiry fee in a later milestone", async t => {
  const { input, pay, clock, escrow, order } = await market(t);
  clock.at = escrow.expires;
  await pay("first", 40, 0, "expiry");
  await pay("last", 60, 4);
  const audit = await escrowAudit(input());
  assert.equal(audit.order(order.id).fee, "4");
  assert.equal(audit.pooled, "0");
});

test("pooled holds reconcile with an issuance-backed exchange and exclude owner reservations", async () => {
  const { input, post, buyer, seller, operator } = await history();
  const agreement = { from: buyer.id, to: seller.id, amount: "20" };
  await post([{ ...agreement, kind: "hold", hold_id: "owner" }], buyer,
    [[buyer.id, -20], [buyer.id, 20, "held"]]);
  await post([{ ...agreement, kind: "hold", hold_id: "pooled", custodian: "escrow" }], buyer,
    [[buyer.id, -20], ["escrow", 20, "held"]]);
  const hold_id = "fx-give-" + id("exchange").split(".").at(-1);
  await post([{ kind: "issuance", from: "issuance", to: seller.id, amount: "35" },
    { kind: "hold", hold_id, from: seller.id, to: buyer.id, amount: "35", custodian: "escrow", minted: true }],
  seller, [["issuance", -35], [seller.id, 35], [seller.id, -35, "available", "hold"], ["escrow", 35, "held", "hold"]]);
  const before = await escrowAudit(input());
  assert.equal(before.pooled, "55");
  assert.equal(before.open, 2);
  assert.equal(before.hold("owner").custodian, buyer.id);
  assert.equal(before.hold(hold_id).remaining, "35");
  await post([{ kind: "refund", hold_id, from: seller.id, to: "issuance", amount: "35" }], operator,
    [["escrow", -35, "held"], ["issuance", 35]]);
  await post([{ ...agreement, kind: "release", amount: "5", hold_id: "pooled" }], operator,
    [["escrow", -5, "held"], [seller.id, 5]]);
  const after = await escrowAudit(input());
  assert.equal(after.hold(hold_id).refunded, "35");
  assert.equal(after.hold("pooled").remaining, "15");
  assert.equal(after.open, 1);
  assert.equal(after.pooled, "15");
});

test("missing graph or settlement evidence, switched namespace and mismatched signed pool fail closed", async () => {
  const { input, post, buyer, seller } = await history();
  const valid = input();
  assert.equal((await escrowAudit(valid)).pooled, "0");
  await assert.rejects(escrowAudit({ ...valid, recordings: [] }));
  await assert.rejects(escrowAudit({ ...valid, recordings: [...valid.recordings, ...valid.recordings] }));
  await assert.rejects(escrowAudit({ ...valid, lookup: () => null }));
  await assert.rejects(escrowAudit({ ...valid, journal: valid.journal.slice(1) }));
  await assert.rejects(escrowAudit({ ...valid, resolve: name => {
    const found = valid.resolve(name);
    return { ...found, binding: { ...found.binding, namespaceId: id("wrong-home") } };
  } }));
  const altered = structuredClone(valid.recordings);
  altered[0].bytes[1] ^= 1;
  await assert.rejects(escrowAudit({ ...valid, recordings: altered }));
  await post([{ kind: "hold", hold_id: "mismatch", from: buyer.id, to: seller.id, amount: "20",
    custodian: "escrow" }], buyer, [[buyer.id, -20], ["escrow", 20, "held"]], {}, "19");
  await assert.rejects(escrowAudit(input()));
});

test("valid signatures and a correct total cannot excuse payment to the wrong beneficiary", async () => {
  const { input, post, buyer, seller, operator } = await history();
  const hold = { hold_id: "buyer", from: buyer.id, to: seller.id, amount: "30" };
  await post([{ ...hold, kind: "hold", custodian: "escrow" }], buyer,
    [[buyer.id, -30], ["escrow", 30, "held"]]);
  await post([{ ...hold, kind: "release" }], operator, [["escrow", -30, "held"], [operator.id, 30]]);
  await assert.rejects(escrowAudit(input()));
});

test("a fee cannot be charged a second time after the first milestone", async t => {
  const { input, pay } = await market(t);
  await pay("first", 40, 4);
  await pay("last", 60, 4);
  await assert.rejects(escrowAudit(input()));
});

// The authority signs every variant. A refund is admissible only if the
// published prefix itself proves this purchase's exact outstanding share.
async function returned({ changes = {}, amount = 100, elapsed = 0 } = {}) {
  const { post, input, buyer, seller, operator, clock } = await history({ purchases: true });
  const market = { order: id("order"), listing: id("listing"), buyer: buyer.id, seller: seller.id,
    amount: "100", fee: "0", fees: { bps: 0, flat: "0" }, purpose: "gear" };
  const terms = id("terms"), agreement = commitment("escrow-agreement", { order: market.order, terms });
  const hold_id = "escrow-" + agreement.split(".").at(-1);
  const escrow = { agreement, hold_id, terms, expires: clock.at + 172_800_000, on_expiry: "release",
    reason: null, evidence: null, milestone: null };
  const details = { market, currency_id: id("currency"), escrow };
  const link = { order_id: market.order, listing_id: market.listing, hold_id, from: buyer.id };
  await post([{ ...link, kind: "hold", to: seller.id, amount: market.amount, custodian: "escrow",
    conditions: agreement, expires: escrow.expires, on_expiry: escrow.on_expiry }], buyer,
  [[buyer.id, -100], ["escrow", 100, "held"]], details);
  const { checkpoint, recordings } = input();
  const refund = { ...escrow, reason: "purchase-reversal", milestone: "order-return", evidence: recordings[0].id,
    exposure: "50", purchase_id: id("one"), checkpoint: checkpoint.binding.target, ...changes };
  clock.at += elapsed;
  await post([{ ...link, kind: "refund", to: buyer.id, amount: String(amount), fee: "0" }], operator,
    [["escrow", -amount, "held"], [buyer.id, amount]], { ...details, escrow: refund });
  return { options: input(), refund, hold_id };
}

test("a return links the complete refunded principal to one smaller purchase exposure at its exact head", async () => {
  const { options, refund, hold_id } = await returned();
  const audit = await escrowAudit(options);
  const entry = audit.hold(hold_id).entries.at(-1);
  assert.equal(audit.pooled, "0");
  assert.equal(entry.amount, "100");
  assert.equal(entry.exposure, "50");
  assert.equal(entry.purchase_id, refund.purchase_id);
  assert.equal(entry.evidence, refund.evidence);
  assert.equal(entry.checkpoint, refund.checkpoint);
  await assert.rejects(escrowAudit({ ...options, provisional: undefined }));
  await assert.rejects(escrowAudit({ ...options, provisional: { policy: { ...options.provisional.policy } } }));
});

test("a signed return cannot change source, exposure, prefix, deadline or leave a funded remainder", async () => {
  for (const variant of [
    { changes: { purchase_id: id("two") } }, { changes: { evidence: id("fake") } },
    { changes: { exposure: "49" } }, { changes: { checkpoint: id("stale") } },
    { changes: { milestone: "first" } }, { amount: 50 }, { elapsed: 86_400_000 },
  ]) {
    const { options } = await returned(variant);
    await assert.rejects(escrowAudit(options));
  }
});
