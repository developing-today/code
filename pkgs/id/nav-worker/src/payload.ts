// The mcpx -> id-nav payload contract (#32882).
//
// mcpx's id-mcp adapter (pkgs/mcpx/worker/src/id-mcp.ts) POSTs
// {ID_NAV_BASE}/v1/nav with a JSON body {op, id, target?, limit?,
// max_depth?} and the id-nav service token as a bearer. This module
// validates that body with the same strictness the adapter validates
// with (unknown keys refused, bounded strings and integers) and maps
// it onto the wire request the executor speaks:
//
//   op        -> op (same names)
//   id        -> target
//   target    -> to (path only)
//   limit     -> page_size
//   max_depth -> max_depth (path only)
//
// The adapter never sends edge_kinds, direction, or a cursor, so
// those stay at the executor's defaults on this surface, exactly as
// they did behind `id mcp serve --nav`.

import type { WireOp, WireRequest } from "./navigation-wire.ts";

/** The ops the mcpx adapter may name (ID_NAV_OPS in id-mcp.ts). */
export const NAV_OPS: readonly WireOp[] = [
  "neighbors",
  "backlinks",
  "threads-for-object",
  "history-for-object",
  "path",
];

const ALLOWED_KEYS: ReadonlySet<string> = new Set([
  "op",
  "id",
  "target",
  "limit",
  "max_depth",
]);

/** Why a payload was refused: a stable machine name, mirroring the
 * adapter's own refusal reasons where they overlap. */
export type PayloadRefusal =
  | "not-an-object"
  | "unknown-keys"
  | "unknown-op"
  | "missing-id"
  | "invalid-target"
  | "invalid-limit"
  | "invalid-max-depth";

export type PayloadResult =
  | { ok: true; request: WireRequest }
  | { ok: false; refusal: PayloadRefusal };

function boundedId(value: unknown): value is string {
  return typeof value === "string" && value.length >= 1 && value.length <= 1024;
}

function boundedInt(
  value: unknown,
  min: number,
  max: number,
): value is number {
  return (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= min &&
    value <= max
  );
}

/** Validates one mcpx payload and maps it to a wire request. */
export function payloadToWireRequest(body: unknown): PayloadResult {
  if (typeof body !== "object" || body === null || Array.isArray(body)) {
    return { ok: false, refusal: "not-an-object" };
  }
  const payload = body as Record<string, unknown>;
  for (const key of Object.keys(payload)) {
    if (!ALLOWED_KEYS.has(key)) return { ok: false, refusal: "unknown-keys" };
  }
  if (
    typeof payload.op !== "string" ||
    !(NAV_OPS as readonly string[]).includes(payload.op)
  ) {
    return { ok: false, refusal: "unknown-op" };
  }
  if (!boundedId(payload.id)) return { ok: false, refusal: "missing-id" };
  const request: WireRequest = { op: payload.op as WireOp, target: payload.id };
  if (payload.target !== undefined) {
    if (!boundedId(payload.target)) return { ok: false, refusal: "invalid-target" };
    request.to = payload.target;
  }
  if (payload.limit !== undefined) {
    if (!boundedInt(payload.limit, 1, 50)) {
      return { ok: false, refusal: "invalid-limit" };
    }
    request.page_size = payload.limit;
  }
  if (payload.max_depth !== undefined) {
    if (!boundedInt(payload.max_depth, 1, 6)) {
      return { ok: false, refusal: "invalid-max-depth" };
    }
    request.max_depth = payload.max_depth;
  }
  return { ok: true, request };
}
