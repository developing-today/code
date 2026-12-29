import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { receiptPolicy } from "../src/payments/evidence.mjs";
import { createRecording, recordingObject, verifyRecording } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "platform-pending", amount = "9007199254740993";
const purchase_id = commitment("purchase", "public"), policy_id = commitment("policy", "terms");
const exchange_id = commitment("exchange", "swap"), entitlement_id = commitment("entitlement", "item");
const direct = key => ({ mode: "direct", principal: key.id, signer: key.id });

async function fixture() {
  const [operator, buyer, app, authority] = await Promise.all(Array.from({ length: 4 }, signer));
  const at = Date.now();
  const admin = { ...direct(operator), capability_id: "admin", admin_id: "operator" };
  const issue = { kind: "purchase-issuance", actor: direct(operator), from: "issuance", to: buyer.id,
    amount, purchase_id, policy_id, method: "steam", provider_reference: "secret-rail-reference",
    payment_method: "private-confirmation", device: "private-device" };
  const grant = { issuer: buyer.id, delegate: app.id, unit, kinds: ["charge"], path: ["shop"],
    parent: null, id: "charge", per_tx: amount, total: amount, valid_until: at + 60_000 };
  const chain = [{ grant, signature: await sign(buyer.key, "grant", grant) }];
  const charge = { kind: "charge", from: buyer.id, to: app.id, amount, path: ["shop"], entitlement_id,
    actor: { mode: "delegated", signer: app.id, principal: buyer.id, capability_id: grant.id,
      chain_hash: commitment("chain", chain) } };
  const conversion = { kind: "conversion", from: buyer.id, to: "revoked", amount, purchase_id, exchange_id,
    target_unit: "platform", actor: direct(buyer) };
  const revoke = { kind: "revocation", from: app.id, to: "revoked", amount, purchase_id, actor: admin };

  // Build independent signed evidence, including the original authority
  // result, settlement event and graph-addressed checkpoint.
  async function record(op, posted = op.amount) {
    const who = [operator, buyer, app].find(key => key.id === op.actor.signer);
    const request = await proposal(unit, "private-nonce", [op], [who],
      { chains: op.kind === "charge" ? [chain] : [] });
    const { intent } = request;
    const intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit, caller: intent.caller, nonce: intent.idempotency_key,
      intentHash: intent_hash });
    const outputs = [op.from, op.to].map((account, i) => ({
      account, kind: op.kind, balance: "available", amount: i ? posted : "-" + posted,
    }));
    if (op.kind === "charge") outputs.push({ account: "fees", kind: "fee", balance: "available", amount: "0" });
    const common = { authority: authority.id, unit, at };
    const receipt = receiptPolicy([op], at, {});
    const result = { ...common, tx_id, intent_hash, submission_id: intent.submission_id, status: "settled",
      reason: null, outputs, receipt, proposal_hash: commitment("proposal", request) };
    const signature = await sign(authority.key, "outputs", result);
    const tx = { ...result, signature, ops: [op] };
    const event = { ...common, tx_id, seq: 3, state: "settled", previous: commitment("entry", "authorized"),
      detail: { result_hash: commitment("result", { record: result, signature }) } };
    const settlement = { record: event, signature: await sign(authority.key, "event", event) };
    settlement.hash = commitment("entry", settlement);
    const anchor = { ...common, operator: operator.id, count: 3, tip: settlement.hash };
    const checkpoint = { record: anchor, signature: await sign(authority.key, "checkpoint", anchor) };
    const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
    const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
      hash: digest(bytes), size: bytes.length, sources: [] });
    checkpoint.binding = { target, name: "u-" + operator.id + "/ledger/" +
      commitment("unit", unit).split(".").at(-1) + "/3", namespaceId: commitment("namespace", operator.id),
      claimId: commitment("claim", operator.id) };
    const inputs = { tx, proposal: request, settlement, checkpoint, secret: authority.key };
    const signed = await createRecording(inputs);
    const graph = recordingObject(signed);
    async function verify(object = graph) {
      return verifyRecording(object, { unit, tx_id, operator: operator.id, authority: authority.id,
        resolve: async name => name === checkpoint.binding.name ? checkpoint : null,
        lookup: async () => ({ record: result, signature, digest: commitment("outputs", result),
          recording: object.id, policy: receipt, contests: [], appeals: [],
          receipts: receipt.parties.map(account => ({ account, contested: false, evidence: null,
            state: receipt.class === "C" ? "not-expected" : "pending" })) }) });
    }
    assert.deepEqual(recordingObject(await createRecording(inputs)), graph);
    return { signed, graph, leg: signed.record.legs[0], verify };
  }
  return { authority, buyer, issue, conversion, revoke, charge, record };
}

