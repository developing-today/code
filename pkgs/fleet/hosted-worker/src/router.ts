// Router for fleet-hosted (#12583). One Worker, route modules per
// front door (design §3.1), one shared plumbing path for every
// non-public route, in order:
//   route match (404) -> authenticate (401/403/503) -> caller-tenancy
//   assertion (403 cross-tenant) -> route scope for service tokens
//   (403) -> door handler.
// Public routes are /health, /capabilities and /version (#15793:
// the deployed-commit answer the edge probe reads; it names no
// config value beyond the commit) — the hosted door's identity
// surface, which callers must be able to read before
// they hold a credential — plus the ingestion webhook receiver
// (#12590): GitHub deliveries hold no fleet credential, so that
// route is reachable without one and its handler authenticates
// each delivery by its HMAC signature instead (failing closed:
// 503 unconfigured, 401 unverified) — plus the decisions door's
// set pages (#18224): a page's authority is its per-set token,
// which its handlers check themselves (403, showing nothing,
// without it) — plus the three host-agent endpoints
// (/v1/hosts/:id/{checkin,desired-config,telemetry}) which enforce
// dual auth (PM_MANAGED_AUTHORITY host client credentials OR
// standard hosts-door Bearer auth) fail-closed in routes/hosts.ts.
// Every other route requires
// auth, including unknown paths' absence: an unmatched path is a
// plain 404 and advertises nothing about the doors.

import { assertCallerTenancy, authenticate, authorizeRoute, type AuthDeps, type CallerContext } from "./auth.ts";
import { buildCapabilitiesDocument } from "./capabilities.ts";
import { FailClosed } from "./errors.ts";
import { buildHealthDocument, versionAnswer } from "./health.ts";
import { readAtlasSchedulerStatus } from "./atlas-scheduler.ts";
import { routes as bridgeRoutes } from "./routes/bridge.ts";
import { DECISIONS_ROUTES as decisionsRoutes } from "./routes/decisions.ts";
import { routes as feedRoutes } from "./routes/feed.ts";
import { routes as fleetParityRoutes } from "./routes/fleet-parity.ts";
import { routes as gitHttpRoutes } from "./routes/git-http.ts";
import { routes as hostsRoutes } from "./routes/hosts.ts";
import { routes as actionsExecRoutes } from "./routes/actions-exec.ts";
import { routes as ainventoryRoutes } from "./routes/ainventory.ts";
import { routes as ingestionRoutes } from "./routes/ingestion.ts";
import { routes as kvRoutes } from "./routes/kv.ts";
import { routes as mcpToolsRoutes } from "./routes/mcp-tools.ts";
import { routes as queryRoutes } from "./routes/query.ts";
import { routes as queueRoutes } from "./routes/queue.ts";
import { routes as secretsRoutes } from "./routes/secrets.ts";
import { routes as sessionRoutes } from "./routes/sessions.ts";
import { routes as stampingRoutes } from "./routes/stamping.ts";
import { routes as syncRoutes } from "./routes/sync.ts";

export interface RouteDef {
  method: string;
  path: string;
  /** Optional pathname matcher for a parameterized route (the kv
   * group door's database segment); when present it decides the
   * match instead of the exact `path`, which then documents the
   * route's shape. The handler reads the parameter from the URL. */
  match?: (pathname: string) => boolean;
  /** Door id for service-token scoping; null for the public meta routes. */
  door: string | null;
  public?: boolean;
  handler: (req: Request, ctx: CallerContext | null, deps: AuthDeps) => Promise<Response> | Response;
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

const META_ROUTES: RouteDef[] = [
  {
    method: "GET",
    path: "/health",
    door: null,
    public: true,
    handler: (_req, _ctx, deps) => json(buildHealthDocument(deps.config)),
  },
  {
    method: "GET",
    path: "/version",
    door: null,
    public: true,
    handler: (_req, _ctx, deps) => json(versionAnswer(deps.config)),
  },
  {
    // Atlas scheduler watchdog read-back (#37326/#37340): the last
    // tick's per-loop outcomes (counts and run ids only, no config
    // values), public like /health so a silent scheduler is
    // diagnosable from outside. Absent record answers honestly
    // instead of inventing a state.
    method: "GET",
    path: "/v1/atlas-scheduler/status",
    door: null,
    public: true,
    handler: async (_req, _ctx, deps) => {
      if (!deps.atlasSchedulerKv) {
        return json({ status: "unbound", loops: [] });
      }
      const report = await readAtlasSchedulerStatus(deps.atlasSchedulerKv);
      return json(report ?? { status: "no_tick_recorded", loops: [] });
    },
  },
  {
    method: "GET",
    path: "/capabilities",
    door: null,
    public: true,
    handler: (_req, _ctx, deps) => json(buildCapabilitiesDocument(deps.config)),
  },
];

export const ROUTES: RouteDef[] = [
  ...META_ROUTES,
  ...sessionRoutes,
  ...stampingRoutes,
  ...queryRoutes,
  ...queueRoutes,
  ...ingestionRoutes,
  ...syncRoutes,
  ...bridgeRoutes,
  ...kvRoutes,
  ...secretsRoutes,
  ...decisionsRoutes,
  ...feedRoutes,
  ...actionsExecRoutes,
  ...ainventoryRoutes,
  ...mcpToolsRoutes,
  ...gitHttpRoutes,
  ...hostsRoutes,
  ...fleetParityRoutes,
];

export async function dispatch(req: Request, deps: AuthDeps): Promise<Response> {
  try {
    const { pathname } = new URL(req.url);
    const route = ROUTES.find((r) => r.method === req.method && (r.match ? r.match(pathname) : r.path === pathname));
    if (!route) {
      throw new FailClosed(404, "not_found", "no such route");
    }
    if (route.public) {
      return await route.handler(req, null, deps);
    }
    const ctx = await authenticate(req, deps);
    assertCallerTenancy(req, ctx);
    if (route.door) authorizeRoute(ctx, route.door);
    return await route.handler(req, ctx, deps);
  } catch (e) {
    if (e instanceof FailClosed) {
      return json({ error: e.code, message: e.message }, e.status);
    }
    console.error("fleet-hosted: unhandled error", e);
    return json({ error: "internal", message: "internal error" }, 500);
  }
}
