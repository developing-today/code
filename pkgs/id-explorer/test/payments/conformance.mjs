// Backend-independent LedgerCore contract (#32536). No storage or
// Cloudflare assumptions. A factory supplies a fresh unit per scenario.
import assert from "node:assert/strict";
import { commitment, hex, sign, verifies } from "../../src/payments/signing.mjs";

export async function signer() {
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  return { id: hex(await crypto.subtle.exportKey("raw", pair.publicKey)), key: pair.privateKey };
}

const direct = ({ id }) => ({ mode: "direct", signer: id, principal: id });
const transfer = (from, to, amount) =>
  ({ kind: "transfer", from: from.id, to: to.id, amount, actor: direct(from) });
const issue = (issuer, to, amount) =>
  ({ kind: "issuance", from: "issuance", to: to.id, amount, actor: direct(issuer) });

export async function proposal(unit, nonce, ops, signers, { chains = [], valid_until = Date.now() + 300_000,
  submission_id = "submission-" + nonce } = {}) {
  const intent = { unit, submission_id, caller: ops[0].actor.principal, idempotency_key: nonce, valid_until, ops };
  const signatures = await Promise.all(signers.map(async ({ id, key }) =>
    ({ signer: id, signature: await sign(key, "intent", intent) })));
  return { intent, signatures, chains };
}

async function validates(tx, authority) {
  const { ops, signature, reversed_by, ...record } = tx;
  assert.ok(await verifies(authority, signature, "outputs", record));
  assert.equal(record.outputs.reduce((n, output) => n + BigInt(output.amount), 0n), 0n);
}

async function link(issuer, delegate, fields) {
  const grant = { issuer: issuer.id, delegate: delegate.id, ...fields };
  return { grant, signature: await sign(issuer.key, "grant", grant) };
}

