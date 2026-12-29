import assert from "node:assert/strict";
import test from "node:test";
import { ContractBook, contractTerms, isContractOrder } from "../src/payments/contract-terms.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const actor = p => ({ mode: "direct", principal: p.id, signer: p.id });
const executor = (p, delegable = false) => ({ principal: p.id, delegable });
const leg = (a, b) => ({ kind: "transfer", from: a.id, to: b.id, actor: actor(a),
  amount: "3", fee: "0", contingent: "all" });
const block = when => [{ action: "combine", when }];

async function fixture(t) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const [a, b, x, y, z] = await Promise.all(Array.from({ length: 5 }, signer));
  let nonce = 0;
  const state = { at: 10, revoked: false, joins: [], single: [] };
  const apply = orders => storage.transactionSync(() => {
    for (const [i, order] of orders.entries()) {
      assert.ok(isContractOrder(order) && order.current());
      const next = order.index + 1 < order.terms.template.stages.length ? order.index + 1 : null;
      order.commit({ stage: order.index, outcome: next ? "advanced" : "settled", next,
        output: commitment("outputs", order.id), reason: null, kind: null, inputs: { at: state.at } });
      if (i === 0 && state.crash) throw Error("lost coordinator");
    }
  });
  const open = () => new ContractBook(storage, {
    now: () => state.at,
    active: () => !state.revoked,
    inFlight: id => state.inFlight?.(id),
    execute: order => { state.single.push(order); apply([order]); },
    join: async orders => {
      state.joins.push(orders);
      assert.ok(Object.isFrozen(orders));
      if (state.prepare) await state.prepare(orders);
      apply(orders);
    },
  });
  const book = open();
  async function create(p, options = {}) {
    const record = contractTerms({ unit: "cash", creator: a.id, template: { stages: [{ ops: [leg(a, b)] }] },
      executors: [executor(p)], nonce: "create-" + ++nonce, ...options });
    const { id } = await book.create({ record, signature: await sign(a.key, "contract-create", record) });
    for (const party of [a, b]) await book.arm(id,
      { signer: party.id, signature: await sign(party.key, "contract-arm", record) });
    return id;
  }
  async function share(id, p, join, action = "execute", delegated) {
    const record = book.command(id, { action, actor: delegated?.actor ?? actor(p), nonce: "command-" + ++nonce,
      ...(join ? { join } : {}) });
    const result = { record, signature: await sign(p.key, "contract-order", record) };
    if (delegated) result.chain = delegated.chain;
    if (["resume", "continue"].includes(record.action)) result.receipt = await sign(p.key, "contract-receipt", book.results(id));
    return result;
  }
  return { state, a, b, x, y, z, book, open, create, share };
}

test("#32579 independent quorums dispatch in manifest order exactly once after restart", async t => {
  const { book, create, share, open, x, y, z, state } = await fixture(t);
  const one = await create(x, { threshold: 2, executors: [executor(x), executor(z)] });
  const two = await create(y), join = [two, one];
  const left = await share(one, x, join);
  assert.deepEqual(left.record.join, join.map(contract => ({ contract, epoch: 1, index: 0 })));
  await book.submit(left);
  await book.submit(left);
  await book.submit(await share(two, y, join));
  await open().retry(two);
  assert.equal(state.joins.length, 0);
  assert.equal(book.head(one).held.length, 1);
  await assert.rejects(book.submit(await share(one, z)), /contract-join/);
  await open().submit(await share(one, z, join));
  assert.equal(state.joins.length, 1);
  assert.equal(state.single.length, 0);
  assert.deepEqual(state.joins[0].map(order => order.contract), join);
  assert.equal(state.joins[0][1].proof.submissions.length, 2);
  for (const id of join) {
    assert.equal(book.head(id).status, "exhausted");
    assert.equal(book.head(id).counters.attempts, 1);
  }
  await assert.rejects(book.submit(left));
});

test("#32579 mixed manifests, reordered signatures and missing membership never combine", async t => {
  const { book, create, share, x, y, state } = await fixture(t);
  const a = await create(x), b = await create(y), join = [a, b];
  for (const ids of [[a], [a, a], [b, b], [a, "bad"], Array(65).fill(a)]) await assert.rejects(share(a, x, ids));
  await assert.rejects(share(a, x, join, "cancel"));
  const first = await share(a, x, join), swapped = await share(b, y, [b, a]);
  await assert.rejects(book.submit([first, swapped]), /contract-join/);
  const tampered = structuredClone(first);
  tampered.record.join.reverse();
  await assert.rejects(book.submit(tampered), /contract-signature/);
  assert.equal(book.head(a).held.length, 0);
  await book.submit(first);
  await assert.rejects(book.submit(swapped), /contract-join/);
  assert.equal(book.head(b).held.length, 0);
  await book.submit(await share(b, y, join));
  assert.equal(state.joins.length, 1);
  assert.equal(state.single.length, 0);
});

test("#32579 denial checks peer contract, currency, union of executors and delegated restrictions", async t => {
  const { book, create, share, x, y, z, state } = await fixture(t);
  const b = await create(y, { unit: "other" });
  const when = { all: [{ field: "contract", is: b }, { field: "currency", is: "other" },
    { field: "executor", is: x.id }, { field: "executor", is: y.id }] };
  const a = await create(x, { denials: block(when) });
  await assert.rejects(book.submit([await share(a, x, [a, b]), await share(b, y, [a, b])]), /contract-denied/);
  for (const id of [a, b]) {
    assert.equal(book.head(id).counters.attempts, 0);
    assert.equal(book.head(id).held.length, 0);
    assert.equal(book.history(id).at(-1).type, "rejected");
  }
  const c = await create(x, { executors: [executor(x, true)] });
  const grant = { id: "cap", issuer: x.id, delegate: z.id, parent: null, start: 1,
    valid_until: 100, depth: 0, contract: c, deny: block(when) };
  const chain = [{ grant, signature: await sign(x.key, "grant", grant) }];
  const delegated = { chain, actor: { mode: "delegated", principal: x.id, signer: z.id,
    capability_id: grant.id, chain_hash: commitment("chain", chain) } };
  await book.submit(await share(c, z, [c, b], "execute", delegated));
  await assert.rejects(book.submit(await share(b, y, [c, b])), /contract-denied/);
  assert.equal(book.head(c).counters.attempts, 0);
  assert.deepEqual(state.joins, []);
  assert.deepEqual(state.single, []);
});

