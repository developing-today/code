// Guest-facing test oracle. parseView deliberately falls back to text for
// malformed input, which is right for users but must not mask a producer bug.
import assert from "node:assert/strict";
import { parseView } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

export function assertSemanticDocument(raw, producer) {
  assert.equal(typeof raw, "string", producer + " must produce a string");
  let doc;
  assert.doesNotThrow(() => { doc = JSON.parse(raw); },
    producer + " must emit one complete JSON document without terminal text");
  assert.equal(doc?.kind, "semantic", producer + " must emit a semantic view");
  assert.ok(doc.version === 1 || doc.version === 2, producer + " uses an unsupported semantic version");
  assert.ok(doc.root && typeof doc.root === "object" && !Array.isArray(doc.root), producer + " has no semantic root");
  assert.ok(Array.isArray(doc.actions), producer + " must supply an action list");
  assert.equal(parseView(raw).kind, "semantic", producer + " must be accepted by the player parser");
  return doc;
}
