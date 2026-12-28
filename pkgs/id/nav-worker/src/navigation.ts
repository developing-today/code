// Native graph navigation API v1 — TypeScript port (#32882).
//
// A line-for-line port of crates/id-core/src/graph/navigation.rs (the
// core half; the wire half lives in ./navigation-wire.ts). The oracle
// is the Rust implementation: for a fixed snapshot, this port's
// answers must equal the Rust executor's answers exactly, cursors
// included. The shared fixture suite in test/fixtures/ is generated
// and verified by the Rust side (crates/id-core/tests/
// nav_fixture_parity.rs) and asserted here, so either side drifting
// fails a test.
//
// Fidelity notes:
// - `created_at` is a u64 in Rust (receipt milliseconds, or u64::MAX
//   for the legacy cohort). It is a bigint here so ordering and JSON
//   output stay exact past 2^53.
// - Rust string order is byte order (UTF-8). Ids compare byte-wise
//   here too (see compareIds), never by UTF-16 code units.
// - Rust's sort_by / sort_by_cached_key are stable; so is
//   Array.prototype.sort. dedup keeps the first of each equal-key run,
//   exactly like Vec::dedup_by after a stable sort.

import { blake3 } from "../../../hosted-primitives/src/blake3.ts";
import {
  decodeCanonical,
  encodeCanonical,
  type CborValue,
} from "../../../hosted-primitives/src/canonical-cbor.ts";

/** Domain separator for request digests bound into cursors. */
const REQUEST_DOMAIN = new TextEncoder().encode("id.graph.navigation.request.v1");

/** Cursor format version (v2 binds the authority generation). */
export const NAV_CURSOR_VERSION = 2n;

/** The v1 node types (record Decision 1), in declaration order. */
export const NODE_KINDS = [
  "note",
  "board",
  "post",
  "reply",
  "chat-thread",
  "version",
  "fork",
  "actor",
] as const;
export type NodeKind = (typeof NODE_KINDS)[number];

/** The v1 edge types (record Decision 1), in declaration order. */
export const EDGE_KINDS = [
  "references",
  "discusses",
  "shared-as",
  "anchored-to",
  "contains",
  "authored-by",
  "edited-as",
  "forked-from",
  "derived-from",
  "talk-for",
  "mentions",
] as const;
export type EdgeKind = (typeof EDGE_KINDS)[number];

/** Whether this kind is an object (anything but an actor). */
export function isObject(kind: NodeKind): boolean {
  return kind !== "actor";
}

/** Whether an edge of this kind may run from a `from` node kind to a
 * `to` node kind (record Decision 1) — mirrors EdgeKind::allows. */
export function allows(kind: EdgeKind, from: NodeKind, to: NodeKind): boolean {
  switch (kind) {
    case "references":
      return from === "note" && isObject(to);
    case "discusses":
    case "derived-from":
    case "talk-for":
      return from === "chat-thread" && isObject(to);
    case "shared-as":
      return from === "note" && to === "post";
    case "anchored-to":
      return (
        (from === "reply" && (to === "note" || to === "version")) ||
        (from === "chat-thread" && isObject(to))
      );
    case "contains":
      return (
        (from === "board" && to === "post") || (from === "post" && to === "reply")
      );
    case "authored-by":
      return isObject(from) && to === "actor";
    case "edited-as":
      return isObject(from) && from !== "version" && to === "version";
    case "forked-from":
      return from === "fork" && isObject(to);
    case "mentions":
      return isObject(from);
  }
}

/** The edge kinds that point *at* an object from content that refers
 * to it — what backlinks walks. */
export const BACKLINK_KINDS: ReadonlySet<EdgeKind> = new Set([
  "references",
  "discusses",
  "shared-as",
  "anchored-to",
  "derived-from",
  "talk-for",
  "mentions",
]);

/** One typed node. `disputed` is answer state, never stored state:
 * inserts clear it, threads-for-object sets it on returned copies. */
