import type { BrowserOAuthD1Database } from "./browser-oauth-storage.ts";
import type { Catalog } from "./mcpx-client-policy.ts";
import { McpxClientRegistry } from "./mcpx-client-registry.ts";

export interface McpxPmConfiguration {
  PM_AUTH_DB?: BrowserOAuthD1Database;
  PM_OAUTH_ISSUER?: string;
  PM_MCPX_MANAGEMENT?: string;
  PM_MCPX_AUTHORITY?: string;
  PM_MCPX_OWNER_ACCOUNT?: string;
  PM_MCPX_OWNER_BINDING?: string;
  PM_MCPX_OWNER_SUB?: string;
}
// Start with a small read-only catalogue. Managed token dispatch must re-check
// the canonical tool schema and underlying Fleet repo authorization separately.
export const MCPX_ADMIN_CATALOG: Catalog = new Map([
  ["launchpad.catalog.search", { scopes: ["launchpad:catalog:read"], params: ["query", "limit"], required: [] }],
  [
    "fleet.repo.branches.list",
    { scopes: ["fleet:read"], params: ["repo", "page", "per_page", "limit"], required: ["repo"] },
  ],
  [
    "fleet.repo.pulls.list",
    { scopes: ["fleet:read"], params: ["repo", "state", "page", "per_page", "limit"], required: ["repo"] },
  ],
]);
export const PM_MCPX_ORIGIN = "https://pm.security.cab";

/** Uses the D1 binding itself, not a read-replica session. */
export function configuredMcpxRegistry(env: McpxPmConfiguration): McpxClientRegistry | null {
  const accountId = env.PM_MCPX_OWNER_ACCOUNT,
    bindingId = env.PM_MCPX_OWNER_BINDING;
  const providerSub = env.PM_MCPX_OWNER_SUB,
    issuer = env.PM_OAUTH_ISSUER;
  if (
    env.PM_MCPX_MANAGEMENT !== "enabled" ||
    !env.PM_AUTH_DB ||
    !accountId ||
    !bindingId ||
    !providerSub ||
    issuer !== "https://accounts.google.com"
  )
    return null;
  return new McpxClientRegistry(env.PM_AUTH_DB, { accountId, bindingId, providerSub, issuer }, MCPX_ADMIN_CATALOG);
}
