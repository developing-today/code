import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { forkSelection } from "../src/fork-selection.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = n => digest(Uint8Array.of(n));
const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64);
const parent = id(1), left = id(2), right = id(3), query = { name: "notes", kind: "text" };

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage);
  await authority.primary(alice);
  await authority.primary(bob);
  const state = { winner: left, policy: id(4), active: true, hidden: null, calls: 0, pins: 0, key: "c".repeat(64) };
  const trust = { active: () => state.active, canRead: id => id !== state.hidden, key: () => state.key };
  const forks = { async resolve(base, actor, options) {
    if (parent !== base || ![alice, bob].includes(actor)) return null;
    const target = options.pin ?? state.winner;
    if (![left, right].includes(target) || target === state.hidden) return null;
    const revision = { id: target === left ? id(5) : id(6) };
    if (options.pin) {
      state.pins++;
      if (state.onPin) await state.onPin();
      return { target, revision, rule: "pin-exact", trace: { target, revision: revision.id, via: "pin-exact" } };
    }
    state.calls++;
    return { target, revision, rule: "float-ranked", trace: { target, via: "ranked", mode: "live",
      policy: state.policy, weights: id(7), winner: target === left ? id(8) : id(9), asOf: Date.now() } };
  } };
  const open = (actor = alice) => forkSelection(new NamespaceAuthority(storage), forks, trust, actor, query);
  const host = open();
  async function choose(options = { query }) {
    const { target, rule, trace } = await host.resolve(parent, options);
    return { parent, target, rule, trace };
  }
  return { open, state, host, choose, sql: authority.sql };
}

test("private signed choices survive restart and replay never consults a fresh ranking", async t => {
  const { open, state, host, choose, sql } = await fixture(t);
  const pinned = await host.remember(await choose({ pin: left }));
  const first = await host.remember(await choose());
  state.winner = right;
  const second = await host.remember(await choose());
  const fresh = open(), calls = state.calls;
  assert.equal(new Set([pinned, first, second]).size, 3);
  assert.deepEqual((await fresh.choices(parent)).map(x => x.ledger), [pinned, first, second]);
  assert.equal((await fresh.replay(first)).target, left);
  assert.equal((await fresh.replay(pinned)).rule, "pin-exact");
  assert.equal((await fresh.replay(second)).target, right);
  assert.equal(state.calls, calls);
  assert.deepEqual(await open(bob).choices(parent), []);
  await assert.rejects(open(bob).replay(first));
  assert.throws(() => sql("DELETE FROM fork_selections"));
  assert.throws(() => sql("UPDATE fork_selections SET actor=?", bob));
  state.hidden = left;
  assert.equal(await fresh.replay(first), null);
  assert.deepEqual((await fresh.choices(parent)).map(x => x.ledger), [second]);
  state.active = false;
  await assert.rejects(fresh.replay(second));
});

test("browser replay binds the receipt to this reader, parent and original signed child proof", async t => {
  const { open, state, host, choose } = await fixture(t);
  const saved = await choose(), ledger = await host.remember(saved);
  state.policy = id(12);
  state.winner = right;
  await host.remember(await choose());
  const reader = open(), calls = state.calls;
  assert.deepEqual(await reader.replayChoice(parent, ledger), { ...saved, ledger, revision: id(5) });
  await assert.rejects(reader.replayChoice(right, ledger));
  await assert.rejects(reader.replayChoice(parent, "invalid"));
  await assert.rejects(open(bob).replayChoice(parent, ledger));
  assert.equal((await reader.currentChoices(parent)).ranked.target, right);
  state.onPin = () => { state.hidden = left; };
  assert.equal(await reader.replayChoice(parent, ledger), null);
  state.hidden = null;
  state.onPin = () => { state.active = false; };
  await assert.rejects(reader.replayChoice(parent, ledger));
  assert.equal(state.calls, calls);
});

