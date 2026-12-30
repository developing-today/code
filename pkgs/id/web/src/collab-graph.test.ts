import { Unpackr } from "msgpackr";
import { Node } from "prosemirror-model";
import { Step } from "prosemirror-transform";
import { describe, expect, it } from "vitest";
import { MAX_STEPS_MESSAGE_BYTES, MAX_STEPS_PER_MESSAGE } from "./collab-step-budget";
import { getSchema } from "./editor";
import vectors from "./test-fixtures/collab-graph-v1.json";
import records from "./test-fixtures/collab-graph-v1.schema.json";
import corpus from "./test-fixtures/prosemirror-step-corpus.json";

// The editor is the document oracle. The saved bytes are pinned separately
// in the vectors using the Rust pretty-printer's map order for these keys.
function savedBytes(doc: Node) {
  return JSON.stringify(
    doc.toJSON(),
    (_, value) => {
      if (!value || typeof value !== "object" || Array.isArray(value)) return value;
      return Object.fromEntries(
        Object.keys(value)
          .sort()
          .map((key) => [key, value[key]]),
      );
    },
    2,
  );
}

describe("graph document interchange (#32506)", () => {
  it("pins the corpus version, success and rollback examples and the editor's wire limits", () => {
    expect(vectors.format).toBe("id.collab.interop/v1");
    expect(vectors.source).toBe(corpus.format);
    expect(vectors.cases.map((item) => item.name)).toEqual(["rich-two-steps", "raw-two-steps", "reject-entire-batch"]);
    const limits = records.$defs.batch.properties;
    expect(limits.steps.maximum).toBe(MAX_STEPS_PER_MESSAGE);
    expect(limits.stepBytes.maximum).toBe(MAX_STEPS_MESSAGE_BYTES);
    expect(limits.frameBytes.maximum).toBe(1024 * 1024);
  });

  for (const vector of vectors.cases) {
    it(vector.name, () => {
      const { mode, expected } = vector;
      if (mode !== "rich" && mode !== "raw") throw Error("unknown fixture mode");
      const schema = getSchema(mode);
      const base = corpus.cases[vector.baseCase];
      if (!base.accepted || !("final" in base)) throw Error("missing corpus result");
      expect(base.mode).toBe(mode);
      const sourceSteps = vector.stepIndices.map(([row, column]) => {
        const source = corpus.cases[row];
        if (source.mode !== mode || !("steps" in source) || !source.steps) throw Error("invalid corpus reference");
        return source.steps[column];
      });
      const frame = Buffer.from(vector.frameHex, "hex");
      expect(frame.toString("hex")).toBe(vector.frameHex);
      expect(frame.byteLength).toBe(vector.frameBytes);
      // These short vectors have a fixarray header, two positive fixints,
      // a steps fixarray and one final fixint. Count the original step
      // bytes. Re-encoding a map can change its header size.
      expect([...frame.subarray(0, 4)]).toEqual([0x94, 1, 0, 0x90 + sourceSteps.length]);
      expect(frame.at(-1)).toBe(7);
      expect(frame.subarray(4, -1).byteLength).toBe(vector.stepBytes);
      const unpackr = new Unpackr({ useRecords: false, structuredClone: true });
      const decoded: unknown = unpackr.unpack(frame);
      expect(decoded).toEqual([1, 0, sourceSteps, 7]);
      if (!Array.isArray(decoded) || !Array.isArray(decoded[2])) throw Error("missing steps");
      const steps: unknown[] = decoded[2];
      const original = Node.fromJSON(schema, base.base);
      let draft = original;
      let refusedAt: number | null = null;
      for (const [index, raw] of steps.entries()) {
        const step = Step.fromJSON(schema, raw as Parameters<typeof Step.fromJSON>[1]);
        try {
          const result = step.apply(draft);
          if (result.doc && !result.failed) {
            draft = result.doc;
            continue;
          }
        } catch (error) {
          if (!(error instanceof RangeError)) throw error;
        }
        refusedAt = index;
        break;
      }
      expect(refusedAt).toBe(expected.refusedAt);
      expect(refusedAt === null ? 1 : 0).toBe(expected.operations);
      expect(refusedAt === null ? steps.length : 0).toBe(expected.version);
      const committed = refusedAt === null ? draft : original;
      if (refusedAt === null) expect(committed.toJSON()).toEqual(base.final);
      else expect(draft.eq(original)).toBe(false); // The valid prefix really changed the draft.
      const bytes = savedBytes(committed);
      expect(bytes).toBe(expected.pmJson);
      expect(Buffer.byteLength(bytes, "utf8")).toBe(expected.size);
      const recovered = Node.fromJSON(schema, JSON.parse(bytes));
      recovered.check();
      expect(recovered.eq(committed)).toBe(true);
      expect(savedBytes(recovered)).toBe(expected.pmJson);
    });
  }
});
