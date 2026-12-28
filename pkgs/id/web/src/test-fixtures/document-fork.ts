// Synthetic projection for the private Explorer browser test. No keys or
// authority data cross into the rendered page. The actual catalog signs.
import { Packr } from "msgpackr";
import { graphDocumentMerge, graphDocumentRevision } from "../collab-graph-fork";
import { type GraphDivergence } from "../collab-graph-merge";

const id = (n: number) => n.toString(16).padStart(64, "0");
const document = "content/raw-blake3-256." + id(7);
const pm = (text: string) => ({ type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text }] }] });
const replace = (from: number, to: number, text: string) => ({
  stepType: "replace",
  from,
  to,
  slice: { content: [{ type: "text", text }] },
});
const wire = new Packr({ useRecords: false, structuredClone: false });
function batch(n: number, ...steps: ReturnType<typeof replace>[]) {
  return { operation: id(n), baseVersion: 0, frame: new Uint8Array(wire.pack([1, 0, steps, n])) };
}

export function graphProjection(input: GraphDivergence) {
  const path = structuredClone(input);
  for (const side of [path.left, path.right]) {
    for (const batch of side.batches) {
      if (
        !Array.isArray(batch.frame) ||
        batch.frame.length > 1024 * 1024 ||
        !batch.frame.every((n) => Number.isInteger(n) && n >= 0 && n <= 255)
      )
        throw Error("Bad native frame");
      batch.frame = new Uint8Array(batch.frame);
    }
  }
  return path;
}

export function documentFork(actor: string, native?: GraphDivergence) {
  const path: GraphDivergence = native
    ? graphProjection(native)
    : {
        doc: document,
        mode: "rich",
        base: { head: id(1), pm: pm("a brown cat") },
        left: { head: id(2), pm: pm("a blue cat"), batches: [batch(10, replace(3, 8, "blue"))] },
        right: {
          head: id(3),
          pm: pm("a green cat!"),
          batches: [batch(11, replace(3, 8, "green"), replace(12, 12, "!"))],
        },
      };
  const revision = (tip: GraphDivergence["base"]) => ({
    ...graphDocumentRevision(path.doc, tip),
    document: path.doc,
    classification: "private",
  });
  const base = revision(path.base),
    left = revision(path.left),
    right = revision(path.right);
  let enabled = true;
  const documentMerge = graphDocumentMerge((_pins, reader) => {
    if (reader !== actor || !enabled) throw Error("Unauthenticated reader");
    return { path, objects: [base.id, left.id, right.id] };
  });
  return {
    documentMerge,
    base,
    left,
    right,
    path,
    revoke() {
      enabled = false;
    },
  };
}
