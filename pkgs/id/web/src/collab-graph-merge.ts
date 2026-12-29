// #32509. Review proposals only. The private host must authenticate the
// descriptor, editor build, unique merge base, ancestry, exact signed batch
// paths and snapshot bytes. Neither the editor nor a proposal can admit a head.
import { Mapping, type Step } from "prosemirror-transform";
import { savedPM } from "./collab-graph";
import { applyGraphFrame, graphNode, type GraphMode, index, requireGraph } from "./collab-graph-frame";
import { MAX_STEPS_PER_MESSAGE } from "./collab-step-budget";

type Tip = { head: string; pm: unknown };
type Branch = Tip & { batches: { operation: string; baseVersion: number; frame: Uint8Array }[] };
export type GraphDivergence = { doc: string; mode: GraphMode; base: Tip; left: Branch; right: Branch };
type Side = "left" | "right";
export type GraphResolution = { conflict: string; side: Side };
type Range = { from: number; to: number; operation: string; offset: number };
type Edit = { side: Side; range: Range; step: Step };
type Conflict = { id: string; reason: "overlap" | "transform"; left: Range[]; right: Range[] };
const hash = (id: string) => typeof id === "string" && /^[0-9a-f]{64}$/.test(id);
const maxBytes = 4 * 1024 * 1024;

function snapshot(mode: GraphMode, pm: unknown) {
  const bytes = savedPM(pm);
  requireGraph(bytes.length <= maxBytes, "merge snapshot budget");
  const doc = graphNode(mode, pm);
  const canonical = savedPM(doc.toJSON());
  requireGraph(bytes.length === canonical.length && bytes.every((b, i) => b === canonical[i]), "merge snapshot");
  return doc;
}

// Marks and attributes have empty StepMaps. Include their actual targets.
// A wrap can change what is legal inside its gap, so reserve the complete
// range. Positions on either side of an insertion map back to its anchor.
function footprint(step: Step, prior: Mapping, size: number) {
  const json = step.toJSON();
  let from: number, to: number;
  switch (json.stepType) {
    case "replace":
    case "replaceAround":
    case "addMark":
    case "removeMark":
      from = json.from;
      to = json.to;
      break;
    case "attr":
    case "addNodeMark":
    case "removeNodeMark":
      from = json.pos;
      to = from + 1;
      break;
    case "docAttr":
      return { from: 0, to: size };
    default:
      throw Error("Graph document unsupported merge step");
  }
  requireGraph(index(from) && index(to) && from <= to, "merge range");
  const back = prior.invert();
  const start = back.map(from, -1),
    end = back.map(to, 1);
  requireGraph(start >= 0 && start <= end && end <= size, "merge base range");
  return { from: start, to: end };
}

function replay(input: GraphDivergence, side: Side, size: number, seen: Set<string>) {
  const branch = input[side],
    prior = new Mapping();
  const edits: Edit[] = [];
  let pm = input.base.pm,
    bytes = 0;
  requireGraph(branch.batches.length > 0 && branch.batches.length <= 128, "merge batch count");
  for (const { operation, baseVersion, frame } of branch.batches) {
    requireGraph(hash(operation) && !seen.has(operation) && index(baseVersion), "merge operation");
    seen.add(operation);
    bytes += frame.byteLength;
    requireGraph(bytes <= maxBytes, "merge frame budget");
    // Versions belong to the authenticated session of each batch. A new
    // session on a checkpoint can restart at a different opening version.
    const fold = applyGraphFrame(input.mode, pm, baseVersion, frame);
    requireGraph(edits.length + fold.steps.length <= MAX_STEPS_PER_MESSAGE, "merge step budget");
    for (const [offset, step] of fold.steps.entries()) {
      const range = { operation, offset, ...footprint(step, prior, size) };
      edits.push({ side, range, step });
      prior.appendMap(step.getMap());
    }
    pm = fold.pm;
  }
  requireGraph(snapshot(input.mode, branch.pm).eq(graphNode(input.mode, pm)), "merge branch fold");
  return edits;
}

