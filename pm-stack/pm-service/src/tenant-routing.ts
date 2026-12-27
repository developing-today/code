/** Resolve a browser principal's binding through central tenancy and
 * select only the tenant-store binding configured for its jurisdiction.
 * Request headers never participate in this decision.
 */
import type { D1DatabaseLike } from "./tenant-store/d1.ts";
import type { AsyncSqlDb } from "./tenant-store/libsql-http.ts";

export const TENANT_JURISDICTIONS = ["us", "eu", "fedramp"] as const;
export type TenantJurisdiction = (typeof TENANT_JURISDICTIONS)[number];

export interface TenantStoreBindings {
  us?: AsyncSqlDb;
  eu?: AsyncSqlDb;
  fedramp?: AsyncSqlDb;
}

export type TenantStoreRoute =
  | { ok: true; jurisdiction: TenantJurisdiction; store: AsyncSqlDb }
  | { ok: false; reason: "tenant_unresolved" | "store_unconfigured"; jurisdiction?: TenantJurisdiction };

interface JurisdictionRow {
  jurisdiction: string;
}

function isJurisdiction(value: unknown): value is TenantJurisdiction {
  return typeof value === "string" && TENANT_JURISDICTIONS.includes(value as TenantJurisdiction);
}

/** Central lookup for an active hosted binding and its active tenant DB. */
export function createD1TenantJurisdictionResolver(
  database: D1DatabaseLike,
): (bindingId: string) => Promise<TenantJurisdiction | null> {
  return async (bindingId) => {
    if (typeof bindingId !== "string" || bindingId.length === 0) return null;
    const statement = database.prepare(
      `SELECT tenant_db.jurisdiction AS jurisdiction
       FROM tenant_db
       JOIN binding ON binding.binding_id = tenant_db.tenant_id
       JOIN account ON account.account_id = binding.account_id
       WHERE binding.binding_id = ?
         AND binding.status = 'active'
         AND account.state = 'active'
         AND tenant_db.participant_kind = 'user_hosted'
         AND tenant_db.state = 'active'
       LIMIT 1`,
    );
    const result = await statement.bind(bindingId).all<JurisdictionRow>();
    if (result.success !== true || !Array.isArray(result.results)) {
      throw new Error("central tenancy jurisdiction lookup failed or returned malformed results");
    }
    const value = result.results[0]?.jurisdiction;
    return isJurisdiction(value) ? value : null;
  };
}

/** Select a configured store from the server-side central jurisdiction.
 * Missing mappings and bindings are explicit refusals; no fallback store
 * is returned.
 */
export async function routeTenantStore(
  bindingId: string,
  resolveJurisdiction: (bindingId: string) => Promise<TenantJurisdiction | null>,
  stores: TenantStoreBindings,
): Promise<TenantStoreRoute> {
  const jurisdiction = await resolveJurisdiction(bindingId);
  if (jurisdiction === null) return { ok: false, reason: "tenant_unresolved" };
  const store = stores[jurisdiction];
  if (!store) return { ok: false, reason: "store_unconfigured", jurisdiction };
  return { ok: true, jurisdiction, store };
}
