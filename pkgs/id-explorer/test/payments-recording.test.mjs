import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { createRecording, recordingObject, verifyRecording } from "../src/payments/recording.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "platform", amount = "710332255188";
const direct = key => ({ signer: key.id, principal: key.id, mode: "direct" });

async function fixture(t, fees) {
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  const [operator, authority, buyer, seller, app] = await Promise.all(Array.from({ length: 5 }, signer));
  const policy = { issuer: operator.id, operator: operator.id, authority: authority.id,
    operator_capability: "admin-1", revocation: "operator", apps: { [app.id]: operator.id }, receipt_ms: 60_000,
    ...(fees && { fees }) };
  ctx.id = unit;
  ctx.storage.getAlarm = async () => 1;
  const env = {
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)), LEDGER_UNITS: { [unit]: policy },
    LEDGER: { idFromName: id => id, get: () => ({ fetch: (url, init) => actor.fetch(new Request(url, init)) }) },
  };
  const actor = new CurrencyLedger(ctx, env);
  const ledger = cloudflareLedger(env, unit);
  async function issue(to, nonce) {
    return ledger.submit(await proposal(unit, nonce, [
      { kind: "issuance", actor: direct(operator), from: "issuance", to: to.id, amount },
    ], [operator]));
  }
  await issue(buyer, "fund");
  const purchase = await proposal(unit, "private-nonce", [{
    kind: "transfer", from: buyer.id, to: seller.id, actor: direct(buyer), amount,
  }], [buyer, seller], { submission_id: "internal-registration" });

  async function prepare(intent = purchase) {
    const tx = await ledger.submit(intent);
    assert.equal(tx.status, "settled", tx.reason);
    const settlement = (await ledger.log(0, 100)).find(event =>
      event.record.tx_id === tx.tx_id && event.record.state === "settled");
    const checkpoint = await actor.record("checkpoint", { ...actor.tip(), at: Date.now(), operator: operator.id,
      issuance: actor.account("issuance").available, revoked: actor.account("revoked").available,
      escrow: actor.account("escrow").held, previous: null });
    const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
    const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
      hash: digest(bytes), size: bytes.length, sources: [] });
    const path = "ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + checkpoint.record.count;
    checkpoint.binding = { target, name: "u-" + operator.id + "/" + path,
      namespaceId: commitment("namespace", operator.id), claimId: commitment("claim", operator.id) };
    const inputs = { tx, proposal: intent, settlement, checkpoint, secret: authority.key };
    const signed = await createRecording(inputs);
    const object = recordingObject(signed);
    const lookup = async (currency, id) => {
      assert.equal(currency, unit);
      assert.equal(id, tx.tx_id);
      return { ...await ledger.verify(id), recording: object.id };
    };
    const resolve = async name => name === checkpoint.binding.name ? checkpoint : null;
    const options = { unit, tx_id: tx.tx_id, operator: operator.id, authority: authority.id, lookup, resolve };
    async function proof(signer, action, nonce, fields) {
      const record = { unit, tx_id: tx.tx_id, account: signer.id, digest: signed.record.digest,
        valid_until: Date.now() + 300_000, idempotency_key: nonce, ...fields };
      return ledger[action]({ record, signature: await sign(signer.key, action, record) });
    }
    return { tx, inputs, signed, object, options, proof };
  }
  return { ledger, authority, buyer, seller, operator, app, issue, prepare };
}

