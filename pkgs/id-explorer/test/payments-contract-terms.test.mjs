import assert from "node:assert/strict";
import test from "node:test";
import { ContractBook, contractGraph, contractTerms, isContractOrder, unboundedWarning } from "../src/payments/contract-terms.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const actor = p => ({ mode: "direct", principal: p.id, signer: p.id });
const executor = (p, delegable = false) => ({ principal: p.id, delegable });
const leg = (from, to, amount = "5") => ({ kind: "transfer", actor: actor(from),
  from: from.id, to: to.id, contingent: "all", amount, fee: "0" });
const zero = { attempts: 0, successes: 0, conditionFailures: 0, legFailures: 0 };

async function fixture(t, customize = () => ({}), draft = false) {
  const db = catalogDb();
  t.after(() => db.close());
  const [a, b, c, x, y, z] = await Promise.all(Array.from({ length: 6 }, signer));
  const state = { at: 100, orders: [], revoked: new Set(), confirmed: false };
  const open = () => new ContractBook(db, { now: () => state.at, active: grant => !state.revoked.has(grant.id),
    confirmUnbounded: () => state.confirmed, execute: async order => {
      state.orders.push(order);
      assert.ok(isContractOrder(order) && order.current());
      assert.equal(isContractOrder({ ...order }), false);
      if (state.execute) return state.execute(order);
      return apply(order);
    } });
  const book = open();
  const raw = { unit: "coins", creator: c.id, nonce: "contract", template: { stages: [{ ops: [leg(a, b)] }] },
    executors: [executor(x)], ...customize({ a, b, c, x, y, z }) };
  const record = contractTerms(raw);
  const creation = { record, signature: await sign(c.key, "contract-create", record) };
  const { id } = contractGraph(creation);
  const arm = async (p, body = record) =>
    book.arm(id, { signer: p.id, signature: await sign(p.key, "contract-arm", body) });
  if (!draft) {
    assert.equal((await book.create(creation)).id, id);
    await arm(a);
    await arm(b);
  }
  let nonce = 0;
  const submitter = async (p, action = "execute", options = {}) => {
    const { chain, receipt = true, ...args } = options;
    const body = book.command(id, { action, actor: actor(p), nonce: "n" + ++nonce, ...args });
    const signed = { record: body, signature: await sign(p.key, "contract-order", body) };
    if (chain) signed.chain = chain;
    if (body.prior && receipt) signed.receipt = await sign(p.key, "contract-receipt", book.results(id));
    return signed;
  };
  const submit = async (...args) => book.submit(await submitter(...args));
  function apply(order, kind = null, next = null) {
    return db.transactionSync(() => order.commit({ outcome: kind ? "failed" : next ? "advanced" : "settled",
      stage: order.index, next, kind, reason: kind ? "refused" : null,
      inputs: { at: state.at, checked: ["fee", "currency"] },
      output: kind ? null : commitment("outputs", { order: order.id }) }));
  }
  return { db, book, open, a, b, c, x, y, z, state, raw, creation, record, id, arm, apply,
    submit, submitter, head: () => book.head(id), history: () => book.history(id) };
}

