import { test } from "node:test";
import assert from "node:assert/strict";
import { createScoreAdapter, scoreSimulation } from "../player/club/app-services.mjs";

const header = { appId: "sample", settings: { target: 8 } };
const replay = { ok: true, verified: true, status: "verified", ended: true, updates: 5, rounds: 1,
  finalStateHash: "a".repeat(64), nextTickAssisted: false, restarted: false, settingsChanged: false,
  records: { phase: "done", hits: 6, value: 900 } };

test("terminal scoring calls no host service and ignores claimed scores", () => {
  const score = createScoreAdapter((id, state, rules) =>
    id === "sample" && state.phase === "done" ? Math.min(state.hits, rules.target) : null, { max: 8 });
  assert.equal(score(header, { ...replay, score: 900 }), 6);
  assert.equal(score(header, { ...replay, offline: true }), 6);
  for (const invalid of [{ ok: false }, { status: "partial" }, { verified: false }, { ended: false },
    { updates: 0 }, { rounds: 2 }, { nextTickAssisted: true }, { restarted: true }, { settingsChanged: true },
    { finalStateHash: "bad" }, { records: { phase: "playing" } }])
    assert.equal(score(header, { ...replay, ...invalid }), null);
  for (const value of [-1, 9, 0.5, NaN, Infinity, "5", undefined, null])
    assert.equal(createScoreAdapter(() => value, { max: 8 })(header, replay), null);
  assert.equal(createScoreAdapter(() => 0)(header, replay), 0);
  assert.equal(scoreSimulation(header, replay), null);
});