test("#32538 public recordings join late signatures and contestations without changing graph bytes", async t => {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const { buyer, seller, authority, prepare } = await fixture(t);
  const { tx, signed, object, options, inputs, proof } = await prepare();
  const text = new TextDecoder().decode(object.bytes);
  assert.equal(object.file.label, "id.ledger/transfer-recording/v1");
  assert.deepEqual(object.file.sources, [inputs.checkpoint.binding.target]);
  assert.equal(signed.record.kind, "transfer-recording");
  assert.equal(signed.record.visibility, "public");
  assert.equal(signed.record.output_signature, tx.signature);
  assert.deepEqual(signed.record.legs[0].recipient, direct(seller));
  assert.deepEqual(signed.record.postings, tx.outputs);
  assert.equal(text.includes(amount), true);
  for (const token of ["internal-registration", "private-nonce", "valid_until", "payment_method"])
    assert.equal(text.includes(token), false);
  assert.ok(await verifies(authority.id, signed.signature, "recording", signed.record));
  const initial = await verifyRecording(object, options);
  assert.equal(initial.verified, true, JSON.stringify(initial));
  assert.equal(initial.countersignatures, "unsigned");
  assert.equal(initial.elements.countersignatures, "unsigned");
  assert.deepEqual(initial.receipts.map(item => item.state), ["pending", "pending"]);
  await proof(buyer, "after", "first");
  now += 60_000;
  const one = await verifyRecording(object, options);
  assert.equal(one.countersignatures, "one-signed");
  assert.deepEqual(one.receipts.map(item => item.state), ["signed", "absent"]);
  const late = await proof(seller, "after", "late");
  const both = await verifyRecording(object, options);
  assert.equal(both.countersignatures, "both-signed");
  assert.equal(both.receipts[1].late, true);
  assert.equal(both.receipts[1].event, late.hash);
  assert.equal(both.contested, false);
  await proof(buyer, "contest", "appeal", { rationale: "incorrect" });
  const current = await verifyRecording(object, options);
  assert.equal(current.verified, true);
  assert.equal(current.contested, true);
  assert.deepEqual(current.receipts.map(item => item.contested), [true, false]);
  assert.deepEqual(recordingObject(await createRecording(inputs)), object);
});

test("#32538 independently diagnose broken bytes, false trust, missing evidence and forged acknowledgments", async t => {
  const { buyer, seller, prepare, authority } = await fixture(t);
  const { tx, inputs, signed, object, options, proof } = await prepare();
  const broken = structuredClone(object);
  broken.bytes[0] ^= 1;
  assert.equal((await verifyRecording(broken, options)).elements.content, "broken");
  const tampered = structuredClone(signed);
  tampered.record.legs[0].amount = "1";
  assert.equal((await verifyRecording(recordingObject(tampered), options)).elements.authority, "broken");
  for (const field of ["operator", "authority", "unit", "tx_id"]) {
    const view = await verifyRecording(object, { ...options, [field]: seller.id });
    assert.equal(view.elements.authority, "broken");
    assert.equal(view.verified, false);
  }
  const unavailable = await verifyRecording(object, { ...options, resolve: () => null });
  assert.equal(unavailable.elements.checkpoint, "missing");
  assert.equal(unavailable.elements.outputs, "verified");
  assert.equal(unavailable.verified, false);
  for (const field of ["claimId", "target", "namespaceId", "name"]) {
    const changed = structuredClone(inputs.checkpoint);
    changed.binding[field] = commitment("other", field);
    const view = await verifyRecording(object, { ...options, resolve: () => changed });
    assert.equal(view.elements.checkpoint, "broken");
    assert.equal(view.verified, false);
  }
  const missing = await verifyRecording(object, { ...options, lookup: () => null });
  assert.equal(missing.elements.lookup, "missing");
  assert.equal(missing.elements.authority, "verified");
  await proof(buyer, "after", "first");
  const change = async mutate => {
    const current = await options.lookup(unit, tx.tx_id);
    mutate(current);
    const result = await verifyRecording(object, { ...options, lookup: () => current });
    assert.equal(result.verified, false);
    return result.elements;
  };
  assert.equal((await change(p => { p.record.outputs[0].amount = "-1"; })).outputs, "broken");
  assert.equal((await change(p => { p.recording = tx.tx_id; })).lookup, "broken");
  assert.equal((await change(p => { p.receipts[0].evidence.record.detail.signature = "a".repeat(128); }))
    .countersignatures, "broken");
  // A fresh authority signature is still not the buyer's acknowledgment.
  const replacement = await options.lookup(unit, tx.tx_id);
  const event = replacement.receipts[0].evidence;
  event.record.detail.signature = await sign(seller.key, "after", event.record.detail.record);
  event.signature = await sign(authority.key, "event", event.record);
  event.hash = commitment("entry", { record: event.record, signature: event.signature });
  const forged = await verifyRecording(object, { ...options, lookup: () => replacement });
  assert.equal(forged.elements.countersignatures, "broken");
  assert.equal(forged.elements.outputs, "verified");
  assert.equal((await change(p => { p.receipts.reverse(); p.receipts[0].account = buyer.id; }))
    .countersignatures, "missing");
  await proof(seller, "contest", "contest", { rationale: "disputed" });
  assert.equal((await change(p => { p.contests[0].record.detail.record.rationale = "edited"; })).contests, "broken");
});

