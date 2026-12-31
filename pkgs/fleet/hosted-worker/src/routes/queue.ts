// Queue door (#12589; design §6; P1-5 composite parity): the broker protocol
// of the one fleet queue over hosted transports — a second, peer front door
// onto the existing fleet-queue backend, not a second queue. One POST route
// per broker verb, plus fallback-claim routes and bounded inspection composites
// (/v1/queue/{history,models,surfaces,placement-load,verify-disposition}).

import type { AuthDeps, CallerContext } from "../auth.ts";
import { readJsonBody } from "../body.ts";
import { FailClosed } from "../errors.ts";
import {
  buildQueueEnv,
  raiseActionsExecExtensionAlert,
  runQueueHistory,
  runQueueModels,
  runQueuePlacementLoad,
  runQueueSurfaces,
  runQueueVerifyDisposition,
} from "../queue-composites.ts";
import {
  fallbackClaim,
  fallbackHeartbeat,
  fallbackRelease,
  fallbackStatus,
  type FallbackCtx,
  type FallbackResult,
} from "../queue-fallback.ts";
import type { QueueStore } from "../queue-store.ts";
import type { JsonObject } from "../queue-validate.ts";
import { executeQueueVerb, QUEUE_VERBS } from "../queue.ts";
import type { RouteDef } from "../router.ts";

function storeFrom(deps: AuthDeps): QueueStore {
  if (!deps.queueStore) {
    throw new FailClosed(
      503,
      "queue_store_not_configured",
      "this deployment has no queue store configured; failing closed",
    );
  }
  return deps.queueStore;
}

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) {
    throw new FailClosed(401, "missing_token", "queue routes require an authenticated caller");
  }
  return ctx;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

async function jsonBody(req: Request): Promise<JsonObject> {
  const parsed: unknown = await readJsonBody(req);
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
  }
  return parsed as JsonObject;
}

async function optionalJsonBody(req: Request): Promise<Record<string, unknown>> {
  const contentLength = req.headers.get("content-length");
  if (contentLength === "0") return {};
  const text = await req.clone().text();
  if (text.trim() === "") return {};
  return jsonBody(req);
}

/** Agent credentials cap what the caller may assert (design §4.1):
 * a queue request naming a lane or session other than the
 * credential's is refused, never silently rewritten. */
function assertAgentCeiling(me: CallerContext, body: JsonObject): void {
  if (me.kind !== "agent") return;
  const lane = body["lane"];
  if (typeof lane === "string" && me.lane && lane !== me.lane) {
    throw new FailClosed(403, "lane_beyond_credential", "request lane differs from the agent credential's lane");
  }
  const sessionId = body["session_id"];
  if (typeof sessionId === "string" && me.sessionId && sessionId !== me.sessionId) {
    throw new FailClosed(
      403,
      "session_beyond_credential",
      "request session differs from the agent credential's session",
    );
  }
}

function verbHandler(verb: string): RouteDef["handler"] {
  return async (req, ctx, deps) => {
    const me = caller(ctx);
    const store = storeFrom(deps);
    const body = await jsonBody(req);
    assertAgentCeiling(me, body);
    const env = buildQueueEnv(deps, me.bindingId);
    const resp = await executeQueueVerb(store, verb, body, env);
    if (verb === "actions-exec-extend-request" && resp["requested"] === true) {
      await raiseActionsExecExtensionAlert(deps, resp);
    }
    return json(resp);
  };
}

function fallbackHandler(run: (ctx: FallbackCtx, req: JsonObject) => Promise<FallbackResult>): RouteDef["handler"] {
  return async (req, ctx, deps) => {
    caller(ctx);
    if (!deps.githubComments) {
      throw new FailClosed(
        503,
        "github_comments_not_configured",
        "this deployment has no GitHub comment surface configured; failing closed",
      );
    }
    const body = await jsonBody(req);
    const result = await run(
      {
        surface: deps.githubComments,
        nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
      },
      body,
    );
    return json(result.body, result.status);
  };
}

export const routes: RouteDef[] = [
  ...QUEUE_VERBS.map((verb) => ({
    method: "POST",
    path: `/v1/queue/${verb}`,
    door: "queue",
    handler: verbHandler(verb),
  })),
  {
    method: "POST",
    path: "/v1/queue/history",
    door: "queue",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      return json(await runQueueHistory(storeFrom(deps), await jsonBody(req)));
    },
  },
  {
    method: "POST",
    path: "/v1/queue/models",
    door: "queue",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      return json(await runQueueModels(storeFrom(deps), deps, await optionalJsonBody(req)));
    },
  },
  {
    method: "POST",
    path: "/v1/queue/surfaces",
    door: "queue",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      const nowEpoch = () => Math.floor((deps.now?.() ?? Date.now()) / 1000);
      return json(await runQueueSurfaces(storeFrom(deps), nowEpoch));
    },
  },
  {
    method: "POST",
    path: "/v1/queue/placement-load",
    door: "queue",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      return json(await runQueuePlacementLoad(storeFrom(deps), deps, await optionalJsonBody(req)));
    },
  },
  {
    method: "POST",
    path: "/v1/queue/verify-disposition",
    door: "queue",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      return json(await runQueueVerifyDisposition(storeFrom(deps), await jsonBody(req)));
    },
  },
  {
    method: "POST",
    path: "/v1/queue/fallback/status",
    door: "queue",
    handler: fallbackHandler(fallbackStatus),
  },
  {
    method: "POST",
    path: "/v1/queue/fallback/claim",
    door: "queue",
    handler: fallbackHandler(fallbackClaim),
  },
  {
    method: "POST",
    path: "/v1/queue/fallback/heartbeat",
    door: "queue",
    handler: fallbackHandler(fallbackHeartbeat),
  },
  {
    method: "POST",
    path: "/v1/queue/fallback/release",
    door: "queue",
    handler: fallbackHandler(fallbackRelease),
  },
];
