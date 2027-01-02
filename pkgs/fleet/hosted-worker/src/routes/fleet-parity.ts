// HTTP parity routes for the `fleet` door (P1-5): 1:1 HTTP surface matching
// MCP tools across orgs, deploy, cert, agent, dispatch, dispatch-test, remote,
// and ergonomic /v1/actions-exec/* aliases.

import type { AuthDeps, CallerContext } from "../auth.ts";
import { readJsonBody } from "../body.ts";
import { FailClosed } from "../errors.ts";
import {
  addAgentShortlist,
  addFleetRemote,
  computeDeployPlan,
  enqueueDispatch,
  explainCertInput,
  getAgentKinds,
  getAgentNext,
  getCertAlgorithms,
  getCertInventory,
  getCertProfile,
  getDeployRegistry,
  getDispatchStatus,
  getFleetRemoteStats,
  launchDispatch,
  listAgentShortlist,
  listFleetOrgs,
  listFleetRemotes,
  removeAgentShortlist,
  removeFleetRemote,
  runAgentDoctor,
  runCertDoctor,
  scanDispatchTest,
  showFleetRemote,
  submitDispatchTest,
  syncFleetOrgs,
  verifyCertSignature,
} from "../fleet-parity.ts";
import { buildQueueEnv, raiseActionsExecExtensionAlert } from "../queue-composites.ts";
import { executeQueueVerb } from "../queue.ts";
import type { JsonObject } from "../queue-validate.ts";
import type { RouteDef } from "../router.ts";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function caller(ctx: CallerContext | null): CallerContext {
  if (!ctx) throw new FailClosed(401, "missing_token", "fleet routes require an authenticated caller");
  return ctx;
}

async function jsonObjectBody(req: Request): Promise<Record<string, unknown>> {
  const parsed: unknown = await readJsonBody(req);
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new FailClosed(400, "invalid_body", "request body must be a JSON object");
  }
  return parsed as Record<string, unknown>;
}

function pathSeg(pathname: string, index: number): string {
  const raw = pathname.split("/")[index] ?? "";
  try {
    return decodeURIComponent(raw);
  } catch {
    throw new FailClosed(400, "invalid_path", "malformed URL path encoding");
  }
}

function actionsExecAliasHandler(verb: string): RouteDef["handler"] {
  return async (req, ctx, deps) => {
    const me = caller(ctx);
    if (!deps.queueStore) {
      throw new FailClosed(
        503,
        "queue_store_not_configured",
        "this deployment has no queue store configured; failing closed",
      );
    }
    const body = (await jsonObjectBody(req)) as JsonObject;
    const resp = await executeQueueVerb(deps.queueStore, verb, body, buildQueueEnv(deps, me.bindingId));
    if (verb === "actions-exec-extend-request" && resp["requested"] === true) {
      await raiseActionsExecExtensionAlert(deps, resp);
    }
    return json(resp);
  };
}

const REMOTE_NAME_RE = /^\/v1\/fleet\/remote\/([^/]+)$/;
const SHORTLIST_ID_RE = /^\/v1\/fleet\/agent\/shortlist\/([^/]+)$/;

