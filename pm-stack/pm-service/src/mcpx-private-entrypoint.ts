/** Production wrapper for a named service binding once the caller is verified.
 * The existing PM Worker fetch routes are unchanged; this class has no HTTP API.
 */
import { WorkerEntrypoint } from "cloudflare:workers";
import {
  configuredMcpxAuthorityRegistry,
  MCPX_ADMIN_CATALOG,
  type McpxPmConfiguration,
} from "./mcpx-client-configuration.ts";
import { McpxManagedAuthority } from "./mcpx-managed-authority.ts";
import { executePmReadApiRpc, type PmReadApiRpcEnv } from "./pm-mcp-rpc.ts";
import { EnrollLinksStore, renderMultiArchInstallerScript } from "./enroll-links.ts";
import { McpxClientHostConfigStore, mintManagedClientFromShortlink } from "./mcpx-host-config.ts";
import { cspHeaders, generatePageNonce, renderSimpleQrMatrixSvg } from "./qr-svg.ts";
import { McpCommandLog } from "./mcp-command-log.ts";
export { BoardDO, default } from "./worker.ts";

const disabled = { ok: false, reason: "unavailable" } as const;
export class McpxPrivateAuthority extends WorkerEntrypoint<McpxPmConfiguration & PmReadApiRpcEnv> {
  async fetch(_request: Request): Promise<Response> {
    return new Response(null, { status: 404, headers: { "cache-control": "no-store" } });
  }
  private async authority(): Promise<McpxManagedAuthority | null> {
    const db = this.env.PM_AUTH_DB;
    if (this.env.PM_MCPX_AUTHORITY !== "enabled" || !db) return null;
    const registry = await configuredMcpxAuthorityRegistry(this.env);
    return registry ? new McpxManagedAuthority(db, registry, MCPX_ADMIN_CATALOG) : null;
  }
  async exchange(clientId: unknown, secret: unknown, resource: unknown, scopes?: unknown) {
    const auth = await this.authority();
    return auth ? auth.exchange(clientId, secret, resource, scopes) : disabled;
  }
  async discover(token: unknown, resource: unknown) {
    const auth = await this.authority();
    return auth ? auth.discover(token, resource) : disabled;
  }
  async authorize(token: unknown, resource: unknown, alias: unknown, args: unknown) {
    const auth = await this.authority();
    return auth ? auth.authorize(token, resource, alias, args) : disabled;
  }
  async authenticateHostClient(clientId: unknown, secret: unknown) {
    const db = this.env.PM_AUTH_DB;
    if (!db || this.env.PM_MCPX_AUTHORITY !== "enabled") return { ok: false as const, reason: "unavailable" };
    const registry = await configuredMcpxAuthorityRegistry(this.env);
    if (!registry) return { ok: false as const, reason: "unavailable" };
    if (typeof clientId !== "string" || typeof secret !== "string") {
      return { ok: false as const, reason: "invalid_client" };
    }
    try {
      const grant = await registry.authenticate(clientId, secret, "https://mcpx.security.cab/mcp");
      if (!grant) return { ok: false as const, reason: "invalid_client" };
      const hostConfig = await new McpxClientHostConfigStore(db).get(grant.clientId);
      if (!hostConfig || !hostConfig.allowAsHost) {
        return { ok: false as const, reason: "host_not_allowed" };
      }
      return { ok: true as const, client_id: grant.clientId, host_config: hostConfig };
    } catch {
      return { ok: false as const, reason: "unavailable" };
    }
  }
  async getEnrollLink(slug: unknown, format: unknown, origin: unknown) {
    if (!this.env.PM_AUTH_DB) return { ok: false, status: 503, error: "enroll_links_unavailable" };
    if (typeof slug !== "string" || !slug.trim()) return { ok: false, status: 400, error: "invalid_slug" };
    const store = new EnrollLinksStore(this.env.PM_AUTH_DB);
    const link = await store.getBySlug(slug.trim().toLowerCase());
    if (!link) return { ok: false, status: 404, error: "not_found" };
    const safeOrigin =
      typeof origin === "string" && origin.startsWith("https://") ? origin : "https://mcpx.security.cab";
    if (format === "sh") {
      return {
        ok: true,
        status: 200,
        contentType: "text/x-shellscript; charset=utf-8",
        body: renderMultiArchInstallerScript(link, safeOrigin),
      };
    }
    const nonce = generatePageNonce();
    const html = `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Enroll ${link.slug}</title><style nonce="${nonce}">body{font:1rem system-ui,sans-serif;max-width:42rem;margin:2rem auto;padding:0 1rem}pre{background:#8882;padding:.75rem;border-radius:.5rem;overflow:auto}</style><body><h1>Enroll: ${link.label.replace(/[<>&]/g, "")}</h1><p>Kind: <strong>${link.kind}</strong> · Slug: <code>${link.slug}</code></p><p>Run this command on your machine:</p><pre>${link.curlCommand}</pre>${renderSimpleQrMatrixSvg(link.browserUrl)}</body></html>`;
    return { ok: true, status: 200, contentType: cspHeaders(nonce)["content-type"], body: html };
  }
  async redeemEnrollLink(slug: unknown, _payload: unknown) {
    if (!this.env.PM_AUTH_DB) return { ok: false, status: 503, error: "enroll_links_unavailable" };
    if (typeof slug !== "string" || !slug.trim()) return { ok: false, status: 400, error: "invalid_slug" };
    const store = new EnrollLinksStore(this.env.PM_AUTH_DB);
    const link = await store.redeem(slug.trim().toLowerCase());
    if (!link) return { ok: false, status: 410, error: "expired_or_exhausted" };
    let minted: { clientId: string; clientSecret: string } | null = null;
    if (link.ownerAccount && link.ownerBinding) {
      minted = await mintManagedClientFromShortlink(this.env.PM_AUTH_DB, {
        ownerAccount: link.ownerAccount,
        ownerBinding: link.ownerBinding,
        kind: link.kind,
        label: link.label,
        scopes: link.scopes,
        expectedCapabilities: link.expectedCapabilities,
        disallowExtraCapabilities: link.disallowExtraCapabilities,
        autoPools: link.autoPools,
        expiresAt: link.expiresAt,
      });
    }
    return {
      ok: true,
      status: 200,
      data: {
        ok: true,
        slug: link.slug,
        kind: link.kind,
        ...(minted ? { client_id: minted.clientId, client_secret: minted.clientSecret } : {}),
        expected_capabilities: link.expectedCapabilities,
        disallow_extra_capabilities: link.disallowExtraCapabilities,
        auto_pools: link.autoPools,
        scopes: link.scopes,
        mcpx_url: "https://mcpx.security.cab/mcp",
        fleet_hosted_url: "https://fleet-hosted.developing-today.workers.dev",
        expires_at: link.expiresAt,
      },
    };
  }
  /** Record commands that arrived at the mcpx door (#36123), for
   * the console's Live view. Metadata only; the log re-checks and
   * caps every field. Recording must never break a command, so a
   * failure here is reported, not thrown at the caller. */
  async recordMcpCommands(entries: unknown) {
    if (!this.env.PM_AUTH_DB) {
      console.error("mcp command log: PM_AUTH_DB unbound");
      return { ok: false as const, reason: "unavailable" };
    }
    try {
      const recorded = await new McpCommandLog(this.env.PM_AUTH_DB).record(entries);
      return { ok: true as const, recorded };
    } catch (error) {
      console.error("mcp command log: record failed", error instanceof Error ? error.message : String(error));
      return { ok: false as const, reason: "unavailable" };
    }
  }
  async readPmApi(tool: unknown, args: unknown, tenantBindingId?: unknown) {
    if (this.env.PM_MCPX_AUTHORITY !== "enabled" || !this.env.TENANCY_DB) {
      return { ok: false as const, status: 503, error: "unavailable", message: "PM read API RPC is disabled" };
    }
    if (typeof tool !== "string" || !tool.trim()) {
      return { ok: false as const, status: 400, error: "invalid_args", message: "tool must be a non-empty string" };
    }
    const cleanArgs = args && typeof args === "object" && !Array.isArray(args) ? (args as Record<string, unknown>) : {};
    const tenant = typeof tenantBindingId === "string" && tenantBindingId.trim() ? tenantBindingId.trim() : undefined;
    return executePmReadApiRpc(this.env, { tool: tool.trim(), args: cleanArgs, tenantBindingId: tenant });
  }
}

/** Narrow Live-feed producer door (#37170): record-only, none of the
 * authority RPCs. Bound by ai-router for pool/free-tier events. */
export class LiveEventsEntrypoint extends WorkerEntrypoint<McpxPmConfiguration & PmReadApiRpcEnv> {
  async fetch(_request: Request): Promise<Response> {
    return new Response(null, { status: 404, headers: { "cache-control": "no-store" } });
  }
  async recordLiveEvents(entries: unknown) {
    if (!this.env.PM_AUTH_DB) return { ok: false as const, reason: "unavailable" };
    try {
      const recorded = await new McpCommandLog(this.env.PM_AUTH_DB).record(entries);
      return { ok: true as const, recorded };
    } catch (error) {
      console.error("live events: record failed", error instanceof Error ? error.message : String(error));
      return { ok: false as const, reason: "unavailable" };
    }
  }
}
