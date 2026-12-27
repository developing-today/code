import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { createRecording, recordingObject, verifyRecording } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const unit = "platform", nonce = "private-bundle-nonce";
const direct = id => ({ mode: "direct", principal: id, signer: id });
const utf8 = new TextEncoder();

// Independent witnesses for the ordered proposal, the authority's result,
// the signed settlement and its operator-namespace checkpoint. Negative
// vectors can deliberately sign inconsistent results at any one layer.
async function fixture() {
  const [operator, authority, a, b, c] = await Promise.all(Array.from({ length: 5 }, signer));
  const part = (from, to) => ({ from: from.id, to: to.id, actor: direct(from.id), contingent: "all" });
  const object = (from, to, label) => {
    const bytes = utf8.encode("private-payload-" + label);
    const hash = digest(bytes);
    const object = descriptor({ kind: "file", format: "text", label, size: bytes.length, hash, sources: [] });
    return { kind: "object-transfer", ...part(from, to), object, hash,
      provenance: commitment("ownership", { owner: from.id, object }) };
  };
  const first = object(a, b, "one"), second = object(b, c, "two");
  const cash = { kind: "transfer", ...part(c, a), fee: "2", amount: "9007199254740993" };
  const mixed = [first, cash, second];
  async function vector(ops, mutate = () => {}, excluded = null) {
    const at = Date.now();
    const parties = [...new Set(ops.flatMap(op => [op.from, op.to]))];
    const signers = [a, b, c].filter(p => parties.includes(p.id) && p.id !== excluded);
    const { intent, signatures } = await proposal(unit, nonce, ops, signers);
    const intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit, caller: intent.caller, nonce, intentHash: intent_hash });
    const common = { unit, authority: authority.id, at };
    const objects = ops.filter(op => op.kind === "object-transfer").map(({ object, hash, provenance, from, to }) =>
      ({ object, hash, provenance, from, to }));
    const outputs = ops.filter(op => op.kind === "transfer").flatMap(({ from, to, kind, amount, fee }) => [
      { kind, account: from, balance: "available", amount: "-" + amount },
      { kind, account: to, balance: "available", amount: String(BigInt(amount) - BigInt(fee)) },
      { kind: "fee", account: "fees", balance: "available", amount: fee },
    ]);
    const receipt = { class: "B", parties, deadline: at + 60_000 };
    const result = { ...common, tx_id, intent_hash, submission_id: intent.submission_id, status: "settled",
      reason: null, outputs, receipt, bundle: { id: intent_hash, objects } };
    mutate(result);
    const signature = await sign(authority.key, "outputs", result);
    const tx = { ...result, signature, ops };
    const event = { ...common, tx_id, seq: 3, state: "settled", previous: commitment("entry", "authorized"),
      detail: { result_hash: commitment("result", { record: result, signature }) } };
    const settlement = { record: event, signature: await sign(authority.key, "event", event) };
    settlement.hash = commitment("entry", settlement);
    const anchor = { ...common, operator: operator.id, count: 3, tip: settlement.hash };
    const checkpoint = { record: anchor, signature: await sign(authority.key, "checkpoint", anchor) };
    const bytes = utf8.encode(JSON.stringify(checkpoint));
    const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
      hash: digest(bytes), size: bytes.length, sources: [] });
    checkpoint.binding = { target, name: "u-" + operator.id + "/ledger/" +
      commitment("unit", unit).split(".").at(-1) + "/3", namespaceId: commitment("namespace", operator.id),
      claimId: commitment("claim", operator.id) };
    const inputs = { tx, proposal: { intent, signatures }, settlement, checkpoint, secret: authority.key };
    const signed = await createRecording(inputs);
    async function verify(record = signed.record) {
      // Even a newly signed graph object must match the original output set.
      const graph = recordingObject({ record, signature: await sign(authority.key, "recording", record) });
      return verifyRecording(graph, { unit, tx_id, operator: operator.id, authority: authority.id,
        resolve: name => name === checkpoint.binding.name ? checkpoint : null,
        lookup: () => ({ record: result, signature, digest: commitment("outputs", result),
          recording: graph.id, policy: receipt, contests: [], appeals: [],
          receipts: parties.map(account => ({ account, contested: false, evidence: null, state: "pending" })) }) });
    }
    return { inputs, signed, record: signed.record, verify };
  }
  return { first, second, cash, mixed, vector, operator };
}