test("current receipts match independent pin and rank histories beyond the last 32 entries", async t => {
  const { open, state, host, choose } = await fixture(t);
  const pins = [], ranks = [], history = [];
  // The oracle reduces each rule independently over the entire append-only log.
  for (const [pinned, count] of [[true, 1], [false, 34], [true, 34]]) {
    for (let i = 0; i < count; i++) {
      state.winner = i % 2 ? right : left;
      const ledger = await host.remember(await choose(pinned ? { pin: state.winner } : { query }));
      history.push(ledger);
      (pinned ? pins : ranks).push(ledger);
      if (![0, 1, 30, 31, 32, 33].includes(i)) continue;
      const fresh = open(), calls = state.calls, before = state.pins;
      const { pin, ranked, previous } = await fresh.currentChoices(parent);
      assert.deepEqual([pin?.ledger, ranked?.ledger, previous?.ledger], [pins.at(-1), ranks.at(-1), ranks.at(-2)]);
      assert.ok(state.pins - before <= 3);
      assert.equal(state.calls, calls);
    }
  }
  assert.deepEqual((await host.choices(parent)).map(item => item.ledger), history.slice(-32));
  assert.equal((await host.replay(pins[0])).target, left);
  assert.equal((await host.replay(ranks[0])).target, left);
  assert.equal((await host.replayChoice(parent, ranks[0])).target, left);
});

test("withdrawal hides current choices without promoting older readable receipts", async t => {
  const { open, state, host, choose } = await fixture(t);
  const pin = await host.remember(await choose({ pin: left }));
  const earlier = await host.remember(await choose());
  state.winner = right;
  const fixed = await host.remember(await choose({ pin: right }));
  const winner = await host.remember(await choose());
  const empty = { pin: null, ranked: null, previous: null };
  assert.deepEqual(await open(bob).currentChoices(parent), empty);
  assert.deepEqual(await host.currentChoices(left), empty);
  state.hidden = right;
  assert.deepEqual((await host.choices(parent)).map(item => item.ledger), [pin, earlier]);
  assert.deepEqual(await open().currentChoices(parent), empty);
  state.hidden = left;
  assert.deepEqual(await open().currentChoices(parent), {
    pin: await host.replay(fixed), ranked: await host.replay(winner), previous: null,
  });
  state.hidden = null;
  assert.deepEqual((await open().currentChoices(parent)).previous, await host.replay(earlier));
  state.active = false;
  await assert.rejects(host.currentChoices(parent));
});

test("a new receipt during verification invalidates the older current snapshot", async t => {
  const { open, state, host, choose } = await fixture(t);
  const original = await host.remember(await choose({ pin: left }));
  const next = await choose({ pin: right });
  state.onPin = () => {
    state.onPin = null;
    return host.remember(next);
  };
  const reader = open();
  await assert.rejects(reader.currentChoices(parent), /Fork selection unavailable/);
  assert.equal((await reader.currentChoices(parent)).pin.target, right);
  assert.equal((await reader.replay(original)).target, left);
});

test("changed winner, changed policy, forged trace, stale UI and switched actor fail closed", async t => {
  const { host, choose, state, sql } = await fixture(t);
  const first = await choose();
  state.winner = right;
  await assert.rejects(host.remember(first));
  const second = await choose();
  state.policy = id(12);
  await assert.rejects(host.remember(second));
  const third = await choose();
  third.trace.winner = id(13);
  await assert.rejects(host.remember(third));
  const fourth = await choose({ pin: left });
  await choose({ pin: right });
  await assert.rejects(host.remember(fourth));
  await assert.rejects(host.resolve(parent, { query: { name: "another" } }));
  const last = await choose();
  state.active = false;
  await assert.rejects(host.remember(last));
  assert.deepEqual(sql("SELECT * FROM fork_selections"), []);
});

test("a damaged restore cannot return a wrong winner under an authentic ledger ID", async t => {
  const { host, choose, sql } = await fixture(t);
  const ledger = await host.remember(await choose());
  sql("DROP TRIGGER keep_fork_selections_UPDATE");
  sql("UPDATE fork_selections SET record=replace(record,?,?)", left, right);
  await assert.rejects(host.replay(ledger));
  await assert.rejects(host.choices(parent));
  await assert.rejects(host.currentChoices(parent));
});
