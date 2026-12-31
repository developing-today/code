// The browser hosts share these labels and the same key normalizer.
// The optional guest check uses only locally built first-party web bundles.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { gameKey, midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";

const games = ["pebble-sow", "crown-crossing", "crest-tricks", "cairn", "pig-picnic", "glimmer-otter"];
function command(id, label) {
  const matches = midway.get(id).keys.filter(([, text]) => text === label);
  assert.equal(matches.length, 1, id + " · " + label);
  const key = matches[0][0];
  assert.equal(gameKey(key), key, id + " · " + key);
  return key;
}

test("oracle: current solo, shared and CPU matches expose valid touch commands for progression", () => {
  for (const id of games) {
    const item = midway.get(id);
    assert.deepEqual(item.caps, [], id);
    assert.equal(new Set(item.keys.map(([key]) => key)).size, item.keys.length, id);
    assert.equal(command(id, "Next"), ["pebble-sow", "crown-crossing", "cairn"].includes(id) ? "next" : "n");
    if (!["cairn", "pig-picnic"].includes(id)) assert.equal(item.mode, "Solo");
  }
  assert.equal(midway.get("cairn").mode, "Solo or hotseat");
  assert.equal(command("cairn", "Toggle CPU"), "c");
  assert.equal(midway.get("pig-picnic").mode, "Hotseat or CPU");
  assert.equal(command("pig-picnic", "Shield"), "a");
  assert.equal(command("glimmer-otter", "Dive"), "z");
  assert.equal(command("glimmer-otter", "Wait"), "wait");
  assert.equal(gameKey("."), null, "a touch wait does not claim the replay clock token");
});

if (process.env.ID_MIDWAY_BUTTONS === "1") test("oracle: labeled controls drive six owned Roc guests", async () => {
  const { WebWasmApp } = await import("../../id/examples/roc-web-wasm/web/runtime.mjs");
  for (const id of games) {
    const binary = new URL("../../id/apps/" + id + "/web/" + id + "-web.wasm", import.meta.url);
    const guest = await WebWasmApp.instantiate(await readFile(binary), 0n);
    const tap = label => guest.update(1, command(id, label));
    if (id === "glimmer-otter") {
      for (const key of ["East", "East", "Dive", "East"]) tap(key);
      assert.equal(guest.records().air, 4);
      tap("Wait");
      assert.equal(guest.records().steps, 4);
    } else if (id === "pig-picnic") {
      for (const key of "xxxxzxxxzx") tap(key === "x" ? "Roll" : "Pack");
      assert.equal(guest.records().app_result.outcome, "round_over");
      tap("Next");
      assert.equal(guest.records().round, 2);
      tap("Cautious");
      assert.equal(guest.records().rival, "Cautious AI");
    } else if (id === "cairn") {
      tap("Toggle CPU");
      tap("Build");
      assert.equal(guest.records().plays, 1, "second build belongs to the other person");
    } else {
      tap({ "pebble-sow": "Hint −2", "crown-crossing": "Hint −15", "crest-tricks": "Hint −10" }[id]);
      assert.equal(guest.records().hints, 1, id);
    }
  }
});

test("Crank Castle gives both players distinct wind, brake, hook and coil orders", () => {
  for (const [player, keys] of [["A", "adsxw"], ["B", "jlkmi"]]) {
    ["Left", "Right", "Brake", "Hook", "Coil"].forEach((action, index) => {
      assert.equal(command("crank-castle", player + " " + action), keys[index]);
    });
  }
});