export interface NavNode {
  id: string;
  kind: NodeKind;
  created_at: bigint;
  disputed: boolean;
}

/** A by-reference part anchor carried by a chat `anchored-to` edge. */
export interface PartAnchorRef {
  revision: string;
  selector: string;
}

/** One typed, directed edge. */
export interface NavEdge {
  kind: EdgeKind;
  from: string;
  to: string;
  created_at: bigint;
  part_anchor: PartAnchorRef | null;
  disputed: boolean;
}

/** The edge's id, the second half of its order key — mirrors Edge::id. */
export function edgeId(edge: NavEdge): string {
  if (edge.part_anchor === null && !edge.disputed) {
    return `${edge.kind}:${edge.from}>${edge.to}`;
  }
  const anchor =
    edge.part_anchor === null
      ? ""
      : `@${edge.part_anchor.revision}#${edge.part_anchor.selector}`;
  return `${edge.kind}:${edge.from}>${edge.to}${anchor}:disputed=${edge.disputed}`;
}

/** Why a node or edge was refused by the graph (GraphError). The
 * Worker fails closed on any of these at snapshot load; the variant
 * never crosses the wire. */
export class GraphError extends Error {
  readonly variant:
    | "DuplicateNode"
    | "DuplicateEdge"
    | "MissingEndpoint"
    | "UntypedRelationship"
    | "InvalidEdgeMetadata";
  constructor(
    variant: GraphError["variant"],
    message: string,
  ) {
    super(message);
    this.variant = variant;
  }
}

function validPartAnchorRef(part: PartAnchorRef): boolean {
  const fields = part.selector.split("~");
  const [head, form, revision] = fields;
  return (
    head === "pa1" &&
    (form === "r" || form === "b" || form === "g") &&
    revision === part.revision &&
    part.revision.length === 64 &&
    /^[0-9a-f]+$/.test(part.revision)
  );
}

/** Byte-wise (UTF-8) string comparison — Rust's str Ord. */
const utf8 = new TextEncoder();
export function compareIds(a: string, b: string): number {
  if (a === b) return 0;
  const ab = utf8.encode(a);
  const bb = utf8.encode(b);
  const n = Math.min(ab.length, bb.length);
  for (let i = 0; i < n; i++) {
    if (ab[i] !== bb[i]) return ab[i]! < bb[i]! ? -1 : 1;
  }
  return ab.length < bb.length ? -1 : 1;
}

/** `(created_at, id)`: the one total order of every paged operation. */
export interface OrderKey {
  created_at: bigint;
  id: string;
}

export function compareKeys(a: OrderKey, b: OrderKey): number {
  if (a.created_at !== b.created_at) return a.created_at < b.created_at ? -1 : 1;
  return compareIds(a.id, b.id);
}

/** A snapshot of the typed graph (record Decision 4). */
export class NavGraph {
  readonly nodes = new Map<string, NavNode>();
  readonly edges: NavEdge[] = [];
  private readonly edgeIds = new Set<string>();
  /** object id -> candidate thread ids (BTreeMap/BTreeSet in Rust:
   * iteration is sorted; consumers re-sort through paginate). */
  readonly disputedThreads = new Map<string, Set<string>>();
  private readonly outgoing = new Map<string, number[]>();
  private readonly incoming = new Map<string, number[]>();

  insertNode(node: NavNode): void {
    if (this.nodes.has(node.id)) {
      throw new GraphError("DuplicateNode", `node \`${node.id}\` is already in the graph`);
    }
    this.nodes.set(node.id, { ...node, disputed: false });
  }

