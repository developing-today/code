import assert from "node:assert/strict";
import test from "node:test";
import { ledgerContracts } from "../src/payments/contract-host.mjs";
import { contractTerms } from "../src/payments/contract-terms.mjs";
import { setupPhaseSigner } from "../src/payments/phase-signer.mjs";
import { reviewPhase } from "../src/payments/phase-verify.mjs";
import { registeredPolicy } from "../src/payments/registered-unit.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const direct = p => ({ mode: "direct", principal: p.id, signer: p.id });
const transfer = (from, to, amount) => ({ kind: "transfer", actor: direct(from), from: from.id, to: to.id,
  amount, fee: "0" });

async function fixture(t) {
  const { authority, buyer: user, owner, currency, actors, env } = await purchaseFixture(t);
  const { unit } = currency;
  const [world, other] = await Promise.all([signer(), signer()]);
  const storage = catalogDb();
  t.after(() => storage.close());
  const policy = registeredPolicy(env, unit);
  const worldId = commitment("world", world.id);
  const calls = [], disabled = new Set();
  const state = { online: true };
  const session = new AbortController();
  const trust = { user: user.id, signal: session.signal, ledger: name => name === unit && currency,
    active: (key, id) => !disabled.has(key) && (id === null ? key === user.id : key === world.id && id === worldId),
    sign: async (key, domain, body) => {
      assert.equal(key, user.id);
      calls.push([key, domain]);
      return sign(user.key, domain, body);
    },
    world: { id: worldId, account: world.id, backends: [
      { online: () => false, sign: () => assert.fail("offline backend") },
      { online: () => state.online, sign: async (domain, body) => {
        calls.push([world.id, domain]);
        await state.onWorldSign?.();
        return sign(world.key, domain, body);
      } },
    ] },
  };
  const setup = overrides => setupPhaseSigner(storage, { ...trust, ...overrides });
  let index = 0;
  async function submit(op, keys) {
    const request = await proposal(unit, "proposal-" + ++index, [op], keys);
    const tx = await currency.submit(request);
    assert.equal(tx.status, "settled", tx.reason);
    return tx.tx_id;
  }
  const issue = (who, amount) => submit({ kind: "issuance", actor: direct(owner), from: "issuance",
    to: who.id, amount }, [owner]);
  await issue(user, "40");
  const sale = () => submit(transfer(user, world, "4"), [user, world]);
  async function review(tx_id, key) {
    const request = actors.get(unit).load("proposal:" + tx_id);
    return reviewPhase({ unit, authority: authority.id, account: key.id, tx_id, proposal: request,
      verification: await currency.verify(tx_id), policy });
  }
  return { user, owner, world, other, unit, authority, storage, setup, sale, issue, submit, review, trust,
    calls, disabled, session, state, currency, actor: actors.get(unit), policy };
}

test("#32569 hosted receipts use any backend online at init, user receipts require opt-in, replay signs once", async t => {
  const { setup, sale, review, world, user, currency, calls, state, authority } = await fixture(t);
  state.online = false;
  const offline = await setup();
  const id = await sale();
  const personal = await review(id, user), hosted = await review(id, world);
  assert.equal(hosted.action, "after");
  assert.equal(hosted.policy.class, "A");
  state.online = true;
  assert.equal(await offline.complete(hosted), null);
  const client = await setup();
  assert.deepEqual(await client.settings(), { user: user.id, personal: false, world: true, revision: null });
  assert.equal(await client.complete(personal), null);
  const event = await client.complete(hosted);
  assert.equal(event.record.detail.record.digest, hosted.digest);
  assert.ok(await verifies(world.id, event.record.detail.signature, "after", event.record.detail.record));
  assert.ok(await verifies(authority.id, event.signature, "event", event.record));
  assert.deepEqual(await (await setup()).complete(hosted), event);
  assert.deepEqual(calls, [[world.id, "after"]]);
  const proof = await currency.verify(id);
  assert.equal(proof.receipts.find(row => row.account === user.id).state, "pending");
  assert.equal(proof.receipts.find(row => row.account === world.id).state, "signed");
  const confirmed = await client.manual(personal);
  assert.equal(confirmed.record.detail.record.account, user.id);
  assert.deepEqual(calls.at(-1), [user.id, "after"]);
  assert.equal((await currency.account(user.id)).available, "36");
});

