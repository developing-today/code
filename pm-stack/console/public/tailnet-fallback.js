// The canonical front door already walks hosted → tunnel server-side. If
// that request cannot answer a read, the browser can reach the same laptop
// API over its private Tailscale HTTPS name. Writes never pass through here.

const API_PATH = /^\/console\/api(?:\/|$)/;
const HEALTH_PATH = "/console/health";

export function tailnetReadUrl(url, { primaryOrigin, tailnetOrigin }) {
  if (!primaryOrigin || !tailnetOrigin) return null;
  let source;
  let tailnet;
  try {
    source = new URL(url, primaryOrigin);
    tailnet = new URL(tailnetOrigin);
  } catch {
    return null;
  }
  if (
    source.origin !== primaryOrigin ||
    tailnet.protocol !== "https:" ||
    !tailnet.hostname.endsWith(".ts.net") ||
    tailnet.origin === primaryOrigin ||
    !(API_PATH.test(source.pathname) || source.pathname === HEALTH_PATH)
  ) {
    return null;
  }
  tailnet.pathname = source.pathname;
  tailnet.search = source.search;
  tailnet.hash = "";
  return tailnet.href;
}

const readMethod = (method) => method === "GET" || method === "HEAD";
const shouldFall = (response, url, primaryOrigin) => {
  if (response.status >= 500 || response.headers.get("x-pm-offline") === "1") return true;
  const path = new URL(url, primaryOrigin).pathname;
  return (API_PATH.test(path) || path === HEALTH_PATH) && /text\/html/i.test(response.headers.get("content-type") ?? "");
};

/** Try the canonical request first, then a direct owner-authenticated tailnet
 * read only after a network/server/offline-copy failure. */
export async function readWithTailnetFallback(url, init = {}, options = {}) {
  const method = String(init.method ?? "GET").toUpperCase();
  const fallbackUrl = readMethod(method) ? tailnetReadUrl(url, options) : null;
  const fetchImpl = options.fetchImpl ?? fetch;
  let primary;
  let primaryError;
  try {
    primary = await fetchImpl(url, init);
    if (!fallbackUrl || !shouldFall(primary, url, options.primaryOrigin)) return primary;
  } catch (error) {
    primaryError = error;
    if (!fallbackUrl) throw error;
  }

  try {
    // Headers such as If-None-Match and X-PM-Probe are unnecessary for a
    // direct fallback and would cause CORS preflight. No cookies or write
    // body cross the origin boundary.
    return await fetchImpl(fallbackUrl, {
      method,
      mode: "cors",
      credentials: "omit",
      cache: "no-store",
      redirect: "manual",
      ...(init.signal ? { signal: init.signal } : {}),
    });
  } catch {
    if (primary) return primary;
    throw primaryError;
  }
}
