import assert from "node:assert/strict";
import test from "node:test";
import { assertSemanticDocument } from "./semantic-document-contract.mjs";

const doc = {
  kind: "semantic",
  version: 1,
  title: "Example",
  root: { kind: "document", children: [] },
  actions: [],
};
const raw = JSON.stringify(doc);

test("accepts one semantic document and trailing JSON whitespace", () => {
  assert.deepEqual(assertSemanticDocument(raw + "\n ", "example guest"), doc);
});

test("rejects terminal buttons after an otherwise valid semantic document", () => {
  assert.throws(() => assertSemanticDocument(raw + "\n[Example] [Challenge]", "example guest"),
    /example guest must emit one complete JSON document/);
});

test("rejects a second document and an unsupported semantic version", () => {
  assert.throws(() => assertSemanticDocument(raw + "\n" + raw, "example guest"), /one complete JSON document/);
  assert.throws(() => assertSemanticDocument(JSON.stringify({ ...doc, version: 99 }), "example guest"),
    /unsupported semantic version/);
});
