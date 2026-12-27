import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { cycleId, cycleIntent, joinedContract, verifyContractProof } from "../src/payments/contract-proof.mjs";
import { contractGraph, contractTerms } from "../src/payments/contract-terms.mjs";
import { receiptPolicy } from "../src/payments/evidence.mjs";
import { createRecording, recordingObject, verifyRecording } from "../src/payments/recording.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { stage } from "../src/payments/stage.mjs";
import { signer } from "./payments/conformance.mjs";

const actor = id => ({ mode: "direct", signer: id, principal: id });
const at = 300, red = "red", blue = "blue";
const graph = x => commitment("join-fixture", x);

function reference(id, submissions, position = 0) {
  const action = position ? "continue" : "execute", epoch = 1 + position, attempt = 1;
  const order = commitment("contract-execution", { contract: id, epoch, index: position, attempt, action,
    submissions: submissions.map(s => commitment("contract-order", s.record)) });
  return { id, order, position, epoch, attempt, action, actors: submissions.map(s => s.record.actor), unbounded: false };
}

// Two independently armed contracts share one executor. One also
// requires a second executor, and the other imposes the earliest expiry.
async function fixture() {
  const [a, b, x, y] = await Promise.all(Array.from({ length: 4 }, signer));
  const pay = (from, to, amount, unit) => ({ kind: "transfer", actor: actor(from.id), contingent: "all",
    from: from.id, to: to.id, amount, fee: "0", ...(unit && { unit }) });
  const sets = [[x, y], [y]];
  async function arm(unit, ops, index, expires) {
    const record = contractTerms({ unit, creator: a.id, nonce: "private-" + unit, expires,
      template: { stages: [{ ops }, { ops: [pay(a, b, "6")] }] },
      threshold: sets[index].length, executors: sets[index].map(p => ({ principal: p.id, delegable: false })) });
    const signature = await sign(a.key, "contract-create", record);
    const { id } = contractGraph({ record, signature });
    const approvals = await Promise.all([a, b].map(async p => ({ signer: p.id,
      signature: await sign(p.key, "contract-arm", record) })));
    return { id, record, signature, approvals };
  }
  const armed = await Promise.all([
    arm(red, [pay(a, b, "7"), pay(b, a, "3", blue)], 0, null),
    arm(blue, [pay(b, a, "2", red), pay(a, b, "4")], 1, 600),
  ]);
  const manifest = armed.map(row => ({ contract: row.id, epoch: 1, index: 0 }));
  async function orders(join = manifest) {
    const proofs = [], refs = [], legs = [];
    for (const [index, { id, record, signature, approvals }] of armed.entries()) {
      const submissions = await Promise.all(sets[index].map(async p => {
        const command = { contract: id, epoch: 1, index: 0, actor: actor(p.id), action: "execute",
          at: 100, valid_until: record.expires, nonce: "private-executor", prior: null, ...(join && { join }) };
        return { record: command, signature: await sign(p.key, "contract-order", command) };
      }));
      proofs.push({ record, signature, approvals, submissions, prior: null });
      refs.push(reference(id, submissions));
      legs.push(...record.template.stages[0].ops.map(op => ({ ...op, unit: op.unit ?? record.unit })));
    }
    const contract = joinedContract(refs);
    const proposal = (unit, components = proofs) => ({
      intent: cycleIntent(contract, { unit: red, expires: 600 }, legs, unit),
      contract_proof: JSON.stringify({ components }),
    });
    return { proofs, refs, contract, legs, proposal };
  }
  return { orders, manifest, ...await orders() };
}

test("#32579 oracle: every currency projects the same ordered join, quorum and earliest deadline", async () => {
  const { contract, proposal, refs, proofs, legs } = await fixture();
  assert.equal(contract.id, commitment("joined-contract", refs));
  assert.equal(contract.order, commitment("joined-order", refs.map(ref => ref.order)));
  assert.deepEqual(contract.actors, refs[0].actors);
  assert.deepEqual(contract.components, refs);
  assert.ok(Object.isFrozen(contract.components[0].actors[0]));
  for (const unit of [red, blue]) {
    const input = proposal(unit);
    assert.deepEqual(input.intent.ops.map(op => op.amount), unit === red ? ["7", "2"] : ["3", "4"]);
    assert.equal(await verifyContractProof(input, contract, at, cycleId(contract)), true);
    await assert.rejects(verifyContractProof(input, contract, 600, cycleId(contract)));
    await assert.rejects(verifyContractProof(input, contract, at));
    const wrong = { ...input, intent: { ...input.intent, valid_until: 601 } };
    await assert.rejects(verifyContractProof(wrong, contract, at, cycleId(contract)));
  }
  // Even recomputing both aggregate commitments and the transaction
  // intent cannot substitute another ordering for the signed manifest.
  const reversed = joinedContract([...refs].reverse());
  const swapped = { intent: cycleIntent(reversed, { unit: blue, expires: 600 }, [...legs].reverse(), blue),
    contract_proof: JSON.stringify({ components: [...proofs].reverse() }) };
  await assert.rejects(verifyContractProof(swapped, reversed, at, cycleId(reversed)));
});

