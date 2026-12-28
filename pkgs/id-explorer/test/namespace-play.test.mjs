import assert from "node:assert/strict";
import test from "node:test";
import { resolutionFixture } from "./namespace-play-fixture.mjs";

test("signed app confirmation precedes delivery, saves a distinct ledger and changes the private board", async t => {
  const { a, b, select, counts, play, open, score, sql, state } = await resolutionFixture(t);
  const original = await play();
  assert.equal(original.target, a.target);
  assert.equal(original.rule, "app");
  const first = await score(original);
  assert.equal(first.status, "verified");
  assert.equal(first.receipt.board.key.altered, false);
  select();
  const reads = state.reads;
  await assert.rejects(play(change => {
    assert.equal(change.previous, a.target);
    assert.equal(change.target, b.target);
    assert.deepEqual(counts(), [1, 1]);
    return false;
  }), { code: "declined" });
  assert.equal(state.reads, reads);
  assert.deepEqual(counts(), [1, 1]);
  const altered = await play(() => true);
  assert.equal(altered.altered, true);
  assert.equal(altered.bundle.frames[2].payload.event.value.data, b.data);
  assert.deepEqual(counts(), [2, 2]);
  assert.notEqual(altered.runId, original.runId);
  assert.notEqual(altered.ledger, original.ledger);
  const { event } = JSON.parse(sql("SELECT record FROM namespace_resolution_ledgers WHERE id=?", altered.ledger)[0].record);
  assert.equal(event.confirmed, true);
  assert.equal(event.previous, original.ledger);
  assert.equal(event.rule, "user");
  const changed = await score(altered);
  assert.equal(changed.status, "verified");
  assert.equal(changed.receipt.board.key.altered, true);
  assert.notEqual(first.receipt.board.id, changed.receipt.board.id);
  assert.equal(changed.receipt.board.effects[0].binding, b.binding);
  state.rank = false;
  for (const run of [original, altered]) {
    const exact = await open().replay(run.bundle);
    assert.equal(exact.replayed, true);
    assert.equal(exact.finalStateHash, run.bundle.frames.at(-1).stateHash);
    assert.equal(exact.target, run.target);
    assert.equal(exact.ledger, run.ledger);
  }
  assert.deepEqual(counts(), [2, 2]);
  assert.throws(() => sql("DELETE FROM namespace_run_resolutions"), /immutable/);
  assert.throws(() => sql("UPDATE namespace_run_resolutions SET owner='other'"), /immutable/);
});

test("catalog withdrawal invalidates scores at issue and read while preserving exact safe local replay", async t => {
  const { a, b, select, open, play, score, standings, withdraw, state } = await resolutionFixture(t);
  const original = await play();
  select();
  const changed = await play(() => true);
  const { receipt } = await score(original);
  assert.equal((await standings(receipt)).rows.length, 1);
  withdraw(a);
  state.rank = false;
  assert.deepEqual((await standings(receipt)).rows, []);
  assert.equal((await score(original)).verified, false);
  assert.equal(state.signatures, 1);
  assert.equal((await score(changed)).verified, true);
  const exact = await open().replay(original.bundle);
  assert.equal(exact.replayed, true);
  assert.equal(exact.retracted, true);
  assert.equal(exact.target, a.target);
  assert.notEqual(exact.target, b.target);
  state.held = false;
  let reads = state.reads;
  const missing = await open().replay(original.bundle);
  assert.equal(missing.missing, true);
  assert.equal(missing.replayed, false);
  state.held = true;
  state.safe = false;
  assert.equal((await open().replay(original.bundle)).replayed, false);
  assert.equal(reads, state.reads);
  state.safe = true;
  state.stale = true;
  assert.equal((await open().replay(original.bundle)).replayed, false);
  state.stale = false;
  withdraw(a, "restore");
  assert.equal((await standings(receipt)).rows.length, 1);
  state.duringSign = () => withdraw(a);
  assert.equal((await score(original)).verified, false);
  assert.deepEqual((await standings(receipt)).rows, []);
});

test("cross-account, modified evidence, stale admission, absent authority and same-hash override fail closed", async t => {
  const { play, score, standings, state, open, same, select } = await resolutionFixture(t);
  const original = await play();
  const { receipt } = await score(original);
  const other = open({ owner: "u-" + "b".repeat(64) });
  await assert.rejects(other.replay(original.bundle));
  assert.equal((await score(original, other.competition)).verified, false);
  const edit = structuredClone(original);
  edit.bundle.header.runId = "other";
  assert.equal((await score(edit)).verified, false);
  const modified = structuredClone(original);
  const terminal = modified.bundle.frames.at(-1);
  terminal.nowMs++;
  terminal.dtMs++;
  await assert.rejects(open().replay(modified.bundle));
  assert.equal((await score(modified)).verified, false);
  select(same);
  const duplicate = await play();
  assert.equal(duplicate.target, original.target);
  assert.equal(duplicate.altered, true);
  assert.equal((await score(duplicate)).verified, false);
  for (const key of ["active", "authoritative", "current", "pin", "safe", "held", "permission"]) {
    state[key] = false;
    assert.equal((await score(original)).verified, false, key);
    assert.deepEqual((await standings(receipt)).rows, [], key);
    state[key] = true;
  }
  assert.equal(state.signatures, 1);
});

