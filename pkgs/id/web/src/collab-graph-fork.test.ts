import { describe, expect, it } from "vitest";
import { graphDocumentBranches, graphDocumentRevision, historyRevision } from "./collab-graph-fork";
import { savedPM } from "./collab-graph";
import { documentFork, nextDocumentFork } from "./test-fixtures/document-fork";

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

it("reopens an earlier merge under its catalog identity for the next two signed edits", () => {
  const actor = "owner";
  const first = documentFork(actor);
  const { base, left, right } = first;
  const old = { base, left, right, resolutions: [] };
  const { conflict } = first.documentMerge(old, actor).conflicts[0];
  const result = first.documentMerge({ ...old, resolutions: [{ conflict, choice: "left" }] }, actor).output!;
  const next = nextDocumentFork();
  expect(result.bytes).toEqual(savedPM(next.base.pm));
  function row(tip: typeof next.base) {
    const pin = graphDocumentRevision(next.doc, tip);
    return {
      object: pin.id,
      checkpointObject: pin.id,
      parents: [next.base.head],
      snapshot: pin.file.hash,
      bytes: pin.bytes.length,
      merge: null,
    };
  }
  const previous = {
    ...row(next.base),
    object: result.id,
    parents: [first.path.left.head, first.path.right.head],
    merge: { receipt: { target: result.id, base: first.path.base.head, objects: [base.id, left.id, right.id] } },
  };
  const revisions = {
    [next.base.head]: previous,
    [next.left.head]: row(next.left),
    [next.right.head]: row(next.right),
  };
  const current = { doc: next.doc, revisions };
  const adapter = graphDocumentBranches(
    () => next,
    "private",
    (reader) => {
      if (reader !== actor) throw Error("Reader denied");
      return current;
    },
  );
  const pins = adapter.read(actor);
  expect(pins.base.id).toBe(result.id);
  expect(pins.base.file).toEqual(result.file);
  expect(pins.base.id).not.toBe(previous.checkpointObject);
  expect(historyRevision(next.doc, next.base, previous, previous.checkpointObject).id).toBe(previous.checkpointObject);
  expect(() => historyRevision(next.doc, next.base, previous, right.id)).toThrow(/history selection/);
  const input = { base: pins.base, output: pins.left, classification: "private" };
  expect(adapter.documentRevision(input, actor)).toBe(true);
  expect(adapter.documentRevision({ ...input, base: { ...pins.base, id: previous.checkpointObject } }, actor)).toBe(
    false,
  );
  const plan = { ...pins, resolutions: [] };
  const joined = adapter.documentMerge(plan, actor);
  expect(joined.conflicts).toEqual([]);
  expect(new TextDecoder().decode(joined.output!.bytes)).toContain("a pink dog!");
  expect(() => adapter.documentMerge(plan, "different")).toThrow(/denied/);
  previous.parents.reverse();
  expect(() => adapter.documentMerge(plan, actor)).toThrow(/history object/);
  previous.parents.reverse();
  previous.snapshot = right.file.hash;
  expect(() => adapter.documentRevision(input, actor)).toThrow(/history checkpoint/);
  previous.snapshot = result.file.hash;
  current.doc = "another";
  expect(() => adapter.read(actor)).toThrow(/history document/);
});