test("#32569 signed preferences survive reload, prevent stale edits and remain scoped to the authenticated user", async t => {
  const { user, world, other, setup, storage, sale, review } = await fixture(t);
  const first = await setup(), second = await setup();
  const previous = await first.settings();
  const state = await first.save(previous, { world: false, personal: true });
  assert.equal(Object.isFrozen(state), true);
  const row = storage.sql.exec("SELECT * FROM phase_preferences WHERE account=?", user.id).toArray()[0];
  const proof = JSON.parse(row.data);
  assert.equal(commitment("phase-preference", proof), state.revision);
  assert.ok(await verifies(user.id, proof.signature, "phase-preference", proof.record));
  await assert.rejects(second.save(previous, { world: true, personal: false }), /stale-phase-preference/);
  const client = await setup();
  assert.deepEqual(await client.settings(), state);
  const tx = await sale();
  assert.equal(await client.complete(await review(tx, world)), null);
  assert.equal((await client.complete(await review(tx, user))).record.detail.record.account, user.id);
  const foreign = await setup({ user: other.id, active: key => key === other.id, world: null });
  assert.deepEqual(await foreign.settings(), { user: other.id, world: true, personal: false, revision: null });
  await assert.rejects(foreign.save(state, { world: true, personal: true }));
  assert.throws(() => storage.sql.exec("DELETE FROM phase_preferences"));
  // Even an inserted row with a self-consistent graph ID is insufficient
  // without the right user's signature over that exact setting.
  const forged = { ...proof, record: { ...proof.record, user: other.id } };
  storage.sql.exec("INSERT INTO phase_preferences VALUES(?,?,?,?)", other.id,
    commitment("phase-preference", forged), "", JSON.stringify(forged));
  await assert.rejects(foreign.settings());
});

test("#32569 stale identity, foreign party, forged review, changed settlement and withdrawn preference fail closed", async t => {
  const { user, world, other, setup, sale, review, currency, state, session, disabled, calls, trust } = await fixture(t);
  const tx = await sale(), hosted = await review(tx, world);
  const client = await setup();
  await assert.rejects(client.complete({ ...hosted }));
  const foreign = await setup({ user: other.id, active: key => key === other.id, world: null });
  await assert.rejects(foreign.manual(hosted));
  const wrong = await setup({ ledger: unit => ({ unit, async verify(id) {
    const result = await currency.verify(id);
    result.record.outputs[0].amount = "-900";
    return result;
  } }) });
  await assert.rejects(wrong.complete(hosted));
  assert.deepEqual(calls, []);
  const replaced = await setup({ world: { ...trust.world,
    backends: [{ online: () => true, sign: (d, r) => sign(other.key, d, r) }] } });
  await assert.rejects(replaced.complete(hosted));
  state.onWorldSign = () => disabled.add(world.id);
  await assert.rejects(client.complete(hosted));
  disabled.clear();
  state.onWorldSign = async () => client.save(await client.settings(), { world: false, personal: false });
  await assert.rejects(client.complete(hosted), /stale-phase-preference/);
  state.onWorldSign = () => session.abort();
  await assert.rejects(client.manual(hosted));
  await assert.rejects(client.manual(await review(tx, user)));
  const proof = await currency.verify(tx);
  assert.ok(proof.receipts.every(row => row.state === "pending"));
});

test("#32569 class B requires an approved successor, class C only permits explicit contest", async t => {
  const { user, world, owner, policy, state, setup, review, submit, currency } = await fixture(t);
  const hold = await submit({ kind: "hold", actor: direct(user), from: user.id, to: world.id,
    amount: "4", hold_id: "hold", custodian: "escrow", conditions: "delivery",
    expires: Date.now() + 300_000, on_expiry: "refund" }, [user]);
  const reviewB = await review(hold, world);
  assert.equal(reviewB.policy.class, "B");
  const next_intent = commitment("intent", { unit: currency.unit, id: "approved" });
  let approved = true;
  const client = await setup({ approveNext: (result, id) => approved && result === reviewB && id === next_intent });
  assert.equal(await client.complete(reviewB), null);
  await assert.rejects(client.complete(reviewB, { next_intent: commitment("intent", "other") }));
  state.onWorldSign = () => { approved = false; };
  await assert.rejects(client.complete(reviewB, { next_intent }));
  state.onWorldSign = null;
  approved = true;
  const signed = await client.complete(reviewB, { next_intent });
  assert.equal(signed.record.detail.record.next_intent, next_intent);
  const freeze = await submit({ kind: "freeze", from: world.id, rationale: "review",
    actor: { ...direct(owner), admin_id: owner.id, capability_id: policy.operator_capability } }, [owner]);
  const reviewC = await review(freeze, world);
  assert.equal(reviewC.policy.class, "C");
  assert.equal(await client.complete(reviewC), null);
  const contest = await client.manual(reviewC, { rationale: "incorrect-freeze" });
  assert.equal(contest.record.state, "contest");
  assert.equal(contest.record.detail.record.account, world.id);
  assert.equal((await currency.verify(freeze)).receipts[0].state, "not-expected");
});