export async function conformance(t, create) {
  const [issuer, operator, alice, bob, carol, app, delegate, disabled] =
    await Promise.all(Array.from({ length: 8 }, signer));
  const config = { issuer: issuer.id, operator: operator.id, operator_capability: "operator-1",
    apps: { [app.id]: issuer.id }, revoked_grants: ["withdrawn"], disabled_keys: [disabled.id] };
  const admin = { ...direct(operator), capability_id: config.operator_capability };

  await t.test("oracle: signed, monotonic lifecycle and an immutable linked reversal", async () => {
    const { unit, ledger, authority } = await create("journal", config);
    assert.equal((await ledger.account("revoked")).available, "0");
    const funding = await proposal(unit, "fund", [issue(issuer, alice, "9007199254740993")], [issuer]);
    const first = await ledger.submit(funding);
    assert.equal(first.status, "settled");
    await validates(first, authority);
    const signed = await proposal(unit, "pay", [transfer(alice, bob, "13")], [alice, bob]);
    const [sale, ...duplicates] = await Promise.all(Array.from({ length: 5 }, () => ledger.submit(signed)));
    assert.equal(sale.status, "settled");
    await validates(sale, authority);
    for (const retry of duplicates) assert.deepEqual(retry, sale);
    assert.equal((await ledger.account(bob.id)).available, "13");
    assert.equal((await ledger.account(alice.id)).available, "9007199254740980");
    assert.deepEqual(sale.outputs.at(-1), { kind: "fee", account: "fees", balance: "available", amount: "0" });
    const undo = { kind: "reversal", actor: { ...admin, admin_id: operator.id },
      reversal_of: sale.tx_id, rationale: "operator-review",
      amount: "13", from: bob.id, to: alice.id };
    const compensation = await ledger.submit(await proposal(unit, "undo", [undo], [operator]));
    assert.equal(compensation.status, "settled");
    const original = await ledger.transaction(sale.tx_id);
    assert.deepEqual(original, { ...sale, reversed_by: compensation.tx_id });
    await validates(original, authority);
    assert.equal((await ledger.account(alice.id)).available, "9007199254740993");
    const repeat = await ledger.submit(await proposal(unit, "redo", [undo], [operator]));
    assert.equal(repeat.reason, "bad-reversal");
    const events = [...await ledger.log(0, 5), ...await ledger.log(5, 100)];
    assert.deepEqual(events.map(x => x.record.state), [
      "proposed", "authorized", "settled", "proposed", "authorized", "settled",
      "proposed", "authorized", "settled", "reversed", "proposed", "failed",
    ]);
    let previous = null;
    for (const [index, { record, hash, signature }] of events.entries()) {
      assert.equal(record.previous, previous);
      assert.equal(record.seq, index + 1);
      assert.equal(hash, commitment("entry", { record, signature }));
      assert.ok(await verifies(authority, signature, "event", record));
      previous = hash;
    }
    const checkpoint = await ledger.checkpoint();
    assert.ok(await verifies(authority, checkpoint.signature, "checkpoint", checkpoint.record));
    assert.equal(checkpoint.record.tip, previous);
    assert.equal(checkpoint.record.count, events.length);
    assert.equal(checkpoint.record.issuance, "-9007199254740993");
    assert.deepEqual(await ledger.checkpoint(), checkpoint);
  });

  await t.test("oracle: authorization failures move nothing, idempotency is scoped to the signer", async () => {
    const { unit, ledger, authority } = await create("intents", config);
    const mint = issue(issuer, alice, "40");
    const bad = await proposal(unit, "same", [mint], [issuer]);
    bad.intent.ops[0].amount = "41";
    const invalid = await ledger.submit(bad);
    assert.equal(invalid.reason, "bad-signature");
    assert.deepEqual(invalid.outputs, []);
    await validates(invalid, authority);
    assert.deepEqual(await ledger.submit(bad), invalid);
    const submit = async (nonce, ops, keys, options) => ledger.submit(await proposal(unit, nonce, ops, keys, options));
    assert.equal((await submit("same", [issue(issuer, alice, "40")], [issuer])).status, "settled");
    assert.equal((await submit("same", [issue(issuer, bob, "30")], [issuer])).reason, "idempotency-conflict");
    const pay = transfer(alice, bob, "9");
    const paid = await proposal(unit, "same", [pay], [alice, bob], { submission_id: "another" });
    const receipt = await ledger.submit(paid);
    assert.equal(receipt.status, "settled");
    const impersonation = structuredClone(paid);
    impersonation.signatures[0].signature = "0".repeat(128);
    const rejected = await ledger.submit(impersonation);
    assert.equal(rejected.reason, "bad-signature");
    assert.notEqual(rejected.tx_id, receipt.tx_id);
    assert.deepEqual(rejected.outputs, []);
    assert.deepEqual(await ledger.submit(paid), receipt);
    const offUnit = await proposal("some-other-unit", "different", [pay], [alice, bob]);
    offUnit.intent.unit = unit;
    assert.equal((await ledger.submit(offUnit)).reason, "bad-signature");
    assert.equal((await submit("blocked", [transfer(alice, disabled, "1")], [alice, disabled])).reason, "bad-signature");
    const forbidden = { ...pay, actor: { ...direct(app), principal: alice.id } };
    assert.equal((await submit("app-impersonation", [forbidden], [app, bob])).reason, "wrong-principal");
    assert.equal((await submit("late", [pay], [alice, bob], { valid_until: 1 })).reason, "expired");
    assert.equal((await submit("late", [pay], [alice, bob])).reason, "idempotency-conflict");
    assert.equal((await submit("missing", [pay], [alice])).reason, "transfer-consent");
    assert.equal((await submit("fake", [issue(bob, alice, "100")], [bob])).reason, "issuer-only");
    assert.equal((await submit("theft", [{ ...pay, from: carol.id }], [alice, bob])).reason, "wrong-principal");
    assert.equal((await submit("batch", [pay, transfer(bob, carol, "19")], [alice, bob, carol])).reason,
      "insufficient-funds");
    assert.equal((await ledger.account(alice.id)).available, "31");
    assert.equal((await ledger.account(bob.id)).available, "9");
    assert.equal((await ledger.account(carol.id)).available, "0");
    const race = await Promise.all(["r1", "r2"].map(n => submit(n, [transfer(alice, bob, "25")], [alice, bob])));
    assert.deepEqual(race.map(tx => tx.status).sort(), ["failed", "settled"]);
    assert.equal((await ledger.account(alice.id)).available, "6");
  });

  await t.test("oracle: pooled custody equals open hold remainders and released funds work in-step", async () => {
    const { unit, ledger } = await create("holds", config);
    const hold = { kind: "hold", hold_id: "h1", custodian: "escrow", from: alice.id, to: bob.id, amount: "18", actor: direct(alice),
      conditions: "terms-1", expires: Date.now() + 300_000, on_expiry: "refund" };
    const funded = await ledger.submit(await proposal(unit, "fund", [issue(issuer, alice, "20"), hold], [issuer, alice]));
    assert.equal(funded.status, "settled");
    assert.equal((await ledger.account("escrow")).held, "18");
    assert.equal((await ledger.account(alice.id)).available, "2");
    const release = { kind: "release", hold_id: "h1", from: alice.id, to: bob.id, amount: "7",
      actor: admin, rationale: "delivery" };
    const redirected = await ledger.submit(await proposal(unit, "redirect", [{ ...release, to: carol.id }], [operator]));
    assert.equal(redirected.reason, "hold-party-mismatch");
    const next = await proposal(unit, "close", [release, transfer(bob, carol, "7")], [operator, bob, carol]);
    const blocked = await ledger.submit(next);
    assert.equal(blocked.reason, "missing-phase-confirmation");
    assert.equal((await ledger.hold("h1")).remaining, "18");
    const prior = await ledger.verify(funded.tx_id);
    const confirm = { unit, tx_id: funded.tx_id, account: alice.id, digest: prior.digest,
      idempotency_key: "confirm", valid_until: Date.now() + 300_000, next_intent: commitment("intent", next.intent) };
    await ledger.after({ record: confirm, signature: await sign(alice.key, "after", confirm) });
    const closed = await ledger.submit(next);
    assert.deepEqual(await ledger.submit(next), closed);
    assert.equal(closed.status, "settled");
    assert.equal((await ledger.hold("h1")).remaining, "11");
    assert.equal((await ledger.account("escrow")).held, "11");
    const refund = { ...release, kind: "refund", amount: "11", to: alice.id };
    assert.equal((await ledger.submit(await proposal(unit, "refund", [refund], [operator]))).status, "settled");
    assert.equal((await ledger.hold("h1")).state, "closed");
    assert.equal((await ledger.account("escrow")).held, "0");
    assert.equal((await ledger.account(alice.id)).available, "13");
    assert.equal((await ledger.account(carol.id)).available, "7");
    const owned = { ...hold, hold_id: "h2", amount: "9", custodian: alice.id };
    assert.equal((await ledger.submit(await proposal(unit, "owned", [owned], [alice]))).status, "settled");
    assert.equal((await ledger.account(alice.id)).held, "9");
    assert.equal((await ledger.account(alice.id)).available, "4");
    assert.equal((await ledger.account("escrow")).held, "0");
  });

  await t.test("oracle: mixed actors, trusted chain, strict attenuation and cumulative limits", async () => {
    const { unit, ledger } = await create("delegation", config);
    const base = { unit, parent: null, path: ["shop"], valid_until: Date.now() + 300_000,
      total: "10", per_tx: "8", depth: 1, kinds: ["charge"] };
    const treasury = [await link(issuer, app, { ...base, id: "treasury", kinds: ["grant"] })];
    const root = await link(alice, delegate, { ...base, id: "spend" });
    const narrower = { ...base, parent: commitment("grant", root.grant), path: ["shop", "gear"],
      depth: 0, id: "gear", per_tx: "6" };
    const spend = [root, await link(delegate, app, narrower)];
    const op = (kind, principal, chain, amount) => ({
      kind, actor: { mode: kind === "grant" ? "app-self" : "delegated", signer: app.id, principal: principal.id,
        chain_hash: commitment("chain", chain), capability_id: chain.at(-1).grant.id },
      from: principal.id, to: bob.id, path: ["shop", "gear"], amount,
    });
    const batch = [issue(issuer, alice, "22"), issue(issuer, app, "20"),
      op("charge", alice, spend, "6"), op("grant", app, treasury, "2")];
    const accepted = await ledger.submit(await proposal(unit, "mixed", batch, [issuer, app], { chains: [spend, treasury] }));
    assert.equal(accepted.status, "settled");
    assert.equal((await ledger.account(bob.id)).available, "8");
    // A valid signature and spend grant do not make the intermediate
    // delegate an app. A rejected request must not consume the shared cap.
    const unbound = op("charge", alice, [root], "1");
    unbound.actor.signer = delegate.id;
    const denied = await ledger.submit(await proposal(unit, "unbound", [unbound], [delegate],
      { chains: [[root]] }));
    assert.equal(denied.reason, "unbound-app");
    assert.deepEqual(denied.outputs, []);
    // The last leg fails after the delegated debit has been staged. Both
    // balance and grant usage must roll back so the final charge can settle.
    const aborted = await ledger.submit(await proposal(unit, "abort",
      [op("charge", alice, spend, "2"), transfer(bob, carol, "11")],
      [app, bob, carol], { chains: [spend] }));
    assert.equal(aborted.reason, "insufficient-funds");
    assert.equal((await ledger.account(bob.id)).available, "8");
    const charge = async (n, chain, amount = "1") => ledger.submit(await proposal(unit, n,
      [op("charge", alice, chain, amount)], [app], { chains: [chain] }));
    assert.equal((await charge("cap", spend, "5")).reason, "cumulative-cap");
    const wide = [root, await link(delegate, app, { ...narrower, per_tx: "9" })];
    assert.equal((await charge("wide", wide)).reason, "grant-widened");
    const forged = [await link(bob, app, { ...base, id: "forged" })];
    assert.equal((await charge("forged", forged)).reason, "bad-grant");
    const revoked = [await link(alice, app, { ...base, id: "withdrawn" })];
    assert.equal((await charge("revoked", revoked)).reason, "bad-grant");
    assert.equal((await charge("last", spend, "4")).status, "settled");
    assert.equal((await ledger.account(bob.id)).available, "12");
  });
}
