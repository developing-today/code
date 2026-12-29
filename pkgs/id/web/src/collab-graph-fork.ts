// #32509. Private GraphForks.documentMerge hook. The host supplies the
// authenticated native projection for the reader on each preview and
// each admission check. Guest data never supplies revisions or a signer.
import { Mapping, Step } from "prosemirror-transform";
// @ts-expect-error Shared graph pack is plain JavaScript.
import { descriptor, digest } from "../../../id-explorer/graph/pack.mjs";
// @ts-expect-error Shared catalog is plain JavaScript.
import { graphRecord } from "../../../id-explorer/src/namespace-registry.mjs";
import { savedPM } from "./collab-graph";
import { graphNode, requireGraph } from "./collab-graph-frame";
import { type GraphDivergence, type GraphResolution, mergeGraphDocument } from "./collab-graph-merge";

type Revision = { id: string; document: string; bytes: Uint8Array };
type Choice = { conflict: string; choice: GraphResolution["side"] };
type Request = { base: Revision; left: Revision; right: Revision; resolutions: Choice[] };
type Pins = { doc: string; base: string; left: string; right: string };
type Resolve = (
  pins: Pins,
  actor: string,
) => {
  path: GraphDivergence;
  // Registered catalog IDs for the exact native pins, in base/left/right
  // order. A previous merged checkpoint retains its catalog object ID.
  objects: [string, string, string];
};

function fileFor(pm: unknown, source: string) {
  const bytes = savedPM(pm);
  const file = {
    kind: "file",
    format: "record",
    label: "id.collab.snapshot/v1",
    sources: [source],
    hash: digest(bytes),
    size: bytes.length,
  };
  return { file, bytes, id: descriptor(file) as string };
}

// Use for original and fork checkpoints after the host verifies the note.
// Identical content at two signed heads still has two revision IDs.
export function graphDocumentRevision(doc: string, tip: GraphDivergence["base"]) {
  const source = graphRecord({ schema: "id.collab.revision/v1", doc, head: tip.head }).id;
  return fileFor(tip.pm, source);
}

function same(bytes: Uint8Array, pm: unknown) {
  const expected = savedPM(pm);
  return bytes.length === expected.length && bytes.every((value, i) => value === expected[i]);
}

// These rows must come from the native authenticated document history,
// never the guest or a catalog decision. A merge has two valid identities:
// its retained publication and the same signed checkpoint registered anew.
type HistoryRow = {
  parents: string[];
  snapshot: string;
  bytes: number;
  object: string;
  checkpointObject: string;
  merge: null | { receipt: { base: string; objects: string[]; target: string } };
};
type History = { doc: string; revisions: Record<string, HistoryRow> };

export function historyRevision(doc: string, tip: GraphDivergence["base"], row: HistoryRow, selected?: string) {
  const checkpoint = graphDocumentRevision(doc, tip);
  requireGraph(
    row &&
      row.checkpointObject === checkpoint.id &&
      row.snapshot === checkpoint.file.hash &&
      row.bytes === checkpoint.bytes.length,
    "history checkpoint",
  );
  let published = checkpoint;
  if (row.merge !== null) {
    const { receipt } = row.merge;
    const [base, left, right] = receipt.objects;
    requireGraph(
      receipt.objects.length === 3 &&
        new Set(receipt.objects).size === 3 &&
        row.parents.length === 2 &&
        row.parents[0] !== row.parents[1] &&
        receipt.target === row.object,
      "history parents",
    );
    const source = graphRecord({
      schema: "id.collab.merge-parents/v1",
      doc,
      base,
      left,
      right,
      baseHead: receipt.base,
      parents: row.parents,
    }).id;
    published = fileFor(tip.pm, source);
  }
  requireGraph(published.id === row.object, "history object");
  if (selected === checkpoint.id) return checkpoint;
  requireGraph(selected === undefined || selected === published.id, "history selection");
  return published;
}

// Owner-local divergence. The host reloads an authenticated native
// projection on every catalog operation. A snapshot or a matching document
// label alone cannot authorize the creation of a new fork relationship.
export function graphDocumentBranches(
  load: (actor: string) => GraphDivergence,
  classification: string,
  history?: (actor: string) => History,
) {
  function read(actor: string) {
    const path = load(actor);
    const current = history?.(actor);
    if (history) requireGraph(current?.doc === path.doc && classification === "private", "history document");
    const revision = (tip: GraphDivergence["base"]) => ({
      ...(current ? historyRevision(path.doc, tip, current.revisions[tip.head]) : graphDocumentRevision(path.doc, tip)),
      document: path.doc,
      classification,
    });
    const base = revision(path.base),
      left = revision(path.left),
      right = revision(path.right);
    return { path, base, left, right };
  }
  const documentMerge = graphDocumentMerge((_pins, actor) => {
    const { base, left, right, path } = read(actor);
    return { path, objects: [base.id, left.id, right.id] };
  });
  type Input = { base: Revision; output: Omit<Revision, "document">; classification: string };
  function documentRevision(input: Input, actor: string) {
    const { path, base, left, right } = read(actor);
    const { output } = input;
    if (
      input.base.document !== path.doc ||
      input.classification !== classification ||
      input.base.id !== base.id ||
      !same(input.base.bytes, path.base.pm)
    )
      return false;
    // Prove that both authenticated step paths fold from this exact base.
    mergeGraphDocument(path);
    return (
      (output.id === left.id && same(output.bytes, path.left.pm)) ||
      (output.id === right.id && same(output.bytes, path.right.pm))
    );
  }
  return { read, documentRevision, documentMerge };
}

