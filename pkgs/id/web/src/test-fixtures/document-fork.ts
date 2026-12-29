// Synthetic projection for the private Explorer browser test. No keys or
// authority data cross into the rendered page. The actual catalog signs.
import { Packr } from "msgpackr";
import { graphDocumentBranches } from "../collab-graph-fork";
import { type GraphDivergence } from "../collab-graph-merge";
import { graphProjection } from "../collab-graph-native";
export { graphProjection } from "../collab-graph-native";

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
  let enabled = true;
  const branches = graphDocumentBranches((reader) => {
    if (reader !== actor || !enabled) throw Error("Unauthenticated reader");
    return path;
  }, "private");
  return {
    ...branches,
    ...branches.read(actor),
    revoke() {
      enabled = false;
    },
  };
}

// Fork the result of accepting the left overlap in documentFork.
export function nextDocumentFork(): GraphDivergence {
  return {
    doc: document,
    mode: "rich",
    base: { head: id(4), pm: pm("a blue cat!") },
    left: { head: id(5), pm: pm("a blue dog!"), batches: [batch(12, replace(8, 11, "dog"))] },
    right: { head: id(6), pm: pm("a pink cat!"), batches: [batch(13, replace(3, 7, "pink"))] },
  };
}
