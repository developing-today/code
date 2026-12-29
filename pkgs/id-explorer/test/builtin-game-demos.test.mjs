import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { routes } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";
import { plays, seeds } from "../legacy-plays.mjs";
import { captureGameDemo, gameDemo, gameDemoIds } from "../scripts/builtin-game-demos.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { paired, reportProfiles } from "./builtin-demo-profiles.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { sha } from "./release-fixture.mjs";

const midway = new Map(routes.map(([id, ...row]) => [id, row]));
test("portable inputs retain the seed, participant, whole commands and every authored step", async () => {
  const registry = JSON.parse(await readFile("src/packaged.json"));
  const ids = new Set([...midway.keys(), ...Object.keys(plays)]);
  assert.deepEqual([...gameDemoIds].sort(), [...ids].sort());
  for (const id of gameDemoIds) {
    const { seed, actions } = gameDemo(id);
    assert.equal(registry.filter(row => row.id === id && row.service === false).length, 1, id);
    if (id === "chess" || id === "checkers") {
      assert.equal(seed, "18446744073709551615");
      assert.deepEqual(actions.map(a => [a.participant, a.text]), id === "chess"
        ? [[1, "[Up]"], [2, "[Up]"], [1, "e2e4"], [2, "e7e5"]]
        : [[1, "a3b4"], [2, "d6c5"], [1, "b4d6"]]);
      continue;
    }
    const local = ["glass-orchard", "loomdeep", "sonar-hunt", "tide-lines", "territory"].includes(id);
    assert.equal(seed, local ? "18446744073709551615" : String(midway.has(id) ? 0 : seeds[id] ?? 0));
    const source = midway.get(id)?.[0] ?? plays[id];
    const tape = id === "territory" ? source.slice(1) : source;
    let elapsed = 0, ticks = 0;
    for (const [i, action] of actions.entries()) {
      const key = tape[i];
      if (action.op === "tick") {
        assert.equal(gameDemo(id).clock, "recorded");
        elapsed += action.interval;
        assert.equal(action.now, elapsed);
        if (key !== ".") assert.deepEqual(JSON.parse(key), {cap:"time.tick", interval:action.interval, now:elapsed});
        ticks++;
      } else {
        assert.deepEqual(action, { op: "input", participant: 1, text: key === "~" ? "tick" : key }, id);
        assert.ok(![".", "?"].includes(action.text) && !action.text.startsWith('{"cap":'));
      }
    }
    assert.ok(actions.length > 0 && ticks <= 16);
    if (id === "reef-rush") assert.equal(actions.length, 22);
    else if (ticks !== 16) assert.equal(actions.length, tape.length, id);
    if (local) assert.equal(gameDemo(id).clock, undefined, id);
  }
  const intervals = id => gameDemo(id).actions.filter(a => a.op === "tick").map(a => a.interval);
  assert.deepEqual(intervals("switchback"), Array.from({length:16}, (_, n) => 300 - 2*n));
  assert.deepEqual(intervals("dockyard-dash"), [...Array(5).fill(600), ...Array(7).fill(480), ...Array(4).fill(360)]);
  assert.deepEqual(intervals("space-invaders"), Array(5).fill(500));
  const drift = gameDemo("asteroids").actions.filter(a => a.op === "tick");
  assert.equal(drift[6].now, 7 * 33, "clock stays monotone across the steering break");
  assert.equal(gameDemo("light-trails").actions[1].text, "start");
  const edited = gameDemo("hex-tactics");
  edited.actions[0].text = "other";
  assert.equal(gameDemo("hex-tactics").actions[0].text, "move 1,1 0,0");
  for (const id of ["constructor", "missing", "toString"])
    assert.throws(() => gameDemo(id), /builtin-game/);
});

test("preview commands grant no right to run a different artifact or service", async () => {
  const release = { record: "{}", bytes: new Uint8Array(1) };
  for (const service of [false, true])
    await assert.rejects(captureGameDemo({ id: "reversi", service }, release, {}), /builtin-form-release/);
});

const requested = process.env.ID_GAME_DEMOS;
const ids = requested === "all" ? gameDemoIds : requested ? requested.split(",") : [];
const samples = requested && process.env.ID_DEMO_PROFILE === "1" ? [] : null;
for (const id of ids) {
  const { seed, actions, clock } = gameDemo(id);
  test("#32440 " + id + " plays and retains the signed preview", async t => {
    const root = join("../id/apps", id, "web");
    const bytes = new Uint8Array(await readFile(join(root, id + "-web.wasm")));
    const source = new Uint8Array(await readFile(join(root, "main.roc")));
    const f = await builtIn(t, { storeName: id, bytes, source, maxBytes: 24 << 20, seed, actions,
      ...(clock && { clock, recordedDemoClock: true,
        privileges: () => ({ priv: { askedFor: [{ op: "time.tick" }], canAskFor: [], noAdditional: true } }),
      }),
    });
    const entry = { id, service: false, wasmSha256: sha(bytes) };
    const packet = { ...f.status.packet, bytes };
    const { object, summary } = await captureGameDemo(entry, packet, f.namesHost);
    assert.equal(object.id, f.demo.id);
    assert.equal(f.pack.evidence.seed, seed);
    assert.equal(summary.steps, actions.length);
    assert.ok(summary.restored && summary.replayed);
    const input = { seed: BigInt(seed), replay: [],
      actions: [{ op: "view" }, ...actions, { op: "view" }, { op: "records" }] };
    const run = clock ? await runIsolated({ ...packet, ...input }, f.namesHost) : await f.first.run(input);
    assert.ok(run.ok, run.reason);
    const [opening, final, records] = run.results;
    assert.notEqual(opening, final, "no visible move");
    if (midway.has(id) && (id === "reef-rush" || actions.length === midway.get(id)[0].length)) {
      const [, outcome, fields] = id === "reef-rush"
        ? [null, "in_progress", { p1: 100, swims: 13, beds: 1 }] : midway.get(id);
      const result = JSON.parse(records);
      assert.equal(result.app_result.app_id, id);
      assert.equal(result.app_result.outcome, outcome);
      for (const [key, value] of Object.entries(fields)) assert.equal(result[key], value, key);
    }
    if (actions.some(action => action.op === "tick")) {
      assert.equal(JSON.parse(records).app_result.app_id, id);
      assert.equal(run.events.length, 0);
    }
    const proof = await f.index.promote(f.first, f.host, null);
    f.host.obtain = () => assert.fail("source offline");
    const retained = await f.index.open(f.first, f.host);
    assert.equal(retained.evidence, proof.evidence);
    assert.deepEqual((await retained.read(object.id)).bytes, object.bytes);
    assert.ok((await f.first.checkDemo(object.id)).summary.replayed);
    const result = { id, steps: actions.length, build: entry.wasmSha256, demo: object.id };
    if (samples) {
      assert.equal(summary.buildSha256, entry.wasmSha256);
      const rows = await paired(f, id, actions.length);
      samples.push(...rows);
      result.variant = rows[0].variantHash;
    }
    t.diagnostic(JSON.stringify(result));
  });
}

if (samples) test("report complete build pairs separately for each cache state", t => reportProfiles(t, samples, ids));