export function graphDocumentMerge(resolve: Resolve) {
  return ({ base, left, right, resolutions }: Request, actor: string) => {
    const pins = { doc: base.document, base: base.id, left: left.id, right: right.id };
    const { path, objects } = resolve({ ...pins }, actor);
    const tips = [path.base, path.left, path.right];
    requireGraph(
      [base, left, right].every(
        (item, i) => item.document === path.doc && item.id === objects[i] && same(item.bytes, tips[i].pm),
      ),
      "fork binding",
    );

    const initial = mergeGraphDocument(path);
    const ids = (key: string) => graphRecord({ schema: "id.collab.conflict/v1", ...pins, key }).id as string;
    const available = new Map(initial.conflicts.filter((c) => c.reason === "overlap").map((c) => [ids(c.id), c.id]));
    requireGraph(resolutions.length <= available.size, "fork resolution count");
    const decisions = resolutions.map((item) => {
      const conflict = available.get(item.conflict);
      requireGraph(
        conflict && Object.keys(item).length === 2 && ["left", "right"].includes(item.choice),
        "fork resolution",
      );
      available.delete(item.conflict);
      return { conflict, side: item.choice };
    });
    const result = decisions.length ? mergeGraphDocument(path, decisions) : initial;
    const { changes } = result;
    const before = graphNode(path.mode, path.base.pm);
    function project(side: "left" | "right") {
      const after = graphNode(path.mode, path[side].pm);
      const map = new Mapping();
      for (const edit of changes[side]) map.appendMap(Step.fromJSON(before.type.schema, edit.step).getMap());
      return (from: number, to: number) => after.textBetween(map.map(from, -1), map.map(to, 1), "\n", "•");
    }
    const projectLeft = project("left"),
      projectRight = project("right");
    const conflicts = result.conflicts.map((problem) => {
      const ranges = [...problem.left, ...problem.right];
      const start = Math.min(...ranges.map((r) => r.from)),
        end = Math.max(...ranges.map((r) => r.to));
      const original = before.textBetween(start, end, "\n", "•");
      return {
        conflict: ids(problem.id),
        start,
        end,
        reason: problem.reason,
        base: start === end ? "Insertion at " + start : original,
        left: projectLeft(start, end) || "(removed)",
        right: projectRight(start, end) || "(removed)",
      };
    });
    const lineage = graphRecord({
      schema: "id.collab.merge-parents/v1",
      ...pins,
      baseHead: result.base,
      parents: result.parents,
    }).id;
    const output = result.output ? fileFor(result.output.pm, lineage) : null;
    const proof = graphRecord({
      schema: "id.collab.merge/v1",
      lineage,
      choices: decisions,
      unresolved: conflicts.map((c) => c.conflict),
      steps: result.output?.steps ?? [],
      target: output?.id ?? null,
    }).id;
    return { proof, conflicts, output, changes };
  };
}

// @ts-expect-error Shared catalog verification is plain JavaScript.
import { verifyFork } from "../../../id-explorer/src/graph-forks.mjs";

type CatalogRecord = {
  id: string;
  signed: {
    event: {
      actor: string;
      namespace: string;
      era: string;
      operation: string;
      data: {
        classification: string;
        base: string;
        parents: string[];
        target: string;
        proof: string;
        resolutions: Choice[];
      };
    };
  };
  receipt: { event: { key: string } };
  evidence: { document: string };
};
type CatalogAuthority = {
  home: string;
  actor: string;
  namespace: string;
  era: string;
  signer: string;
  classification: string;
  objects: [string, string, string];
};

// The host resolves authority independently of the signed record and
// supplies the current verified native branch projection under the writer.
// Check the receipt and rerun every transform before returning any PM.
export async function replayDocumentMerge(
  path: GraphDivergence,
  catalog: string,
  record: CatalogRecord,
  authority: CatalogAuthority,
) {
  const source = structuredClone(path);
  const signed = structuredClone(record);
  const auth = structuredClone(authority);
  requireGraph(signed.id === catalog && (await verifyFork(signed, auth.home)), "catalog signature");
  const { actor, namespace, era, operation, data } = signed.signed.event;
  requireGraph(
    operation === "merge" &&
      actor === auth.actor &&
      namespace === auth.namespace &&
      era === auth.era &&
      auth.signer === signed.receipt.event.key &&
      data.classification === auth.classification &&
      signed.evidence.document === source.doc &&
      data.base === auth.objects[0] &&
      data.parents[0] === auth.objects[1] &&
      data.parents[1] === auth.objects[2],
    "catalog authority",
  );
  const engine = graphDocumentMerge(() => ({ path: source, objects: auth.objects }));
  const revision = (index: number, tip: GraphDivergence["base"]) => ({
    id: auth.objects[index],
    bytes: savedPM(tip.pm),
    document: source.doc,
  });
  const { output, proof, conflicts } = engine(
    {
      base: revision(0, source.base),
      left: revision(1, source.left),
      right: revision(2, source.right),
      resolutions: data.resolutions,
    },
    actor,
  );
  requireGraph(!conflicts.length && output && output.id === data.target && proof === data.proof, "catalog proof");
  return {
    receipt: {
      base: source.base.head,
      objects: auth.objects,
      resolutions: data.resolutions,
      proof,
      target: output.id,
      catalog,
    },
    pm: JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(output.bytes)),
  };
}
