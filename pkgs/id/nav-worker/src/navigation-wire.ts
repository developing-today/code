// The wire form of the native graph navigation API — TypeScript port
// (#32882) of crates/id-core/src/graph/navigation_wire.rs.
//
// Same request shape, same answer shape, same executor semantics as
// the Rust module; ./navigation.ts is the core it runs. The oracle is
// the Rust executor over the same snapshot (see ./navigation.ts).
//
// Fidelity notes:
// - JSON field order in answers matches serde's struct order, and
//   optional fields are omitted exactly where serde omits them
//   (skip_serializing_if), so answers are byte-identical, not just
//   deep-equal.
// - `created_at` travels as a bigint and is emitted as bare digits;
//   the snapshot parser captures the exact digits (see
//   parseSnapshotEnvelope) because u64 receipt times can exceed 2^53
//   (the legacy cohort sits at u64::MAX).
// - Parsing mirrors serde with deny_unknown_fields: an unknown field,
//   a wrong type, or an out-of-range integer refuses the whole value.

import {
  base64UrlToBytes,
  bytesToBase64Url,
} from "../../../hosted-primitives/src/encoding.ts";
import {
  DEFAULT_BOUNDS,
  EDGE_KINDS,
  NODE_KINDS,
  NavGraph,
  NavError,
  newRequest,
  type Bounds,
  type Direction,
  type EdgeKind,
  type NavNode,
  type NodeKind,
  type Page,
  type PartAnchorRef,
  type Request,
  type Step,
  type Truncation,
  backlinks,
  historyForObject,
  neighbors,
  path,
  threadsForObject,
} from "./navigation.ts";

/** The page size a request gets when it names none. */
export const DEFAULT_PAGE_SIZE = 20;

/** The snapshot envelope format version this Worker reads. */
export const NAV_SNAPSHOT_VERSION = 1;

export function nodeKind(name: string): NodeKind | undefined {
  return (NODE_KINDS as readonly string[]).includes(name)
    ? (name as NodeKind)
    : undefined;
}

export function edgeKind(name: string): EdgeKind | undefined {
  return (EDGE_KINDS as readonly string[]).includes(name)
    ? (name as EdgeKind)
    : undefined;
}

export function direction(name: string): Direction | undefined {
  return name === "out" || name === "in" || name === "both" ? name : undefined;
}

// ---------------------------------------------------------------------------
// Wire graph (snapshot side)

export interface WireNode {
  id: string;
  kind: string;
  created_at: bigint;
}

export interface WireEdge {
  kind: string;
  from: string;
  to: string;
  created_at: bigint;
  part_anchor: PartAnchorRef | null;
  disputed: boolean;
}

export interface WireDisputedThread {
  thread: string;
  object: string;
}

export interface WireGraph {
  nodes: WireNode[];
  edges: WireEdge[];
  disputed_threads: WireDisputedThread[];
  hidden: Set<string>;
}

/** The stamped snapshot artifact `id nav-export` writes (#34994). */
export interface NavSnapshotEnvelope {
  snapshot_version: number;
  exported_at: number;
  graph: WireGraph;
}

/** A snapshot (or a fixture file) the Worker cannot read. The Worker
 * fails closed: any of these at load time is a 503, never a guess. */
export class SnapshotError extends Error {}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function exactKeys(
  value: Record<string, unknown>,
  required: readonly string[],
  optional: readonly string[],
  what: string,
): void {
  for (const key of Object.keys(value)) {
    if (!required.includes(key) && !optional.includes(key)) {
      throw new SnapshotError(`${what}: unknown field \`${key}\``);
    }
  }
  for (const key of required) {
    if (!(key in value)) throw new SnapshotError(`${what}: missing field \`${key}\``);
  }
}

function asString(value: unknown, what: string): string {
  if (typeof value !== "string") throw new SnapshotError(`${what}: expected a string`);
  return value;
}

function asBool(value: unknown, what: string): boolean {
  if (typeof value !== "boolean") throw new SnapshotError(`${what}: expected a boolean`);
  return value;
}

/** A u64 as the snapshot parser captured it: a digit string (exact at
 * any magnitude) or a JSON number (accepted when a safe integer). */
