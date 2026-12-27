// Read-only Launchpad catalog provider for the private MCP front door (#32388).
// This module is not registered as an MCP tool. A future gateway must derive
// this grant from verified owner enrollment, never from tool args or headers.

export const LAUNCHPAD_CATALOG_TOOL = "launchpad.catalog.search";
export const LAUNCHPAD_CATALOG_SCOPE = "launchpad:catalog:read";
export const LAUNCHPAD_CATALOG_SCHEMA = {
  name: LAUNCHPAD_CATALOG_TOOL,
  description: "Search the public Launchpad player catalog through this private connection.",
  inputSchema: {
    type: "object",
    properties: {
      query: { type: "string", maxLength: 96 },
      limit: { type: "integer", minimum: 1, maximum: 12 },
    },
    additionalProperties: false,
  },
};
const CATALOG_URL = "https://id-launchpad.developing-today.workers.dev/try/player/catalog.json";
const MAX_CATALOG_BYTES = 768 * 1024;
const MAX_CATALOG_ENTRIES = 1024;
const MAX_QUERY = 96;
const MAX_RESULTS = 12;
const FETCH_TIMEOUT_MS = 5000;
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/u;

export interface LaunchpadPrivateGrant {
  ownerVerified: boolean;
  scopes: readonly string[];
  capabilities: readonly string[];
}

export interface LaunchpadCatalogEntry {
  id: string;
  title: string;
  description: string;
  primary_genre?: string;
  launch_path: string;
}

export type LaunchpadCatalogResult =
  | { ok: true; results: LaunchpadCatalogEntry[] }
  | { ok: false; error: "forbidden_capability" | "invalid_args" | "catalog_unavailable" };

type FetchCatalog = (url: string, init: RequestInit) => Promise<Response>;

function record(x: unknown): x is Record<string, unknown> {
  return typeof x === "object" && x !== null && !Array.isArray(x);
}

function clean(x: unknown, max: number): string {
  if (typeof x !== "string") return "";
  return x
    .replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/gu, " ")
    .replace(/\s+/gu, " ")
    .trim()
    .slice(0, max)
    .trimEnd();
}

function project(row: unknown): LaunchpadCatalogEntry | undefined {
  if (
    !record(row) ||
    row.service !== false ||
    row.hidden === true ||
    row.private === true ||
    (row.visibility !== undefined && row.visibility !== "public")
  )
    return undefined;
  const id = row.id;
  if (typeof id !== "string" || id.length > 80 || !SLUG.test(id)) return undefined;
  const title = clean(row.title, 100);
  if (!title) return undefined;
  const description = clean(row.description, 320);
  const primaryGenre = clean(row.primaryGenre, 48);
  return {
    id,
    title,
    description,
    ...(primaryGenre ? { primary_genre: primaryGenre } : {}),
    // The upstream launch field is deliberately never copied or followed.
    launch_path: "/try/player/?app=" + id,
  };
}

async function boundedCatalog(response: Response): Promise<unknown> {
  if (
    (response.status >= 300 && response.status < 400) ||
    !response.ok ||
    response.redirected ||
    response.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase() !== "application/json" ||
    !response.body
  )
    throw new Error("unavailable");
  const length = response.headers.get("content-length");
  if (length !== null && (!/^[0-9]+$/u.test(length) || Number(length) > MAX_CATALOG_BYTES)) {
    await response.body.cancel();
    throw new Error("catalog too large");
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size = 0;
  let json = "";
  try {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) break;
      size += chunk.value.byteLength;
      if (size > MAX_CATALOG_BYTES) throw new Error("catalog too large");
      json += decoder.decode(chunk.value, { stream: true });
    }
    json += decoder.decode();
    return JSON.parse(json) as unknown;
  } catch (err) {
    void reader.cancel().catch(() => {});
    throw err;
  } finally {
    reader.releaseLock();
  }
}

export async function searchLaunchpadCatalog(
  caller: LaunchpadPrivateGrant | undefined,
  args: unknown,
  fetchCatalog: FetchCatalog = (url, init) => fetch(url, init),
): Promise<LaunchpadCatalogResult> {
  if (
    caller?.ownerVerified !== true ||
    !caller.scopes.includes(LAUNCHPAD_CATALOG_SCOPE) ||
    !caller.capabilities.includes(LAUNCHPAD_CATALOG_TOOL)
  ) {
    return { ok: false, error: "forbidden_capability" };
  }
  if (!record(args) || Object.keys(args).some((key) => key !== "query" && key !== "limit")) {
    return { ok: false, error: "invalid_args" };
  }
  const query = args.query === undefined ? "" : args.query;
  const limit = args.limit === undefined ? 8 : args.limit;
  if (
    typeof query !== "string" ||
    query.length > MAX_QUERY ||
    typeof limit !== "number" ||
    !Number.isInteger(limit) ||
    limit < 1 ||
    limit > MAX_RESULTS
  ) {
    return { ok: false, error: "invalid_args" };
  }
  const needle = query.trim().normalize("NFKC").toLowerCase();
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), FETCH_TIMEOUT_MS);
  try {
    const upstream = await fetchCatalog(CATALOG_URL, {
      method: "GET",
      // workerd at compatibility_date 2025-09-15 throws TypeError on redirect: "error";
      // use "manual" and explicitly fail closed on any 3xx redirect response.
      redirect: "manual",
      headers: { accept: "application/json" },
      signal: controller.signal,
    });
    if (upstream.status >= 300 && upstream.status < 400) {
      return { ok: false, error: "catalog_unavailable" };
    }
    const catalog = await boundedCatalog(upstream);
    if (!Array.isArray(catalog) || catalog.length > MAX_CATALOG_ENTRIES) {
      return { ok: false, error: "catalog_unavailable" };
    }
    const results: LaunchpadCatalogEntry[] = [];
    const seen = new Set<string>();
    for (const row of catalog) {
      const entry = project(row);
      if (!entry || seen.has(entry.id)) continue;
      seen.add(entry.id);
      const searchable = [entry.id, entry.title, entry.description, entry.primary_genre ?? ""]
        .join(" ")
        .normalize("NFKC")
        .toLowerCase();
      if (needle && !searchable.includes(needle)) continue;
      results.push(entry);
      if (results.length === limit) break;
    }
    return { ok: true, results };
  } catch {
    return { ok: false, error: "catalog_unavailable" };
  } finally {
    clearTimeout(timeout);
  }
}