test("#32538 a signed display must reconcile each gross amount and fee with the original outputs", async t => {
  const { buyer, seller, operator, authority, prepare } = await fixture(t, { bps: 1000, flat: "0" });
  const transfer = (from, to, amount, fee) =>
    ({ kind: "transfer", from: from.id, to: to.id, amount, fee, actor: direct(from) });
  const request = await proposal(unit, "split-test",
    [transfer(buyer, seller, "20", "2"), transfer(seller, operator, "10", "1")], [buyer, seller, operator]);
  const { signed, object, options, tx, proof } = await prepare(request);
  await proof(buyer, "after", "received");
  assert.equal((await verifyRecording(object, options)).verified, true);
  const current = await options.lookup(unit, tx.tx_id);
  for (const change of [
    legs => { legs[0].amount = "21"; legs[1].amount = "9"; },
    legs => { legs[0].fee = "1"; legs[1].fee = "2"; },
    legs => { delete legs[0].fee; },
    legs => { legs[1].fee = "11"; },
  ]) {
    const record = structuredClone(signed.record);
    change(record.legs);
    const altered = recordingObject({ record, signature: await sign(authority.key, "recording", record) });
    const report = await verifyRecording(altered, { ...options, lookup: () => ({ ...current, recording: altered.id }) });
    assert.equal(report.verified, false);
    assert.equal(report.elements.amounts, "broken");
    for (const field of ["authority", "lookup", "checkpoint", "outputs", "countersignatures"])
      assert.equal(report.elements[field], "verified", field);
    assert.doesNotMatch(JSON.stringify(report), /split-test|idempotency_key|submission_id/);
  }
});

test("#32538 an authority cannot project a mismatched intent, signed entry or checkpoint", async t => {
  const { prepare, seller } = await fixture(t);
  const { inputs } = await prepare();
  for (const mutate of [
    value => { value.tx.ops[0].kind = "redemption"; },
    value => { value.proposal.intent.ops[0].to = value.proposal.intent.ops[0].from; },
    value => { value.proposal.signatures.pop(); },
    value => { value.settlement.record.seq++; },
    value => { value.settlement.record.detail.result_hash = value.tx.tx_id; },
    value => { value.checkpoint.record.tip = value.tx.tx_id; },
    value => { value.secret = seller.key; },
  ]) {
    const bad = structuredClone(inputs);
    mutate(bad);
    await assert.rejects(createRecording(bad));
  }
});

test("#32538 only a specific operator approval can withhold amounts and raw outputs", async t => {
  const { operator, buyer, prepare } = await fixture(t);
  const { inputs, signed, options, tx } = await prepare();
  const record = { unit, operator: operator.id, tx_id: tx.tx_id, digest: signed.record.digest, visibility: "withheld" };
  const approve = async (key, body = record) => ({ record: body,
    signature: await sign(key.key, "recording-visibility", body) });
  await assert.rejects(createRecording({ ...inputs, approval: await approve(buyer) }));
  await assert.rejects(createRecording({ ...inputs, approval: await approve(operator, {
    ...record, tx_id: commitment("transaction", "other"),
  }) }));
  const withheld = await createRecording({ ...inputs, approval: await approve(operator) });
  const object = recordingObject(withheld);
  assert.equal(withheld.record.digest, signed.record.digest);
  assert.equal(withheld.record.output_signature, tx.signature);
  assert.equal(withheld.record.postings, null);
  assert.equal(new TextDecoder().decode(object.bytes).includes(amount), false);
  const current = await options.lookup(unit, tx.tx_id);
  current.recording = object.id;
  const verify = () => verifyRecording(object, { ...options, lookup: () => current });
  assert.equal((await verify()).elements.outputs, "broken");
  delete current.record;
  current.visibility = "withheld";
  const report = await verify();
  assert.equal(report.verified, true);
  assert.equal(report.elements.amounts, "withheld");
  assert.equal(report.elements.outputs, "withheld");
  assert.equal(report.elements.authority, "verified");
});

