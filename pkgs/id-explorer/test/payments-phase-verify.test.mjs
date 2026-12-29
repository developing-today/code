import assert from "node:assert/strict";
import test from "node:test";
import { ledgerContracts } from "../src/payments/contract-host.mjs";
import { contractTerms } from "../src/payments/contract-terms.mjs";
import { isPhaseReview, phaseMessage, reviewPhase } from "../src/payments/phase-verify.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const direct = party => ({ mode: "direct", signer: party.id, principal: party.id });
const pay = (a, b, amount) => ({ kind: "transfer", from: a.id, to: b.id, actor: direct(a), amount, fee: "0" });
const options = idempotency_key => ({ idempotency_key, valid_until: Date.now() + 300_000 });
const graph = name => commitment("phase-fixture", name);

async function setup(t) {
  const { currency: ledger, owner, buyer: a, authority, actors } = await purchaseFixture(t);
  const b = await signer(), unit = ledger.unit, actor = actors.get(unit);
  const mint = await proposal(unit, "fund", [{ kind: "issuance", from: "issuance", to: a.id,
    amount: "120", actor: direct(owner) }], [owner]);
  async function submit(request) {
    const tx = await ledger.submit(request);
    assert.equal(tx.status, "settled", tx.reason);
    return tx.tx_id;
  }
  const funding = await submit(mint);
  async function read(tx_id, party = a) {
    return { unit, tx_id, account: party.id, authority: authority.id, policy: actor.policy,
      proposal: actor.load("proposal:" + tx_id), verification: await ledger.verify(tx_id) };
  }
  // The ledger may sign a result inconsistent with the local intent. It
  // is still the exact result this party would need to contest.
  async function altered(input, change) {
    const result = structuredClone(input);
    const v = result.verification;
    change(v.record, result);
    v.signature = await sign(authority.key, "outputs", v.record);
    v.digest = commitment("outputs", v.record);
    return reviewPhase(result);
  }
  return { a, b, owner, actor, ledger, unit, submit, read, altered, funding };
}

async function attest(ledger, party, review, fields) {
  const record = phaseMessage(review, fields);
  assert.ok(Object.isFrozen(record));
  assert.equal(record.account, party.id);
  const event = await ledger[review.action]({ record, signature: await sign(party.key, review.action, record) });
  assert.deepEqual(event.record.detail.record, record);
  return event;
}

test("#32569 A: verify both before-signers, ordered debits, zero fees and a countersigned acknowledgment", async t => {
  const { a, b, ledger, unit, submit, read, funding } = await setup(t);
  assert.equal((await reviewPhase(await read(funding))).matches, true);
  const tx = await submit(await proposal(unit, "pay", [pay(a, b, "24"), pay(b, a, "6")], [a, b]));
  const input = await read(tx);
  const review = await reviewPhase(input);
  assert.equal(review.matches, true);
  assert.equal(review.action, "after");
  assert.equal(review.policy.class, "A");
  assert.equal(review.digest, input.verification.digest);
  assert.ok(isPhaseReview(review) && Object.isFrozen(review) && Object.isFrozen(review.policy.parties));
  assert.equal(isPhaseReview(structuredClone(review)), false);
  assert.throws(() => phaseMessage({ ...review }, options("forged")));
  assert.throws(() => phaseMessage(review, { ...options("extra"), next_intent: graph("extra") }));
  assert.throws(() => phaseMessage(review, options("ctr-" + "f".repeat(64))));
  assert.throws(() => phaseMessage(review, { ...options("late"), valid_until: review.at }));
  const fields = options("ack");
  assert.deepEqual(phaseMessage(review, fields), { unit, account: a.id, tx_id: tx, digest: review.digest, ...fields });
  await attest(ledger, a, review, fields);
  const reread = await read(tx);
  const prior = await reviewPhase(reread);
  assert.equal(prior.action, "none");
  assert.equal(prior.acknowledged, true);
  assert.throws(() => phaseMessage(prior, options("duplicate")));
  reread.verification.receipts[0].evidence.record.detail.record.account = b.id;
  await assert.rejects(reviewPhase(reread));
  assert.equal((await reviewPhase(await read(tx, b))).action, "after");
  assert.equal((await ledger.account(a.id)).available, "102");
});