test("#32578 immutable creator graph, all senders and recipients approve the entire ordered template", async t => {
  const f = await fixture(t, ({ a, b }) => ({ template: { stages: [{ ops: [leg(a, b), leg(b, a)] }] } }), true);
  const { book, id, record, raw, creation, a, b, c, x, y, arm, head, submit, state, history, db } = f;
  assert.deepEqual(record.limits, { successes: 1, conditionFailures: 1, legFailures: 1, attempts: 1 });
  assert.equal(record.scope, "per-unit");
  assert.equal(record.cancel.rule, "any-executor");
  assert.equal(record.stop, "any-executor");
  assert.ok(Object.isFrozen(record.template.stages[0].ops[0].actor));
  assert.throws(() => contractTerms({ ...raw, executors: [executor(x), executor(x)] }));
  assert.throws(() => contractTerms({ ...raw, threshold: 2 }));
  assert.throws(() => contractTerms({ ...raw, exclusions: [] }));
  let invoked = false;
  assert.throws(() => contractTerms({ ...raw, get cancel() { invoked = true; return {}; } }));
  assert.equal(invoked, false);
  const reordered = structuredClone(record);
  reordered.template.stages[0].ops.reverse();
  await assert.rejects(book.create({ ...creation, record: reordered }));
  const input = structuredClone(creation);
  const pending = book.create(input);
  input.record.template.stages[0].ops[0].amount = "999";
  await pending;
  assert.deepEqual(head().terms, record);
  assert.equal(head().status, "draft");
  await assert.rejects(arm(a, reordered));
  await assert.rejects(arm(x));
  await arm(a);
  await arm(a);
  assert.equal(head().approvals.length, 1);
  assert.throws(() => book.command(id, { action: "execute", actor: actor(x), nonce: "early" }));
  await arm(b);
  for (const member of [a, b, c, x]) {
    assert.equal(book.view(id, member.id).status, "armed");
    assert.deepEqual(book.list(member.id).map(row => row.id), [id]);
  }
  assert.deepEqual(book.list(y.id), []);
  assert.throws(() => book.view(id, y.id));
  await submit(x);
  const [order] = state.orders;
  assert.equal(contractGraph(order.proof).id, id);
  for (const p of order.proof.approvals)
    assert.ok(await verifies(p.signer, p.signature, "contract-arm", order.terms));
  assert.equal(head().status, "exhausted");
  assert.deepEqual(head().counters, { ...zero, successes: 1, attempts: 1 });
  assert.equal(order.current(), false);
  assert.deepEqual(book.list(b.id), []);
  const events = history();
  assert.deepEqual(events.map(e => e.type), ["draft", "approval", "armed", "held", "settled"]);
  events.forEach((event, i) => assert.equal(event.previous, events[i - 1]?.id ?? null));
  assert.throws(() => db.sql.exec("DELETE FROM payment_contract_events"));
  db.sql.exec("UPDATE payment_contracts SET state=? WHERE id=?", JSON.stringify({ ...head(), status: "armed" }), id);
  assert.throws(head, /contract-state/);
});

test("#32578 signed quorum survives restart, counts a principal once and voids each expired or cancelled order", async t => {
  const { open, book, state, x, y, z, head, history, submitter, submit, id } =
    await fixture(t, ({ x, y, z }) => ({ threshold: 2, executors: [executor(x), executor(y), executor(z)],
      orderTtlMs: 5, expires: 150 }));
  const first = await submitter(x);
  assert.equal(first.record.valid_until, 105);
  await book.submit([first, first]);
  await submit(x);
  assert.equal(open().head(id).held.length, 1);
  state.at = 105;
  await submit(y);
  assert.equal(history().find(event => event.type === "void").detail.voided.length, 1);
  assert.equal(head().held.length, 1);
  await assert.rejects(book.submit(first));
  const cancel = await submitter(y, "cancel");
  await open().submit(cancel);
  assert.equal(head().status, "cancelled");
  assert.equal(history().at(-1).detail.voided.length, 1);
  assert.deepEqual(head().held, []);
  assert.deepEqual(head().counters, zero);
  assert.equal(state.orders.length, 0);
  assert.equal(book.list(z.id).length, 0);
});

test("#32578 default expiry follows the contract, and all-atomic execution requires each leaf quorum", async t => {
  const select = ({ a, b, x, y }) => ({
    executors: [executor(x), executor(y)], expires: 105, template: { mode: "all-atomic", stages: [
      { ops: [leg(a, b)], executors: [x.id], threshold: 1 }, { ops: [leg(b, a)], executors: [y.id], threshold: 1 },
    ] },
  });
  const f = await fixture(t, select);
  await f.submit(f.x);
  assert.equal(f.head().held[0].signed.record.valid_until, 105);
  assert.deepEqual(f.head().counters, zero);
  f.state.at = 105;
  assert.equal(f.head().status, "expired");
  assert.equal(f.history().at(-1).detail.voided.length, 1);
  const g = await fixture(t, select);
  await g.book.submit([await g.submitter(g.x), await g.submitter(g.y)]);
  assert.equal(g.head().counters.attempts, 1);
  assert.equal(g.state.orders[0].proof.submissions.length, 2);
});