  insertEdge(edge: NavEdge): void {
    const fromNode = this.nodes.get(edge.from);
    if (fromNode === undefined) {
      throw new GraphError(
        "MissingEndpoint",
        `edge names node \`${edge.from}\`, which the graph does not hold`,
      );
    }
    const toNode = this.nodes.get(edge.to);
    if (toNode === undefined) {
      throw new GraphError(
        "MissingEndpoint",
        `edge names node \`${edge.to}\`, which the graph does not hold`,
      );
    }
    const from = fromNode.kind;
    const to = toNode.kind;
    if (!allows(edge.kind, from, to)) {
      throw new GraphError(
        "UntypedRelationship",
        `a \`${edge.kind}\` edge cannot relate a \`${from}\` node to a \`${to}\` node`,
      );
    }
    const needsPartAnchor = edge.kind === "anchored-to" && from === "chat-thread";
    if (needsPartAnchor && edge.part_anchor === null) {
      throw new GraphError(
        "InvalidEdgeMetadata",
        "a `anchored-to` edge has invalid metadata: chat-thread anchored-to edges require a pinned part anchor",
      );
    }
    if (!needsPartAnchor && edge.part_anchor !== null) {
      throw new GraphError(
        "InvalidEdgeMetadata",
        "a `anchored-to` edge has invalid metadata: part-anchor metadata is valid only on chat-thread anchored-to edges",
      );
    }
    if (
      edge.disputed &&
      edge.kind !== "discusses" &&
      edge.kind !== "anchored-to" &&
      edge.kind !== "derived-from"
    ) {
      throw new GraphError(
        "InvalidEdgeMetadata",
        `a \`${edge.kind}\` edge has invalid metadata: disputed edge metadata is valid only on ordinary chat anchor relations`,
      );
    }
    if (edge.part_anchor !== null && !validPartAnchorRef(edge.part_anchor)) {
      throw new GraphError(
        "InvalidEdgeMetadata",
        "a `anchored-to` edge has invalid metadata: part-anchor revision and pa1 selector must agree in canonical form",
      );
    }
    const id = edgeId(edge);
    if (this.edgeIds.has(id)) {
      throw new GraphError("DuplicateEdge", `edge \`${id}\` is already in the graph`);
    }
    this.edgeIds.add(id);
    const index = this.edges.length;
    pushTo(this.outgoing, edge.from, index);
    pushTo(this.incoming, edge.to, index);
    this.edges.push(edge);
  }

  insertDisputedThreadCandidate(thread: string, object: string): void {
    const fromNode = this.nodes.get(thread);
    if (fromNode === undefined) {
      throw new GraphError(
        "MissingEndpoint",
        `edge names node \`${thread}\`, which the graph does not hold`,
      );
    }
    const toNode = this.nodes.get(object);
    if (toNode === undefined) {
      throw new GraphError(
        "MissingEndpoint",
        `edge names node \`${object}\`, which the graph does not hold`,
      );
    }
    if (fromNode.kind !== "chat-thread" || !isObject(toNode.kind)) {
      throw new GraphError(
        "UntypedRelationship",
        `a \`talk-for\` edge cannot relate a \`${fromNode.kind}\` node to a \`${toNode.kind}\` node`,
      );
    }
    let set = this.disputedThreads.get(object);
    if (set === undefined) {
      set = new Set();
      this.disputedThreads.set(object, set);
    }
    set.add(thread);
  }

  node(id: string): NavNode | undefined {
    return this.nodes.get(id);
  }

  /** The edges incident to `id` in `direction`, as (edge, other end):
   * outgoing first, then incoming, each in insertion order — mirrors
   * NavGraph::incident. */
  incident(id: string, direction: Direction): [NavEdge, string][] {
    const found: [NavEdge, string][] = [];
    if (direction === "out" || direction === "both") {
      for (const index of this.outgoing.get(id) ?? []) {
        const edge = this.edges[index]!;
        found.push([edge, edge.to]);
      }
    }
    if (direction === "in" || direction === "both") {
      for (const index of this.incoming.get(id) ?? []) {
        const edge = this.edges[index]!;
        found.push([edge, edge.from]);
      }
    }
    return found;
  }
}

