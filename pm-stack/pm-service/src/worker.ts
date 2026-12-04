/**
 * The pm-service Worker entry (CF-5c, #14969): mounts the hosted
 * read API (read-api/async-api.ts) over the async tenant store
 * (tenant-store/libsql-http.ts), and answers /health with the
 * commit stamp the deploy workflow sets as the VERSION var — the
 * design §4 health gate requires the deployed version to report
 * the exact commit it was deployed from.
 *
 * Configuration is by name only, from the Worker's environment:
 * - VERSION — plain var, set by the deploy workflow per deploy.
 * - PM_TENANT_DB_URL / PM_TENANT_DB_TOKEN — Worker secrets for the
 *   tenant plane's Turso DB (set with `wrangler secret put`; the
 *   values never appear in this repo). Until they are set the API
 *   routes answer a structured 503 — an unconfigured store is an
 *   honest state, never invented data (#14065) — while /health
 *   keeps answering so the deploy gate can still verify the build.
 *
 * The dashboard pages (dashboard/dashboard.ts, #12829) are served
 * first; any path they do not own falls through to the JSON API.
 *
 * Surface C (surface-c-api.ts, H4 #14262) is mounted ahead of the
 * browser-session gate: its routes carry their own auth (the H3
 * browser session for the minting routes, client credentials for
 * the token exchange, the agent Bearer token for whoami), so the
 * gate must not pre-empt them. The composition is supplied by the
 * deployment, like BROWSER_OAUTH; until it is supplied the surface
 * C routes answer a structured 503 — the production token signer
 * is the #9077 long pole, and an unconfigured surface is an honest
 * state, never a stub that pretends to mint.
 *
 * The browser issuance UI (agent-credentials-ui.ts, #18169) is
 * mounted after the browser-session gate and before the tenant
 * store check: it is a session page, not a tenant-DB surface, so
 * it renders while the tenant store is unconfigured and its
 * surface C calls fail honestly until SURFACE_C is supplied.
 *
 * Identity wiring (component A slice 7a, #12832): when the
 * deployment supplies BROWSER_OAUTH, the browser-session gate
 * below is the front door for every data route — the dashboard,
 * the read API, the BoardDO subscribe route, and the
 * agent-credentials UI. The gate's resolved principal is wired
 * through, not discarded: a principal with no binding or no live
 * roles is denied (403) before any handler or store is reached,
 * and the session's sliding-expiry Set-Cookie refresh is applied
 * to the gated response. Routes fail closed individually: no
 * binding, no role, no data — including for read routes. The
 * production composition that supplies BROWSER_OAUTH and the
 * jurisdiction-selected tenant routing are #19542.
 *
 * The workers.dev host is health-only (#19525): wrangler.toml keeps
 * workers_dev = true so the deploy workflow can verify the deployed
 * version at pm-service.developing-today.workers.dev/health, but the
 * Worker is a backend reached through the console edge's PM_SERVICE
 * service binding behind the single Access front door — direct
 * workers.dev API paths must never bypass that door. The gate runs
 * before browser authentication, D1/tenant-store lookup, and every
 * other handler: on a *.workers.dev host only GET /health is
 * served; everything else is a 404 that touches nothing.
 */
import { createDashboardHandler } from "./dashboard/dashboard.ts";
import { createAsyncReadApiHandler } from "./read-api/async-api.ts";
import { d1AsyncDb, type D1DatabaseLike } from "./tenant-store/d1.ts";
import { libsqlHttpDb } from "./tenant-store/libsql-http.ts";
import { BoardDO } from "./board-do.ts";
import { completeBrowserLogin, startBrowserLogin, type BrowserOAuthDeps } from "./oauth-pkce.ts";
import { authenticateBrowserSession, logoutBrowserSession } from "./session.ts";
import { createSurfaceCHandler, type SurfaceCDeps } from "./surface-c-api.ts";
import { createAgentCredentialsUiHandler } from "./agent-credentials-ui.ts";
import type { AgentCredentialStore } from "./agent-credential-store.ts";
import type { AgentFrontDoorDeps } from "./agent-front-door.ts";
import type { AccessTokenClaims, AgentCredentialDeps } from "./agent-credentials.ts";
import type { ResolvedPrincipal } from "./front-door.ts";

