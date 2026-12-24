/** Regenerate the checked-in compatibility corpus from the actual editor schemas. */
import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { Fragment, Node, Slice } from "prosemirror-model";
import { Mapping, Transform, type Step } from "prosemirror-transform";
import { rawSchema, richSchema } from "../editor";

const schemaByMode = { rich: richSchema, raw: rawSchema } as const;

function generated(mode: keyof typeof schemaByMode, baseJSON: unknown, edits: (tr: Transform) => void) {
  const schema = schemaByMode[mode];
  const base = Node.fromJSON(schema, baseJSON);
  const transform = new Transform(base);
  edits(transform);
  return {
    mode,
    base: base.toJSON(),
    steps: transform.steps.map((step) => step.toJSON()),
    accepted: true,
    final: transform.doc.toJSON(),
  };
}

/**
 * Rebase `steps` (authored against the same base as `overSteps`) onto
 * the document produced by `overSteps`, mapping each step through the
 * ones already crossed. Mirrors the convergence replay in
 * prosemirror-step-corpus.test.ts — the two must agree, and the
 * generator refuses to emit a case whose two merge orders diverge.
 */
function rebaseOnto(base: Node, overSteps: readonly Step[], steps: readonly Step[]): Node {
  let doc = base;
  for (const step of overSteps) {
    const applied = step.apply(doc);
    if (applied.failed || !applied.doc) throw new Error(`base step failed: ${applied.failed}`);
    doc = applied.doc;
  }
  let mapping = new Mapping();
  for (const step of overSteps) mapping.appendMap(step.getMap());
  for (const step of steps) {
    const mapped = step.map(mapping);
    const crossed = new Mapping();
    crossed.appendMap(step.getMap().invert());
    crossed.appendMapping(mapping);
    if (mapped) {
      const applied = mapped.apply(doc);
      if (applied.failed || !applied.doc) throw new Error(`rebased step failed: ${applied.failed}`);
      doc = applied.doc;
      crossed.appendMap(mapped.getMap());
    }
    mapping = crossed;
  }
  return doc;
}

function generatedTwoClient(
  mode: keyof typeof schemaByMode,
  baseJSON: unknown,
  editsA: (tr: Transform) => void,
  editsB: (tr: Transform) => void,
) {
  const schema = schemaByMode[mode];
  const base = Node.fromJSON(schema, baseJSON);
  const transformA = new Transform(base);
  editsA(transformA);
  const transformB = new Transform(base);
  editsB(transformB);
  const finalAB = rebaseOnto(base, transformA.steps, transformB.steps);
  const finalBA = rebaseOnto(base, transformB.steps, transformA.steps);
  if (JSON.stringify(finalAB.toJSON()) !== JSON.stringify(finalBA.toJSON())) {
    throw new Error(`two-client case for ${mode} does not converge at generation time`);
  }
  return {
    mode,
    base: base.toJSON(),
    stepsA: transformA.steps.map((step) => step.toJSON()),
    stepsB: transformB.steps.map((step) => step.toJSON()),
    accepted: true,
    final: finalAB.toJSON(),
  };
}

const richBase = { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "hello" }] }] };
const richWorldBase = {
  type: "doc",
  content: [{ type: "paragraph", content: [{ type: "text", text: "hello world" }] }],
};
const rawBase = {
  type: "doc",
  content: [{ type: "code_block", attrs: { language: "txt" }, content: [{ type: "text", text: "hello" }] }],
};

const cases = [
  generated("rich", richBase, (tr) => {
    tr.insert(6, richSchema.text("!")).insert(7, richSchema.text("?"));
  }),
  generated("raw", rawBase, (tr) => {
    tr.insert(6, rawSchema.text("!")).insert(7, rawSchema.text("?"));
  }),
  // Two-client interleavings (#26250): both clients edit the same base
  // concurrently; the corpus final is the converged document both
  // merge orders must reach.
  generatedTwoClient(
    "rich",
    richWorldBase,
    (tr) => {
      tr.insert(12, richSchema.text("!"));
    },
    (tr) => {
      tr.insert(1, richSchema.text(">> "));
    },
  ),
  generatedTwoClient(
    "rich",
    richWorldBase,
    (tr) => {
      tr.replace(1, 6, new Slice(Fragment.from(richSchema.text("HELLO")), 0, 0));
    },
    (tr) => {
      tr.insert(12, richSchema.text("?"));
    },
  ),
  generatedTwoClient(
    "raw",
    rawBase,
    (tr) => {
      tr.insert(6, rawSchema.text("!"));
    },
    (tr) => {
      tr.delete(1, 2);
    },
  ),
  generatedTwoClient(
    "rich",
    richWorldBase,
    (tr) => {
      tr.insert(6, richSchema.text("-")).insert(7, richSchema.text("-"));
    },
    (tr) => {
      tr.replace(7, 12, new Slice(Fragment.from(richSchema.text("there")), 0, 0));
    },
  ),
  {
    mode: "rich",
    base: richBase,
    steps: [{ stepType: "not-a-prosemirror-step", from: 1, to: 1 }],
    accepted: false,
    rejection: "unknown-step-type",
  },
  {
    mode: "rich",
    base: richBase,
    steps: [{ stepType: "replace", from: 6, to: 6, slice: { content: [{ type: "not-a-schema-node" }] } }],
    accepted: false,
    rejection: "unknown-node-in-slice",
  },
  {
    mode: "rich",
    base: richBase,
    steps: [{ stepType: "replace", from: 99, to: 99, slice: { content: [{ type: "text", text: "x" }] } }],
    accepted: false,
    rejection: "out-of-range-position",
  },
  {
    mode: "rich",
    base: richBase,
    steps: ["not-an-object"],
    accepted: false,
    rejection: "non-object-step",
  },
];

const output = {
  format: "prosemirror-step-corpus/v1",
  source: "Generated by generate-prosemirror-step-fixtures.ts from editor.ts schemas and prosemirror-transform.",
  cases,
};
const outputPath = resolve(import.meta.dirname, "prosemirror-step-corpus.json");
const serialized = `${JSON.stringify(output, null, 2)}\n`;
if (process.argv.includes("--check")) {
  const checkedIn = await readFile(outputPath, "utf8");
  if (checkedIn !== serialized) {
    console.error("ProseMirror fixture corpus is stale; rerun without --check.");
    process.exitCode = 1;
  }
} else {
  await writeFile(outputPath, serialized);
}
