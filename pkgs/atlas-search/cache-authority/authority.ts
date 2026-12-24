/**
 * #20637, pre-rollout. The authenticated principal and the installation's
 * single tenant come from the Worker. No tenant or epoch field is accepted
 * from the search payload. See README for the policy publisher contract.
 */
import { resolveCacheAuthorization } from "../worker/src/control_record";
import { queryKey } from "../worker/src/key";
import { executeSearch, type SearchEnv, type SearchOutcome } from "../worker/src/search";
import { CEILING, CONTEXT, isCorpusId, normalizeCorpora } from "../worker/src/space";

export type Caller = { kind: "gate" } | { kind: "agent"; id: string };

export interface Scope {
  ceiling: "shareable" | "personal";
  corpora?: readonly string[];
}

export interface Authority {
  // The scope of this Worker's search-service installation. One private
  // corpus cannot be made multi-tenant just by partitioning its cache.
  tenant: string;
  registry: Pick<D1Database, "withSession">;
}

// The epoch and the scope must be one current grant, read atomically
// alongside the three liveness checks. A historic grant can never pick
// up a newer tenant epoch by joining on tenant_id alone.
const CURRENT = `
  SELECT t.tenant_id, e.policy_epoch
    FROM atlas_search_grant AS g
    JOIN atlas_search_epoch AS e
      ON e.tenant_id = g.tenant_id AND e.policy_epoch = g.policy_epoch
    JOIN tenant_db AS t ON t.tenant_id = e.tenant_id
    JOIN binding AS b ON b.binding_id = t.tenant_id
    JOIN account AS a ON a.account_id = b.account_id
   WHERE g.tenant_id = ? AND g.caller_kind = ? AND g.caller_id = ?
     AND g.ceiling = ? AND g.corpora = ? AND g.revoked_at IS NULL
     AND t.participant_kind = 'user_hosted'
     AND t.state = 'active' AND t.deleted_at IS NULL
     AND b.status = 'active' AND b.superseded_by IS NULL
     AND a.state = 'active'
   LIMIT 2`;

export const GATE_SCOPE: Readonly<Scope> = { ceiling: CEILING };

export async function authorizeSearch(authority: Authority, caller: Caller, scope: Scope) {
  const { tenant, registry } = authority;
  if (typeof tenant !== "string" || !/^[0-9a-f]{32}$/.test(tenant)) return null;
  if (caller.kind !== "gate" && caller.kind !== "agent") return null;
  if (
    caller.kind === "agent" &&
    (typeof caller.id !== "string" || !/^[A-Za-z0-9._:-]{1,128}$/.test(caller.id) || caller.id === "__proto__")
  ) {
    return null;
  }
  const { ceiling, corpora } = scope;
  if (ceiling !== "personal" && ceiling !== "shareable") return null;
  if (
    corpora !== undefined &&
    (!Array.isArray(corpora) || !corpora.length || corpora.length > 64 || !corpora.every(isCorpusId))
  ) {
    return null;
  }
  const canonical = corpora === undefined ? undefined : normalizeCorpora(corpora);
  try {
    // Each call starts a fresh primary read, including each MCP batch item.
    const rows = await registry
      .withSession("first-primary")
      .prepare(CURRENT)
      .bind(tenant, caller.kind, caller.kind === "agent" ? caller.id : "", ceiling, JSON.stringify(canonical ?? []))
      .all<{ tenant_id: unknown; policy_epoch: unknown }>();
    if (rows.success !== true || !Array.isArray(rows.results) || rows.results.length !== 1) return null;
    const row = rows.results[0];
    if (row.tenant_id !== tenant) return null;
    const auth = resolveCacheAuthorization({ tenant, authorizedEpoch: row.policy_epoch });
    return auth && { ...auth, ceiling, context: CONTEXT, corpora: canonical };
  } catch {
    return null;
  }
}

/** The inspect and purge routes must address the same entry as REST. */
export async function gateQueryKey(authority: Authority, query: string, k: number) {
  const auth = await authorizeSearch(authority, { kind: "gate" }, GATE_SCOPE);
  if (!auth) return null;
  return queryKey({
    q: query,
    k,
    ceiling: auth.ceiling,
    context: auth.context,
    corpora: [],
    tenant: auth.tenant,
    policyEpoch: auth.authorizedEpoch,
  });
}

/** Accept normalized queries and clamped k only, as executeSearch does. */
export async function authorizedSearch(
  env: SearchEnv,
  authority: Authority,
  caller: Caller,
  scope: Scope,
  query: string,
  k: number,
  flags: { noCache?: boolean; realtime?: boolean } = {},
): Promise<SearchOutcome> {
  const auth = await authorizeSearch(authority, caller, scope);
  if (!auth) return { status: 403, payload: { error: { code: "search_not_authorized" } } };
  // The experimental D1 hot tier does not implement the policy lease.
  // Keep this path on boundedQuery even when a hot tier is configured.
  return executeSearch({ QUERY_CACHE: env.QUERY_CACHE, WATERMARK: env.WATERMARK }, query, k, {
    ...auth,
    noCache: flags.noCache === true,
    realtime: flags.realtime === true,
  });
}