function asU64(value: unknown, what: string): bigint {
  if (typeof value === "string" && /^[0-9]+$/.test(value)) {
    const parsed = BigInt(value);
    if (parsed <= 0xffffffffffffffffn) return parsed;
  }
  if (typeof value === "number" && Number.isSafeInteger(value) && value >= 0) {
    return BigInt(value);
  }
  throw new SnapshotError(`${what}: expected a u64`);
}

function parsePartAnchor(value: unknown, what: string): PartAnchorRef | null {
  if (value === undefined || value === null) return null;
  if (!isRecord(value)) throw new SnapshotError(`${what}: expected an object or null`);
  exactKeys(value, ["revision", "selector"], [], what);
  return {
    revision: asString(value.revision, `${what}.revision`),
    selector: asString(value.selector, `${what}.selector`),
  };
}

export function parseWireGraph(value: unknown): WireGraph {
  if (!isRecord(value)) throw new SnapshotError("graph: expected an object");
  exactKeys(value, [], ["nodes", "edges", "disputed_threads", "hidden"], "graph");
  const nodes: WireNode[] = [];
  if (value.nodes !== undefined) {
    if (!Array.isArray(value.nodes)) throw new SnapshotError("graph.nodes: expected an array");
    for (const raw of value.nodes) {
      if (!isRecord(raw)) throw new SnapshotError("graph.nodes[]: expected an object");
      exactKeys(raw, ["id", "kind", "created_at"], [], "graph.nodes[]");
      nodes.push({
        id: asString(raw.id, "graph.nodes[].id"),
        kind: asString(raw.kind, "graph.nodes[].kind"),
        created_at: asU64(raw.created_at, "graph.nodes[].created_at"),
      });
    }
  }
  const edges: WireEdge[] = [];
  if (value.edges !== undefined) {
    if (!Array.isArray(value.edges)) throw new SnapshotError("graph.edges: expected an array");
    for (const raw of value.edges) {
      if (!isRecord(raw)) throw new SnapshotError("graph.edges[]: expected an object");
      exactKeys(
        raw,
        ["kind", "from", "to", "created_at"],
        ["part_anchor", "disputed"],
        "graph.edges[]",
      );
      edges.push({
        kind: asString(raw.kind, "graph.edges[].kind"),
        from: asString(raw.from, "graph.edges[].from"),
        to: asString(raw.to, "graph.edges[].to"),
        created_at: asU64(raw.created_at, "graph.edges[].created_at"),
        part_anchor: parsePartAnchor(raw.part_anchor, "graph.edges[].part_anchor"),
        disputed:
          raw.disputed === undefined
            ? false
            : asBool(raw.disputed, "graph.edges[].disputed"),
      });
    }
  }
  const disputedThreads: WireDisputedThread[] = [];
  if (value.disputed_threads !== undefined) {
    if (!Array.isArray(value.disputed_threads)) {
      throw new SnapshotError("graph.disputed_threads: expected an array");
    }
    for (const raw of value.disputed_threads) {
      if (!isRecord(raw)) {
        throw new SnapshotError("graph.disputed_threads[]: expected an object");
      }
      exactKeys(raw, ["thread", "object"], [], "graph.disputed_threads[]");
      disputedThreads.push({
        thread: asString(raw.thread, "graph.disputed_threads[].thread"),
        object: asString(raw.object, "graph.disputed_threads[].object"),
      });
    }
  }
  const hidden = new Set<string>();
  if (value.hidden !== undefined) {
    if (!Array.isArray(value.hidden)) throw new SnapshotError("graph.hidden: expected an array");
    for (const raw of value.hidden) hidden.add(asString(raw, "graph.hidden[]"));
  }
  return { nodes, edges, disputed_threads: disputedThreads, hidden };
}

/** Parses the snapshot envelope from its JSON text. `created_at`
 * digits are captured as strings before JSON.parse can round them:
 * the pattern anchors on the `"created_at":` key (the exporter
 * writes serde_json's compact form; whitespace is tolerated so
 * pretty-printed snapshots parse too). Node ids in this system are
 * hashes and cannot contain the pattern. */