test("#32579 joining an unrelated unit never bypasses a restriction on the original multi-leg contract", async t => {
  const { a, b, x, y, create, share, book, state } = await fixture(t);
  const left = await create(x, { template: { stages: [{ ops: [leg(a, b), leg(b, a)] }] },
    denials: block({ field: "currency", is: "cash" }) });
  const right = await create(y, { unit: "other" });
  await assert.rejects(book.submit(await share(left, x)), /contract-denied/);
  const ids = [right, left];
  await assert.rejects(book.submit([await share(left, x, ids), await share(right, y, ids)]), /contract-denied/);
  assert.equal(state.joins.length + state.single.length, 0);
  for (const id of ids) {
    assert.equal(book.head(id).counters.attempts, 0);
    assert.equal(book.history(id).at(-1).detail.voided.length, 1);
  }
});

test("#32579 a cancelled or expired peer voids stale attachments and invalidates an in-flight group", async t => {
  const { book, create, share, x, y, state } = await fixture(t);
  const a = await create(x), b = await create(y, { expires: 100 });
  await book.submit(await share(a, x, [a, b]));
  const stale = await share(b, y, [a, b]);
  state.at = 100;
  assert.equal(book.head(a).held.length, 0);
  await assert.rejects(book.submit(stale));
  const c = await create(y);
  state.prepare = async orders => {
    await book.submit(await share(c, y, null, "cancel"));
    assert.ok(orders.every(order => !order.current()));
  };
  await assert.rejects(book.submit([await share(a, x, [c, a]), await share(c, y, [c, a])]));
  assert.equal(book.head(a).held.length, 0);
  assert.equal(book.head(a).counters.attempts, 0);
  assert.equal(book.head(c).status, "cancelled");
});

test("#32579 failed joint write rolls back both frontiers, and the next joined stage needs a fresh receipt", async t => {
  const { a, b, x, y, create, share, book, open, state } = await fixture(t);
  const template = { stages: [{ ops: [leg(a, b)] }, { ops: [leg(b, a)] }] };
  const left = await create(x, { template });
  const right = await create(y, { template, scope: "per-stage" });
  const ids = [left, right];
  const first = [await share(right, y, ids), await share(left, x, ids)];
  state.crash = true;
  await assert.rejects(book.submit(first), /lost coordinator/);
  for (const id of ids) assert.equal(book.head(id).counters.attempts, 0);
  state.crash = false;
  await open().retry(left);
  assert.equal(book.head(left).index, 1);
  assert.throws(() => book.continue(left));
  await assert.rejects(book.submit(first));
  const l = await share(left, x, ids, "continue"), r = await share(right, y, ids, "continue");
  assert.deepEqual(l.record.join, ids.map(contract => ({ contract, epoch: 2, index: 1 })));
  await assert.rejects(book.submit([l, { record: r.record, signature: r.signature }]), /contract-receipt/);
  assert.equal(book.head(left).held.length, 0);
  await open().submit([l, r]);
  assert.equal(state.single.length, 0);
  for (const id of ids) {
    assert.equal(book.head(id).counters.successes, 1);
    assert.equal(book.head(id).counters.attempts, 1);
    assert.equal(book.head(id).status, "exhausted");
  }
});

test("#32579 a signed nested stop invalidates every joined write without granting standalone execution", async t => {
  const { a, b, x, y, book, create, share, state } = await fixture(t);
  const left = await create(x, { limits: { attempts: 2 }, template: { mode: "all-atomic", stages: [
    { mode: "stage-atomic", stages: [{ ops: [leg(a, b)] }, { ops: [leg(b, a)] }] },
  ] } });
  const right = await create(y);
  const join = [left, right];
  const first = await share(left, x, join);
  state.prepare = async orders => {
    const [order] = orders;
    state.inFlight = id => id === left ? { order: order.id, epoch: order.epoch,
      index: order.index, attempt: order.attempt, path: [0, 1] } : null;
    const stop = await share(left, x, null, "stop");
    await book.submit(stop);
    state.inFlight = null;
    assert.ok(orders.every(item => !item.current()));
    throw Error("joined order stopped");
  };
  await assert.rejects(book.submit([first, await share(right, y, join)]), /joined order stopped/);
  const stopped = book.head(left);
  assert.deepEqual(stopped.counters, { attempts: 1, successes: 0, conditionFailures: 0, legFailures: 0 });
  assert.equal(stopped.halt, null);
  assert.equal(stopped.running, false);
  assert.deepEqual(stopped.outputs, []);
  assert.deepEqual(book.history(left).at(-1).detail.inputs[0].path, [0, 1]);
  assert.equal(book.head(right).held.length, 0);
  assert.equal(book.head(right).counters.attempts, 0);
  await assert.rejects(book.submit(first), /stale-contract-join/);
  state.prepare = null;
  await book.submit([await share(left, x, join), await share(right, y, join)]);
  assert.equal(book.head(left).counters.attempts, 2);
  assert.equal(book.head(right).counters.attempts, 1);
  assert.equal(state.single.length, 0);
});
