import assert from "node:assert/strict";
import test from "node:test";
import { commitment, sign, verifyParties, walkGrant } from "../src/payments/signing.mjs";
import { emptyAccount, stage } from "../src/payments/stage.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const buyer = "a".repeat(64), seller = "b".repeat(64);
const saleId = commitment("transaction", "sale"), freezeId = commitment("transaction", "freeze");
const actor = { mode: "direct", admin_id: "admin-42", capability_id: "instrument-7" };
const freeze = { kind: "freeze", actor, from: seller, rationale: "review" };
const revoke = { kind: "revocation", actor, from: seller, to: "revoked", amount: "5" };
const undo = { kind: "reversal", actor, from: seller, to: buyer, amount: "10",
  reversal_of: saleId, rationale: "fraud" };
const pay = { kind: "transfer", from: buyer, to: seller, amount: "10" };
const view = (balances, transactions = {}) => ({
  account: id => ({ ...emptyAccount(id), available: balances[id] ?? "0" }),
  transaction: id => transactions[id],
  hold: () => null,
});

test("#32537 all three instruments require the attributed, direct, live operator signature", async () => {
  const [operator, user, app] = await Promise.all([signer(), signer(), signer()]);
  const policy = { operator: operator.id, admin_id: actor.admin_id, operator_capability: actor.capability_id,
    revocation: "operator", apps: { [app.id]: user.id } };
  const signed = (op, who = operator, fields = actor) => proposal("unit", "key",
    [{ ...op, actor: { signer: who.id, principal: who.id, ...fields } }], [who]);
  for (const op of [freeze, undo, revoke]) {
    const valid = await signed(op);
    assert.equal((await verifyParties(valid, policy, 0)).size, 0);
    const deny = (request, overrides = {}) => assert.rejects(verifyParties(request, { ...policy, ...overrides }, 0),
      /operator-only|bad-signature/);
    await deny(valid, { revoked_grants: [actor.capability_id] });
    await deny(valid, { disabled_keys: [operator.id] });
    await deny(await signed(op, user));
    await deny(await signed(op, app, { ...actor, mode: "app-self" }));
    await deny(await signed(op, app, { ...actor, mode: "delegated", principal: operator.id }));
    await deny(await signed(op, operator, { mode: "direct", capability_id: actor.capability_id }));
    await deny(await signed(op, operator, { mode: "direct", admin_id: actor.admin_id }));
    await deny(await signed(op, operator, { ...actor, admin_id: "another" }));
    await deny(await signed(op, operator, { ...actor, capability_id: "another" }));
    await deny(await signed({ ...op, rationale: "raw private reason" }));
    const { rationale, ...bare } = op;
    if (op !== revoke) await deny(await signed(bare));
    valid.intent.ops[0].actor.admin_id = "forged";
    await assert.rejects(verifyParties(valid, policy, 0), /bad-signature/);
  }
  await assert.rejects(verifyParties(await signed({ ...freeze, amount: "1" }), policy, 0), /unknown-field/);
  await assert.rejects(verifyParties(await signed(revoke), { ...policy, revocation: null }, 0),
    /revocation-disabled/);
  await verifyParties(await signed({ ...revoke, rationale: "review" }), policy, 0);
});

test("#32537 freeze takes effect in order, allows incoming credits and preserves already held funds", () => {
  const state = view({ [seller]: "8", [buyer]: "20" });
  const hold = { kind: "hold", hold_id: "order", from: seller, to: buyer, amount: "3", expires: 10,
    conditions: "order", on_expiry: "refund" };
  const run = ops => stage(ops, state, 1, undefined, freezeId);
  for (const debit of [hold, ...["transfer", "charge", "grant"].map(kind =>
    ({ kind, from: seller, to: buyer, amount: "1" }))]) {
    assert.throws(() => run([pay, freeze, debit]), /frozen/);
    assert.deepEqual(state.account(seller), { ...emptyAccount(seller), available: "8" });
  }
  assert.throws(() => run([freeze, freeze]), /already-frozen/);
  assert.throws(() => run([{ ...freeze, from: "fees" }]), /bad-freeze/);
  const result = run([hold, freeze, pay]);
  assert.deepEqual(result.accounts.get(seller),
    { ...emptyAccount(seller), available: "15", held: "3", frozen_by: freezeId });
  assert.deepEqual(result.instruments, [{ kind: "freeze", from: seller, rationale: "review",
    admin_id: actor.admin_id, capability_id: actor.capability_id }]);
  const refund = run([hold, freeze, { kind: "refund", from: seller, to: seller, amount: "3", hold_id: "order" }]);
  assert.equal(refund.accounts.get(seller).available, "8");
  assert.equal(refund.accounts.get(seller).held, "0");
  const release = run([hold, freeze, { kind: "release", from: seller, to: buyer, amount: "3", hold_id: "order" }]);
  assert.equal(release.accounts.get(buyer).available, "23");
  assert.equal(release.accounts.get(seller).held, "0");
  assert.throws(() => run([hold, { ...revoke, amount: "6" }]), /insufficient-funds/);
});

