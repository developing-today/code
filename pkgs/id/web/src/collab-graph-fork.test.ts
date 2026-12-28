import { describe, expect, it } from "vitest";
import { graphDocumentRevision } from "./collab-graph-fork";
import { savedPM } from "./collab-graph";
import { documentFork } from "./test-fixtures/document-fork";

describe("private Explorer document proposals (#32509)", () => {
  it("requires current native evidence for each private catalog branch", () => {
    const { base, left, right, documentRevision, revoke } = documentFork("reader");
    const input = { base, output: left, classification: "private" };
    expect(documentRevision(input, "reader")).toBe(true);
    expect(documentRevision({ ...input, output: right }, "reader")).toBe(true);
    expect(documentRevision({ ...input, base: right }, "reader")).toBe(false);
    expect(documentRevision({ ...input, classification: "public" }, "reader")).toBe(false);
    expect(documentRevision({ ...input, output: { ...left, bytes: right.bytes } }, "reader")).toBe(false);
    expect(() => documentRevision(input, "stranger")).toThrow();
    revoke();
    expect(() => documentRevision(input, "reader")).toThrow();
  });

  it("shows source ranges and binds the selected fold with both signed heads", () => {
    const { base, left, right, documentMerge, path } = documentFork("reader");
    const inputs = { base, left, right, resolutions: [] };
    const plan = documentMerge(inputs, "reader");
    expect(plan.output).toBeNull();
    expect(plan.changes.left).toHaveLength(1);
    expect(plan.changes.right).toHaveLength(2);
    expect(plan.conflicts).toHaveLength(1);
    expect(plan.conflicts[0]).toMatchObject({ start: 3, end: 8, base: "brown", reason: "overlap" });
    expect(plan.conflicts[0].left).toContain("blue");
    expect(plan.conflicts[0].right).toContain("green");
    const { conflict } = plan.conflicts[0];
    const pick = (choice: "left" | "right") =>
      documentMerge({ ...inputs, resolutions: [{ conflict, choice }] }, "reader");
    const a = pick("left"),
      b = pick("right");
    expect(a).toEqual(pick("left"));
    expect(a.output!.bytes).toEqual(
      savedPM({ type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "a blue cat!" }] }] }),
    );
    expect(b.output!.bytes).toEqual(savedPM(path.right.pm));
    expect(b.output!.id).not.toBe(right.id);
    expect(a.proof).not.toBe(b.proof);
    expect(a.proof).not.toBe(plan.proof);
    expect(b.conflicts).toEqual([]);
    expect(graphDocumentRevision(path.doc, { ...path.left, head: path.right.head }).id).not.toBe(left.id);
  });

  it("refuses swapped identities, stale decisions, changed bytes, text edits and expired access", () => {
    const { base, left, right, documentMerge, revoke } = documentFork("reader");
    const inputs = { base, left, right, resolutions: [] };
    const { conflict } = documentMerge(inputs, "reader").conflicts[0];
    expect(() => documentMerge({ ...inputs, left: right, right: left }, "reader")).toThrow(/binding/);
    expect(() => documentMerge({ ...inputs, left: { ...left, bytes: right.bytes } }, "reader")).toThrow(/binding/);
    expect(() => documentMerge({ ...inputs, right: { ...right, document: "other" } }, "reader")).toThrow(/binding/);
    expect(() => documentMerge({ ...inputs, resolutions: [{ conflict, choice: "edit" as "left" }] }, "reader")).toThrow(
      /resolution/,
    );
    expect(() => documentMerge({ ...inputs, resolutions: [{ conflict: "stale", choice: "left" }] }, "reader")).toThrow(
      /resolution/,
    );
    expect(() => documentMerge(inputs, "guest")).toThrow(/reader/);
    revoke();
    expect(() => documentMerge(inputs, "reader")).toThrow(/reader/);
  });
});

it("binds imported frame arrays to their native descriptor instead of the synthetic fixture", () => {
  const { path } = documentFork("reader");
  path.doc = "content/raw-blake3-256." + "b".repeat(64);
  const native = JSON.parse(JSON.stringify(path, (_key, value) => (value instanceof Uint8Array ? [...value] : value)));
  const { documentMerge, base, left, right } = documentFork("reader", native);
  for (const item of [base, left, right]) expect(item.document).toBe(path.doc);
  expect(documentMerge({ base, left, right, resolutions: [] }, "reader").conflicts).toHaveLength(1);
  native.left.batches[0].frame[1] = 257;
  expect(() => documentFork("reader", native)).toThrow(/native frame/);
});
