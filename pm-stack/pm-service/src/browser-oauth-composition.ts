/** Production composition for pm-service's H3 browser OAuth boundary.
 * Configuration is supplied by Worker vars, D1 bindings, and secrets;
 * the returned dependency graph contains real persistence and tenancy
 * resolvers, never in-memory production substitutes.
 */
import type { BrowserOAuthDeps, OAuthProvider } from "./oauth-pkce.ts";
import {
  createD1SessionAudit,
  D1BrowserSessionStore,
  D1PendingLoginStore,
  type BrowserOAuthD1Database,
} from "./browser-oauth-storage.ts";
import { createD1LivePrincipalResolver } from "./tenancy-principal.ts";
import { createD1TenantJurisdictionResolver, type BrowserTenantPin } from "./tenant-routing.ts";
import type { D1DatabaseLike } from "./tenant-store/d1.ts";
import type { JsonWebKeySet } from "./front-door.ts";

const JWKS_CACHE_MS = 5 * 60 * 1000;
const jwksCache = new Map<string, { until: number; keys: JsonWebKeySet }>();

export interface BrowserOAuthEnvironment {
  PM_BROWSER_BINDING_ID?: string;
  PM_BROWSER_DATABASE_ID?: string;
  PM_BROWSER_JURISDICTION?: string;
  PM_AUTH_DB?: BrowserOAuthD1Database;
  TENANCY_DB?: D1DatabaseLike;
  PM_OAUTH_ISSUER?: string;
  PM_OAUTH_AUTHORIZATION_ENDPOINT?: string;
  PM_OAUTH_TOKEN_ENDPOINT?: string;
  PM_OAUTH_JWKS_URL?: string;
  PM_OAUTH_CLIENT_ID?: string;
  PM_OAUTH_CLIENT_SECRET?: string;
  PM_OAUTH_REDIRECT_URI?: string;
}

export interface BrowserOAuthCompositionOptions {
  fetchImpl?: typeof fetch;
  now?: () => number;
}

function httpsUrl(value: string | undefined): string | null {
  if (typeof value !== "string" || value.length === 0 || value.trim() !== value) return null;
  try {
    const parsed = new URL(value);
    return parsed.protocol === "https:" ? value : null;
  } catch {
    return null;
  }
}

async function loadJwks(url: string, fetchImpl: typeof fetch, nowMs: number): Promise<JsonWebKeySet> {
  const cached = jwksCache.get(url);
  if (cached && cached.until > nowMs) return cached.keys;
  const response = await fetchImpl(url, {
    method: "GET",
    headers: { accept: "application/json" },
    cache: "no-store",
  });
  if (!response.ok) throw new Error("OIDC key endpoint is unavailable");
  const value: unknown = await response.json();
  if (
    typeof value !== "object" ||
    value === null ||
    Array.isArray(value) ||
    !Array.isArray((value as Record<string, unknown>).keys)
  ) {
    throw new Error("OIDC key endpoint returned an invalid JWKS");
  }
  const keys = (value as { keys: unknown[] }).keys.filter(
    (key): key is JsonWebKeySet["keys"][number] => typeof key === "object" && key !== null && !Array.isArray(key),
  );
  if (keys.length === 0) throw new Error("OIDC key endpoint returned no usable keys");
  const jwks = { keys };
  jwksCache.set(url, { until: nowMs + JWKS_CACHE_MS, keys: jwks });
  return jwks;
}

function basicCredentials(clientId: string, secret: string): string {
  const bytes = new TextEncoder().encode(`${clientId}:${secret}`);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return `Basic ${btoa(binary)}`;
}