test("a policy switch cannot put a same-target user override on the default board", async t => {
  const { play, score, open, configure, select, same, state, sql } = await resolutionFixture(t);
  const original = await play();
  select(same);
  const ladder = await play();
  const version = await configure({ strategies: ["ranking-led"] });
  const weighted = await play();
  const { event } = JSON.parse(sql("SELECT record FROM namespace_resolution_ledgers WHERE id=?", weighted.ledger)[0].record);
  assert.equal(event.trace.policy, version);
  assert.equal(event.rule, "app");
  assert.equal(event.altered, true);
  assert.equal(event.trace.proposals[0].weighted.scores[0].contributions[0].issuer, "user");
  assert.notEqual(weighted.ledger, ladder.ledger);
  await configure({ strategies: ["specificity"] });
  state.rank = false;
  for (const run of [ladder, weighted]) {
    assert.equal(run.target, original.target);
    assert.equal(run.altered, true);
    assert.equal((await score(run)).verified, false);
    const exact = await open().replay(run.bundle);
    assert.equal(exact.ledger, run.ledger);
    assert.equal(exact.altered, true);
    assert.equal(exact.finalStateHash, run.bundle.frames.at(-1).stateHash);
  }
  assert.equal((await score(original)).verified, true);
  assert.equal(state.signatures, 1);
});

test("the prompt cannot approve changed records, withdrawn data, revoked access or a competing resolution", async t => {
  const { b, play, select, counts, state, withdraw, same } = await resolutionFixture(t);
  state.permission = false;
  await assert.rejects(play());
  state.permission = true;
  select();
  await assert.rejects(play(() => { state.active = false; return true; }));
  state.active = true;
  await assert.rejects(play(() => { state.permission = false; return true; }));
  state.permission = true;
  await assert.rejects(play(() => { select(same); return true; }));
  select();
  await assert.rejects(play(() => { withdraw(b); return true; }));
  assert.deepEqual(counts(), [0, 0]);
  assert.equal(state.reads, 0);
  withdraw(b, "restore");
  await assert.rejects(play(async () => {
    await play(() => true);
    return true;
  }), { code: "stale" });
  assert.deepEqual(counts(), [1, 1]);
});

test("a rebinding changes fresh play only, and a click cannot replace privileged material", async t => {
  const { state, a, b, rows, open, play, select, score, trust } = await resolutionFixture(t);
  state.records = [];
  const first = await play();
  rows.reverse();
  const second = await play();
  assert.equal(first.rule, "ranked");
  assert.equal(first.target, a.target);
  assert.equal(second.target, b.target);
  assert.equal((await open().replay(first.bundle)).target, a.target);
  assert.equal((await score(first)).verified, true);
  trust.privileged = () => a.target;
  trust.approved = () => false;
  select();
  await assert.rejects(play(() => assert.fail("a click cannot grant code privileges")), { code: "privileged" });
});

test("private controls bind the archive to its run and stop on lost permission", async t => {
  const { state, open, play, a } = await resolutionFixture(t);
  const first = await play(), second = await play();
  const controls = open().controls({
    drive(session) {
      assert.equal(typeof session.view(), "string");
      session.input("a");
      state.permission = false;
    },
    save: () => assert.fail("archive permission withdrawn"),
    load: () => second.bundle,
    verify: () => assert.fail("incorrect private archive entry"),
  });
  await assert.rejects(controls.replay(first.runId));
  await assert.rejects(controls.score(first.runId));
  await assert.rejects(controls.play(), /Private resolution unavailable/);
  state.permission = true;
  const wrong = open({ held: () => ({ bytes: new TextEncoder().encode(a.data), version: "99" }) });
  await assert.rejects(wrong.start());
  assert.equal((await wrong.replay(first.bundle)).replayed, false);
});

test("private points require the current owner's exact receipt and a still eligible object", async t => {
  const { open, state, play, score, a, withdraw } = await resolutionFixture(t);
  const first = await play(), second = await play();
  const original = await score(first), other = await score(second);
  let response = other;
  const controls = open().controls({ load: () => first.bundle, verify: () => response });
  const check = () => controls.score(first.runId);
  assert.deepEqual(await check(), { verified: false, retracted: false });
  response = original;
  assert.deepEqual(await check(), { verified: true, retracted: false, points: original.receipt.score });
  for (const key of ["safe", "held", "authoritative"]) {
    state[key] = false;
    assert.deepEqual(await check(), { verified: false, retracted: false });
    state[key] = true;
  }
  withdraw(a);
  assert.deepEqual(await check(), { verified: false, retracted: true });
});
