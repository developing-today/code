// Hostnames serving the Developing MCP door, and the host-relative
// URLs derived from them. Leaf module: oauth.ts and managed-mcp.ts
// import each other, so shared host logic lives here to avoid a cycle.

export const ISSUER = "https://mcpx.security.cab";
export const RESOURCE = "https://mcpx.security.cab/mcp";

// Every hostname that serves this same Worker/door. Hosted clients
// (Claude, ChatGPT) validate the RFC 9728 `resource` against the exact
// MCP URL the user entered, so each known host is its own allowed
// RFC 8707 audience and PRM answers host-relative for these hosts.
// The issuer is host-relative too: entering mcp.developing.today must
// not bounce the CIMD/DCR flow through security.cab URLs. Tokens are
// opaque KV records validated against the resource allowlist, so a
// grant minted under one host's issuer works on every known host;
// ISSUER/RESOURCE remain the fallback for unknown hosts (previews,
// tests, stray Host headers never mint new audiences).
export const KNOWN_HOSTS = [
  "mcpx.security.cab",
  "mcp.security.cab",
  "mcp.developing.today",
  "mcp.developing-today.com",
] as const;
export const ALLOWED_RESOURCES = KNOWN_HOSTS.map((host) => `https://${host}/mcp`) as readonly string[];

/** True when `resource` is one of the known-host /mcp audiences. */
export function isAllowedResource(resource: string): boolean {
  return ALLOWED_RESOURCES.includes(resource);
}

function knownHost(hostname: string | null | undefined): string | null {
  const host = (hostname ?? "").toLowerCase();
  return (KNOWN_HOSTS as readonly string[]).includes(host) ? host : null;
}

/** The /mcp resource URL for a request hostname. */
export function resourceForHost(hostname: string | null | undefined): string {
  const host = knownHost(hostname);
  return host ? `https://${host}/mcp` : RESOURCE;
}

/**
 * The OAuth issuer for a request hostname. Discovery, endpoints and
 * the RFC 9207 `iss` all derive from this, so a client that entered
 * mcp.developing.today never loads a security.cab URL.
 */
export function issuerForHost(hostname: string | null | undefined): string {
  const host = knownHost(hostname);
  return host ? `https://${host}` : ISSUER;
}
