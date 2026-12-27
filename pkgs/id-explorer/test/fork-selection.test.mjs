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
  const state = { winner: left, policy: id(4), active: true, hidden: null, calls: 0, key: "c".repeat(64) };
  const trust = { active: () => state.active, canRead: id => id !== state.hidden, key: () => state.key };
  const forks = { async resolve(base, actor, options) {
    if (parent !== base || ![alice, bob].includes(actor)) return null;
    const target = options.pin ?? state.winner;
    if (![left, right].includes(target) || target === state.hidden) return null;
    const revision = { id: target === left ? id(5) : id(6) };
    if (options.pin) return { target, revision, rule: "pin-exact",
      trace: { target, revision: revision.id, via: "pin-exact" } };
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
});