function makeProvider(config: {
  authorizationEndpoint: string;
  tokenEndpoint: string;
  clientId: string;
  clientSecret: string;
  redirectUri: string;
  fetchImpl: typeof fetch;
}): OAuthProvider {
  return {
    authorizationEndpoint: config.authorizationEndpoint,
    clientId: config.clientId,
    redirectUri: config.redirectUri,
    async exchangeCode({ code, verifier, redirectUri }) {
      const response = await config.fetchImpl(config.tokenEndpoint, {
        method: "POST",
        headers: {
          authorization: basicCredentials(config.clientId, config.clientSecret),
          "content-type": "application/x-www-form-urlencoded",
          accept: "application/json",
        },
        body: new URLSearchParams({
          grant_type: "authorization_code",
          client_id: config.clientId,
          code,
          code_verifier: verifier,
          redirect_uri: redirectUri,
        }),
        cache: "no-store",
      });
      if (!response.ok) throw new Error("OAuth code exchange failed");
      const value: unknown = await response.json();
      if (
        typeof value !== "object" ||
        value === null ||
        Array.isArray(value) ||
        typeof (value as Record<string, unknown>).id_token !== "string"
      ) {
        throw new Error("OAuth token endpoint returned no ID token");
      }
      return { idToken: (value as { id_token: string }).id_token };
    },
  };
}

/** Returns null when any required binding/config value is missing or
 * malformed. The Worker treats that state as unavailable and fails closed.
 */
export async function createBrowserOAuthComposition(
  env: BrowserOAuthEnvironment,
  options: BrowserOAuthCompositionOptions = {},
): Promise<BrowserOAuthDeps | null> {
  const authorizationEndpoint = httpsUrl(env.PM_OAUTH_AUTHORIZATION_ENDPOINT);
  const tokenEndpoint = httpsUrl(env.PM_OAUTH_TOKEN_ENDPOINT);
  const jwksUrl = httpsUrl(env.PM_OAUTH_JWKS_URL);
  const redirectUri = httpsUrl(env.PM_OAUTH_REDIRECT_URI);
  const issuer = httpsUrl(env.PM_OAUTH_ISSUER);
  const clientId = env.PM_OAUTH_CLIENT_ID;
  const clientSecret = env.PM_OAUTH_CLIENT_SECRET;
  const database = env.TENANCY_DB;
  const authDatabase = env.PM_AUTH_DB;
  const bindingId = env.PM_BROWSER_BINDING_ID;
  const databaseId = env.PM_BROWSER_DATABASE_ID;
  const jurisdiction = env.PM_BROWSER_JURISDICTION;
  if (
    !bindingId ||
    !databaseId ||
    !jurisdiction ||
    !authorizationEndpoint ||
    !tokenEndpoint ||
    !jwksUrl ||
    !redirectUri ||
    !issuer ||
    !clientId ||
    !clientSecret ||
    !database ||
    !authDatabase
  ) {
    return null;
  }

  const fetchImpl = options.fetchImpl ?? fetch;
  const now = options.now ?? Date.now;
  const jwks = await loadJwks(jwksUrl, fetchImpl, now());
  const google = issuer === "https://accounts.google.com";
  const resolver = createD1LivePrincipalResolver(database, google ? "google" : "devtoday");
  const pin: BrowserTenantPin = { bindingId, databaseId, jurisdiction };
  const resolveTenant = createD1TenantJurisdictionResolver(database, pin);
  const loadRoles = async (account: string, binding: string) => {
    if (binding !== bindingId || !(await resolveTenant(binding))) return [];
    return resolver.loadRoles(account, binding);
  };
  return {
    googleBinding: google ? bindingId : undefined,
    tenantPin: pin,
    provider: makeProvider({
      authorizationEndpoint,
      tokenEndpoint,
      clientId,
      clientSecret,
      redirectUri,
      fetchImpl,
    }),
    pending: new D1PendingLoginStore(authDatabase),
    sessions: new D1BrowserSessionStore(authDatabase),
    resolveLivePrincipal: async (session) => {
      if (session.principal.issuer !== issuer) return null;
      const accountId = await resolver.resolveAccountId(session.principal.providerSub);
      if (accountId === null || accountId !== session.principal.accountId) return null;
      const roles = await loadRoles(accountId, session.principal.bindingId);
      if (!roles.length) return null;
      return { ...session.principal, roles };
    },
    frontDoor: {
      issuer,
      audience: clientId,
      jwks,
      resolveAccountId: resolver.resolveAccountId,
      loadRoles,
    },
    audit: createD1SessionAudit(authDatabase),
    now,
  };
}