test("#32537 revocation credits only the unit sink and links to the exact preceding freeze", () => {
  const state = view({ [seller]: "10" });
  const partial = stage([revoke], state, 0);
  assert.equal(partial.accounts.get("revoked").available, "5");
  assert.equal(partial.accounts.get(seller).available, "5");
  assert.equal(Object.hasOwn(partial.instruments[0], "rationale"), false);
  assert.throws(() => stage([{ ...revoke, to: buyer }], state, 0), /bad-revocation/);
  const linked = { ...revoke, freeze_id: freezeId };
  assert.throws(() => stage([linked], state, 0), /bad-freeze-link/);
  assert.throws(() => stage([freeze, linked], state, 0, undefined, freezeId), /bad-freeze-link/);
  const prior = stage([freeze], state, 0, undefined, freezeId);
  assert.deepEqual(prior.outputs, []);
  const record = { tx_id: freezeId, status: "settled", instruments: prior.instruments };
  const frozen = { account: id => prior.accounts.get(id) ?? state.account(id), transaction: () => record };
  assert.throws(() => stage([revoke], frozen, 1), /bad-freeze-link/);
  assert.throws(() => stage([{ ...linked, freeze_id: saleId }], frozen, 1), /bad-freeze-link/);
  for (const bad of [{ status: "failed" }, { instruments: [{ kind: "freeze", from: buyer }] }])
    assert.throws(() => stage([linked], { ...frozen, transaction: () => ({ ...record, ...bad }) }, 1),
      /bad-freeze-link/);
  assert.throws(() => stage([linked, linked, linked], frozen, 1), /insufficient-funds/);
  assert.equal(frozen.account(seller).available, "10");
  const all = stage([linked, linked], frozen, 1);
  assert.equal(all.accounts.get("revoked").available, "10");
  assert.equal(all.accounts.get(seller).available, "0");
  assert.equal(all.accounts.get(seller).frozen_by, freezeId);
  assert.equal(all.instruments[1].freeze_id, freezeId);
  assert.equal(all.outputs.reduce((n, line) => n + BigInt(line.amount), 0n), 0n);
});

test("#32537 compensation undoes the exact signed split or records one obligation without movement", () => {
  const sale = { ...pay, fee: "2" };
  const charged = stage([sale], view({ [buyer]: "10" }), 0, { bps: 1000, flat: "1" });
  const original = { tx_id: saleId, status: "settled", ops: [sale], outputs: charged.outputs };
  const after = (available, fees = "2") => view({ [seller]: available, fees }, { [saleId]: original });
  const result = stage([undo], after("8"), 1);
  assert.equal(result.accounts.get(buyer).available, "10");
  assert.equal(result.accounts.get(seller).available, "0");
  assert.equal(result.accounts.get("fees").available, "0");
  assert.deepEqual(result.obligations, []);
  assert.equal(result.instruments[0].reversal_of, saleId);
  for (const state of [after("7"), after("8", "1"), {
    ...after("8"), account: id => ({ ...after("8").account(id), ...(id === seller && { frozen_by: freezeId }) }),
  }]) {
    const owed = stage([undo], state, 1);
    assert.deepEqual(owed.outputs, []);
    assert.equal(owed.accounts.size, 0);
    assert.deepEqual(owed.obligations, [{ from: seller, to: buyer, amount: "10", reversal_of: saleId,
      reason: "unreachable" }]);
    assert.deepEqual([...owed.reversed], [saleId]);
    assert.throws(() => stage([undo, undo], state, 1), /bad-reversal/);
  }
  for (const invalid of [{ reversed_by: "other" }, { status: "failed" }, { outputs: [] },
    { outputs: [...original.outputs].reverse() }])
    assert.throws(() => stage([undo], view({}, { [saleId]: { ...original, ...invalid } }), 1), /bad-reversal/);
  assert.throws(() => stage([{ ...undo, amount: "9" }], after("8"), 1), /bad-reversal/);
});

test("#32537 caller access chains attenuate separately from monetary grants", async () => {
  const [user, delegate, library] = await Promise.all([signer(), signer(), signer()]);
  const signed = async (who, grant) => ({ grant, signature: await sign(who.key, "grant", grant) });
  const links = async (rootFields = {}, childFields = {}) => {
    const root = { issuer: user.id, delegate: delegate.id, id: "root", parent: null, unit: "unit",
      path: ["payments"], kinds: ["account", "submit"], valid_until: 500, depth: 1, ...rootFields };
    const child = { issuer: delegate.id, delegate: library.id, id: "leaf", parent: commitment("grant", root),
      unit: "unit", path: ["payments"], kinds: ["account"], valid_until: 400, depth: 0, ...childFields };
    return [await signed(user, root), await signed(delegate, child)];
  };
  const check = (chain, kind = "account", policy = {}) => walkGrant({
    signer: library.id, capability_id: "leaf", chain_hash: commitment("chain", chain),
  }, chain, user.id, { kind, path: ["payments"] }, { unit: "unit" }, policy, 1, null);
  const chain = await links();
  await check(chain);
  await assert.rejects(check(chain, "submit"), /bad-grant/);
  await assert.rejects(check(chain, "charge"), /bad-grant-scope/);
  await assert.rejects(check(chain, "account", { revoked_grants: ["root"] }), /bad-grant/);
  await assert.rejects(check(await links({ total: "1" })), /bad-grant/);
  await assert.rejects(check(await links({}, { per_tx: "1" })), /bad-grant/);
  await assert.rejects(check(await links({}, { valid_until: 501 })), /grant-widened/);
  await assert.rejects(check(await links({}, { path: [] })), /grant-widened/);
});
