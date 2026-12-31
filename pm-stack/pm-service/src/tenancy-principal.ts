import {
  expandLegacyRoleGrantScope,
  formatTenantScope,
  isValidTenantId,
} from "../../../pkgs/hosted-primitives/src/authz.ts";
import { ROLES, type Role } from "./front-door.ts";
import type { D1DatabaseLike } from "./tenant-store/d1.ts";

export type IdentityDoor = "github" | "google" | "microsoft" | "devtoday" | "cf-access";

export interface LivePrincipalResolvers {
  resolveAccountId(providerSub: string): Promise<string | null>;
  loadRoles(accountId: string, bindingId: string): Promise<Role[]>;
}

/**
 * Normalize a legacy `role_grant.scope` value (`"*"`, bare `<binding_id>`, or
 * already-prefixed `tenant:<id>` / `tenant:*`) into a canonical tenant scope.
 */
export function normalizeRoleGrantScope(rawScope: string): string | null {
  return expandLegacyRoleGrantScope(rawScope);
}

interface IdentityLinkRow {
  account_id: string;
}

interface RoleGrantRow {
  role: string;
  scope?: string;
}

export function createD1LivePrincipalResolver(database: D1DatabaseLike, door: IdentityDoor): LivePrincipalResolvers {
  return {
    async resolveAccountId(providerSub) {
      const statement = database.prepare(
        "SELECT account_id FROM identity_link WHERE door = ? AND provider_sub = ? AND unlinked_at IS NULL LIMIT 1",
      );
      const result = await statement.bind(door, providerSub).all<IdentityLinkRow>();
      if (result.success !== true || !Array.isArray(result.results)) {
        throw new Error("D1 identity-link lookup failed or returned malformed results");
      }
      const accountId = result.results[0]?.account_id;
      return typeof accountId === "string" && accountId.length > 0 ? accountId : null;
    },
    async loadRoles(accountId, bindingId) {
      const canonicalTenantScope = isValidTenantId(bindingId) ? formatTenantScope(bindingId) : bindingId;
      const statement = database.prepare(
        `SELECT role, scope FROM role_grant
         WHERE binding_id = ?
           AND revoked_at IS NULL
           AND scope IN (?, ?, '*', 'tenant:*')
           AND role IN ('owner', 'orchestrator', 'agent', 'read-only')
           AND EXISTS (
             SELECT 1 FROM binding
             WHERE binding.binding_id = role_grant.binding_id
               AND binding.account_id = ?
               AND binding.status = 'active'
               AND EXISTS (
                 SELECT 1 FROM account
                 WHERE account.account_id = binding.account_id
                   AND account.state = 'active'
               )
           )`,
      );
      const result = await statement.bind(bindingId, bindingId, canonicalTenantScope, accountId).all<RoleGrantRow>();
      if (result.success !== true || !Array.isArray(result.results)) {
        throw new Error("D1 live-role lookup failed or returned malformed results");
      }
      return [
        ...new Set(
          result.results
            .filter((row) => {
              if (!ROLES.has(row.role)) return false;
              if (row.scope === undefined) return true;
              const normalized = expandLegacyRoleGrantScope(row.scope);
              return normalized === "tenant:*" || normalized === canonicalTenantScope;
            })
            .map((row) => row.role as Role),
        ),
      ].sort();
    },
  };
}