test("#32578 an execution cancellation wins over an outstanding prepare, leaving no phantom attempt", async t => {
  const { state, submit, x, head, apply } = await fixture(t);
  state.execute = async order => {
    await submit(x, "cancel");
    assert.equal(order.current(), false);
    assert.throws(() => apply(order), /stale-contract-order/);
  };
  await submit(x);
  assert.equal(head().status, "cancelled");
  assert.deepEqual(head().counters, zero);
});

test("#32578 each failure kind has its own bound, the evaluation journal follows the committed attempt", async t => {
  const f = await fixture(t, ({ a, b }) => ({ template: { stages: [{ ops: [leg(a, b), leg(b, a)] }] },
    limits: { conditionFailures: 2, legFailures: 2, attempts: 10 } }));
  const failure = ["condition", "leg", "condition"];
  f.state.execute = order => f.apply(order, failure.shift());
  const wrong = await f.submitter(f.x);
  wrong.record = { ...wrong.record, nonce: "tampered" };
  await assert.rejects(f.book.submit(wrong));
  assert.deepEqual(f.head().counters, zero);
  for (let i = 0; i < 3; i++) await f.submit(f.x);
  assert.deepEqual(f.head().counters, { ...zero, conditionFailures: 2, legFailures: 1, attempts: 3 });
  assert.equal(f.head().status, "exhausted");
  assert.deepEqual(f.history().filter(e => e.type === "failed").map(e => e.detail.kind), ["condition", "leg", "condition"]);
  assert.deepEqual(f.history().at(-1).detail.inputs.checked, ["fee", "currency"]);
});

test("#32578 any versus combined cancellation conditions, including an independent m-of-n cancel quorum", async t => {
  const windows = [{ kind: "window", start: 90, end: 110 }, { kind: "window", start: 105, end: 125 }];
  for (const mode of ["any", "all"]) {
    const f = await fixture(t, ({ x, y }) => ({ executors: [executor(x), executor(y)], threshold: 2,
      cancel: { rule: "m-of-n-cancel", mode, conditions: windows } }));
    await f.submit(f.x);
    await f.submit(f.x, "cancel");
    assert.equal(f.head().held.length, 2);
    if (mode === "all") {
      await assert.rejects(f.submit(f.y, "cancel"), /cancel-conditions/);
      assert.equal(f.head().held.length, 1);
      f.state.at = 105;
      await f.submit(f.x, "cancel");
    }
    await f.submit(f.y, "cancel");
    assert.equal(f.head().status, "cancelled");
    assert.deepEqual(f.head().counters, zero);
    assert.equal(f.history().at(-1).detail.inputs.length, 2);
  }
});

