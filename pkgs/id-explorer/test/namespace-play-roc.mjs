import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { digest } from "../graph/pack.mjs";
import { playerFixture } from "./namespace-play-fixture.mjs";

test("compiled Trio Drop consumes a real result only from the host and preserves the seed-1 score oracle", async () => {
  const bytes = await readFile(process.env.ID_PRIVATE_TRIO_WASM);
  const module = new WebAssembly.Module(bytes);
  assert.deepEqual(WebAssembly.Module.imports(module), []);
  const game = await WebWasmApp.instantiate(bytes, 1n);
  const base = await WebWasmApp.instantiate(await readFile(process.env.ID_PRIVATE_TRIO_BASE), 1n);
  assert.equal(base.abiVersion(), game.abiVersion());
  assert.equal(game.abiVersion(), 1);
  const [{ cap, id, args: { name } }] = JSON.parse(game.wantsRaw()).requests;
  assert.equal(cap, "graph.get");
  assert.equal(id, "opening");
  const answer = data => {
    const raw = new TextEncoder().encode(data);
    return { cap: "result", id, ok: true, value: {
      name, data, ref: digest(raw), size: raw.length, version: "1", encoding: "utf8", via: "kept",
    } };
  };
  const pending = game.snapshot();
  game.update(1, JSON.stringify(answer("left")));
  assert.equal(game.snapshot(), pending);
  game.sendHostEvent(answer("center"));
  assert.equal(game.view().split("\n")[1].indexOf("@"), 3);
  assert.deepEqual(JSON.parse(game.wantsRaw()).requests, []);
  for (let i = 0; i < 7; i++) {
    assert.equal(game.view(), base.view());
    assert.deepEqual(game.records(), base.records());
    assert.equal(game.snapshot(), "center " + base.snapshot());
    base.update(1, "x");
    game.update(1, "x");
  }
  assert.deepEqual(game.records(), base.records());
  assert.equal(game.records().phase, "over");
  assert.equal(game.records().score, 84);
  assert.equal(game.records().app_result.outcome, "finished");
  const end = game.snapshot();
  game.restore(pending);
  game.sendHostEvent(answer("left"));
  assert.equal(game.view().split("\n")[1].indexOf("@"), 2);
  base.reset(1n);
  base.update(1, "a");
  assert.equal(game.view(), base.view());
  game.restore(end);
  assert.equal(game.snapshot(), end);
  game.restore(pending);
  game.sendHostEvent(answer("x"));
  assert.equal(game.view(), "Opening unavailable");
  assert.equal(game.records().score, 0);
});

test("the recorded binding is a signed catalog action on the actual ranked primary namespace", async t => {
  const { built, play, score, a, b, select, sql, state, open } = await playerFixture(t);
  assert.ok(built);
  const original = await play();
  assert.equal(original.target, a.target);
  assert.equal(original.rule, "app");
  select();
  const changed = await play(change => change.previous === a.target && change.target === b.target);
  assert.equal(changed.target, b.target);
  assert.equal(changed.rule, "user");
  assert.ok(changed.altered);
  for (const run of [original, changed]) {
    const [row] = sql(`SELECT l.record, a.record AS binding FROM namespace_resolution_ledgers l
      JOIN namespace_actions a ON a.id=? WHERE l.id=?`, run.binding, run.ledger);
    const { event } = JSON.parse(row.record);
    const action = JSON.parse(row.binding);
    assert.equal(action.signed.event.target, run.target);
    assert.equal(action.signed.event.namespace, event.scope.namespace);
    assert.equal(event.ranking.via, "explicit");
    assert.equal(event.ranking.target, b.target);
    assert.equal(event.ranking.mode, "deterministic");
  }
  state.rank = false;
  const first = await score(original), second = await score(changed);
  assert.equal(first.status, "verified");
  assert.equal(second.status, "verified");
  assert.ok(first.receipt.score > 0 && second.receipt.score > 0);
  assert.notEqual(first.receipt.board.id, second.receipt.board.id);
  assert.equal((await open().replay(original.bundle)).finalStateHash, first.receipt.finalStateHash);
});

test("real play composes all three strategies and observes signed admin changes without changing replay", async t => {
  const { a, b, open, state, play, prefer, configure, sql } = await playerFixture(t);
  const app = await prefer("app", { mode: "float-within-major", version: a.version, confirm: true });
  state.records = [app];
  const pinned = await play();
  assert.equal(pinned.target, a.target);
  const strategies = ["ladder", "specificity", "ranking-led"];
  const version = await configure({ strategies, combine: "consensus", pre1: "float-to-newest" });
  await assert.rejects(play(() => false), { code: "declined" });
  const moved = await play(change => change.previous === a.target && change.target === b.target);
  assert.equal(moved.target, b.target);
  const { event } = JSON.parse(sql("SELECT record FROM namespace_resolution_ledgers WHERE id=?", moved.ledger)[0].record);
  assert.equal(event.trace.policy, version);
  assert.deepEqual(event.trace.proposals.map(item => item.strategy), strategies);
  assert.ok(event.trace.proposals.every(item => item.target === b.target));
  assert.ok(event.confirmed);
  await configure({ strategies: ["ladder"] });
  const server = await prefer("server", { mode: "replace", target: a.target });
  state.records = [app, server];
  const hosted = await play(change => change.rule === "server");
  assert.equal(hosted.target, a.target);
  assert.equal(hosted.altered, true);
  state.records.push(await prefer("user", { mode: "pin-version", version: b.version }));
  const personal = await play(change => change.rule === "user");
  assert.equal(personal.target, b.target);
  state.rank = false;
  for (const run of [pinned, moved, hosted, personal]) {
    const replay = await open().replay(run.bundle);
    assert.equal(replay.target, run.target);
    assert.equal(replay.ledger, run.ledger);
    assert.equal(replay.finalStateHash, run.bundle.frames.at(-1).stateHash);
  }
});