test("#32538 scoped actor, escrow and reversal links expose no private terms or chain details", async t => {
  const { operator, buyer, seller, app, issue, prepare } = await fixture(t);
  const hold = { kind: "hold", actor: direct(buyer), from: buyer.id, to: seller.id, amount: "3",
    hold_id: "hold-1", conditions: "do-not-publish", expires: Date.now() + 240_000, custodian: "escrow",
    on_expiry: "release" };
  const held = await prepare(await proposal(unit, "hold", [hold], [buyer]));
  assert.equal(held.signed.record.legs[0].hold_id, hold.hold_id);
  assert.equal(new TextDecoder().decode(held.object.bytes).includes(hold.conditions), false);
  const next_intent = commitment("intent", "next-phase");
  await held.proof(buyer, "after", "confirm", { next_intent });
  const confirmation = await verifyRecording(held.object, held.options);
  assert.equal(confirmation.verified, true);
  assert.equal(confirmation.receipts[0].next_intent, next_intent);

  const grant = { id: "spend", parent: null, unit, issuer: buyer.id, delegate: app.id, depth: 0,
    per_tx: "9", total: "10", valid_until: Date.now() + 180_000, kinds: ["charge"], path: ["private-shop"] };
  const chain = [{ grant, signature: await sign(buyer.key, "grant", grant) }];
  const actor = { mode: "delegated", signer: app.id, principal: buyer.id,
    capability_id: grant.id, chain_hash: commitment("chain", chain) };
  const charge = { kind: "charge", actor, from: buyer.id, to: seller.id, amount: "5", path: grant.path };
  const sale = await prepare(await proposal(unit, "charge", [charge], [app], { chains: [chain] }));
  assert.deepEqual(sale.signed.record.legs[0].actor, actor);
  assert.equal(new TextDecoder().decode(sale.object.bytes).includes("private-shop"), false);
  const lost = structuredClone(sale.inputs);
  lost.proposal.chains.length = 0;
  await assert.rejects(createRecording(lost));
  const admin = { ...direct(operator), admin_id: operator.id, capability_id: "admin-1" };
  const undo = { kind: "reversal", actor: admin, reversal_of: sale.tx.tx_id,
    from: seller.id, to: buyer.id, amount: "5", rationale: "operator-review" };
  const reversal = await prepare(await proposal(unit, "undo", [undo], [operator]));
  assert.equal(reversal.signed.record.legs[0].reversal_of, sale.tx.tx_id);
  assert.equal((await verifyRecording(sale.object, sale.options)).verified, true);
  await issue(seller, "another");
  const revoke = { kind: "revocation", actor: admin, from: seller.id, to: "revoked", amount: "3" };
  const revoked = await prepare(await proposal(unit, "revoke", [revoke], [operator]));
  const unilateral = await verifyRecording(revoked.object, revoked.options);
  assert.equal(unilateral.verified, true);
  assert.deepEqual(unilateral.receipts.map(row => row.state), ["not-expected"]);
  await revoked.proof(seller, "contest", "challenge", { rationale: "wrong-account" });
  assert.equal((await verifyRecording(revoked.object, revoked.options)).contested, true);
});

