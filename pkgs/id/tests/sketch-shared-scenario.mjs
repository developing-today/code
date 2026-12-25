// Shared deterministic guest scenario, not a Unity/Unreal or hardware trace.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { open } from "../examples/roc-web-wasm/test/continuation-fixtures.mjs";

const guest = file => readFile(new URL("../apps/sketch/" + file, import.meta.url));
const bytes = {
  plaza: await guest("program/sketch.wasm"),
  web: await guest("web/sketch-web.wasm"),
};
const steps = [
  [1, { kind: "BeginDraft", x: 10, y: 20 }, "preview-only"],
  [1, { kind: "AppendDraftVertices", x: 15, y: 25 }, "preview-only"],
  [1, { kind: "ConfirmStroke", id: "A.1", event: "add1", instrument: "stylus", pressure: 750 }, "confirmed"],
  [2, { kind: "UndoOwnStroke", id: "A.1", event: "wrong-undo" }, "refused-author"],
  [1, { kind: "UndoOwnStroke", id: "A.1", event: "u1" }, "undone"],
  [1, { kind: "Redeliver", ref: "u1" }, "already-folded"],
  [1, { kind: "CopyOwnStroke", id: "A.2", copy_of: "A.1", event: "copy1" }, "copied"],
];

function step(guestApp, index) {
  const [author, input, expected] = steps[index];
  guestApp.update(author, JSON.stringify(input));
  const record = guestApp.records();
  assert.equal(record.outcome, expected, input.kind);
  if (index < 2) assert.deepEqual(record.visible_strokes, []);
  if (index === 2 || index === 3) {
    assert.deepEqual(record.visible_strokes.map(stroke => [stroke.id, stroke.author, stroke.pressure]),
      [["A.1", 1, [750]]]);
    assert.deepEqual(record.visible_strokes[0].points, [[10, 20], [15, 25]]);
  }
  if (index === 4 || index === 5) {
    assert.deepEqual(record.visible_strokes, []);
    assert.deepEqual(record.tombstones, ["A.1"]);
  }
  if (index === 6) {
    assert.deepEqual(record.tombstones, ["A.1"]);
    assert.deepEqual(record.visible_strokes.map(stroke => [stroke.id, stroke.author, stroke.copy_of]),
      [["A.2", 1, "A.1"]]);
  }
  return record;
}

for (const [from, to] of [["plaza", "web"], ["web", "plaza"]]) {
  const running = await open(bytes, from, 7);
  const uninterrupted = await open(bytes, to, 7);
  let checkpoint;
  for (let i = 0; i < 3; i++) {
    assert.deepEqual(step(running, i), step(uninterrupted, i));
    checkpoint = running.snapshot();
    assert.equal(checkpoint, uninterrupted.snapshot());
    if (i < 2) assert.deepEqual(JSON.parse(checkpoint).strokes, []);
  }
  const received = await open(bytes, to, 12);
  received.restore(checkpoint);
  assert.equal(received.snapshot(), checkpoint);
  for (let i = 3; i < steps.length; i++) {
    assert.deepEqual(step(received, i), step(uninterrupted, i));
    assert.equal(received.snapshot(), uninterrupted.snapshot());
  }
  console.log("SKETCH_GUEST_SCENARIO_OK", JSON.stringify({
    from, to, actions: steps.length, finalSha256: createHash("sha256").update(received.snapshot()).digest("hex"),
  }));
}
