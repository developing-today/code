// id-nav — the hosted executor for the id.nav grant surface (#32882).
//
// Decision (Drew, 2026-12-28, recorded on #32882): a TypeScript
// Worker over a synced snapshot, instead of hosting the Rust binary.
// The snapshot is produced on the node by `id nav-export` (#34994),
// published to R2 by scripts/publish-snapshot.sh, and read here from
// the SNAPSHOTS bucket (`current.json`). Answers come from the port
// in ./navigation.ts + ./navigation-wire.ts, held to the Rust
// executor by the shared fixture oracle (test/fixtures/).
//
// Surface:
//   POST /v1/nav   the executor. Bearer: the mcpx id-nav service
//                  token (env.ID_NAV_SERVICE_TOKEN, provisioned per
//                  deployed version by the release workflow). Body:
//                  the mcpx payload (see ./payload.ts). Answer: the
//                  wire response JSON, exactly as the Rust executor
//                  serializes it, with an x-id-nav-snapshot header
//                  naming the snapshot's exported_at stamp.
//   GET  /version  {service, version} — the release health check.
//   GET  /healthz  {ok: true}.
//
// Fails closed throughout: no token configured or a mismatched one
// is a 401; no snapshot or an unreadable one is a 503; nothing is
// answered from a partial or stale-but-broken graph.

import {
  buildGraph,
  execute,
  parseSnapshotEnvelope,
  responseJson,
  type NavSnapshotEnvelope,
  type WireGraph,
} from "./navigation-wire.ts";
import type { NavGraph } from "./navigation.ts";
import { payloadToWireRequest } from "./payload.ts";

export interface Env {
  VERSION?: string;
  ID_NAV_SERVICE_TOKEN?: string;
  SNAPSHOTS: R2Bucket;
}

/** The R2 key the publisher writes and this Worker reads. */
export const SNAPSHOT_KEY = "current.json";

interface LoadedSnapshot {
  etag: string;
  envelope: NavSnapshotEnvelope;
  wire: WireGraph;
  graph: NavGraph;
}

let loaded: LoadedSnapshot | null = null;

function json(body: string, status: number, headers?: HeadersInit): Response {
  return new Response(body, {
    status,
    headers: { "content-type": "application/json", ...headers },
  });
}

function wireError(code: string, message: string, status: number): Response {
  return json(
    `{"result":"error","code":${JSON.stringify(code)},"message":${JSON.stringify(message)}}`,
    status,
  );
}

/** Timing-safe bearer check: digests compare in constant time and an
 * unset configured token refuses everything (fail closed). */
async function authorized(request: Request, env: Env): Promise<boolean> {
  const expected = env.ID_NAV_SERVICE_TOKEN;
  if (expected === undefined || expected.length === 0) return false;
  const header = request.headers.get("authorization");
  if (header === null || !header.startsWith("Bearer ")) return false;
  const presented = header.slice("Bearer ".length);
  if (presented.length === 0) return false;
  const encoder = new TextEncoder();
  const [presentedDigest, expectedDigest] = await Promise.all([
    crypto.subtle.digest("SHA-256", encoder.encode(presented)),
    crypto.subtle.digest("SHA-256", encoder.encode(expected)),
  ]);
  const a = new Uint8Array(presentedDigest);
  const b = new Uint8Array(expectedDigest);
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i]! ^ b[i]!;
  return diff === 0;
}

/** Loads (and caches) the current snapshot; any failure is a thrown
 * {status, body} the handler turns into a 503. */
async function loadSnapshot(env: Env): Promise<LoadedSnapshot> {
  const object = await env.SNAPSHOTS.get(SNAPSHOT_KEY);
  if (object === null) {
    throw { status: 503, body: { error: "snapshot_unavailable" } };
  }
  if (loaded !== null && loaded.etag === object.etag) return loaded;
  let envelope: NavSnapshotEnvelope;
  try {
    envelope = parseSnapshotEnvelope(await object.text());
  } catch {
    throw { status: 503, body: { error: "snapshot_invalid" } };
  }
  let graph: NavGraph;
  try {
    graph = buildGraph(envelope.graph);
  } catch {
    throw { status: 503, body: { error: "snapshot_invalid" } };
  }
  loaded = { etag: object.etag, envelope, wire: envelope.graph, graph };
  return loaded;
}

async function nav(request: Request, env: Env): Promise<Response> {
  if (!(await authorized(request, env))) {
    return json(`{"error":"unauthorized"}`, 401);
  }
  let body: unknown;
  try {
    body = await request.json();
  } catch {
    return wireError("bad-request", "the request body is not JSON", 400);
  }
  const mapped = payloadToWireRequest(body);
  if (!mapped.ok) {
    return wireError("bad-request", `invalid nav payload: ${mapped.refusal}`, 400);
  }
  let snapshot: LoadedSnapshot;
  try {
    snapshot = await loadSnapshot(env);
  } catch (err) {
    const failure = err as { status: number; body: unknown };
    return json(JSON.stringify(failure.body), failure.status);
  }
  const answer = execute(snapshot.graph, snapshot.wire, mapped.request);
  return json(responseJson(answer), 200, {
    "x-id-nav-snapshot": String(snapshot.envelope.exported_at),
  });
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (request.method === "POST" && url.pathname === "/v1/nav") {
      return nav(request, env);
    }
    if (request.method === "GET" && url.pathname === "/version") {
      return json(
        JSON.stringify({ service: "id-nav", version: env.VERSION ?? "dev" }),
        200,
      );
    }
    if (request.method === "GET" && url.pathname === "/healthz") {
      return json(JSON.stringify({ ok: true }), 200);
    }
    if (request.method === "GET" && url.pathname === "/") {
      return json(
        JSON.stringify({ service: "id-nav", version: env.VERSION ?? "dev" }),
        200,
      );
    }
    return json(`{"error":"not_found"}`, 404);
  },
};