test("#32556 public issuance and exchange replay link only the purchase, method and signed policy", async () => {
  const { issue, conversion, buyer, record } = await fixture();
  const sale = await record(issue);
  assert.deepEqual(sale.leg, { kind: "purchase-issuance", actor: issue.actor, from: "issuance", to: buyer.id,
    amount, purchase_id, method: "steam", policy_id });
  assert.doesNotMatch(new TextDecoder().decode(sale.graph.bytes),
    /secret-rail-reference|private-confirmation|private-device|private-nonce|provider_reference|payment_method|lot/);
  assert.equal((await sale.verify()).verified, true);
  const exchange = await record({ ...conversion, issuance: sale.graph.id });
  assert.deepEqual(exchange.leg, { ...conversion, issuance: sale.graph.id });
  assert.equal((await exchange.verify()).verified, true);
  assert.equal(exchange.signed.record.unit, unit);
  assert.equal(exchange.leg.target_unit, "platform");
  assert.equal(exchange.leg.to, "revoked");
});

test("#32556 a charge and its clawback retain the entitlement, including a separate fee-only revocation", async () => {
  const { issue, revoke, charge, record } = await fixture();
  const issuance = (await record(issue)).graph.id;
  const spend = await record(charge);
  assert.equal(spend.leg.entitlement_id, entitlement_id);
  assert.equal((await spend.verify()).verified, true);
  const freeze_id = commitment("transaction", "freeze");
  const lost = await record({ ...revoke, issuance, entitlement_id, freeze_id });
  assert.equal(lost.leg.purchase_id, purchase_id);
  assert.equal(lost.leg.issuance, issuance);
  assert.equal(lost.leg.freeze_id, freeze_id);
  assert.equal(lost.leg.entitlement_id, entitlement_id);
  assert.equal((await lost.verify()).verified, true);
  const fee = await record({ ...revoke, issuance, from: "fees", amount: "1" });
  assert.deepEqual(fee.signed.record.policy, { class: "C", parties: [], deadline: null });
  assert.equal(fee.leg.issuance, issuance);
  assert.equal(fee.leg.actor.capability_id, "admin");
  const report = await fee.verify();
  assert.equal(report.verified, true, JSON.stringify(report));
  assert.deepEqual(report.counts, { signed: 0, expected: 0 });
});

test("#32556 malformed or incomplete provenance and unauthorized fee-only records fail closed", async () => {
  const { issue, conversion, revoke, charge, record, buyer, authority } = await fixture();
  const original = await record(issue);
  const issuance = original.graph.id;
  const fee = { ...revoke, issuance, from: "fees", amount: "1" };
  const { method, policy_id: ignored, ...oldIssue } = issue;
  for (const invalid of [oldIssue, { ...issue, method: "provider/reference" },
    { ...issue, policy_id: "private-policy" }, { ...issue, method: "constructor" },
    conversion, { ...conversion, issuance: "not-a-graph-id" }, { ...conversion, issuance, target_unit: unit },
    { ...conversion, issuance, to: buyer.id }, { ...charge, entitlement_id: "private" },
    revoke, { ...fee, actor: { ...direct(buyer), capability_id: "admin" } },
    { ...fee, entitlement_id }, { ...fee, freeze_id: issuance }])
    await assert.rejects(record(invalid), /Inconsistent transfer evidence/);
  await assert.rejects(record(issue, "1"), /Inconsistent transfer evidence/);
  await assert.rejects(record(charge, "1"), /Inconsistent transfer evidence/);
  // A re-signed legacy shape still cannot discard links from a current
  // authority result that committed the receipt policy.
  const altered = structuredClone(original.signed.record);
  delete altered.legs[0].method;
  delete altered.legs[0].policy_id;
  const disguised = recordingObject({ record: altered, signature: await sign(authority.key, "recording", altered) });
  assert.equal((await original.verify(disguised)).verified, false);
});