function pushTo(map: Map<string, number[]>, key: string, index: number): void {
  const list = map.get(key);
  if (list === undefined) map.set(key, [index]);
  else list.push(index);
}

/** Which way an operation follows edges from its target. */
export type Direction = "out" | "in" | "both";

export function directionTag(direction: Direction): bigint {
  return direction === "out" ? 0n : direction === "in" ? 1n : 2n;
}

/** The caps every traversal carries (record Decision 4). */
export interface Bounds {
  max_fanout: number;
  max_results: number;
  max_depth: number;
  max_page_size: number;
}

export const DEFAULT_BOUNDS: Bounds = {
  max_fanout: 1_000,
  max_results: 10_000,
  max_depth: 6,
  max_page_size: 100,
};

/** A bound that cut a result. */
export type Bound = "fan-out" | "results" | "depth";

/** The truncation marker: which bound cut the result, at what limit. */
export interface Truncation {
  bound: Bound;
  limit: number;
}

/** Why an operation was refused (NavError). */
export type NavErrorCode = "not-found" | "invalid-cursor" | "cursor-expired";
export class NavError extends Error {
  readonly code: NavErrorCode;
  constructor(code: NavErrorCode) {
    super(code);
    this.code = code;
  }
}

/** One paged request (record Decision 2: one shape for every op). */
export interface Request {
  target: string;
  /** Only these edge kinds, or null for every kind the op walks. */
  edge_kinds: ReadonlySet<EdgeKind> | null;
  direction: Direction;
  /** Raw cursor bytes from the wire request, if any. */
  cursor: Uint8Array | null;
  authority_generation: bigint;
  page_size: number;
}

export function newRequest(target: string, page_size: number): Request {
  return {
    target,
    edge_kinds: null,
    direction: "both",
    cursor: null,
    authority_generation: 0n,
    page_size,
  };
}

function admits(request: Request, kind: EdgeKind): boolean {
  return request.edge_kinds === null || request.edge_kinds.has(kind);
}

/** The paged operations, for cursor binding. */
export type Operation = "neighbors" | "backlinks" | "threads" | "history";

function operationName(operation: Operation): string {
  switch (operation) {
    case "neighbors":
      return "neighbors";
    case "backlinks":
      return "backlinks";
    case "threads":
      return "threads-for-object";
    case "history":
      return "history-for-object";
  }
}

/** What the request asks, without page size or cursor: the digest a
 * cursor is bound to (invariant 5). The edge filter travels in
 * declaration order, as the Rust BTreeSet<EdgeKind> iterates. */
export function requestDigest(request: Request, operation: Operation): Uint8Array {
  const kinds: CborValue =
    request.edge_kinds === null
      ? { kind: "null" }
      : {
          kind: "array",
          value: EDGE_KINDS.filter((kind) => request.edge_kinds!.has(kind)).map(
            (kind): CborValue => ({ kind: "text", value: kind }),
          ),
        };
  const bytes = encodeCanonical({
    kind: "array",
    value: [
      { kind: "text", value: operationName(operation) },
      { kind: "text", value: request.target },
      { kind: "uint", value: directionTag(request.direction) },
      kinds,
    ],
  });
  const input = new Uint8Array(REQUEST_DOMAIN.length + bytes.length);
  input.set(REQUEST_DOMAIN, 0);
  input.set(bytes, REQUEST_DOMAIN.length);
  return blake3(input);
}

/** An opaque continuation token for the next page of one request. */
export function mintCursor(
  digest: Uint8Array,
  generation: bigint,
  key: OrderKey,
): Uint8Array {
  return encodeCanonical({
    kind: "array",
    value: [
      { kind: "uint", value: NAV_CURSOR_VERSION },
      { kind: "bytes", value: digest },
      { kind: "uint", value: generation },
      { kind: "uint", value: key.created_at },
      { kind: "text", value: key.id },
    ],
  });
}

