import { Packr } from "msgpackr";
import { type Node } from "prosemirror-model";
import { ReplaceStep, Step, Transform } from "prosemirror-transform";
import { afterEach, describe, expect, it, vi } from "vitest";
import { type GraphDivergence, mergeGraphDocument } from "./collab-graph-merge";
import { previewDocumentFork } from "./collab-graph-native";
import { getSchema } from "./editor";

const pack = new Packr({ useRecords: false, structuredClone: false });
const id = (n: number) => n.toString(16).padStart(64, "0");
const schema = getSchema("rich");
const text = "abcdefgh";
function document(value = text, raw = false) {
  const s = raw ? getSchema("raw") : schema;
  return s.node("doc", null, [s.node(raw ? "code_block" : "paragraph", null, s.text(value))]);
}

function branch(head: number, source: Transform, split = false) {
  let baseVersion = 11;
  const groups = split ? source.steps.map((s) => [s]) : [source.steps];
  const batches = groups.map((steps, i) => {
    const frame = new Uint8Array(pack.pack([1, baseVersion, steps.map((step) => step.toJSON()), head]));
    const record = { operation: id(100 * head + i), baseVersion, frame };
    baseVersion += steps.length;
    return record;
  });
  return { head: id(head), pm: source.doc.toJSON(), batches };
}

function input(left: Transform, right: Transform, raw = false): GraphDivergence {
  return {
    doc: "content/raw-blake3-256." + id(4),
    mode: raw ? "raw" : "rich",
    base: { head: id(1), pm: left.before.toJSON() },
    left: branch(2, left),
    right: branch(3, right, true),
  };
}

function expectFold(result: ReturnType<typeof mergeGraphDocument>, oracle: Node, start = document()) {
  expect(result.conflicts).toEqual([]);
  expect(result.parents).toEqual([id(2), id(3)]);
  expect(result.base).toBe(id(1));
  expect(result.output?.pm).toEqual(oracle.toJSON());
  const replay = new Transform(start);
  for (const item of result.output!.steps) replay.step(Step.fromJSON(start.type.schema, item.step));
  expect(replay.doc.toJSON()).toEqual(oracle.toJSON());
}

