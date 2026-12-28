import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { routes } from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";
import { plays, seeds } from "../legacy-plays.mjs";
import { captureGameDemo, gameDemo, gameDemoIds } from "../scripts/builtin-game-demos.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { builtIn } from "./builtin-fixture.mjs";
import { sha } from "./release-fixture.mjs";

const midway = new Map(routes.map(([id, ...row]) => [id, row]));
test("portable inputs retain the seed, participant, whole commands and every authored step", async () => {
  const registry = JSON.parse(await readFile("src/packaged.json"));
  assert.equal(gameDemoIds.length, 83);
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
    const source = midway.get(id)?.[0] ?? plays[id];
    const tape = id === "reef-rush" ? source.slice(0, 22) : source;
    assert.equal(seed, String(midway.has(id) ? 0 : seeds[id] ?? 0));
    assert.deepEqual(actions, Array.from(tape, key => ({
      op: "input", participant: 1, text: key === "~" ? "tick" : key,
    })), id);
    assert.ok(actions.every(a => a.text !== "." && a.text !== "?" && !a.text.startsWith('{"cap":')));
  }
  const edited = gameDemo("hex-tactics");
  edited.actions[0].text = "other";
  assert.equal(gameDemo("hex-tactics").actions[0].text, "move 1,1 0,0");
  for (const id of ["constructor", "missing", "territory", "asteroids", "orbit-sweep"])
    assert.throws(() => gameDemo(id), /builtin-game/);
});

test("preview commands grant no right to run a different artifact or service", async () => {
  const release = { record: "{}", bytes: new Uint8Array(1) };
  for (const service of [false, true])
    await assert.rejects(captureGameDemo({ id: "reversi", service }, release, {}), /builtin-form-release/);
});

const requested = process.env.ID_GAME_DEMOS;
if (requested) for (const id of requested === "all" ? gameDemoIds : requested.split(",")) {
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
    if (midway.has(id)) {
      const [, outcome, fields] = id === "reef-rush"
        ? [null, "in_progress", { p1: 100, swims: 13, beds: 1 }] : midway.get(id);
      const result = JSON.parse(records);
      assert.equal(result.app_result.app_id, id);
      assert.equal(result.app_result.outcome, outcome);
      for (const [key, value] of Object.entries(fields)) assert.equal(result[key], value, key);
    }
    const proof = await f.index.promote(f.first, f.host, null);
    f.host.obtain = () => assert.fail("source offline");
    const retained = await f.index.open(f.first, f.host);
    assert.equal(retained.evidence, proof.evidence);
    assert.deepEqual((await retained.read(object.id)).bytes, object.bytes);
    assert.ok((await f.first.checkDemo(object.id)).summary.replayed);
    t.diagnostic(JSON.stringify({ id, steps: actions.length, build: entry.wasmSha256, demo: object.id }));
  });
}