export { BoardDO };

/**
 * Surface C composition (H4 #14262), supplied by the deployment:
 * the central credential store, the H1 front-door deps for agent
 * tokens, and the access-token signer (the #9077 provider seam —
 * claims in, signed token out). The owner-session resolver is NOT
 * part of the composition: the worker derives it from
 * BROWSER_OAUTH's H3 session store, so minting always rides the
 * same live-principal resolution as every other surface.
 */
export interface SurfaceCComposition {
  store: AgentCredentialStore;
  frontDoor: Omit<AgentFrontDoorDeps, "loadCredential">;
  mintAccessToken: (claims: AccessTokenClaims) => Promise<string>;
  auditLifecycle: AgentCredentialDeps["auditLifecycle"];
  now?: SurfaceCDeps["now"];
  generateJti?: SurfaceCDeps["generateJti"];
  generateSecret?: SurfaceCDeps["generateSecret"];
}

export interface PmServiceEnv {
  VERSION?: string;
  DEPLOYED_AT?: string;
  PM_TENANT_D1?: D1DatabaseLike;
  PM_TENANT_DB_URL?: string;
  PM_TENANT_DB_TOKEN?: string;
  BOARD_DO?: DurableObjectNamespace;
  /** OAuth/session adapters are supplied by the deployment composition. */
  BROWSER_OAUTH?: BrowserOAuthDeps;
  /** Surface C adapters are supplied by the deployment composition. */
  SURFACE_C?: SurfaceCComposition;
}

const SURFACE_C_PATHS = new Set(["/api/agent-credentials", "/oauth/token", "/api/agent/whoami"]);

function isSurfaceCPath(path: string): boolean {
  return SURFACE_C_PATHS.has(path) || path.startsWith("/api/agent-credentials/");
}

const json = (body: unknown, status = 200): Response =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

const isWorkersDevHost = (hostname: string): boolean => hostname.endsWith(".workers.dev");