test("#32569 untrusted pins and unsigned rewrites fail closed, authenticated differences permit only contest", async t => {
  const { a, b, owner, ledger, unit, submit, read, altered, funding } = await setup(t);
  const tx = await submit(await proposal(unit, "sale", [pay(a, b, "19")], [a, b]));
  const input = await read(tx);
  for (const wrong of [{ unit: "other" }, { tx_id: funding }, { account: owner.id },
    { authority: b.id, policy: {} }, { authority: undefined }])
    await assert.rejects(reviewPhase({ ...input, ...wrong }));
  for (const mutate of [
    v => { v.record.outputs[1].account = a.id; v.digest = commitment("outputs", v.record); },
    v => { v.digest = graph("untrusted"); }, v => { v.policy.class = "C"; },
    v => { v.receipts[0].state = "signed"; }, v => { v.receipts[0].contested = true; },
  ]) {
    const raw = structuredClone(input);
    mutate(raw.verification);
    await assert.rejects(reviewPhase(raw));
  }
  for (const mutate of [
    r => { r.outputs.reverse(); }, r => { r.outputs.pop(); },
    r => { r.outputs[1].amount = "18"; r.outputs[2].amount = "1"; },
    r => { r.outputs[1].account = a.id; }, r => { r.outputs[0].balance = "held"; },
    r => { r.outputs[0].kind = "hold"; }, r => { r.submission_id = "another"; },
    r => { r.intent_hash = graph("replacement"); }, r => { r.proposal_hash = graph("other"); },
  ]) {
    const review = await altered(input, mutate);
    assert.equal(review.matches, false);
    assert.equal(review.action, "contest");
    assert.throws(() => phaseMessage(review, options("after")));
  }
  const wrongSigner = structuredClone(input);
  wrongSigner.proposal.signatures.pop();
  assert.equal((await reviewPhase(wrongSigner)).action, "contest");
  assert.equal((await reviewPhase({ ...input, source: b.id })).matches, false);
  const other = await proposal(unit, "sale", [pay(a, b, "18")], [a, b]);
  const review = await reviewPhase({ ...input, proposal: other });
  assert.equal(review.action, "contest");
  const fields = { ...options("contest-sale"), rationale: "amount-mismatch" };
  assert.throws(() => phaseMessage(review, { ...fields, next_intent: graph("never") }));
  await attest(ledger, a, review, fields);
  const disputed = await reviewPhase(await read(tx));
  assert.equal(disputed.contested, true);
  assert.equal(disputed.action, "none");
  assert.equal((await ledger.account(b.id)).available, "19");
});

test("#32569 B: contract proof, execution reference and phase N+1 are all bound", async t => {
  const { a, b, owner, actor, ledger, unit, read, altered } = await setup(t);
  const { book } = ledgerContracts(actor);
  const terms = contractTerms({ unit, creator: a.id, nonce: "contract",
    template: { stages: [{ ops: [{ ...pay(a, b, "20"), contingent: "all" }] }] },
    executors: [{ principal: owner.id, delegable: false }] });
  const { id } = await book.create({ record: terms, signature: await sign(a.key, "contract-create", terms) });
  for (const person of [a, b])
    await book.arm(id, { signer: person.id, signature: await sign(person.key, "contract-arm", terms) });
  const order = book.command(id, { action: "execute", nonce: "run", actor: direct(owner) });
  await book.submit({ record: order, signature: await sign(owner.key, "contract-order", order) });
  const tx = book.history(id).find(event => event.type === "settled").detail.inputs.transaction;
  const input = await read(tx);
  const review = await reviewPhase(input);
  assert.equal(review.matches, true);
  assert.equal(review.policy.class, "B");
  assert.equal(review.action, "after");
  assert.throws(() => phaseMessage(review, options("missing-next")));
  assert.throws(() => phaseMessage(review, { ...options("invalid-next"), next_intent: "unbound" }));
  for (const mutate of [
    r => { r.contract.order = graph("substituted"); },
    r => { r.bundle.id = graph("wrong-bundle"); },
    r => { delete r.contract; },
    (r, copy) => {
      const proof = JSON.parse(copy.proposal.contract_proof);
      proof.approvals.pop();
      copy.proposal.contract_proof = JSON.stringify(proof);
      r.proposal_hash = commitment("proposal", copy.proposal);
    },
  ]) assert.equal((await altered(input, mutate)).action, "contest");
  const next_intent = graph("next");
  await attest(ledger, a, review, { ...options("confirm"), next_intent });
  const linked = await reviewPhase(await read(tx));
  assert.equal(linked.next_intent, next_intent);
  assert.equal(linked.action, "none");
  assert.equal((await ledger.account(b.id)).available, "20");
});