test("#32538 two acknowledgments cannot represent all parties in a three-party transaction", async t => {
  const { buyer, seller, operator, prepare } = await fixture(t);
  const transfer = (from, to) => ({ kind: "transfer", from: from.id, to: to.id, amount: "5", actor: direct(from) });
  const cycle = await proposal(unit, "ordered", [transfer(buyer, seller), transfer(seller, operator)],
    [buyer, seller, operator]);
  const { object, options, proof } = await prepare(cycle);
  await proof(buyer, "after", "buyer");
  await proof(seller, "after", "seller");
  const partial = await verifyRecording(object, options);
  assert.equal(partial.verified, true);
  assert.equal(partial.countersignatures, null);
  assert.deepEqual(partial.legs, ["both-signed", "one-signed"]);
  assert.deepEqual(partial.counts, { signed: 2, expected: 3 });
  await proof(operator, "after", "operator");
  const full = await verifyRecording(object, options);
  assert.deepEqual(full.legs, ["both-signed", "both-signed"]);
  assert.deepEqual(full.counts, { signed: 3, expected: 3 });
});

test("#32538 future purchase and exchange projections select public IDs only", async () => {
  // Signed projection vectors for reserved kinds. No new ledger operation
  // runs here or enables a purchase method, exchange desk or issuance path.
  const [operator, buyer, authority] = await Promise.all([signer(), signer(), signer()]);
  const source = "platform-provisional";
  const at = Date.now();
  const purchase_id = commitment("purchase", "public"), exchange_id = commitment("exchange", "public");
  async function vector(op) {
    const signer = op.kind === "conversion" ? buyer : operator;
    const proposalValue = await proposal(source, "vector", [op], [signer]);
    const { intent } = proposalValue;
    const intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit: source, caller: intent.caller,
      nonce: intent.idempotency_key, intentHash: intent_hash });
    const outputs = [op.from, op.to].map((id, i) => ({ account: id, kind: op.kind, balance: "available",
      amount: i ? amount : "-" + amount }));
    const common = { unit: source, authority: authority.id, at };
    const record = { ...common, tx_id, intent_hash, submission_id: intent.submission_id, status: "settled", outputs };
    const signature = await sign(authority.key, "outputs", record);
    const tx = { ...record, signature, ops: [op] };
    const entry = { ...common, tx_id, seq: 3, state: "settled", previous: commitment("entry", "authorized"),
      detail: { result_hash: commitment("result", { record, signature }) } };
    const settlement = { record: entry, signature: await sign(authority.key, "event", entry) };
    settlement.hash = commitment("entry", settlement);
    const anchor = { ...common, count: 3, tip: settlement.hash, operator: operator.id };
    const checkpoint = { record: anchor, signature: await sign(authority.key, "checkpoint", anchor) };
    const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
    const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
      hash: digest(bytes), size: bytes.length, sources: [] });
    checkpoint.binding = { target, name: "u-" + operator.id + "/ledger/" +
      commitment("unit", source).split(".").at(-1) + "/3", namespaceId: commitment("namespace", operator.id),
      claimId: commitment("claim", operator.id) };
    return createRecording({ tx, proposal: proposalValue, settlement, checkpoint, secret: authority.key });
  }
  const issue = { kind: "purchase-issuance", from: "issuance", to: buyer.id, amount, actor: direct(operator),
    purchase_id, payment_method: "private-method", provider_reference: "private-ref",
    ip: "192.0.2.1", device: "private-device" };
  const receipt = await vector(issue);
  assert.equal(receipt.record.unit, source);
  assert.equal(receipt.record.legs[0].to, buyer.id);
  assert.equal(receipt.record.legs[0].amount, amount);
  assert.equal(receipt.record.legs[0].purchase_id, purchase_id);
  assert.doesNotMatch(JSON.stringify(receipt), /private-method|private-ref|192\.0\.2\.1|private-device/);
  await assert.rejects(vector({ ...issue, purchase_id: "private-ref" }));
  const exchange = { kind: "conversion", from: buyer.id, to: operator.id, amount, actor: direct(buyer),
    exchange_id, target_unit: unit };
  const converted = await vector(exchange);
  assert.equal(converted.record.unit, source);
  assert.equal(converted.record.legs[0].exchange_id, exchange_id);
  assert.equal(converted.record.legs[0].target_unit, unit);
  assert.doesNotMatch(JSON.stringify(converted), /"lot"|"provisional"|"provisional_until"/);
  await assert.rejects(vector({ ...exchange, target_unit: source }));
});