// Connected components keep dependent edits together. Two nonempty
// half-open ranges may abut. A point at a boundary belongs to both ranges.
function groups(edits: Edit[]) {
  const sorted = edits.slice().sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to);
  const result: Edit[][] = [];
  let end = -1,
    point = -1;
  for (const edit of sorted) {
    const { from, to } = edit.range;
    if (from > end || (from === end && from < to && from !== point)) result.push([]);
    if (from === to) point = from;
    end = Math.max(end, to);
    result[result.length - 1].push(edit);
  }
  return result;
}

function describe(id: string, reason: Conflict["reason"], group: Edit[]): Conflict {
  const ranges = (side: Side) => group.filter((edit) => edit.side === side).map((edit) => edit.range);
  return { id, reason, left: ranges("left"), right: ranges("right") };
}

function review(key: string, edits: Edit[], resolutions: GraphResolution[]) {
  const discard = new Set<Edit>(),
    conflicts: Conflict[] = [];
  const decisions = new Map<string, Side>();
  requireGraph(resolutions.length <= edits.length, "merge decisions");
  for (const { conflict, side } of resolutions) {
    requireGraph(!decisions.has(conflict) && (side === "left" || side === "right"), "merge decision");
    decisions.set(conflict, side);
  }
  for (const [i, group] of groups(edits).entries()) {
    if (group.every((edit) => edit.side === group[0].side)) continue;
    const id = key + "/" + i,
      choice = decisions.get(id);
    if (!choice) conflicts.push(describe(id, "overlap", group));
    else for (const edit of group) if (edit.side !== choice) discard.add(edit);
    decisions.delete(id);
  }
  requireGraph(!decisions.size, "stale merge decision");
  return { conflicts, discard };
}

export function mergeGraphDocument(input: GraphDivergence, resolutions: GraphResolution[] = []) {
  const { doc, mode, base, left, right } = input;
  const heads = [base.head, left.head, right.head];
  requireGraph(
    /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(doc) && heads.every(hash) && new Set(heads).size === 3,
    "merge pins",
  );
  const key = [doc, ...heads].join("/");
  let draft = snapshot(mode, base.pm);
  const seen = new Set<string>();
  const branches = [replay(input, "left", draft.content.size, seen), replay(input, "right", draft.content.size, seen)];
  const { conflicts, discard } = review(key, branches.flat(), resolutions);
  const changes = (branch: Edit[]) => branch.map(({ range, step }) => ({ ...range, step: step.toJSON() }));
  const pins = {
    doc,
    base: base.head,
    parents: [left.head, right.head],
    changes: { left: changes(branches[0]), right: changes(branches[1]) },
  };
  if (conflicts.length) return { ...pins, conflicts, output: null };

  const applied: { source: Range; mapped: Step }[] = [];
  for (const branch of branches) {
    // Map from the source step's preimage back to the base, forward over
    // retained changes from the other side, then over this side's prior
    // rebased steps. Mirrored inverse/forward maps preserve positions in
    // inserted content, including when a preceding edit was discarded.
    const mapping = new Mapping();
    for (let i = branch.length - 1; i >= 0; --i) mapping.appendMap(branch[i].step.getMap().invert());
    for (const { mapped } of applied) mapping.appendMap(mapped.getMap());
    for (const [i, edit] of branch.entries()) {
      if (discard.has(edit)) continue;
      const start = branch.length - i;
      try {
        const mapped = edit.step.map(mapping.slice(start));
        requireGraph(mapped, "unmappable step");
        const result = mapped.apply(draft);
        requireGraph(result.doc && !result.failed, "invalid transformed step");
        result.doc.check();
        draft = result.doc;
        mapping.appendMap(mapped.getMap(), start - 1);
        applied.push({ source: edit.range, mapped });
      } catch {
        conflicts.push(describe(key + "/transform/" + edit.side + "/" + i, "transform", [edit]));
        return { ...pins, conflicts, output: null };
      }
    }
  }
  const pm = draft.toJSON();
  requireGraph(savedPM(pm).length <= maxBytes, "merge output budget");
  const steps = applied.map(({ source, mapped }) => ({ source, step: mapped.toJSON() }));
  return { ...pins, conflicts, output: { pm, steps } };
}
