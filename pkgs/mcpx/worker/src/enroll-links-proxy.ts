// Public shortlink proxy on mcpx.security.cab/e/:slug.
// Because mcpx.security.cab is outside Cloudflare Access (only /authorize is
// protected), headless servers/containers can run:
//   curl -fsSL https://mcpx.security.cab/e/<slug> | sh
// with zero Access changes. All state and script generation live in pm-service,
// reached via the private PM_MANAGED_AUTHORITY service binding RPC.

export interface EnrollLinkBinding {
  getEnrollLink?(
    slug: unknown,
    format: unknown,
    origin: unknown,
  ): Promise<{ ok: boolean; status: number; contentType?: string; body?: string; error?: string }>;
  redeemEnrollLink?(
    slug: unknown,
    payload: unknown,
  ): Promise<{ ok: boolean; status: number; data?: unknown; error?: string }>;
}

const ENROLL_LINK_RE = /^\/e\/([a-z0-9][a-z0-9-]{1,47})(\/redeem)?$/;

export function matchEnrollLinkPath(pathname: string): { slug: string; redeem: boolean } | null {
  const m = pathname.match(ENROLL_LINK_RE);
  if (!m) return null;
  return { slug: m[1]!, redeem: Boolean(m[2]) };
}

function wantsShellScript(request: Request, url: URL): boolean {
  const fmt = (url.searchParams.get("format") ?? "").toLowerCase();
  if (fmt === "sh" || fmt === "shell") return true;
  if (fmt === "html") return false;
  const ua = (request.headers.get("user-agent") ?? "").toLowerCase();
  const accept = (request.headers.get("accept") ?? "").toLowerCase();
  if (ua.includes("curl/") || ua.includes("wget/") || ua.includes("libfetch")) return true;
  if (accept.includes("text/x-shellscript")) return true;
  return !accept.includes("text/html");
}

export async function handleEnrollLinkProxy(
  request: Request,
  binding: EnrollLinkBinding | undefined,
): Promise<Response | null> {
  const url = new URL(request.url);
  const matched = matchEnrollLinkPath(url.pathname);
  if (!matched) return null;

  const json = (body: unknown, status: number) =>
    new Response(JSON.stringify(body), {
      status,
      headers: { "content-type": "application/json", "cache-control": "no-store" },
    });

  if (!binding) {
    return json({ ok: false, error: "enroll_links_unavailable" }, 503);
  }

  if (matched.redeem) {
    if (request.method !== "POST") return json({ ok: false, error: "method_not_allowed" }, 405);
    if (!binding.redeemEnrollLink) return json({ ok: false, error: "enroll_links_unavailable" }, 503);
    const payload = await request.json().catch(() => ({}));
    const res = await binding.redeemEnrollLink(matched.slug, payload);
    if (!res.ok) return json({ ok: false, error: res.error ?? "redeem_failed" }, res.status || 400);
    return json(res.data ?? { ok: true }, res.status || 200);
  }

  if (request.method !== "GET" && request.method !== "HEAD") {
    return json({ ok: false, error: "method_not_allowed" }, 405);
  }
  if (!binding.getEnrollLink) return json({ ok: false, error: "enroll_links_unavailable" }, 503);
  const format = wantsShellScript(request, url) ? "sh" : "html";
  const res = await binding.getEnrollLink(matched.slug, format, url.origin);
  if (!res.ok || res.body === undefined) {
    return json({ ok: false, error: res.error ?? "not_found" }, res.status || 404);
  }
  return new Response(request.method === "HEAD" ? null : res.body, {
    status: res.status || 200,
    headers: {
      "content-type":
        res.contentType ?? (format === "sh" ? "text/x-shellscript; charset=utf-8" : "text/html; charset=utf-8"),
      "cache-control": "no-store",
    },
  });
}