test("#32569 a lost posting response is recovered from the authority without appending a second receipt", async t => {
  const { unit, world, setup, review, sale, currency, calls } = await fixture(t);
  const id = await sale(), hosted = await review(id, world);
  let posts = 0;
  const client = await setup({ ledger: () => ({ unit, verify: tx => currency.verify(tx), async after(proof) {
    posts++;
    await currency.after(proof);
    throw Error("lost response");
  } }) });
  const proof = await client.complete(hosted);
  assert.deepEqual(await client.complete(hosted), proof);
  assert.equal(posts, 1);
  assert.deepEqual(calls, [[world.id, "after"]]);
  assert.equal((await currency.log()).filter(row => row.record.state === "after").length, 1);
});

test("#32569 an intent mismatch never auto-signs or auto-contests a verified settlement", async t => {
  const { setup, sale, world, unit, currency, actor, authority, policy, calls } = await fixture(t);
  const tx_id = await sale();
  const request = actor.load("proposal:" + tx_id);
  request.intent.ops[0].amount = "99";
  const result = await reviewPhase({ unit, tx_id, authority: authority.id, account: world.id, policy,
    proposal: request, verification: await currency.verify(tx_id) });
  assert.equal(result.matches, false);
  assert.equal(result.action, "contest");
  const client = await setup();
  assert.equal(await client.complete(result), null);
  assert.deepEqual(calls, []);
  const event = await client.manual(result, { rationale: "unexpected-amount" });
  assert.equal(event.record.state, "contest");
  assert.deepEqual(calls, [[world.id, "contest"]]);
  assert.equal((await currency.account(world.id)).available, "4");
});

test("#32569 a verified world receipt satisfies the resume floor only with a separately signed command", async t => {
  const { user, world, unit, currency, actor, setup, calls, issue, review } = await fixture(t);
  const { book } = ledgerContracts(actor);
  const pay = (from, to, amount) => ({ ...transfer(from, to, amount), contingent: "all" });
  const record = contractTerms({ unit, creator: user.id, nonce: "receipt", executors: [
    { principal: world.id, delegable: false }], limits: { attempts: 3, legFailures: 2 },
    template: { stages: [{ ops: [pay(user, world, "3")] }, { ops: [pay(world, user, "4")] }] } });
  const { id } = await book.create({ record, signature: await sign(user.key, "contract-create", record) });
  for (const party of [user, world])
    await book.arm(id, { signer: party.id, signature: await sign(party.key, "contract-arm", record) });
  const command = async action => {
    const record = book.command(id, { action, actor: direct(world), nonce: action });
    return { record, signature: await sign(world.key, "contract-order", record) };
  };
  await book.submit(await command("execute"));
  assert.equal(book.head(id).halt, "failed");
  assert.equal((await currency.account(world.id)).available, "3");
  const first = book.history(id).find(row => row.type === "advanced");
  await assert.rejects((await setup()).receipt(book, id, world.id));
  const client = await setup({ async verifyResults(source, results, account) {
    if (source !== book || results.contract !== id || account !== world.id || results.outputs.length !== 1)
      return false;
    const check = await review(first.detail.inputs.transaction, world);
    return check.matches && check.digest === results.outputs[0];
  } });
  const receipt = await client.receipt(book, id, world.id);
  assert.ok(await verifies(world.id, receipt, "contract-receipt", book.results(id)));
  assert.deepEqual(calls, [[world.id, "contract-receipt"]]);
  const resume = await command("resume");
  await assert.rejects(book.submit(resume), /contract-receipt/);
  await assert.rejects(book.submit({ ...resume, receipt, signature: receipt }), /contract-signature/);
  assert.equal(book.head(id).index, 1);
  await issue(world, "1");
  await book.submit({ ...resume, receipt });
  assert.equal(book.head(id).counters.successes, 1);
  assert.equal((await currency.account(world.id)).available, "0");
  assert.equal((await currency.account(user.id)).available, "41");
  assert.equal(await verifies(world.id, receipt, "contract-receipt", book.results(id)), false);
});