test("#32579 oracle: no missing signer, substituted frontier, unsigned member or extracted execute order", async () => {
  const { contract, proposal, proofs, refs, orders, manifest } = await fixture();
  for (const mutate of [
    ps => ps.pop(), ps => ps.push(ps[0]), ps => ps[0].submissions.pop(), ps => ps[1].approvals.pop(),
    ps => { ps[1].submissions[0].signature = "0".repeat(128); },
    ps => { ps[1].approvals[0].signature = "0".repeat(128); },
    ps => { delete ps[0].submissions[0].record.join; },
  ]) {
    const altered = structuredClone(proofs);
    mutate(altered);
    await assert.rejects(verifyContractProof(proposal(red, altered), contract, at, cycleId(contract)));
  }
  const mismatched = await orders([manifest[0], { ...manifest[1], index: 1 }]);
  await assert.rejects(verifyContractProof(mismatched.proposal(red), mismatched.contract, at, cycleId(mismatched.contract)));
  const plain = await orders(null);
  await assert.rejects(verifyContractProof(plain.proposal(red), plain.contract, at, cycleId(plain.contract)));
  for (const position of [0, 1]) {
    const standalone = source => {
      const proof = source[0];
      const component = reference(refs[0].id, proof.submissions, position);
      return verifyContractProof({ intent: cycleIntent(component, proof.record,
        proof.record.template.stages[position].ops, red), contract_proof: JSON.stringify(proof) },
      component, at, cycleId(component));
    };
    await assert.rejects(standalone(proofs));
    assert.equal(await standalone(plain.proofs), true);
  }
});

test("#32579 oracle: bounded public references reject duplicate, nested, invalid and oversized actor sets", async () => {
  const { refs } = await fixture();
  const [first, second] = refs;
  for (const invalid of [[first], [first, first], [first, { ...second, components: refs }],
    [first, { ...second, private: true }], [first, { ...second, epoch: 0 }], [first, { ...second, action: "stop" }],
    [first, { ...second, actors: [...second.actors, ...second.actors] }], new Array(2)])
    assert.throws(() => joinedContract(invalid));
  const actors = Array.from({ length: 64 }, (_, i) => actor(i.toString(16).padStart(64, "0")));
  assert.throws(() => joinedContract(Array.from({ length: 64 }, (_, i) =>
    ({ ...first, id: graph(i), order: graph("order-" + i), actors }))));
  assert.equal(joinedContract([first, { ...second, unbounded: true }]).unbounded, true);
});

test("#32579 oracle: the public graph verifies a joined settlement and rejects freshly signed false aggregates", async () => {
  const { contract, proposal } = await fixture();
  const [authority, operator] = await Promise.all([signer(), signer()]);
  const request = proposal(red), { intent } = request;
  const { ops, unit, caller, idempotency_key: nonce, submission_id } = intent;
  const intent_hash = commitment("intent", intent);
  const tx_id = commitment("transaction", { unit, caller, nonce, intentHash: intent_hash });
  const common = { authority: authority.id, unit, at };
  const receipt = receiptPolicy(ops, at, {});
  const result = { ...common, tx_id, intent_hash, submission_id, receipt, contract, cycle: cycleId(contract),
    status: "settled", reason: null, outputs: stage(ops, { account: () => ({ available: "10" }) }, at).outputs,
    bundle: { id: intent_hash, objects: [] }, proposal_hash: commitment("proposal", request) };
  const signature = await sign(authority.key, "outputs", result);
  const event = { ...common, tx_id, seq: 3, state: "settled", previous: graph("authorized"),
    detail: { result_hash: commitment("result", { record: result, signature }) } };
  const settlement = { record: event, signature: await sign(authority.key, "event", event) };
  settlement.hash = commitment("entry", settlement);
  const anchor = { ...common, operator: operator.id, count: 3, tip: settlement.hash };
  const checkpoint = { record: anchor, signature: await sign(authority.key, "checkpoint", anchor) };
  const bytes = new TextEncoder().encode(JSON.stringify(checkpoint));
  const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
    hash: digest(bytes), size: bytes.length, sources: [] });
  checkpoint.binding = { target, name: "u-" + operator.id + "/ledger/" +
    commitment("unit", unit).split(".").at(-1) + "/3", namespaceId: graph("namespace"), claimId: graph("claim") };
  const signed = await createRecording({ tx: { ...result, signature, ops }, proposal: request, settlement, checkpoint,
    secret: authority.key });
  assert.deepEqual(signed.record.contract, contract);
  assert.doesNotMatch(JSON.stringify(signed), /private-|contract_proof|submissions|approvals/);
  async function verify(input) {
    const object = recordingObject(input);
    return verifyRecording(object, { unit, tx_id, operator: operator.id, authority: authority.id,
      resolve: () => checkpoint, lookup: () => ({ record: result, signature, digest: commitment("outputs", result),
        recording: object.id, policy: receipt, contests: [], appeals: [],
        receipts: receipt.parties.map(account => ({ account, contested: false, evidence: null, state: "pending" })) }) });
  }
  const report = await verify(signed);
  assert.equal(report.verified, true, JSON.stringify(report.elements));
  for (const mutate of [
    r => { r.contract.components.reverse(); }, r => { r.contract.unbounded = true; },
    r => { r.contract.components[0].order = graph("other"); }, r => { delete r.cycle; },
    r => { r.contract.components[0].actors[0].private = true; },
  ]) {
    const record = structuredClone(signed.record);
    mutate(record);
    const invalid = await verify({ record, signature: await sign(authority.key, "recording", record) });
    assert.equal(invalid.verified, false);
    assert.equal(invalid.elements.content, "broken");
  }
});