export function parseSnapshotEnvelope(text: string): NavSnapshotEnvelope {
  const captured = text.replace(
    /"created_at":\s*([0-9]+)/g,
    '"created_at":"$1"',
  );
  let value: unknown;
  try {
    value = JSON.parse(captured);
  } catch {
    throw new SnapshotError("snapshot: not JSON");
  }
  if (!isRecord(value)) throw new SnapshotError("snapshot: expected an object");
  exactKeys(value, ["snapshot_version", "exported_at", "graph"], [], "snapshot");
  const version = value.snapshot_version;
  if (typeof version !== "number" || !Number.isSafeInteger(version)) {
    throw new SnapshotError("snapshot.snapshot_version: expected an integer");
  }
  if (version !== NAV_SNAPSHOT_VERSION) {
    throw new SnapshotError(
      `snapshot.snapshot_version: this executor reads version ${NAV_SNAPSHOT_VERSION}, got ${version}`,
    );
  }
  const exportedAt = asU64(value.exported_at, "snapshot.exported_at");
  if (exportedAt > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw new SnapshotError("snapshot.exported_at: out of range");
  }
  return {
    snapshot_version: version,
    exported_at: Number(exportedAt),
    graph: parseWireGraph(value.graph),
  };
}

/** Why a WireGraph could not be built (WireGraphError). */
export class WireGraphError extends Error {
  readonly variant: "UnknownNodeKind" | "UnknownEdgeKind" | "Graph";
  constructor(variant: WireGraphError["variant"], message: string) {
    super(message);
    this.variant = variant;
  }
}

/** Builds the typed graph through NavGraph's checked inserts. */
export function buildGraph(wire: WireGraph): NavGraph {
  const graph = new NavGraph();
  try {
    for (const node of wire.nodes) {
      const kind = nodeKind(node.kind);
      if (kind === undefined) {
        throw new WireGraphError("UnknownNodeKind", `unknown node kind \`${node.kind}\``);
      }
      graph.insertNode({ id: node.id, kind, created_at: node.created_at, disputed: false });
    }
    for (const edge of wire.edges) {
      const kind = edgeKind(edge.kind);
      if (kind === undefined) {
        throw new WireGraphError("UnknownEdgeKind", `unknown edge kind \`${edge.kind}\``);
      }
      graph.insertEdge({
        kind,
        from: edge.from,
        to: edge.to,
        created_at: edge.created_at,
        part_anchor: edge.part_anchor,
        disputed: edge.disputed,
      });
    }
    for (const candidate of wire.disputed_threads) {
      graph.insertDisputedThreadCandidate(candidate.thread, candidate.object);
    }
  } catch (err) {
    if (err instanceof WireGraphError) throw err;
    throw new WireGraphError("Graph", err instanceof Error ? err.message : String(err));
  }
  return graph;
}

/** Whether this snapshot's viewer may see `id`. */
export function canSee(wire: WireGraph, id: string): boolean {
  return !wire.hidden.has(id);
}

// ---------------------------------------------------------------------------
// Wire requests and responses

/** The five operations of the record, by wire name. */
export type WireOp =
  | "neighbors"
  | "backlinks"
  | "threads-for-object"
  | "history-for-object"
  | "path";

/** One operation call. */
export interface WireRequest {
  op: WireOp;
  target: string;
  edge_kinds?: string[] | null;
  direction?: string | null;
  cursor?: string | null;
  page_size?: number | null;
  to?: string | null;
  max_depth?: number | null;
}

const WIRE_OPS: readonly string[] = [
  "neighbors",
  "backlinks",
  "threads-for-object",
  "history-for-object",
  "path",
];

/** Validates an unknown value as a WireRequest with serde's strictness
 * (deny_unknown_fields, typed fields, usize ranges). Returns null when
 * the value is not a readable request. Used by the fixture suite; the
 * Worker's HTTP surface builds its requests from the mcpx payload
 * instead (see ./payload.ts). */