/** The order key this cursor resumes after — mirrors NavCursor::resume. */
export function resumeCursor(
  bytes: Uint8Array,
  digest: Uint8Array,
  generation: bigint,
): OrderKey {
  let value: CborValue;
  try {
    value = decodeCanonical(bytes);
  } catch {
    throw new NavError("invalid-cursor");
  }
  if (value.kind !== "array" || value.value.length !== 5) {
    throw new NavError("invalid-cursor");
  }
  const [version, forRequest, issuedUnder, createdAt, id] = value.value as [
    CborValue,
    CborValue,
    CborValue,
    CborValue,
    CborValue,
  ];
  if (
    version.kind !== "uint" ||
    version.value !== NAV_CURSOR_VERSION ||
    forRequest.kind !== "bytes" ||
    issuedUnder.kind !== "uint" ||
    createdAt.kind !== "uint" ||
    id.kind !== "text"
  ) {
    throw new NavError("invalid-cursor");
  }
  if (!bytesEqual(forRequest.value, digest)) {
    throw new NavError("invalid-cursor");
  }
  if (issuedUnder.value !== generation) {
    throw new NavError("cursor-expired");
  }
  return { created_at: createdAt.value, id: id.value };
}

function bytesEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

/** One result: a typed edge and the node at its far end. */
export interface Step {
  edge: NavEdge;
  node: NavNode;
}

/** One page of results (record Decision 2: one response shape). */
export interface Page<T> {
  items: T[];
  next: Uint8Array | null;
  truncated: Truncation | null;
}

export type CanSee = (id: string) => boolean;

/** Resolve and check a request's target. */
function visibleTarget(graph: NavGraph, target: string, canSee: CanSee): NavNode {
  const node = graph.node(target);
  if (node === undefined || !canSee(target)) throw new NavError("not-found");
  return node;
}

/** Order, cut and page a candidate list — mirrors paginate(). */
function paginate<T>(
  candidates: [OrderKey, T][],
  request: Request,
  operation: Operation,
  bounds: Bounds,
  fanoutCut: Truncation | null,
): Page<T> {
  const digest = requestDigest(request, operation);
  const after =
    request.cursor === null
      ? null
      : resumeCursor(request.cursor, digest, request.authority_generation);
  candidates.sort((a, b) => compareKeys(a[0], b[0]));
  const deduped: [OrderKey, T][] = [];
  for (const candidate of candidates) {
    const last = deduped[deduped.length - 1];
    if (last === undefined || compareKeys(last[0], candidate[0]) !== 0) {
      deduped.push(candidate);
    }
  }
  let truncated: Truncation | null;
  let rest = deduped;
  if (rest.length > bounds.max_results) {
    rest = rest.slice(0, bounds.max_results);
    truncated = { bound: "results", limit: bounds.max_results };
  } else {
    truncated = fanoutCut;
  }
  const pageSize = Math.min(
    Math.max(request.page_size, 1),
    Math.max(bounds.max_page_size, 1),
  );
  const visible =
    after === null ? rest : rest.filter(([key]) => compareKeys(key, after) > 0);
  const items: T[] = [];
  let last: OrderKey | null = null;
  let index = 0;
  while (items.length < pageSize && index < visible.length) {
    const [key, item] = visible[index++]!;
    last = key;
    items.push(item);
  }
  const next =
    index < visible.length && last !== null
      ? mintCursor(digest, request.authority_generation, last)
      : null;
  return { items, next, truncated };
}

/** The visible edges at `id` in `direction` that pass `admits`, capped
 * at the fan-out bound in (created_at, edge id) order. */