test("#32564 oracle: one Class B recording preserves barter, mixed and cash-only order and exact fees", async () => {
  const { first, second, cash, mixed, vector } = await fixture();
  for (const ops of [[first, second], mixed, [cash], [{ ...cash, fee: "0" }], [{ ...cash, fee: cash.amount }]]) {
    const { inputs, signed, record, verify } = await vector(ops);
    assert.deepEqual(record.legs, ops.map(op => ({ ...op, recipient: direct(op.to) })));
    assert.equal(record.bundle.id, commitment("intent", inputs.proposal.intent));
    assert.deepEqual(record.bundle, inputs.tx.bundle);
    assert.equal(record.policy.class, "B");
    assert.deepEqual(record.postings, inputs.tx.outputs);
    assert.deepEqual(recordingObject(await createRecording(inputs)), recordingObject(signed));
    assert.doesNotMatch(JSON.stringify(record), /private-payload|private-bundle-nonce|submission_id|valid_until/);
    const report = await verify();
    assert.equal(report.verified, true, JSON.stringify(report));
    assert.deepEqual(report.counts, { signed: 0, expected: record.parties.length });
    assert.deepEqual(report.legs, ops.map(() => "unsigned"));
  }
  assert.deepEqual((await vector([first, second])).record.postings, []);
  assert.deepEqual((await vector(mixed)).record.postings.map(p => p.amount),
    ["-9007199254740993", "9007199254740991", "2"]);
});

test("#32564 oracle: the projection requires all parties and the exact atomic part schema", async () => {
  const { first, second, cash, vector } = await fixture();
  await assert.rejects(vector([first], undefined, first.to));
  const { contingent, ...unlinked } = first;
  for (const ops of [[unlinked], [first, first], [first, { ...cash, contingent: "some" }],
    [{ ...first, amount: "1" }], [{ ...first, hash: "invalid" }], [{ ...first, provenance: "private" }],
    [{ ...first, object: "label" }], [first, { ...cash, fee: "9007199254740994" }],
    [{ ...first, actor: second.actor }], [{ ...first, provider_reference: "secret" }]])
    await assert.rejects(vector(ops));
});

test("#32564 oracle: signed output manifests and balanced cash postings cannot contradict the parties", async () => {
  const { first, second, mixed, vector } = await fixture();
  for (const mutate of [
    result => { delete result.bundle; },
    result => { result.bundle.id = first.hash; },
    result => { result.bundle.objects.reverse(); },
    result => { result.bundle.objects[0].from = second.from; },
    result => { result.bundle.objects[0].hash = second.hash; },
    result => { result.bundle.objects[0].provenance = second.provenance; },
    result => { result.bundle.objects[0].private = "secret"; },
    result => { result.receipt.class = "A"; },
    result => { result.outputs[1].account = second.from; },
    result => { result.outputs[1].amount = "9007199254740992"; result.outputs[2].amount = "1"; },
    result => { result.outputs.reverse(); },
    result => { result.outputs = []; },
  ]) await assert.rejects(vector(mixed, mutate));
  await assert.rejects(vector([first], result => {
    result.outputs.push({ account: first.to, kind: "transfer", balance: "available", amount: "0" });
  }));
});

test("#32564 oracle: public replay compares the signed projection with independently signed outputs", async () => {
  const { first, second, mixed, vector, operator } = await fixture();
  const { inputs, record, verify } = await vector(mixed);
  for (const mutate of [
    r => { r.bundle.id = first.hash; },
    r => { r.legs[0].hash = r.bundle.objects[0].hash = second.hash; },
    r => { r.legs[0].provenance = r.bundle.objects[0].provenance = second.provenance; },
    r => { r.legs[1].contingent = "any"; },
    r => { r.legs[0].amount = "1"; },
    r => { delete r.legs[2].recipient; },
    r => { delete r.bundle; },
  ]) {
    const altered = structuredClone(record);
    mutate(altered);
    assert.equal((await verify(altered)).verified, false);
  }
  const approval = { unit, operator: operator.id, tx_id: record.tx_id, digest: record.digest, visibility: "withheld" };
  await assert.rejects(createRecording({ ...inputs, approval: { record: approval,
    signature: await sign(operator.key, "recording-visibility", approval) } }));
});