export function parseWireRequest(value: unknown): WireRequest | null {
  if (!isRecord(value)) return null;
  const allowed = [
    "op",
    "target",
    "edge_kinds",
    "direction",
    "cursor",
    "page_size",
    "to",
    "max_depth",
  ];
  for (const key of Object.keys(value)) if (!allowed.includes(key)) return null;
  if (typeof value.op !== "string" || !WIRE_OPS.includes(value.op)) return null;
  if (typeof value.target !== "string") return null;
  const request: WireRequest = { op: value.op as WireOp, target: value.target };
  const stringList = (v: unknown): string[] | null | undefined => {
    if (v === undefined) return undefined;
    if (v === null) return null;
    if (!Array.isArray(v) || v.some((item) => typeof item !== "string")) return null;
    return v as string[];
  };
  const optString = (v: unknown): string | null | undefined => {
    if (v === undefined) return undefined;
    if (v === null) return null;
    return typeof v === "string" ? v : undefined;
  };
  const optUsize = (v: unknown): number | null | undefined => {
    if (v === undefined) return undefined;
    if (v === null) return null;
    return typeof v === "number" && Number.isSafeInteger(v) && v >= 0 ? v : undefined;
  };
  const kinds = stringList(value.edge_kinds);
  if (kinds === null && value.edge_kinds !== null && value.edge_kinds !== undefined)
    return null;
  if (value.edge_kinds !== undefined) request.edge_kinds = kinds ?? null;
  for (const field of ["direction", "cursor", "to"] as const) {
    const parsed = optString(value[field]);
    if (parsed === undefined && value[field] !== undefined && value[field] !== null)
      return null;
    if (value[field] !== undefined) request[field] = parsed ?? null;
  }
  for (const field of ["page_size", "max_depth"] as const) {
    const parsed = optUsize(value[field]);
    if (parsed === undefined && value[field] !== undefined && value[field] !== null)
      return null;
    if (value[field] !== undefined) request[field] = parsed ?? null;
  }
  return request;
}

/** A node as an answer carries it. */
export interface WireNodeOut {
  id: string;
  kind: NodeKind;
  created_at: bigint;
  disputed: boolean;
}

/** One step as an answer carries it: the edge and its far node. */
export interface WireStep {
  edge: EdgeKind;
  from: string;
  to: string;
  created_at: bigint;
  part_anchor: PartAnchorRef | null;
  disputed: boolean;
  node: WireNodeOut;
}

/** The stable refusal codes. */
export type WireErrorCode =
  | "not-found"
  | "invalid-cursor"
  | "cursor-expired"
  | "bad-request";

/** One operation's answer. */
export type WireResponse =
  | { result: "page"; items: WireItem[]; next: string | null; truncated: Truncation | null }
  | { result: "path"; steps: WireStep[] | null; truncated: Truncation | null }
  | { result: "error"; code: WireErrorCode; message: string };

/** An item of a page: a step, or a bare node for threads-for-object. */
export type WireItem =
  | { type: "step"; step: WireStep }
  | { type: "node"; node: WireNodeOut };

function errorResponse(code: WireErrorCode, message: string): WireResponse {
  return { result: "error", code, message };
}

function fromNavError(err: NavError): WireResponse {
  switch (err.code) {
    case "not-found":
      return errorResponse("not-found", "no such node");
    case "invalid-cursor":
      return errorResponse("invalid-cursor", "the cursor does not belong to this request");
    case "cursor-expired":
      return errorResponse(
        "cursor-expired",
        "the cursor was minted under an older authority generation; restart the walk",
      );
  }
}

function nodeOut(node: NavNode): WireNodeOut {
  return { id: node.id, kind: node.kind, created_at: node.created_at, disputed: node.disputed };
}

function stepOut(step: Step): WireStep {
  return {
    edge: step.edge.kind,
    from: step.edge.from,
    to: step.edge.to,
    created_at: step.edge.created_at,
    part_anchor: step.edge.part_anchor,
    disputed: step.edge.disputed,
    node: nodeOut(step.node),
  };
}

function pageOf<T>(
  page: Page<T>,
  item: (value: T) => WireItem,
): WireResponse {
  return {
    result: "page",
    items: page.items.map(item),
    next: page.next === null ? null : bytesToBase64Url(page.next),
    truncated: page.truncated,
  };
}

/** Builds the core request a wire request names — mirrors core_request:
 * edge kinds first, then direction, then the cursor's base64 decode. */
function coreRequest(request: WireRequest): Request | WireResponse {
  const core = newRequest(request.target, request.page_size ?? DEFAULT_PAGE_SIZE);
  if (request.edge_kinds !== undefined && request.edge_kinds !== null) {
    const kinds = new Set<EdgeKind>();
    for (const name of request.edge_kinds) {
      const kind = edgeKind(name);
      if (kind === undefined) {
        return errorResponse("bad-request", `unknown edge kind \`${name}\``);
      }
      kinds.add(kind);
    }
    core.edge_kinds = kinds;
  }
  if (request.direction !== undefined && request.direction !== null) {
    const parsed = direction(request.direction);
    if (parsed === undefined) {
      return errorResponse("bad-request", `unknown direction \`${request.direction}\``);
    }
    core.direction = parsed;
  }
  if (request.cursor !== undefined && request.cursor !== null) {
    const bytes = decodeCursorText(request.cursor);
    if (bytes === null) {
      return errorResponse("invalid-cursor", "the cursor is not readable");
    }
    core.cursor = bytes;
  }
  return core;
}