export const routes: RouteDef[] = [
  // ── Orgs ────────────────────────────────────────────────────────────────
  {
    method: "GET",
    path: "/v1/fleet/orgs",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const cachedOnly = new URL(req.url).searchParams.get("cached_only") === "true";
      return json(await listFleetOrgs(deps, { cachedOnly }));
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/orgs/sync",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await syncFleetOrgs(deps));
    },
  },

  // ── Deploy ──────────────────────────────────────────────────────────────
  {
    method: "GET",
    path: "/v1/fleet/deploy/registry",
    door: "fleet",
    handler: (_req, ctx) => {
      caller(ctx);
      return json(getDeployRegistry());
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/deploy/plan",
    door: "fleet",
    handler: async (req, ctx) => {
      caller(ctx);
      const body = await jsonObjectBody(req);
      return json(computeDeployPlan(body.paths));
    },
  },

  // ── Cert / PKI ──────────────────────────────────────────────────────────
  {
    method: "GET",
    path: "/v1/fleet/cert/algorithms",
    door: "fleet",
    handler: (_req, ctx) => {
      caller(ctx);
      return json(getCertAlgorithms());
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/cert/profile",
    door: "fleet",
    handler: (req, ctx) => {
      caller(ctx);
      const role = new URL(req.url).searchParams.get("role") ?? undefined;
      return json(getCertProfile(role));
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/cert/inventory",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await getCertInventory(deps));
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/cert/doctor",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await runCertDoctor(deps));
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/cert/explain",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      return json(await explainCertInput(deps, await jsonObjectBody(req)));
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/cert/verify",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      return json(await verifyCertSignature(deps, await jsonObjectBody(req)));
    },
  },

  // ── Agent Intake & Shortlist ────────────────────────────────────────────
  {
    method: "GET",
    path: "/v1/fleet/agent/kinds",
    door: "fleet",
    handler: (_req, ctx) => {
      caller(ctx);
      return json(getAgentKinds());
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/agent/doctor",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await runAgentDoctor(deps));
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/agent/next",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const queue = new URL(req.url).searchParams.get("queue") ?? undefined;
      return json(await getAgentNext(deps, queue ? { queue } : {}));
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/agent/shortlist",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await listAgentShortlist(deps));
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/agent/shortlist",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      const me = caller(ctx);
      const body = await jsonObjectBody(req);
      return json(await addAgentShortlist(deps, body, me.serviceLabel ?? me.sessionId ?? me.bindingId), 201);
    },
  },
  {
    method: "DELETE",
    path: "/v1/fleet/agent/shortlist/:id",
    match: (p) => SHORTLIST_ID_RE.test(p),
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const id = pathSeg(new URL(req.url).pathname, 5);
      return json(await removeAgentShortlist(deps, id));
    },
  },

  // ── Dispatch & Dispatch-Test ────────────────────────────────────────────
  {
    method: "GET",
    path: "/v1/fleet/dispatch/status",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await getDispatchStatus(deps));
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/dispatch/launch",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const res = await launchDispatch(deps, await jsonObjectBody(req));
      return json(res.body, res.status);
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/dispatch/enqueue",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      const me = caller(ctx);
      return json(await enqueueDispatch(deps, await jsonObjectBody(req), me.bindingId));
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/dispatch-test/status",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await getDispatchStatus(deps));
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/dispatch-test/scan",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const url = new URL(req.url);
      const repo = url.searchParams.get("repo") ?? undefined;
      const workflowId = url.searchParams.get("workflow_id") ?? undefined;
      return json(
        await scanDispatchTest(deps, { ...(repo ? { repo } : {}), ...(workflowId ? { workflow_id: workflowId } : {}) }),
      );
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/dispatch-test/submit",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      return json(await submitDispatchTest(deps, await jsonObjectBody(req)));
    },
  },

  // ── Remote ──────────────────────────────────────────────────────────────
  {
    method: "GET",
    path: "/v1/fleet/remote",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await listFleetRemotes(deps));
    },
  },
  {
    method: "POST",
    path: "/v1/fleet/remote",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const res = await addFleetRemote(deps, await jsonObjectBody(req));
      return json(res.body, res.status);
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/remote/stats",
    door: "fleet",
    handler: async (_req, ctx, deps) => {
      caller(ctx);
      return json(await getFleetRemoteStats(deps));
    },
  },
  {
    method: "GET",
    path: "/v1/fleet/remote/:name",
    match: (p) => REMOTE_NAME_RE.test(p) && p !== "/v1/fleet/remote/stats",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const name = pathSeg(new URL(req.url).pathname, 4);
      return json(await showFleetRemote(deps, name));
    },
  },
  {
    method: "DELETE",
    path: "/v1/fleet/remote/:name",
    match: (p) => REMOTE_NAME_RE.test(p) && p !== "/v1/fleet/remote/stats",
    door: "fleet",
    handler: async (req, ctx, deps) => {
      caller(ctx);
      const name = pathSeg(new URL(req.url).pathname, 4);
      return json(await removeFleetRemote(deps, name));
    },
  },

  // ── Ergonomic Actions-Exec Seat Aliases (/v1/actions-exec/*) ────────────
  {
    method: "POST",
    path: "/v1/actions-exec/open",
    door: "fleet",
    handler: actionsExecAliasHandler("actions-exec-open"),
  },
  {
    method: "POST",
    path: "/v1/actions-exec/bind",
    door: "fleet",
    handler: actionsExecAliasHandler("actions-exec-bind"),
  },
  {
    method: "POST",
    path: "/v1/actions-exec/command",
    door: "fleet",
    handler: actionsExecAliasHandler("actions-exec-command"),
  },
  {
    method: "POST",
    path: "/v1/actions-exec/stream",
    door: "fleet",
    handler: actionsExecAliasHandler("actions-exec-stream"),
  },
  {
    method: "POST",
    path: "/v1/actions-exec/renew",
    door: "fleet",
    handler: actionsExecAliasHandler("actions-exec-renew"),
  },
  {
    method: "POST",
    path: "/v1/actions-exec/extend-request",
    door: "fleet",
    handler: actionsExecAliasHandler("actions-exec-extend-request"),
  },
  {
    method: "POST",
    path: "/v1/actions-exec/extend-decide",
    door: "fleet",
    handler: actionsExecAliasHandler("actions-exec-extend-decide"),
  },
  {
    method: "POST",
    path: "/v1/actions-exec/close",
    door: "fleet",
    handler: actionsExecAliasHandler("actions-exec-close"),
  },
];
