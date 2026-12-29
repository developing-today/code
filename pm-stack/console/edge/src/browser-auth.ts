// Access protects the canonical hostname. PM service owns browser sessions.
// Never let the HTML 404, a read fallback, or passThroughOnException send a
// one-time code or session action to a different origin.
export async function browserAuthRoute(
  request: Request,
  publicHost: string,
  service?: { fetch(request: Request): Promise<Response> },
): Promise<Response | null> {
  const url = new URL(request.url);
  const path = url.pathname;
  if (path !== "/login" && path !== "/oauth/callback" && path !== "/logout") return null;
  const refusal = (status: number) => new Response(null, { status, headers: { "cache-control": "no-store" } });
  if (url.protocol !== "https:" || url.host !== publicHost) return refusal(404);
  if (request.method !== (path === "/logout" ? "POST" : "GET")) return refusal(405);
  if (path === "/logout" && request.headers.get("origin") !== url.origin) return refusal(403);
  if (!service) return refusal(503);

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 25_000);
  try {
    // Forward only the PM cookies. No Access assertion, external bearer,
    // caller-supplied identity, or body is required by these three handlers.
    const headers = new Headers();
    const cookies = (request.headers.get("cookie") ?? "")
      .split(";")
      .map((part) => part.trim())
      .filter((part) => /^__Host-pm_(oauth_state|oauth_next|session)=/.test(part));
    if (cookies.length) headers.set("cookie", cookies.join("; "));
    const response = await service.fetch(
      new Request(request.url, { method: request.method, headers, redirect: "manual", signal: controller.signal }),
    );
    return response;
  } catch {
    return refusal(503);
  } finally {
    clearTimeout(timer);
  }
}