/** Strict base64url (no padding) decode — the Rust URL_SAFE_NO_PAD
 * engine refuses padding, foreign characters, and impossible lengths
 * before any bytes come out. */
export function decodeCursorText(text: string): Uint8Array | null {
  if (!/^[A-Za-z0-9_-]*$/.test(text) || text.length % 4 === 1) return null;
  try {
    return base64UrlToBytes(text);
  } catch {
    return null;
  }
}

/** Runs one request against the navigation core — mirrors execute(). */
export function execute(
  graph: NavGraph,
  wire: WireGraph,
  request: WireRequest,
  bounds: Bounds = DEFAULT_BOUNDS,
): WireResponse {
  const core = coreRequest(request);
  if (!("target" in core)) return core;
  const see = (id: string) => canSee(wire, id);
  try {
    switch (request.op) {
      case "neighbors":
        return pageOf(neighbors(graph, core, see, bounds), (step) => ({
          type: "step",
          step: stepOut(step),
        }));
      case "backlinks":
        return pageOf(backlinks(graph, core, see, bounds), (step) => ({
          type: "step",
          step: stepOut(step),
        }));
      case "history-for-object":
        return pageOf(historyForObject(graph, core, see, bounds), (step) => ({
          type: "step",
          step: stepOut(step),
        }));
      case "threads-for-object":
        return pageOf(threadsForObject(graph, core, see, bounds), (node) => ({
          type: "node",
          node: nodeOut(node),
        }));
      case "path": {
        if (request.to === undefined || request.to === null) {
          return errorResponse("bad-request", "path needs `to`");
        }
        const depth = request.max_depth ?? bounds.max_depth;
        const result = path(graph, core, request.to, depth, see, bounds);
        return {
          result: "path",
          steps: result.steps === null ? null : result.steps.map(stepOut),
          truncated: result.truncated,
        };
      }
    }
  } catch (err) {
    if (err instanceof NavError) return fromNavError(err);
    throw err;
  }
}

// ---------------------------------------------------------------------------
// Exact JSON serialization (serde field order, bigint-safe)

function esc(text: string): string {
  return JSON.stringify(text);
}

function nodeOutJson(node: WireNodeOut): string {
  const base = `{"id":${esc(node.id)},"kind":${esc(node.kind)},"created_at":${node.created_at.toString()}`;
  return node.disputed ? `${base},"disputed":true}` : `${base}}`;
}

function stepJson(step: WireStep): string {
  let out = `{"edge":${esc(step.edge)},"from":${esc(step.from)},"to":${esc(step.to)},"created_at":${step.created_at.toString()}`;
  if (step.part_anchor !== null) {
    out += `,"part_anchor":{"revision":${esc(step.part_anchor.revision)},"selector":${esc(step.part_anchor.selector)}}`;
  }
  if (step.disputed) out += `,"disputed":true`;
  out += `,"node":${nodeOutJson(step.node)}}`;
  return out;
}

function itemJson(item: WireItem): string {
  return item.type === "step" ? stepJson(item.step) : nodeOutJson(item.node);
}

function truncationJson(truncated: Truncation): string {
  return `{"bound":${esc(truncated.bound)},"limit":${truncated.limit}}`;
}

/** Serializes an answer exactly as the Rust `to_json` does. */
export function responseJson(response: WireResponse): string {
  switch (response.result) {
    case "page": {
      let out = `{"result":"page","items":[${response.items.map(itemJson).join(",")}]`;
      if (response.next !== null) out += `,"next":${esc(response.next)}`;
      if (response.truncated !== null) out += `,"truncated":${truncationJson(response.truncated)}`;
      return `${out}}`;
    }
    case "path": {
      let out = `{"result":"path"`;
      if (response.steps !== null) {
        out += `,"steps":[${response.steps.map(stepJson).join(",")}]`;
      }
      if (response.truncated !== null) out += `,"truncated":${truncationJson(response.truncated)}`;
      return `${out}}`;
    }
    case "error":
      return `{"result":"error","code":${esc(response.code)},"message":${esc(response.message)}}`;
  }
}
