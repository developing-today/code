// #1047: research records are reads on the existing dashboard listener, not
// another public/file server. Only these configured files are addressable;
// no URL path, query parameter, or Markdown link becomes a filesystem path.
import { readFile } from "node:fs/promises";
import type { Config } from "./config.ts";

export async function quotaResearchResponse(
  req: Request,
  path: string,
  config: Pick<Config, "quotaBaselineFile" | "quotaMasterTrackerFile" | "freeServicesTrackerFile">,
): Promise<Response | null> {
  const prefix = "/quota/research/";
  if (!path.startsWith(prefix)) return null;
  const headers = {
    "Content-Type": "text/plain; charset=utf-8",
    "X-Content-Type-Options": "nosniff",
    "Cache-Control": "no-store",
  };
  const files = new Map([
    ["baseline", config.quotaBaselineFile],
    ["tracker", config.quotaMasterTrackerFile],
    ["free-services", config.freeServicesTrackerFile],
  ]);
  const file = files.get(path.slice(prefix.length));
  if (!file) return new Response("research record not found", { status: 404, headers });
  if (req.method !== "GET" && req.method !== "HEAD") {
    return new Response("method not allowed", { status: 405, headers: { ...headers, Allow: "GET, HEAD" } });
  }
  try {
    // Read for HEAD too: a missing file has the same status as GET.
    const text = await readFile(file, "utf8");
    return new Response(req.method === "HEAD" ? null : text, { headers });
  } catch {
    // Never disclose host paths or filesystem error messages.
    return new Response(req.method === "HEAD" ? null : "research record unavailable", { status: 503, headers });
  }
}