const tr = () => new Transform(document());
const replace = (from: number, to: number, value: string) => tr().replaceWith(from, to, schema.text(value));
function overlap() {
  const left = replace(2, 5, "L").insert(7, schema.text("!"));
  const right = replace(3, 6, "R").insert(1, schema.text("?"));
  return input(left, right);
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("graph document branch transforms (#32509)", () => {
  it("reviews disjoint native edits without a choice and rejects malformed byte arrays", () => {
    const data = input(replace(1, 2, "A"), replace(6, 7, "F"));
    const wire = JSON.parse(JSON.stringify(data, (_, value) => (value instanceof Uint8Array ? [...value] : value)));
    const preview = previewDocumentFork(wire, []);
    expectFold(preview, document("AbcdeFgh"));
    expect(preview.previewOnly).toBe(true);
    expect(preview.original).toEqual(data.base.pm);
    expect(preview.left).toEqual(data.left.pm);
    expect(preview.right).toEqual(data.right.pm);
    expect(() => previewDocumentFork(wire, ["--left"])).toThrow(/Expected/);
    expect(() => previewDocumentFork(wire, ["--right", "unknown"])).toThrow();
    for (const bad of [-1, 256, 0.5, "0", null]) {
      wire.left.batches[0].frame[0] = bad;
      expect(() => previewDocumentFork(wire, [])).toThrow(/Bad native frame/);
    }
  });

  it("matches string splicing for every pair of disjoint one-character edits, in either order", () => {
    for (let i = 0; i < text.length; i++) {
      for (let j = 0; j < text.length; j++) {
        if (i === j) continue;
        const left = replace(i + 1, i + 2, "🌍"),
          right = tr().delete(j + 1, j + 2);
        const expected = [...text].map((ch, k) => (k === i ? "🌍" : k === j ? "" : ch)).join("");
        expectFold(mergeGraphDocument(input(left, right)), document(expected));
      }
    }
  });

  it("mirrors later edits inside a prior insertion across batches and a UTF-16 shift", () => {
    const left = tr().insert(2, schema.text("🦀"));
    const right = tr().insert(7, schema.text("AB")).insert(8, schema.text("!"));
    const outcome = mergeGraphDocument(input(left, right));
    expectFold(outcome, document("a🦀bcdefA!Bgh"));
    expect(outcome.output!.steps.map((item) => item.source.operation)).toEqual([id(200), id(300), id(301)]);
  });

  it("folds the raw schema without introducing a rich text node", () => {
    const base = document(text, true),
      raw = base.type.schema;
    const a = new Transform(base).insert(1, raw.text("\n"));
    const b = new Transform(base).insert(9, raw.text("\t"));
    expectFold(mergeGraphDocument(input(a, b, true)), document("\nabcdefgh\t", true), base);
  });

  it("reports exact base ranges, preserves the two independent edits under either choice", () => {
    const request = overlap(),
      result = mergeGraphDocument(request);
    expect(result.output).toBeNull();
    expect(result.conflicts).toEqual([
      {
        id: expect.any(String),
        reason: "overlap",
        left: [{ operation: id(200), offset: 0, from: 2, to: 5 }],
        right: [{ operation: id(300), offset: 0, from: 3, to: 6 }],
      },
    ]);
    const conflict = result.conflicts[0].id;
    expectFold(mergeGraphDocument(request, [{ conflict, side: "left" }]), document("?aLefgh!"));
    expectFold(mergeGraphDocument(request, [{ conflict, side: "right" }]), document("?abRfgh!"));
  });

  it("requires a separate decision for each collision and groups edits to inserted content", () => {
    const left = tr().insert(2, schema.text("AB")).insert(3, schema.text("+")).insert(11, schema.text("L"));
    const right = tr().insert(2, schema.text("Q")).insert(9, schema.text("R"));
    const request = input(left, right),
      initial = mergeGraphDocument(request);
    expect(initial.conflicts.map((c) => c.left.map((r) => r.from))).toEqual([[2, 2], [8]]);
    const [a, b] = initial.conflicts;
    const choice = { conflict: a.id, side: "right" } as const;
    expect(mergeGraphDocument(request, [choice])).toMatchObject({ conflicts: [b], output: null });
    expectFold(mergeGraphDocument(request, [choice, { conflict: b.id, side: "left" }]), document("aQbcdefgLh"));
  });

  it("detects mark and node attribute targets even when their maps are empty", () => {
    const mark = tr().addMark(3, 6, schema.marks.strong.create());
    const rich = input(mark, replace(4, 5, "Q"));
    expect(mergeGraphDocument(rich).conflicts[0].left[0]).toMatchObject({ from: 3, to: 6 });
    const raw = document(text, true);
    const attr = (lang: string) => new Transform(raw).setNodeAttribute(0, "language", lang);
    const result = mergeGraphDocument(input(attr("rs"), attr("ts"), true));
    expect(result.conflicts[0].left[0]).toMatchObject({ from: 0, to: 1 });
    expect(result.output).toBeNull();
  });

  it("surfaces a failed transformation without returning an already-applied prefix", () => {
    const request = input(replace(2, 3, "Q"), replace(6, 7, "W"));
    const original = ReplaceStep.prototype.map;
    vi.spyOn(ReplaceStep.prototype, "map").mockImplementationOnce(original).mockReturnValueOnce(null);
    const result = mergeGraphDocument(request);
    expect(result.output).toBeNull();
    expect(result.conflicts[0]).toMatchObject({
      reason: "transform",
      left: [],
      right: [{ operation: id(300), offset: 0, from: 6, to: 7 }],
    });
  });

  it("rejects duplicate, stale, extraneous and invalid choices", () => {
    const request = overlap(),
      conflict = mergeGraphDocument(request).conflicts[0].id;
    const pick = { conflict, side: "left" } as const;
    expect(() => mergeGraphDocument(request, [pick, pick])).toThrow(/decision/);
    expect(() => mergeGraphDocument(request, [{ conflict, side: "bogus" as "left" }])).toThrow(/decision/);
    expect(() => mergeGraphDocument(request, [{ ...pick, conflict: "unknown" }])).toThrow(/stale/);
    request.right.head = id(85);
    expect(() => mergeGraphDocument(request, [pick])).toThrow(/stale/);
  });

  it("refuses wrong pins, reused operations, altered folds, bad offsets and oversized paths", () => {
    const a = overlap();
    a.left.head = a.base.head;
    expect(() => mergeGraphDocument(a)).toThrow(/pins/);
    const b = overlap();
    b.right.batches[0].operation = b.left.batches[0].operation;
    expect(() => mergeGraphDocument(b)).toThrow(/operation/);
    const c = overlap();
    c.right.pm = c.left.pm;
    expect(() => mergeGraphDocument(c)).toThrow(/fold/);
    const d = overlap();
    d.left.batches[0].baseVersion++;
    expect(() => mergeGraphDocument(d)).toThrow(/base version/);
    const e = overlap();
    e.right.batches = Array(129).fill(e.right.batches[0]);
    expect(() => mergeGraphDocument(e)).toThrow(/batch count/);
    const f = overlap();
    f.left.batches[0].frame = new Uint8Array(4 * 1024 * 1024 + 1);
    expect(() => mergeGraphDocument(f)).toThrow(/frame budget/);
  });
});
