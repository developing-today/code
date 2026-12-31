/**
 * Private PM control-plane API for a trusted MCPX service binding.
 * Never route these methods from PM's public fetch handler.
 */
import { extractTenants, MAX_AUTHZ_SCOPES } from "../../../pkgs/hosted-primitives/src/authz.ts";
import { digestSecret } from "./agent-credentials.ts";
import type { BrowserOAuthD1Database, BrowserOAuthD1Statement } from "./browser-oauth-storage.ts";
import { MCPX_RESOURCE, type ManagedGrant, type McpxClientRegistry } from "./mcpx-client-registry.ts";
import {
  routeMcpxAlias,
  visibleMcpxAliases,
  type Catalog,
  type JsonValue,
  type Policy,
} from "./mcpx-client-policy.ts";

const CLIENT = /^mcpx_[a-f0-9]{32}$/;
const SECRET = /^[A-Za-z0-9_-]{43}$/;
const TOKEN = /^pmat_[A-Za-z0-9_-]{43}$/;
const SCOPE = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,95}$/;
const MAX_TOKEN_SECONDS = 300;
const MAX_ACTIVE_PER_REVISION = 12;
const MAX_ARG_BYTES = 16 * 1024;
type AuthorityRegistry = Pick<McpxClientRegistry, "authenticate" | "livePolicy" | "recordUsage">;
type Deny = {
  ok: false;
  reason: "invalid_client" | "invalid_scope" | "invalid_token" | "not_allowed" | "invalid_arguments" | "unavailable";
};
interface TokenRow {
  client_id: string;
  revision: number;
  resource: typeof MCPX_RESOURCE;
  scopes_json: string;
  expires_at: number;
}

