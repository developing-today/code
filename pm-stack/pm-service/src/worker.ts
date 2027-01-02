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
 * - TENANCY_DB — central identity/role/tenant-registry D1 binding.
 * - PM_TENANT_{US,EU,FEDRAMP}_D1 — tenant-store bindings selected
 *   only from the active principal's central jurisdiction mapping.
 *   Missing configuration fails closed; a single global store is
 *   never used as a fallback.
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
import { createScheduledHandler, type CollectorDeps, type CollectorRunReport } from "./collector/collector.ts";
import { d1AsyncDb, type D1DatabaseLike } from "./tenant-store/d1.ts";
import { BoardDO, boardDoName } from "./board-do.ts";
import { completeBrowserLogin, safeReturnPath, startBrowserLogin, type BrowserOAuthDeps } from "./oauth-pkce.ts";
import { authenticateBrowserSession, logoutBrowserSession, type AuthenticateResult } from "./session.ts";
import { createSurfaceCHandler, type SurfaceCDeps } from "./surface-c-api.ts";
import { createAgentCredentialsUiHandler } from "./agent-credentials-ui.ts";
import { D1AgentCredentialStore } from "./agent-credential-d1.ts";
import type { BrowserOAuthD1Database } from "./browser-oauth-storage.ts";
import type { AgentCredentialStore } from "./agent-credential-store.ts";
import type { AgentFrontDoorDeps } from "./agent-front-door.ts";
import type { AccessTokenClaims, AgentCredentialDeps } from "./agent-credentials.ts";
import { authorizePmRoute } from "./authz-gate.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import {
  createBrowserOAuthComposition,
  type BrowserOAuthCompositionOptions,
  type BrowserOAuthEnvironment,
} from "./browser-oauth-composition.ts";
import { createD1TenantJurisdictionResolver, routeTenantStore, type TenantStoreRoute } from "./tenant-routing.ts";
import { createHostedCollectorComposition, type HostedCollectorConfiguration } from "./collector/composition.ts";
import {
  authoritativeEventsSourceFromEnvironment,
  captureAuthoritativeEventsPage,
  type AuthoritativeEventsEnvironment,
} from "./collector/events-source.ts";

import { handleMcpxClientAdmin, isMcpxClientAdminPath } from "./mcpx-client-admin.ts";
import { handleMcpxOidcAdmin, MCPX_OIDC_GRANTS_PATH } from "./mcpx-oidc-admin.ts";
import { handleMcpxBootstrapMint, MCPX_BOOTSTRAP_MINT_PATH, type McpxBootstrapBinding } from "./mcpx-bootstrap-mint.ts";
import {
  configuredMcpxRegistryForPrincipal,
  PM_MCPX_ORIGIN,
  type McpxPmConfiguration,
} from "./mcpx-client-configuration.ts";
import { MCPX_CLIENT_PAGE, renderMcpxClientPage } from "./mcpx-client-ui.ts";
import { authenticateCloudflareAccess, type CloudflareAccessEnvironment } from "./cloudflare-access.ts";
import {
  EnrollLinksStore,
  handleEnrollLinksAdmin,
  isEnrollLinksAdminPath,
  matchPublicEnrollLinkPath,
  renderMultiArchInstallerScript,
} from "./enroll-links.ts";
import {
  ENROLL_DEVICE_API_PATH,
  handleEnrollDeviceAdmin,
  handleHostsPoolsAdmin,
  isHostsOrPoolsAdminPath,
  type McpxDeviceRpcBinding,
} from "./hosts-admin.ts";
import { HOSTS_PAGE, renderHostsPage } from "./hosts-ui.ts";
import { POOLS_PAGE, renderPoolsPage } from "./pools-ui.ts";
import { ENROLL_PAGE, renderEnrollPage } from "./enroll-ui.ts";
import { cspHeaders, generatePageNonce, renderSimpleQrMatrixSvg } from "./qr-svg.ts";
import { handleMcpCommandsRead, MCP_COMMANDS_PATH } from "./mcp-command-log.ts";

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
  operatorManagement?: SurfaceCDeps["operatorManagement"];
  listAudit?: SurfaceCDeps["listAudit"];
  now?: SurfaceCDeps["now"];
  generateJti?: SurfaceCDeps["generateJti"];
  generateSecret?: SurfaceCDeps["generateSecret"];
}

