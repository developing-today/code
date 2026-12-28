// #34282. These two WebSocket upgrades come from the authenticated
// native editor replica. Neither endpoint accepts a client-selected URL,
// public key or routing override. Only the session authority may pair them.
import type { FrontDoorCaller } from "./front-door-auth.ts";
import { FailClosed } from "./routing.ts";
import { mintWorldCallerContext, WORLD_CALLER_CONTEXT_HEADER } from "./world-caller-context.ts";

export interface GraphSessionEnv {
  GRAPH_SESSION_SERVICE?: { fetch(request: Request): Promise<Response> };
  GRAPH_CALLER_CONTEXT_SECRET?: string;
  GRAPH_CALLER_CONTEXT_ISSUER?: string;
  GRAPH_CALLER_CONTEXT_AUDIENCE?: string;
}

export function isGraphSessionPath(path: string): boolean {
  return path === "/ws/graph" || path.startsWith("/ws/graph/");
}

export async function graphSessionFetch(
  request: Request,
  env: GraphSessionEnv,
  caller: FrontDoorCaller,
): Promise<Response> {
  const url = new URL(request.url);
  const pair = request.headers.get("x-id-graph-pair") ?? "";
  if (
    request.method !== "GET" ||
    (url.pathname !== "/ws/graph/data" && url.pathname !== "/ws/graph/control") ||
    url.search ||
    url.hash ||
    request.headers.get("upgrade")?.toLowerCase() !== "websocket" ||
    !/^[0-9a-f]{64}$/.test(pair)
  ) {
    throw new FailClosed(404, "graph_session_not_found", "invalid graph session upgrade");
  }

  const unavailable = () => new FailClosed(503, "graph_session_unavailable", "graph session service unavailable");
  const service = env.GRAPH_SESSION_SERVICE;
  const issuer = env.GRAPH_CALLER_CONTEXT_ISSUER;
  const audience = env.GRAPH_CALLER_CONTEXT_AUDIENCE;
  const secret = env.GRAPH_CALLER_CONTEXT_SECRET;
  if (
    !service ||
    typeof service.fetch !== "function" ||
    typeof issuer !== "string" ||
    !issuer.trim() ||
    typeof audience !== "string" ||
    !audience.trim() ||
    typeof secret !== "string" ||
    new TextEncoder().encode(secret).byteLength < 32
  )
    throw unavailable();

  let response: Response;
  try {
    // Reuse the service-context verifier with a separate audience and key.
    // This attests the account, never document access. The service must
    // independently verify membership, the pair and its one-use lifetime.
    const context = await mintWorldCallerContext(
      caller,
      {
        issuer,
        audience,
        secret: new TextEncoder().encode(secret),
      },
      Math.floor(Date.now() / 1000),
    );
    const upgrade = new Request("https://graph-session.internal" + url.pathname, {
      redirect: "manual",
      headers: {
        upgrade: "websocket",
        "x-id-graph-pair": pair,
        [WORLD_CALLER_CONTEXT_HEADER]: context,
      },
    });
    response = await service.fetch(upgrade);
  } catch {
    throw unavailable();
  }
  if (response.status === 101 && (response as Response & { webSocket?: unknown }).webSocket) return response;
  // A service decline never becomes a redirect or a fallback to storage.
  if (response.status === 403) throw new FailClosed(403, "graph_session_denied", "graph access denied");
  if (response.status === 409) throw new FailClosed(409, "graph_session_stale", "refresh the graph session");
  if (response.status === 404) throw new FailClosed(404, "graph_session_not_found", "graph session not found");
  throw unavailable();
}