function visibleSteps(
  graph: NavGraph,
  id: string,
  direction: Direction,
  admitsKind: (kind: EdgeKind) => boolean,
  canSee: CanSee,
  bounds: Bounds,
): [[NavEdge, NavNode][], Truncation | null] {
  const steps: [NavEdge, NavNode][] = [];
  for (const [edge, other] of graph.incident(id, direction)) {
    if (!admitsKind(edge.kind) || !canSee(other)) continue;
    const node = graph.node(other);
    if (node === undefined) continue;
    steps.push([edge, node]);
  }
  steps.sort((a, b) => {
    if (a[0].created_at !== b[0].created_at)
      return a[0].created_at < b[0].created_at ? -1 : 1;
    return compareIds(edgeId(a[0]), edgeId(b[0]));
  });
  let cut: Truncation | null = null;
  if (steps.length > bounds.max_fanout) {
    steps.length = bounds.max_fanout;
    cut = { bound: "fan-out", limit: bounds.max_fanout };
  }
  return [steps, cut];
}

function stepCandidates(steps: [NavEdge, NavNode][]): [OrderKey, Step][] {
  return steps.map(([edge, node]) => [
    { created_at: edge.created_at, id: edgeId(edge) },
    { edge, node },
  ]);
}

/** `neighbors(node, edgeTypes?, direction)` — mirrors neighbors(). */
export function neighbors(
  graph: NavGraph,
  request: Request,
  canSee: CanSee,
  bounds: Bounds,
): Page<Step> {
  visibleTarget(graph, request.target, canSee);
  const [steps, cut] = visibleSteps(
    graph,
    request.target,
    request.direction,
    (kind) => admits(request, kind),
    canSee,
    bounds,
  );
  return paginate(stepCandidates(steps), request, "neighbors", bounds, cut);
}

/** `backlinks(node)` — mirrors backlinks(). */
export function backlinks(
  graph: NavGraph,
  request: Request,
  canSee: CanSee,
  bounds: Bounds,
): Page<Step> {
  visibleTarget(graph, request.target, canSee);
  const [steps, cut] = visibleSteps(
    graph,
    request.target,
    "in",
    (kind) => BACKLINK_KINDS.has(kind) && admits(request, kind),
    canSee,
    bounds,
  );
  return paginate(stepCandidates(steps), request, "backlinks", bounds, cut);
}

/** The thread a post or reply belongs to: a post is its own thread; a
 * reply's thread is the visible post that contains it. */
function threadRoot(
  graph: NavGraph,
  node: NavNode,
  canSee: CanSee,
): NavNode | undefined {
  if (node.kind === "post" || node.kind === "chat-thread") return node;
  if (node.kind === "reply") {
    for (const [edge, parent] of graph.incident(node.id, "in")) {
      if (edge.kind !== "contains" || !canSee(parent)) continue;
      const parentNode = graph.node(parent);
      if (parentNode !== undefined && parentNode.kind === "post") return parentNode;
    }
  }
  return undefined;
}

/** `threads-for-object(object)` — mirrors threads_for_object(). */
export function threadsForObject(
  graph: NavGraph,
  request: Request,
  canSee: CanSee,
  bounds: Bounds,
): Page<NavNode> {
  const target = visibleTarget(graph, request.target, canSee);
  const roots = new Map<string, NavNode>();
  const own = threadRoot(graph, target, canSee);
  if (own !== undefined) roots.set(own.id, { ...own });
  const [outgoing, outCut] = visibleSteps(
    graph,
    target.id,
    "out",
    (kind) => kind === "shared-as",
    canSee,
    bounds,
  );
  const [incoming, inCut] = visibleSteps(
    graph,
    target.id,
    "in",
    (kind) =>
      kind === "anchored-to" ||
      kind === "references" ||
      kind === "mentions" ||
      kind === "discusses" ||
      kind === "derived-from" ||
      kind === "talk-for",
    canSee,
    bounds,
  );
  for (const [edge, node] of [...outgoing, ...incoming]) {
    const root = threadRoot(graph, node, canSee);
    if (root === undefined) continue;
    const held = roots.get(root.id);
    if (held !== undefined) {
      held.disputed = held.disputed || edge.disputed;
    } else {
      roots.set(root.id, { ...root, disputed: edge.disputed });
    }
  }
  for (const thread of graph.disputedThreads.get(target.id) ?? []) {
    if (!canSee(thread)) continue;
    const threadNode = graph.node(thread);
    if (threadNode === undefined) continue;
    const held = roots.get(threadNode.id);
    if (held !== undefined) held.disputed = true;
    else roots.set(threadNode.id, { ...threadNode, disputed: true });
  }
  const candidates: [OrderKey, NavNode][] = [...roots.values()].map((root) => [
    { created_at: root.created_at, id: root.id },
    root,
  ]);
  return paginate(candidates, request, "threads", bounds, outCut ?? inCut);
}