export interface PmServiceEnv
  extends BrowserOAuthEnvironment,
    AuthoritativeEventsEnvironment,
    McpxPmConfiguration,
    CloudflareAccessEnvironment {
  VERSION?: string;
  DEPLOYED_AT?: string;
  PM_TENANT_US_D1?: D1DatabaseLike;
  PM_TENANT_EU_D1?: D1DatabaseLike;
  PM_TENANT_FEDRAMP_D1?: D1DatabaseLike;
  BOARD_DO?: DurableObjectNamespace;
  /** Internal service binding to mcpx McpxBootstrapEntrypoint. */
  MCPX?: McpxBootstrapBinding;
  /** Optional runtime composition for an explicitly configured scheduled collector. */
  HOSTED_COLLECTOR?: CollectorDeps;
  /** Select an authoritative registry through central tenancy and atomic D1. */
  HOSTED_COLLECTOR_CONFIG?: HostedCollectorConfiguration;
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

export async function handlePmServiceFetch(
  req: Request,
  env: PmServiceEnv,
  oauthOptions: BrowserOAuthCompositionOptions = {},
): Promise<Response> {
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
  if (path === "/login" && req.method === "GET" && url.searchParams.has("error")) {
    // End a denied callback without starting an automatic redirect loop.
    return new Response(
      '<!doctype html><title>PM sign-in</title><p>Sign-in failed. Check your account link and access with the administrator.</p><a href="/login">Try again</a>',
      {
        status: 403,
        headers: {
          "content-type": "text/html; charset=utf-8",
          "cache-control": "no-store",
          "content-security-policy": "default-src 'none'; base-uri 'none'; frame-ancestors 'none'",
        },
      },
    );
  }
  let browserOAuth: BrowserOAuthDeps | null;
  try {
    browserOAuth = env.BROWSER_OAUTH ?? (await createBrowserOAuthComposition(env, oauthOptions));
  } catch {
    return json({ error: "browser login is not configured" }, 503);
  }
  if ((path === "/login" || path === "/oauth/callback") && req.method === "GET") {
    if (!browserOAuth) return json({ error: "browser login is not configured" }, 503);
    try {
      return path === "/login"
        ? await startBrowserLogin(browserOAuth, url.searchParams.get("next"))
        : await completeBrowserLogin(req, browserOAuth);
    } catch {
      return json({ error: "browser authentication is unavailable" }, 503);
    }
  }
  if (path === "/logout" && req.method === "POST") {
    if (!browserOAuth) return json({ error: "browser login is not configured" }, 503);
    const cookie = await logoutBrowserSession(req, {
      store: browserOAuth.sessions,
      audit: browserOAuth.audit,
    });
    return new Response(null, {
      status: 303,
      headers: {
        location: "/login",
        "set-cookie": cookie,
        "cache-control": "no-store",
        // Issue #24036: quoted Clear-Site-Data for cache + storage.
        // "cookies" is deliberately omitted: the session cookie is
        // already dropped by the clearing Set-Cookie above, and a
        // Clear-Site-Data "cookies" directive would also clear cookies
        // for sibling apps sharing the registrable domain.
        "clear-site-data": '"cache", "storage"',
      },
    });
  }
  if (isSurfaceCPath(path)) {
    // Operator-console management (list / mint / revoke / audit
    // across tenants, Drew 2026-12-31) needs no token signer: when
    // no full surface C composition is supplied but MCPX
    // management is enabled and the central tenancy DB is bound,
    // compose management over that DB and leave the exchange
    // honestly unavailable until a signer exists.
    const managementStore =
      !env.SURFACE_C && env.TENANCY_DB && env.PM_MCPX_MANAGEMENT === "enabled"
        ? new D1AgentCredentialStore(env.TENANCY_DB as unknown as BrowserOAuthD1Database)
        : null;
    if (!env.SURFACE_C && !managementStore) return json({ error: "surface C is not configured" }, 503);
    if (!browserOAuth) return json({ error: "browser login is not configured" }, 503);
    const composition = env.SURFACE_C;
    let ownerSessionSetCookie: string | null = null;
    // H4's injected owner-session resolver, wired to the H3 core:
    // the browser session cookie, re-resolved against live roles on
    // every mint/revoke, exactly as the session gate below does.
    const resolveOwnerSession = async (request: Request): Promise<ResolvedPrincipal | null> => {
      if (!browserOAuth) return null;
      try {
        const auth = await authenticateBrowserSession(request, {
          store: browserOAuth.sessions,
          resolveLivePrincipal: browserOAuth.resolveLivePrincipal,
          now: browserOAuth.now,
        });
        if (auth.ok) {
          ownerSessionSetCookie = auth.setCookie;
          return auth.principal;
        }
        return await authenticateCloudflareAccess(request, env, {
          fetchImpl: oauthOptions.fetchImpl,
          nowMs: oauthOptions.now,
          tenantPin: browserOAuth.tenantPin,
        });
      } catch {
        return null;
      }
    };
    const response = await createSurfaceCHandler({
      store: composition?.store ?? (managementStore as D1AgentCredentialStore),
      resolveOwnerSession,
      frontDoor: composition?.frontDoor ?? {
        issuer: "",
        audience: "",
        jwks: { keys: [] },
        resolveAccountId: async () => null,
        loadRoles: async () => [],
        audit: async () => {},
      },
      mintAccessToken:
        composition?.mintAccessToken ??
        (async () => {
          throw new Error("agent sign-in exchange is not configured yet");
        }),
      auditLifecycle:
        composition?.auditLifecycle ?? ((event) => (managementStore as D1AgentCredentialStore).auditLifecycle(event)),
      operatorManagement: composition?.operatorManagement ?? managementStore?.operatorManagement(),
      listAudit: composition?.listAudit ?? (managementStore ? () => managementStore.listAudit() : undefined),
      exchangeConfigured: composition !== undefined,
      now: composition?.now,
      generateJti: composition?.generateJti,
      generateSecret: composition?.generateSecret,
    })(req);
    if (ownerSessionSetCookie === null || response.status === 101 || Object.hasOwn(response, "webSocket")) {
      return response;
    }
    const headers = new Headers(response.headers);
    headers.append("set-cookie", ownerSessionSetCookie);
    return new Response(response.body, {
      status: response.status,
      statusText: response.statusText,
      headers,
    });
  }
  let sessionSetCookie: string | null = null;
  if (!browserOAuth) return json({ error: "browser login is not configured" }, 503);
  let auth: AuthenticateResult;
  try {
    auth = await authenticateBrowserSession(req, {
      store: browserOAuth.sessions,
      resolveLivePrincipal: browserOAuth.resolveLivePrincipal,
      now: browserOAuth.now,
      audit: browserOAuth.audit,
    });
  } catch {
    return json({ error: "browser authentication is unavailable" }, 503);
  }
  let principal: ResolvedPrincipal;
  if (auth.ok) {
    // Fail closed on the resolved principal (#12832 / P2-3): a session that
    // resolves to no binding, no live roles, or fails canonical `evaluateAuthz`
    // for `pm:read` + `tenant:<bindingId>` reaches no PM handler.
    if (!authorizePmRoute(auth.principal, "pm:read", auth.principal.bindingId).allowed) {
      return json({ error: "forbidden" }, 403);
    }
    principal = auth.principal;
    sessionSetCookie = auth.setCookie;
  } else {
    const accessPrincipal = await authenticateCloudflareAccess(req, env, {
      fetchImpl: oauthOptions.fetchImpl,
      nowMs: oauthOptions.now,
      tenantPin: browserOAuth.tenantPin,
    });
    if (!accessPrincipal) {
      const returnPath = req.method === "GET" || req.method === "HEAD" ? safeReturnPath(path) : null;
      if (returnPath) {
        return new Response(null, {
          status: 302,
          headers: {
            location: `/login?next=${encodeURIComponent(returnPath)}`,
            "cache-control": "no-store",
          },
        });
      }
      return json({ error: "unauthenticated" }, 401);
    }
    if (!authorizePmRoute(accessPrincipal, "pm:read", accessPrincipal.bindingId).allowed) {
      return json({ error: "forbidden" }, 403);
    }
    principal = accessPrincipal;
    sessionSetCookie = null;
  }
  // Refresh the sliding cookie expiry on gated responses. Routes
  // below own their responses, so the shared dispatcher wraps the
  // final response here. A WebSocket upgrade response (the BoardDO
  // subscribe route) is returned untouched: rebuilding it would
  // drop the upgrade, and the session's server-side idle clock was
  // already refreshed by authenticateBrowserSession.
  const withSessionCookie = (response: Response): Response => {
    if (sessionSetCookie === null) return response;
    if (response.status === 101 || Object.hasOwn(response, "webSocket")) return response;
    const headers = new Headers(response.headers);
    headers.append("set-cookie", sessionSetCookie);
    return new Response(response.body, {
      status: response.status,
      statusText: response.statusText,
      headers,
    });
  };
  // The console's Live view (#36123): commands that came into MCP,
  // newest first. Same signed-in gate as every data route above.
  if (path === MCP_COMMANDS_PATH || path.startsWith(MCP_COMMANDS_PATH + "/")) {
    return withSessionCookie(await handleMcpCommandsRead(req, env.PM_AUTH_DB));
  }
  if (
    path === MCPX_CLIENT_PAGE ||
    path === HOSTS_PAGE ||
    path === POOLS_PAGE ||
    path === ENROLL_PAGE ||
    isMcpxClientAdminPath(path) ||
    isEnrollLinksAdminPath(path) ||
    isHostsOrPoolsAdminPath(path) ||
    path === ENROLL_DEVICE_API_PATH ||
    path === MCPX_BOOTSTRAP_MINT_PATH ||
    path === MCPX_OIDC_GRANTS_PATH
  ) {
    const registry = configuredMcpxRegistryForPrincipal(env, principal);
    if (!registry) {
      return withSessionCookie(
        new Response('{"error":"not_found"}', {
          status: 404,
          headers: {
            "content-type": "application/json",
            "cache-control": "no-store",
          },
        }),
      );
    }
    if (path === HOSTS_PAGE) {
      return withSessionCookie(renderHostsPage(req, principal, registry, PM_MCPX_ORIGIN));
    }
    if (path === POOLS_PAGE) {
      return withSessionCookie(renderPoolsPage(req, principal, registry, PM_MCPX_ORIGIN));
    }
    if (path === ENROLL_PAGE) {
      return withSessionCookie(renderEnrollPage(req, principal, registry, PM_MCPX_ORIGIN));
    }
    if (isHostsOrPoolsAdminPath(path)) {
      return withSessionCookie(await handleHostsPoolsAdmin(req, principal, registry, PM_MCPX_ORIGIN, env));
    }
    if (isEnrollLinksAdminPath(path)) {
      if (!env.PM_AUTH_DB) return withSessionCookie(json({ error: "enroll_links_unavailable" }, 503));
      return withSessionCookie(await handleEnrollLinksAdmin(req, principal, registry, env.PM_AUTH_DB, PM_MCPX_ORIGIN));
    }
    if (path === ENROLL_DEVICE_API_PATH) {
      return withSessionCookie(
        await handleEnrollDeviceAdmin(
          req,
          principal,
          registry,
          PM_MCPX_ORIGIN,
          env.MCPX as McpxDeviceRpcBinding | undefined,
        ),
      );
    }
    return withSessionCookie(
      path === MCPX_CLIENT_PAGE
        ? renderMcpxClientPage(req, principal, registry, PM_MCPX_ORIGIN)
        : path === MCPX_BOOTSTRAP_MINT_PATH
          ? await handleMcpxBootstrapMint(req, principal, registry, PM_MCPX_ORIGIN, env.MCPX)
          : path === MCPX_OIDC_GRANTS_PATH
            ? await handleMcpxOidcAdmin(req, principal, registry, PM_MCPX_ORIGIN, env)
            : await handleMcpxClientAdmin(req, principal, registry, PM_MCPX_ORIGIN),
    );
  }
  const publicEnrollMatch = matchPublicEnrollLinkPath(path);
  if (publicEnrollMatch && env.PM_AUTH_DB) {
    const store = new EnrollLinksStore(env.PM_AUTH_DB);
    const link = await store.getBySlug(publicEnrollMatch.slug);
    if (!link) return withSessionCookie(json({ error: "not_found" }, 404));
    const nonce = generatePageNonce();
    const html = `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Enroll ${link.slug}</title><style nonce="${nonce}">body{font:1rem system-ui,sans-serif;max-width:42rem;margin:2rem auto;padding:0 1rem}pre{background:#8882;padding:.75rem;border-radius:.5rem;overflow:auto}</style><body><h1>Enroll: ${link.label.replace(/[<>&]/g, "")}</h1><p>Kind: <strong>${link.kind}</strong> · Slug: <code>${link.slug}</code></p><p>Run this command on your machine:</p><pre>${link.curlCommand}</pre>${renderSimpleQrMatrixSvg(link.browserUrl)}<p><a href="/settings/enroll">Manage enrollment links</a></p></body></html>`;
    return withSessionCookie(new Response(html, { status: 200, headers: cspHeaders(nonce) }));
  }
  const uiPage = createAgentCredentialsUiHandler()(req);
  if (uiPage) return withSessionCookie(uiPage);
  if (!env.TENANCY_DB) {
    return withSessionCookie(json({ error: "pm-service tenant routing is not configured" }, 503));
  }
  let tenantRoute: TenantStoreRoute;
  try {
    tenantRoute = await routeTenantStore(
      principal.bindingId,
      createD1TenantJurisdictionResolver(env.TENANCY_DB, browserOAuth.tenantPin),
      {
        us: env.PM_TENANT_US_D1 ? d1AsyncDb(env.PM_TENANT_US_D1) : undefined,
        eu: env.PM_TENANT_EU_D1 ? d1AsyncDb(env.PM_TENANT_EU_D1) : undefined,
        fedramp: env.PM_TENANT_FEDRAMP_D1 ? d1AsyncDb(env.PM_TENANT_FEDRAMP_D1) : undefined,
      },
    );
  } catch {
    return withSessionCookie(json({ error: "pm-service tenant routing is unavailable" }, 503));
  }
  if (!tenantRoute.ok) {
    const status = tenantRoute.reason === "tenant_unresolved" ? 403 : 503;
    return withSessionCookie(json({ error: "pm-service tenant store is unavailable" }, status));
  }
  const boardMatch = /^\/api\/boards\/([^/]+)\/subscribe$/.exec(path);
  if (boardMatch && req.method === "GET") {
    if (!env.BOARD_DO) return withSessionCookie(json({ error: "BoardDO is not configured" }, 503));
    let boardId: string;
    try {
      boardId = decodeURIComponent(boardMatch[1] as string);
    } catch {
      return withSessionCookie(json({ error: "malformed board id" }, 400));
    }
    return withSessionCookie(
      await env.BOARD_DO.get(
        env.BOARD_DO.idFromName(
          boardDoName({
            bindingId: principal.bindingId,
            jurisdiction: tenantRoute.jurisdiction,
            boardId,
          }),
        ),
      ).fetch(new Request(`https://board-do/subscribe${new URL(req.url).search}`, req)),
    );
  }
  const db = tenantRoute.store;
  const page = await createDashboardHandler({ db })(req);
  if (page) return withSessionCookie(page);
  return withSessionCookie(await createAsyncReadApiHandler({ db })(req));
}

/** Run one hosted collector tick from an explicitly supplied composition.
 * No cron is configured by this code-only seam; a deployment must deliberately
 * provide the authoritative store, token provider and Durable Object adapters. */
export async function handlePmServiceScheduled(
  event: { cron: string; scheduledTime: number },
  env: PmServiceEnv,
): Promise<CollectorRunReport> {
  if (env.HOSTED_COLLECTOR && env.HOSTED_COLLECTOR_CONFIG) {
    throw new Error("hosted collector composition is ambiguous");
  }
  const eventsSource = authoritativeEventsSourceFromEnvironment(env);
  if (env.HOSTED_COLLECTOR_CONFIG) {
    const composition = await createHostedCollectorComposition(env, env.HOSTED_COLLECTOR_CONFIG);
    const report = await createScheduledHandler(composition.collector)(event);
    if (eventsSource) {
      await captureAuthoritativeEventsPage({
        db: composition.atomicDb,
        fetchFn: env.HOSTED_COLLECTOR_CONFIG.fetchFn,
        source: eventsSource,
      });
    }
    return report;
  }
  if (eventsSource) throw new Error("hosted events capture requires the jurisdiction-selected D1 composition");
  if (!env.HOSTED_COLLECTOR) throw new Error("hosted collector is not configured");
  return createScheduledHandler(env.HOSTED_COLLECTOR)(event);
}

export default {
  fetch: (req: Request, env: PmServiceEnv) => handlePmServiceFetch(req, env),
  scheduled: (event: { cron: string; scheduledTime: number }, env: PmServiceEnv) =>
    handlePmServiceScheduled(event, env),
};