test("#32569 escrow: verify exact holding account and historical reservation before a partial release", async t => {
  const { a, b, owner, ledger, unit, submit, read, altered } = await setup(t);
  const hold = { kind: "hold", hold_id: "reserved", from: a.id, to: b.id, actor: direct(a),
    custodian: "escrow", conditions: "accept", amount: "31", on_expiry: "refund", expires: Date.now() + 300_000 };
  const funding = await submit(await proposal(unit, "reserve", [hold], [a]));
  const opening = await read(funding);
  assert.equal((await reviewPhase(opening)).policy.class, "B");
  assert.equal((await reviewPhase(opening)).action, "after");
  assert.equal((await altered(opening, r => { r.outputs[1].account = a.id; })).action, "contest");
  const saved = await ledger.hold(hold.hold_id);
  const release = { kind: "release", from: a.id, to: b.id, hold_id: hold.hold_id, amount: "15",
    actor: { ...direct(owner), capability_id: "admin" }, rationale: "delivery" };
  const request = await proposal(unit, "release", [release], [owner]);
  const event = await attest(ledger, a, await reviewPhase(opening),
    { ...options("accept"), next_intent: commitment("intent", request.intent) });
  const paid = await submit(request);
  const input = await read(paid, b);
  assert.equal((await reviewPhase(input)).action, "contest");
  assert.deepEqual(input.verification.record.phases, [{ hold_id: hold.hold_id, previous: funding, after: event.hash }]);
  const holdAt = id => id === saved.hold_id && saved, lookup = id => ledger.verify(id);
  const checked = await reviewPhase({ ...input, hold: holdAt, lookup });
  assert.equal(checked.action, "after");
  assert.equal(checked.policy.class, "B");
  assert.equal((await reviewPhase({ ...input, hold: holdAt })).action, "contest");
  const badLink = await altered(input, (record, context) => {
    context.hold = holdAt;
    context.lookup = lookup;
    record.phases[0].after = graph("different-after");
  });
  assert.equal(badLink.action, "contest");
  for (const change of [{ hold_id: "unrelated" }, { beneficiary: a.id }, { owner: b.id },
    { remaining: "13" }, { custodian: a.id }]) {
    const review = await reviewPhase({ ...input, lookup, hold: () => ({ ...saved, ...change }) });
    assert.equal(review.action, "contest");
  }
});

test("#32569 C: operator freeze is contestable even on an exact match, never receiptable", async t => {
  const { owner, ledger, unit, a, submit, read } = await setup(t);
  const freeze = { kind: "freeze", from: a.id, rationale: "review",
    actor: { ...direct(owner), capability_id: "admin", admin_id: owner.id } };
  const tx = await submit(await proposal(unit, "freeze", [freeze], [owner]));
  const review = await reviewPhase(await read(tx));
  assert.equal(review.policy.class, "C");
  assert.equal(review.matches, true);
  assert.equal(review.action, "contest");
  assert.throws(() => phaseMessage(review, options("no-after")));
  await attest(ledger, a, review, { ...options("request-review"), rationale: "review-freeze" });
  assert.equal((await reviewPhase(await read(tx))).action, "none");
  assert.equal((await ledger.account(a.id)).frozen_by, tx);
});

test("#32569 delegated spend rechecks grant lineage, the signed payer and exact nonzero fees", async t => {
  const { a, b: app, owner, actor, unit, submit, read, altered } = await setup(t);
  const policy = { ...actor.policy, apps: { [app.id]: owner.id }, fees: { bps: 500, flat: "2" } };
  actor.env.LEDGER_UNITS[unit] = policy;
  const grant = { id: "charge", issuer: a.id, delegate: app.id, unit, kinds: ["charge"], path: ["game"],
    parent: null, per_tx: "20", total: "30", valid_until: Date.now() + 300_000, depth: 0 };
  const chain = [{ grant, signature: await sign(a.key, "grant", grant) }];
  const op = { kind: "charge", from: a.id, to: app.id, path: ["game"], amount: "20", fee: "3",
    actor: { mode: "delegated", signer: app.id, principal: a.id, capability_id: grant.id,
      chain_hash: commitment("chain", chain) } };
  const tx = await submit(await proposal(unit, "charge", [op], [app], { chains: [chain] }));
  const input = { ...await read(tx), policy };
  assert.equal((await reviewPhase(input)).action, "after");
  assert.equal((await altered(input, record => {
    record.outputs[1].amount = "19";
    record.outputs[2].amount = "1";
  })).action, "contest");
  assert.equal((await reviewPhase({ ...input, policy: { ...policy, revoked_grants: [grant.id] } })).action, "contest");
  input.proposal.chains[0][0].grant.total = "200";
  assert.equal((await reviewPhase(input)).action, "contest");
});