/** `history-for-object(object)` — mirrors history_for_object(). */
export function historyForObject(
  graph: NavGraph,
  request: Request,
  canSee: CanSee,
  bounds: Bounds,
): Page<Step> {
  visibleTarget(graph, request.target, canSee);
  const [versions, versionCut] = visibleSteps(
    graph,
    request.target,
    "out",
    (kind) => kind === "edited-as",
    canSee,
    bounds,
  );
  const [forks, forkCut] = visibleSteps(
    graph,
    request.target,
    "in",
    (kind) => kind === "forked-from",
    canSee,
    bounds,
  );
  return paginate(
    stepCandidates([...versions, ...forks]),
    request,
    "history",
    bounds,
    versionCut ?? forkCut,
  );
}

/** The answer to a bounded path query. */
export interface PathResult {
  steps: Step[] | null;
  truncated: Truncation | null;
}

/** `path(from, to, maxDepth)` — mirrors path(). */
export function path(
  graph: NavGraph,
  request: Request,
  to: string,
  maxDepth: number,
  canSee: CanSee,
  bounds: Bounds,
): PathResult {
  const from = visibleTarget(graph, request.target, canSee);
  visibleTarget(graph, to, canSee);
  if (from.id === to) return { steps: [], truncated: null };
  const depthCap = Math.min(maxDepth, bounds.max_depth);
  let truncated: Truncation | null = null;
  const parent = new Map<string, Step>();
  const seen = new Set<string>([from.id]);
  const queue: [string, number][] = [[from.id, 0]];
  while (queue.length > 0) {
    const [current, depth] = queue.shift()!;
    if (depth === depthCap) {
      const hasDeeper = graph
        .incident(current, request.direction)
        .some(([edge, other]) => {
          return (
            admits(request, edge.kind) &&
            canSee(other) &&
            graph.node(other) !== undefined &&
            !seen.has(other)
          );
        });
      if (hasDeeper && truncated === null) {
        truncated = { bound: "depth", limit: depthCap };
      }
      continue;
    }
    const [steps, cut] = visibleSteps(
      graph,
      current,
      request.direction,
      (kind) => admits(request, kind),
      canSee,
      bounds,
    );
    if (cut !== null && truncated === null) truncated = cut;
    for (const [edge, node] of steps) {
      if (seen.has(node.id)) continue;
      seen.add(node.id);
      parent.set(node.id, { edge, node });
      if (node.id === to) {
        return { steps: unwind(parent, from.id, to), truncated: null };
      }
      if (seen.size > bounds.max_results) {
        return {
          steps: null,
          truncated: { bound: "results", limit: bounds.max_results },
        };
      }
      queue.push([node.id, depth + 1]);
    }
  }
  return { steps: null, truncated };
}

/** Rebuild the path ending at `to` from the breadth-first parent map. */
function unwind(parent: Map<string, Step>, from: string, to: string): Step[] {
  const steps: Step[] = [];
  let at = to;
  while (at !== from) {
    const step = parent.get(at);
    if (step === undefined) break;
    steps.push(step);
    at = step.edge.to === at ? step.edge.from : step.edge.to;
  }
  steps.reverse();
  return steps;
}