function makeToken(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return (
    "pmat_" +
    btoa(String.fromCharCode(...bytes))
      .replace(/\+/g, "-")
      .replace(/\//g, "_")
      .replace(/=+$/, "")
  );
}
function parseScopes(value: unknown): Set<string> | null {
  if (
    !Array.isArray(value) ||
    !value.length ||
    value.length > MAX_AUTHZ_SCOPES ||
    !value.every((x): x is string => typeof x === "string" && SCOPE.test(x))
  )
    return null;
  const scopes = new Set(value);
  return scopes.size === value.length ? scopes : null;
}

const OWNER_REPO_RE = /^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/;

function isValidOwnerRepo(value: unknown): value is string {
  return typeof value === "string" && OWNER_REPO_RE.test(value) && !value.includes("..");
}

function resolveAuthorizedRepos(policy: Policy, aliasName: string, routedArgs: Record<string, JsonValue>): string[] {
  const repoRule = policy.aliases.get(aliasName)?.rules.get("repo");
  if (!repoRule) return [];
  if (repoRule.kind === "fixed") {
    return isValidOwnerRepo(repoRule.value) ? [repoRule.value] : [];
  }
  if (repoRule.kind === "one_of") {
    return repoRule.values.filter(isValidOwnerRepo);
  }
  return isValidOwnerRepo(routedArgs["repo"]) ? [routedArgs["repo"]] : [];
}

export class McpxManagedAuthority {
  constructor(
    private readonly db: BrowserOAuthD1Database,
    private readonly registry: AuthorityRegistry,
    private readonly catalog: Catalog,
    private readonly now = () => Math.floor(Date.now() / 1000),
  ) {}
  private async all<T>(sql: string, ...values: (number | string)[]): Promise<T[]> {
    const query = this.db.prepare(sql).bind(...values) as BrowserOAuthD1Statement;
    const result = await query.all<T>();
    if (result.success !== true || !Array.isArray(result.results)) throw new Error("MCPX authority unavailable");
    return result.results;
  }
  async exchange(
    clientId: unknown,
    clientSecret: unknown,
    resource: unknown,
    requested?: unknown,
  ): Promise<Deny | { ok: true; accessToken: string; tokenType: "Bearer"; expiresIn: number; scopes: string[] }> {
    if (
      typeof clientId !== "string" ||
      !CLIENT.test(clientId) ||
      typeof clientSecret !== "string" ||
      !SECRET.test(clientSecret) ||
      resource !== MCPX_RESOURCE
    )
      return { ok: false, reason: "invalid_client" };
    try {
      const grant = await this.registry.authenticate(clientId, clientSecret, resource);
      if (!grant) return { ok: false, reason: "invalid_client" };
      const policy = await this.registry.livePolicy(grant);
      if (!policy) return { ok: false, reason: "invalid_client" };
      const scopes = requested === undefined ? policy.scopes : parseScopes(requested);
      if (!scopes || ![...scopes].every((scope) => policy.scopes.has(scope))) {
        return { ok: false, reason: "invalid_scope" };
      }
      const raw = makeToken();
      const now = this.now();
      // A write to the primary rechecks the revision and active-token cap
      // atomically; a concurrent owner mutation cannot mint an old grant.
      const [token] = await this.all<{ expires_at: number }>(
        `
        INSERT INTO pm_mcpx_access_token(token_digest,client_id,revision,resource,scopes_json,expires_at)
        SELECT ?, c.client_id, c.revision, ?, ?, MIN(c.expires_at,?)
        FROM pm_mcpx_client c
        WHERE c.client_id=? AND c.revision=? AND c.revoked_at IS NULL AND c.expires_at>?
          AND (SELECT count(*) FROM pm_mcpx_access_token t WHERE
            t.client_id=c.client_id AND t.revision=c.revision AND t.expires_at>?) < ?
        RETURNING expires_at`,
        await digestSecret(raw),
        resource,
        JSON.stringify([...scopes]),
        now + MAX_TOKEN_SECONDS,
        grant.clientId,
        grant.revision,
        now,
        now,
        MAX_ACTIVE_PER_REVISION,
      );
      if (!token) return { ok: false, reason: "invalid_client" };
      return {
        ok: true,
        accessToken: raw,
        tokenType: "Bearer",
        expiresIn: token.expires_at - now,
        scopes: [...scopes],
      };
    } catch {
      return { ok: false, reason: "unavailable" };
    }
  }
  private async resolveToken(raw: unknown, resource: unknown) {
    if (typeof raw !== "string" || !TOKEN.test(raw) || resource !== MCPX_RESOURCE) return null;
    const now = this.now();
    // Do not construct this authority with an unconstrained replica session.
    const [token] = await this.all<TokenRow>(
      `
      SELECT t.client_id,t.revision,t.resource,t.scopes_json,t.expires_at
      FROM pm_mcpx_access_token t JOIN pm_mcpx_client c ON c.client_id=t.client_id
      WHERE t.token_digest=? AND t.resource=? AND t.expires_at>? AND c.expires_at>?
        AND c.revoked_at IS NULL AND c.revision=t.revision`,
      await digestSecret(raw),
      resource,
      now,
      now,
    );
    if (!token) return null;
    const grant: ManagedGrant = { clientId: token.client_id, revision: token.revision, resource: token.resource };
    const scopes = parseScopes(JSON.parse(token.scopes_json));
    const policy = await this.registry.livePolicy(grant);
    return scopes && policy ? { grant, scopes, policy, expiresAt: token.expires_at } : null;
  }
  async discover(
    raw: unknown,
    resource: unknown,
  ): Promise<Deny | { ok: true; aliases: string[]; tools: { alias: string; tool: string; params: string[] }[] }> {
    try {
      const authorized = await this.resolveToken(raw, resource);
      if (!authorized) return { ok: false, reason: "invalid_token" };
      const aliases = visibleMcpxAliases(authorized.policy, authorized.scopes);
      const tools = aliases.flatMap((name) => {
        const entry = authorized.policy.aliases.get(name);
        if (!entry) return [];
        const params = [...entry.rules].filter(([, rule]) => rule.kind !== "fixed").map(([key]) => key);
        return [{ alias: name, tool: entry.tool, params }];
      });
      return { ok: true, aliases, tools };
    } catch {
      return { ok: false, reason: "unavailable" };
    }
  }
  /** The trusted gateway must validate the canonical provider schema before invoking the result. */
  async authorize(
    raw: unknown,
    resource: unknown,
    name: unknown,
    args: unknown,
  ): Promise<
    | Deny
    | {
        ok: true;
        clientId: string;
        alias: string;
        tool: string;
        args: Record<string, JsonValue>;
        scopes: string[];
        capabilities: string[];
        repos: string[];
        tenant?: string;
        expiresAt: number;
      }
  > {
    try {
      const authorized = await this.resolveToken(raw, resource);
      if (!authorized) return { ok: false, reason: "invalid_token" };
      if (args !== undefined && new TextEncoder().encode(JSON.stringify(args)).length > MAX_ARG_BYTES) {
        return { ok: false, reason: "invalid_arguments" };
      }
      const { grant, scopes, policy, expiresAt } = authorized;
      const routed = routeMcpxAlias(policy, scopes, this.catalog, name, args);
      // Never log arbitrary alias strings from invalid requests. Record known
      // successful authorizations before releasing the provider invocation.
      if (!routed.ok) {
        await this.registry.recordUsage(grant, null, "denied");
        return routed;
      }
      if (!(await this.registry.recordUsage(grant, routed.alias, "allowed"))) {
        return { ok: false, reason: "not_allowed" };
      }
      const effectiveScopes = [...scopes].filter((scope) => policy.scopes.has(scope));
      const { tenants } = extractTenants(effectiveScopes);
      const tenant = tenants.length === 1 ? tenants[0] : undefined;
      const routedArgs = Object.fromEntries(Object.entries(routed.args));
      const repos = resolveAuthorizedRepos(policy, routed.alias, routedArgs);
      return {
        ...routed,
        clientId: grant.clientId,
        args: routedArgs,
        scopes: effectiveScopes,
        capabilities: [routed.tool],
        repos,
        ...(tenant !== undefined ? { tenant } : {}),
        expiresAt,
      };
    } catch {
      return { ok: false, reason: "unavailable" };
    }
  }
  /** Offline/maintenance only; never perform unbounded cleanups during a tool call. */
  async pruneExpired(): Promise<number> {
    const results = await this.all<{ token_digest: string }>(
      `
      DELETE FROM pm_mcpx_access_token WHERE token_digest IN (
        SELECT token_digest FROM pm_mcpx_access_token WHERE expires_at<=? ORDER BY expires_at LIMIT 200
      ) RETURNING token_digest`,
      this.now(),
    );
    return results.length;
  }
}