test("#32578 ordered contract denials and revoked delegated shares reject before counters move", async t => {
  const blocked = await fixture(t, ({ a, b }) => ({ template: { stages: [{ ops: [leg(a, b), leg(b, a)] }] },
    denials: [{ action: "combine", when: { field: "party", is: b.id } }] }));
  await assert.rejects(blocked.submit(blocked.x), /contract-denied/);
  assert.deepEqual(blocked.head().counters, zero);
  assert.equal(blocked.history().at(-1).type, "rejected");
  const f = await fixture(t, ({ x, y }) => ({ executors: [executor(x, true), executor(y)], threshold: 2 }));
  const { id, state, x, y, z, book, submit, head } = f;
  const grant = { id: "grant", issuer: x.id, delegate: z.id, parent: null,
    contract: id, start: 80, valid_until: 200, depth: 0 };
  const chain = [{ grant, signature: await sign(x.key, "grant", grant) }];
  const delegated = { mode: "delegated", principal: x.id, signer: z.id, capability_id: grant.id,
    chain_hash: commitment("chain", chain) };
  const share = await f.submitter(z, "execute", { actor: delegated, chain });
  await book.submit(share);
  state.revoked.add(grant.id);
  await submit(y);
  assert.deepEqual(head().counters, zero);
  assert.equal(head().held.length, 1);
  state.revoked.clear();
  await assert.rejects(book.submit(share), /void-submission/);
  await submit(z, "execute", { actor: delegated, chain });
  const order = state.orders[0];
  assert.deepEqual(order.actors[1], delegated);
  assert.deepEqual(order.proof.submissions[1].chain, chain);
  assert.equal(head().counters.successes, 1);
});

test("#32578 restart after preparation failure retries the same authenticated order exactly once", async t => {
  const { state, submit, x, head, id, open, apply } = await fixture(t);
  state.execute = () => { throw Error("simulated crash"); };
  await assert.rejects(submit(x), /simulated crash/);
  assert.deepEqual(head().counters, zero);
  assert.equal(head().held.length, 1);
  delete state.execute;
  await open().retry(id);
  assert.equal(state.orders[0].id, state.orders[1].id);
  assert.throws(() => apply(state.orders[0]), /stale-contract-order/);
  assert.equal(head().counters.successes, 1);
});

test("#32578 unbounded templates require a distinct signed warning and host confirmation", async t => {
  const limits = { attempts: null, successes: null, conditionFailures: null, legFailures: null };
  const { state, record, creation, c, id, book, a, b, x, arm, submit } =
    await fixture(t, () => ({ limits, unbounded: true }), true);
  assert.throws(() => contractTerms({ ...record, unbounded: false }), /unbounded-flag/);
  await assert.rejects(book.create(creation), /unbounded-confirmation/);
  const confirmation = await sign(c.key, "contract-unbounded", { contract: id, warning: unboundedWarning });
  await assert.rejects(book.create({ ...creation, confirmation }), /unbounded-confirmation/);
  state.confirmed = true;
  await book.create({ ...creation, confirmation });
  await arm(a);
  await arm(b);
  await submit(x);
  await submit(x);
  assert.equal(book.list(a.id)[0].unbounded, true);
  assert.equal(book.view(id, b.id).counters.successes, 2);
});

test("#32578 receipt-gated resume carries the exact signed partial output set through automatic continuation", async t => {
  const f = await fixture(t, ({ a, b }) => ({ limits: { attempts: 3 }, template: {
    stages: [{ ops: [leg(a, b)] }, { ops: [leg(b, a)] }, { ops: [leg(a, b)] }] },
    denials: [{ action: "resume", when: { not: { field: "receipt", is: a.id } } }] }));
  const { state, book, id, x, submit, apply, a, head } = f;
  state.execute = order => apply(order, null, order.index + 1);
  await submit(x);
  await submit(x, "stop");
  const result = book.results(id);
  assert.equal(result.outputs.length, 1);
  await assert.rejects(submit(x, "resume", { receipt: false }), /contract-receipt/);
  await assert.rejects(submit(x, "resume"), /contract-denied/);
  assert.equal(head().counters.attempts, 1);
  await book.acknowledge(id, { signer: a.id, signature: await sign(a.key, "contract-receipt", result) });
  await submit(x, "resume");
  const last = book.continue(id);
  assert.equal(last.index, 2);
  assert.deepEqual(last.proof.prior, result);
  assert.equal(last.proof.submissions[0].record.prior, commitment("contract-receipt", result));
  assert.ok(await verifies(x.id, last.proof.submissions[0].receipt, "contract-receipt", last.proof.prior));
  apply(last);
  assert.deepEqual(head().counters, { ...zero, attempts: 2, successes: 1 });
});
