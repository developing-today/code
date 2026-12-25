import corpus from "./test-fixtures/prosemirror-step-corpus.json";
import { Node } from "prosemirror-model";
import { Mapping, Step } from "prosemirror-transform";
import { describe, expect, it } from "vitest";
import { rawSchema, richSchema } from "./editor";

const schemas = { rich: richSchema, raw: rawSchema };

type CorpusCase = (typeof corpus.cases)[number];

function parseStep(schema: (typeof schemas)[keyof typeof schemas], stepJSON: unknown): Step {
  if (!stepJSON || typeof stepJSON !== "object" || Array.isArray(stepJSON)) {
    throw new Error("step must be an object");
  }
  return Step.fromJSON(schema, stepJSON as Parameters<typeof Step.fromJSON>[1]);
}

function applySteps(doc: Node, steps: readonly Step[]): Node {
  let current = doc;
  for (const step of steps) {
    const result = step.apply(current);
    if (result.failed || !result.doc) throw new Error(result.failed ?? "step produced no document");
    current = result.doc;
  }
  return current;
}

/**
 * Rebase `steps` (authored against the same base as `overSteps`) onto
 * the document `overSteps` produced — the two-client convergence
 * oracle for #26250: merging A's steps then B's rebased steps must
 * equal merging B's steps then A's rebased steps.
 */
function rebaseOnto(base: Node, overSteps: readonly Step[], steps: readonly Step[]): Node {
  let doc = applySteps(base, overSteps);
  let mapping = new Mapping();
  for (const step of overSteps) mapping.appendMap(step.getMap());
  for (const step of steps) {
    const mapped = step.map(mapping);
    const crossed = new Mapping();
    crossed.appendMap(step.getMap().invert());
    crossed.appendMapping(mapping);
    if (mapped) {
      doc = applySteps(doc, [mapped]);
      crossed.appendMap(mapped.getMap());
    }
    mapping = crossed;
  }
  return doc;
}

function isTwoClient(fixture: CorpusCase): fixture is CorpusCase & { stepsA: unknown[]; stepsB: unknown[] } {
  return "stepsA" in fixture && "stepsB" in fixture;
}

describe("checked-in ProseMirror compatibility corpus", () => {
  for (const fixture of corpus.cases) {
    if (isTwoClient(fixture)) {
      it(`${fixture.mode}: two-client interleaving converges to the same document in both merge orders`, () => {
        const schema = schemas[fixture.mode as keyof typeof schemas];
        const base = Node.fromJSON(schema, fixture.base);
        const stepsA = fixture.stepsA.map((stepJSON) => parseStep(schema, stepJSON));
        const stepsB = fixture.stepsB.map((stepJSON) => parseStep(schema, stepJSON));
        const mergedAB = rebaseOnto(base, stepsA, stepsB);
        const mergedBA = rebaseOnto(base, stepsB, stepsA);
        expect(mergedAB.toJSON()).toEqual(fixture.final);
        expect(mergedBA.toJSON()).toEqual(fixture.final);
      });
      continue;
    }
    it(`${fixture.mode}: ${fixture.accepted ? "accepts" : `rejects ${fixture.rejection}`}`, () => {
      const schema = schemas[fixture.mode as keyof typeof schemas];
      let doc = Node.fromJSON(schema, fixture.base);
      let rejected = false;

      for (const stepJSON of fixture.steps) {
        try {
          if (!stepJSON || typeof stepJSON !== "object" || Array.isArray(stepJSON)) {
            throw new Error("step must be an object");
          }
          const step = Step.fromJSON(schema, stepJSON);
          const result = step.apply(doc);
          if (result.failed || !result.doc) throw new Error(result.failed ?? "step produced no document");
          doc = result.doc;
        } catch {
          rejected = true;
          break;
        }
      }

      expect(rejected).toBe(!fixture.accepted);
      if (fixture.accepted) expect(doc.toJSON()).toEqual(fixture.final);
    });
  }
});
