/** Production wrapper for a named service binding once the caller is verified.
 * The existing PM Worker fetch routes are unchanged; this class has no HTTP API.
 */
import { WorkerEntrypoint } from "cloudflare:workers";
import { configuredMcpxRegistry, MCPX_ADMIN_CATALOG, type McpxPmConfiguration } from "./mcpx-client-configuration.ts";
import { McpxManagedAuthority } from "./mcpx-managed-authority.ts";
export { BoardDO, default } from "./worker.ts";

const disabled = { ok: false, reason: "unavailable" } as const;
export class McpxPrivateAuthority extends WorkerEntrypoint<McpxPmConfiguration> {
  async fetch(_request: Request): Promise<Response> {
    return new Response(null, { status: 404, headers: { "cache-control": "no-store" } });
  }
  private authority(): McpxManagedAuthority | null {
    const db = this.env.PM_AUTH_DB;
    if (this.env.PM_MCPX_AUTHORITY !== "enabled" || !db) return null;
    const registry = configuredMcpxRegistry(this.env);
    return registry ? new McpxManagedAuthority(db, registry, MCPX_ADMIN_CATALOG) : null;
  }
  async exchange(clientId: unknown, secret: unknown, resource: unknown, scopes?: unknown) {
    return this.authority()?.exchange(clientId, secret, resource, scopes) ?? disabled;
  }
  async discover(token: unknown, resource: unknown) {
    return this.authority()?.discover(token, resource) ?? disabled;
  }
  async authorize(token: unknown, resource: unknown, alias: unknown, args: unknown) {
    return this.authority()?.authorize(token, resource, alias, args) ?? disabled;
  }
}