export async function handlePmServiceFetch(req: Request, env: PmServiceEnv): Promise<Response> {
  const url = new URL(req.url);
  const path = url.pathname;
  // Health-only on the public workers.dev host (#19525): reject every
  // other method/path before authentication or any store lookup.
  if (isWorkersDevHost(url.hostname) && !(req.method === "GET" && path === "/health")) {
    return json({ error: "not found" }, 404);
  }
  if (req.method === "GET" && path === "/health") {
    const nowMs = Date.now();
    const deployedAtMs = Date.parse(env.DEPLOYED_AT ?? "");
    const hasDeploymentStamp = Number.isFinite(deployedAtMs) && deployedAtMs <= nowMs;
    const deployedAt = hasDeploymentStamp ? new Date(deployedAtMs).toISOString() : null;
    const ageSeconds = deployedAt === null ? null : Math.floor((nowMs - deployedAtMs) / 1_000);
    return json({ ok: true, service: "pm-service", version: env.VERSION ?? "unknown", deployedAt, ageSeconds });
  }
  if (path === "/login" && req.method === "GET") {
    if (!env.BROWSER_OAUTH) return json({ error: "browser login is not configured" }, 503);
    return startBrowserLogin(env.BROWSER_OAUTH);
  }
  if (path === "/oauth/callback" && req.method === "GET") {
    if (!env.BROWSER_OAUTH) return json({ error: "browser login is not configured" }, 503);
    return completeBrowserLogin(req, env.BROWSER_OAUTH);
  }
  if (path === "/logout" && req.method === "POST") {
    if (!env.BROWSER_OAUTH) return json({ error: "browser login is not configured" }, 503);
    const cookie = await logoutBrowserSession(req, {
      store: env.BROWSER_OAUTH.sessions,
      audit: env.BROWSER_OAUTH.audit,
    });
    return new Response(null, {
      status: 303,
      headers: { location: "/login", "set-cookie": cookie, "cache-control": "no-store" },
    });
  }
  if (isSurfaceCPath(path)) {
    if (!env.SURFACE_C) return json({ error: "surface C is not configured" }, 503);
    const composition = env.SURFACE_C;
    // H4's injected owner-session resolver, wired to the H3 core:
    // the browser session cookie, re-resolved against live roles on
    // every mint/revoke, exactly as the session gate below does.
    const resolveOwnerSession = async (request: Request): Promise<ResolvedPrincipal | null> => {
      if (!env.BROWSER_OAUTH) return null;
      const auth = await authenticateBrowserSession(request, {
        store: env.BROWSER_OAUTH.sessions,
        resolveLivePrincipal: env.BROWSER_OAUTH.resolveLivePrincipal,
        now: env.BROWSER_OAUTH.now,
      });
      return auth.ok ? auth.principal : null;
    };
    return createSurfaceCHandler({
      store: composition.store,
      resolveOwnerSession,
      frontDoor: composition.frontDoor,
      mintAccessToken: composition.mintAccessToken,
      auditLifecycle: composition.auditLifecycle,
      now: composition.now,
      generateJti: composition.generateJti,
      generateSecret: composition.generateSecret,
    })(req);
  }
  let sessionSetCookie: string | null = null;
  if (env.BROWSER_OAUTH && path !== "/login" && path !== "/oauth/callback") {
    const auth = await authenticateBrowserSession(req, {
      store: env.BROWSER_OAUTH.sessions,
      resolveLivePrincipal: env.BROWSER_OAUTH.resolveLivePrincipal,
      now: env.BROWSER_OAUTH.now,
      audit: env.BROWSER_OAUTH.audit,
    });
    if (!auth.ok) return json({ error: "unauthenticated" }, 401);
    // Fail closed on the resolved principal (#12832): a session that
    // resolves to no binding, or to a binding with no live role
    // grants, opens nothing below — not the UI page, not BoardDO,
    // not the tenant store. The denial is returned before any
    // handler runs, so no PM data is produced for it.
    if (auth.principal.bindingId === "" || auth.principal.roles.length === 0) {
      return json({ error: "forbidden" }, 403);
    }
    sessionSetCookie = auth.setCookie;
  }
  // Refresh the sliding cookie expiry on gated responses. Routes
  // below own their responses, so the shared dispatcher wraps the
  // final response here. A WebSocket upgrade response (the BoardDO
  // subscribe route) is returned untouched: rebuilding it would
  // drop the upgrade, and the session's server-side idle clock was
  // already refreshed by authenticateBrowserSession.
  const withSessionCookie = (response: Response): Response => {
    if (sessionSetCookie === null) return response;
    if (response.status === 101 || "webSocket" in response) return response;
    const headers = new Headers(response.headers);
    headers.append("set-cookie", sessionSetCookie);
    return new Response(response.body, {
      status: response.status,
      statusText: response.statusText,
      headers,
    });
  };
  const uiPage = createAgentCredentialsUiHandler()(req);
  if (uiPage) return withSessionCookie(uiPage);
  const boardMatch = /^\/api\/boards\/([^/]+)\/subscribe$/.exec(path);
  if (boardMatch && req.method === "GET") {
    if (!env.BOARD_DO) return json({ error: "BoardDO is not configured" }, 503);
    let boardId: string;
    try {
      boardId = decodeURIComponent(boardMatch[1] as string);
    } catch {
      return json({ error: "malformed board id" }, 400);
    }
    return withSessionCookie(
      await env.BOARD_DO.get(env.BOARD_DO.idFromName(boardId)).fetch(
        new Request(`https://board-do/subscribe${new URL(req.url).search}`, req),
      ),
    );
  }
  const db = env.PM_TENANT_D1
    ? d1AsyncDb(env.PM_TENANT_D1)
    : env.PM_TENANT_DB_URL
      ? libsqlHttpDb({ url: env.PM_TENANT_DB_URL, token: env.PM_TENANT_DB_TOKEN })
      : null;
  if (!db) {
    return withSessionCookie(json({ error: "pm-service tenant store is not configured" }, 503));
  }
  const page = await createDashboardHandler({ db })(req);
  if (page) return withSessionCookie(page);
  return withSessionCookie(await createAsyncReadApiHandler({ db })(req));
}

export default {
  fetch: (req: Request, env: PmServiceEnv) => handlePmServiceFetch(req, env),
};
