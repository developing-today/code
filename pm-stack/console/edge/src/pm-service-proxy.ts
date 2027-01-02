// Same-origin passthrough from pm-console-edge to pm-service for MCPX client
// administration, bootstrap code minting, and agent credential management.
// Keeping these paths on https://<PUBLIC_HOST> preserves __Host-pm_session
// cookies, Origin checks, and full-screen Android TWA navigation.

const FORWARDED_REQUEST_HEADERS = [
  "content-type",
  "origin",
  "x-pm-mcpx-admin",
  "sec-fetch-site",
  "accept",
  "user-agent",
] as const;

const BODY_METHODS = new Set(["POST", "PUT", "PATCH", "DELETE"]);

const ENROLL_LINK_PATH_RE = /^\/e\/[a-z0-9][a-z0-9-]{1,47}$/;

function allowedMethodsForPath(path: string): readonly string[] | null {
  if (
    path === "/settings/mcpx-clients" ||
    path === "/settings/hosts" ||
    path === "/settings/pools" ||
    path === "/settings/enroll" ||
    path === "/agent-credentials" ||
    ENROLL_LINK_PATH_RE.test(path)
  ) {
    return ["GET", "HEAD"];
  }
  if (path === "/api/mcpx/clients" || path.startsWith("/api/mcpx/clients/")) {
    return ["GET", "POST", "PUT", "PATCH", "DELETE"];
  }
  if (path === "/api/mcpx/oidc/grants") {
    return ["GET", "PUT", "DELETE"];
  }
  if (path === "/api/mcpx/bootstrap/mint") {
    return ["POST"];
  }
  if (path === "/api/mcpx/enroll/device") {
    return ["GET", "POST"];
  }
  if (
    path === "/api/hosts" ||
    path.startsWith("/api/hosts/") ||
    path === "/api/pools" ||
    path.startsWith("/api/pools/") ||
    path === "/api/enroll-links" ||
    path.startsWith("/api/enroll-links/")
  ) {
    return ["GET", "POST", "PUT", "PATCH", "DELETE"];
  }
  if (path === "/api/agent-credentials" || path.startsWith("/api/agent-credentials/")) {
    return ["GET", "POST", "DELETE"];
  }
  if (path === "/api/mcp/commands" || /^\/api\/mcp\/commands\/\d+$/.test(path)) {
    return ["GET"];
  }
  return null;
}

export async function pmServiceProxyRoute(
  request: Request,
  publicHost: string,
  service?: { fetch(request: Request): Promise<Response> },
): Promise<Response | null> {
  const url = new URL(request.url);
  const allowedMethods = allowedMethodsForPath(url.pathname);
  if (!allowedMethods) return null;

  const refusal = (status: number, error?: string) =>
    error
      ? new Response(JSON.stringify({ error }), {
          status,
          headers: { "content-type": "application/json", "cache-control": "no-store" },
        })
      : new Response(null, { status, headers: { "cache-control": "no-store" } });

  if (url.protocol !== "https:" || url.host !== publicHost) return refusal(404);
  if (!allowedMethods.includes(request.method)) return refusal(405);
  if (!service) return refusal(503, "pm_service_unavailable");

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 25_000);
  try {
    // Build a fresh allowlisted header set: never forward Authorization or
    // unverified ambient identity headers (cf-access-authenticated-user-*,
    // x-forwarded-*, etc.). Only the cryptographically signed Access JWT is
    // forwarded so pm-service can independently verify its RS256 signature.
    const headers = new Headers();
    const rawCookies = (request.headers.get("cookie") ?? "")
      .split(";")
      .map((part) => part.trim())
      .filter(Boolean);
    const cookies = rawCookies.filter((part) => /^__Host-pm_(oauth_state|oauth_next|session)=/.test(part));
    if (cookies.length) headers.set("cookie", cookies.join("; "));

    for (const name of FORWARDED_REQUEST_HEADERS) {
      const value = request.headers.get(name);
      if (value !== null) headers.set(name, value);
    }

    let accessJwt = request.headers.get("cf-access-jwt-assertion")?.trim() || null;
    if (!accessJwt) {
      for (const part of rawCookies) {
        const eq = part.indexOf("=");
        if (eq > 0 && part.slice(0, eq).trim() === "CF_Authorization") {
          const value = part.slice(eq + 1).trim();
          if (value) {
            accessJwt = value;
            break;
          }
        }
      }
    }
    if (accessJwt) headers.set("cf-access-jwt-assertion", accessJwt);

    let body: ArrayBuffer | undefined;
    if (BODY_METHODS.has(request.method)) {
      const bytes = await request.arrayBuffer();
      if (bytes.byteLength > 0) body = bytes;
    }

    const response = await service.fetch(
      new Request(request.url, {
        method: request.method,
        headers,
        body,
        redirect: "manual",
        signal: controller.signal,
      }),
    );
    return response;
  } catch {
    return refusal(503, "pm_service_unavailable");
  } finally {
    clearTimeout(timer);
  }
}
