// pm-search-door (#30595): unified search backend for the PM Android
// app. One POST /search fans out to every wired source with that
// source's own credential (Worker secrets, installed by vault name)
// and returns results grouped by source. The APK holds no fleet
// credentials — only the low-value app token gated below.
//
// Caller gate follows the drive-door pattern: Authorization: Bearer
// <token> whose SHA-256 is an active key of the CALLER_TOKEN_SHA256
// table scoped "pm:search". Absent/empty table -> 503 (fail closed);
// bad or under-scoped token -> 401.
//
// Launchpad search (#30921, #31062) is available only to the ID
// server via the named LaunchpadSearch binding. Its scoped server
// credential is a second requirement. A public request cannot select
// this entrypoint by setting a header, host, path, or body field.
// Only atlas-live participates, with both scope echoes checked.

// Sources — two distinct Atlas corpora, each its own source of
// truth (Drew's correction, 2026-12-24); neither is a copy or a
// fallback of the other:
//   atlas-live    Atlas's own data in its Turso embedded servers,
//                 searched through the fleet's hosted atlas-search
//                 Worker (hybrid FTS + vector over the shard
//                 manifest, personal ceiling enforced there).
//   atlas-ledger  The Atlas ops ledger (quota registry, subscription
//                 tracker, ports registry, idea register, runbooks)
//                 via Cloudflare AI Search `ask-the-ledger` over the
//                 atlas-ledger-snapshots bucket. STALENESS: the
//                 indexed snapshot is dated 2026-11-05 (the ledger
//                 publisher stopped then; revival is in flight as a
//                 separate fix); the group note says so, always.
//   drive   The Drive patch exchange via the drive-door Worker. The
//           door has no search route, so root listings are
//           name-matched here over a KV snapshot of the roots
//           (refreshed in the background + on a schedule; #30686).
//   github  Issue + code search over developing-today/code.
//   idgraph Not wired: no HTTP query surface exists yet. Returned as
//           an explicit not_wired group, never silently empty.
//   fleet   Not wired: fleet-hosted has no PM-scoped search surface.
//           Same explicit not_wired contract.

const SERVICE = "pm-search-door";
const SEARCH_ROUTE = "pm:search";
const LAUNCHPAD_ROUTE = "launchpad:search";
const CF_ACCOUNT = "234b866b99ce2b142d7963d8d139cbfa";
const ATLAS_INSTANCE = "ask-the-ledger";
const ATLAS_SNAPSHOT_DATE = "2026-11-05";
const DRIVE_DOOR = "https://drive-door.developing-today.workers.dev";
const GITHUB_REPO = "developing-today/code";
const SOURCE_TIMEOUT_MS = 8000;
const DRIVE_CACHE_TTL_S = 600;

function version(env) {
  return env.VERSION || env.CF_VERSION_METADATA?.id || "unknown";
}

function json(body, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8" },
  });
}

async function sha256Hex(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// Returns { record } when the caller is authorized for either
// search route, else { response } with the error to return.
async function gate(env, req) {
  let table = env.CALLER_TOKEN_SHA256;
  if (typeof table === "string") {
    try {
      table = JSON.parse(table);
    } catch {
      table = null;
    }
  }
  if (!table || typeof table !== "object" || Object.keys(table).length === 0) {
    return { response: json({ error: "caller_table_not_configured" }, 503) };
  }
  const header = req.headers.get("Authorization") || "";
  const match = /^Bearer (.+)$/.exec(header);
  if (!match) return { response: json({ error: "unauthorized" }, 401) };
  const record = table[await sha256Hex(match[1])];
  if (
    !record ||
    record.active !== true ||
    !Array.isArray(record.routes) ||
    (!record.routes.includes(SEARCH_ROUTE) && !record.routes.includes(LAUNCHPAD_ROUTE))
  ) {
    return { response: json({ error: "unauthorized" }, 401) };
  }
  return { record };
}

async function fetchJson(url, opts = {}, timeoutMs = SOURCE_TIMEOUT_MS) {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    const res = await fetch(url, { ...opts, signal: ctrl.signal });
    const text = await res.text();
    let body = null;
    try {
      body = JSON.parse(text);
    } catch {
      /* keep null */
    }
    if (!res.ok) throw new Error(`upstream ${res.status}: ${text.slice(0, 160)}`);
    return body;
  } finally {
    clearTimeout(timer);
  }
}

function excerpt(text, n = 280) {
  const flat = String(text ?? "")
    .replace(/\s+/g, " ")
    .trim();
  return flat.length > n ? flat.slice(0, n - 1) + "…" : flat;
}

// --- Atlas (live): Turso via the atlas-search Worker ---------------------
async function searchAtlasLive(env, query, perSource, launchpadUser) {
  if (!env.ATLAS_GATE_TOKEN) throw new Error("ATLAS_GATE_TOKEN not configured");
  const init = {
    method: "POST",
    headers: { Authorization: `Bearer ${env.ATLAS_GATE_TOKEN}`, "Content-Type": "application/json" },
    body: JSON.stringify({
      query,
      k: perSource,
      ...(launchpadUser ? { launchpad_user: launchpadUser } : {}),
    }),
  };
  let body;
  if (env.ATLAS_SEARCH_SVC) {
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), 25000);
    try {
      const res = await env.ATLAS_SEARCH_SVC.fetch("https://atlas-search.internal/v1/search", {
        ...init,
        signal: ctrl.signal,
      });
      const text = await res.text();
      try {
        body = JSON.parse(text);
      } catch {
        body = null;
      }
      if (!res.ok) throw new Error(`atlas-search ${res.status}: ${text.slice(0, 160)}`);
    } finally {
      clearTimeout(timer);
    }
  } else {
    body = await fetchJson("https://atlas-search.developing-today.workers.dev/v1/search", init, 25000);
  }
  const result = body?.result;
  if (!result || result.status !== "done") {
    throw new Error(`atlas-search status: ${result?.status ?? "no result"}`);
  }
  if (launchpadUser) {
    // The scoped answer must state its scope (#30921): the
    // atlas-core envelope names the user it ran for. Anything
    // else — an older Worker, a scope dropped on the way — is
    // refused here rather than served as if it were scoped.
    if (!Array.isArray(result.envelope?.results)) throw new Error("incomplete scoped response");
    if (result.envelope?.launchpad?.user !== launchpadUser) {
      throw new Error("atlas-search did not honor the launchpad scope");
    }
    if (result.effective_launchpad_user !== launchpadUser) {
      throw new Error("atlas-search did not report the launchpad scope");
    }
  }
  const results = result.envelope?.results ?? [];
  return results.slice(0, perSource).map((r) => ({
    title: r.session_id ?? (r.chunk_id != null ? `chunk ${r.chunk_id}` : "(untitled chunk)"),
    snippet: excerpt(r.text),
    text: String(r.text ?? "").slice(0, 6000),
    url: null,
    score: typeof r.score === "number" ? r.score : null,
    updatedAt: null,
  }));
}

// --- Atlas Ledger: ask-the-ledger over the bucket export -----------------
async function searchAtlasLedger(env, query, perSource) {
  if (!env.CF_API_TOKEN) throw new Error("CF_API_TOKEN not configured");
  const body = await fetchJson(
    `https://api.cloudflare.com/client/v4/accounts/${CF_ACCOUNT}/ai-search/instances/${ATLAS_INSTANCE}/search`,
    {
      method: "POST",
      headers: { Authorization: `Bearer ${env.CF_API_TOKEN}`, "Content-Type": "application/json" },
      body: JSON.stringify({ query, max_num_results: perSource }),
    },
  );
  if (!body?.success) throw new Error(`ai-search error: ${JSON.stringify(body?.errors ?? []).slice(0, 160)}`);
  const chunks = (body.result?.chunks ?? []).slice(0, perSource);
  return chunks.map((c) => ({
    title: c.item?.key ?? "(untitled chunk)",
    snippet: excerpt(c.text),
    text: String(c.text ?? "").slice(0, 6000),
    url: null,
    score: typeof c.score === "number" ? c.score : null,
    updatedAt: c.item?.timestamp ? new Date(c.item.timestamp).toISOString() : null,
  }));
}

// --- Drive (via drive-door) ---------------------------------------------
// drive-door is reached through the DRIVE_DOOR_SVC service binding
// when present: fetch() to a workers.dev URL from inside a Worker
// returns Cloudflare error 1042. The plain-URL path remains for local
// dev (wrangler dev has no sibling Worker).
async function driveFetchJson(env, path, headers, timeoutMs = SOURCE_TIMEOUT_MS) {
  if (env.DRIVE_DOOR_SVC) {
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), timeoutMs);
    try {
      const res = await env.DRIVE_DOOR_SVC.fetch(`https://drive-door.internal${path}`, {
        headers,
        signal: ctrl.signal,
      });
      const text = await res.text();
      let body = null;
      try {
        body = JSON.parse(text);
      } catch {
        /* keep null */
      }
      if (!res.ok) throw new Error(`drive-door ${res.status}: ${text.slice(0, 160)}`);
      return body;
    } finally {
      clearTimeout(timer);
    }
  }
  return fetchJson(`${DRIVE_DOOR}${path}`, { headers }, timeoutMs);
}

// --- Drive listings snapshot (KV) ----------------------------------------
// #30686: listings used to be cached in the Cache API, which is
// per-colo — a phone caller met a cold cache essentially every search,
// and the sequential root listings on a miss (published root alone:
// ~18 s, 12k+ children) summed past the app's read timeout, so search
// failed from the app while seat-side calls (warm colo) looked fine.
// The snapshot now lives in KV, which is globally replicated: reads
// are fast in every colo. A stale snapshot is served while a refresh
// runs in the background (stale-while-revalidate), a cron trigger
// keeps it fresh, and only the first-ever build happens on a request
// path — with the roots fetched in parallel. Only the fields the
// name matcher needs are stored.
const DRIVE_SNAPSHOT_KEY = "drive-listings-v1";

function slimFile(f) {
  return {
    id: f.id,
    name: f.name ?? "",
    mimeType: f.mimeType ?? "",
    modifiedTime: f.modifiedTime ?? null,
    trashed: Boolean(f.trashed),
  };
}

async function buildDriveListings(env) {
  const headers = { Authorization: `Bearer ${env.DRIVE_DOOR_TOKEN}` };
  const rootsBody = await driveFetchJson(env, "/v1/roots", headers);
  const roots = rootsBody?.roots ?? [];
  return Promise.all(
    roots.map(async (root) => {
      const body = await driveFetchJson(env, `/v1/folders/${root.id}/children`, headers, 30000);
      return { root: { id: root.id, key: root.key }, files: (body?.files ?? []).map(slimFile) };
    }),
  );
}

async function refreshDriveSnapshot(env) {
  const listings = await buildDriveListings(env);
  await env.DRIVE_LISTINGS_KV.put(DRIVE_SNAPSHOT_KEY, JSON.stringify({ builtAt: Date.now(), listings }));
  return listings;
}

async function driveRootListings(env, ctx) {
  if (!env.DRIVE_LISTINGS_KV) {
    // Binding absent (local dev): build live, roots in parallel.
    return buildDriveListings(env);
  }
  const raw = await env.DRIVE_LISTINGS_KV.get(DRIVE_SNAPSHOT_KEY);
  if (raw) {
    try {
      const snap = JSON.parse(raw);
      if (Array.isArray(snap?.listings)) {
        if (Date.now() - (snap.builtAt ?? 0) > DRIVE_CACHE_TTL_S * 1000) {
          ctx.waitUntil(refreshDriveSnapshot(env).catch(() => {}));
        }
        return snap.listings;
      }
    } catch {
      /* fall through to a rebuild */
    }
  }
  // No snapshot yet: build it in this request (parallel roots), store.
  return refreshDriveSnapshot(env);
}

async function searchDrive(env, query, perSource, ctx) {
  if (!env.DRIVE_DOOR_TOKEN) throw new Error("DRIVE_DOOR_TOKEN not configured");
  const tokens = query.toLowerCase().split(/\s+/).filter(Boolean);
  const listings = await driveRootListings(env, ctx);
  const results = [];
  for (const { root, files } of listings) {
    for (const f of files) {
      if (f.trashed) continue;
      const name = String(f.name ?? "");
      const lower = name.toLowerCase();
      if (!tokens.every((t) => lower.includes(t))) continue;
      const isFolder = f.mimeType === "application/vnd.google-apps.folder";
      results.push({
        title: name,
        snippet: `${root.key} · ${isFolder ? "folder" : f.mimeType || "file"}`,
        url: isFolder
          ? `https://drive.google.com/drive/folders/${f.id}`
          : `https://drive.google.com/file/d/${f.id}/view`,
        score: null,
        updatedAt: f.modifiedTime ?? null,
      });
      if (results.length >= perSource) return results;
    }
  }
  return results;
}

// --- GitHub ---------------------------------------------------------------
async function searchGithub(env, query, perSource) {
  if (!env.GITHUB_TOKEN) throw new Error("GITHUB_TOKEN not configured");
  const headers = {
    Authorization: `Bearer ${env.GITHUB_TOKEN}`,
    Accept: "application/vnd.github+json",
    "User-Agent": SERVICE,
    "X-GitHub-Api-Version": "2022-11-28",
  };
  const [issues, code] = await Promise.allSettled([
    fetchJson(
      `https://api.github.com/search/issues?q=${encodeURIComponent(`repo:${GITHUB_REPO} ${query} is:issue`)}&per_page=${perSource}`,
      { headers },
    ),
    fetchJson(
      `https://api.github.com/search/code?q=${encodeURIComponent(`repo:${GITHUB_REPO} ${query}`)}&per_page=${perSource}`,
      { headers },
    ),
  ]);
  const results = [];
  if (issues.status === "fulfilled") {
    for (const item of issues.value?.items ?? []) {
      results.push({
        title: `#${item.number} ${item.title}`,
        snippet: excerpt(item.body ?? ""),
        url: item.html_url ?? null,
        score: null,
        updatedAt: item.updated_at ?? null,
      });
    }
  }
  if (code.status === "fulfilled") {
    for (const item of code.value?.items ?? []) {
      results.push({
        title: item.path,
        snippet: `code · ${item.repository?.full_name ?? GITHUB_REPO}`,
        url: item.html_url ?? null,
        score: null,
        updatedAt: null,
      });
    }
  }
  if (issues.status === "rejected" && code.status === "rejected") {
    throw new Error(`issues: ${issues.reason.message}; code: ${code.reason.message}`);
  }
  return results.slice(0, perSource * 2);
}

// --- Fan-out ---------------------------------------------------------------
const SOURCES = [
  {
    id: "atlas-live",
    label: "Atlas (live)",
    note: "Live Atlas — Turso embedded servers (hybrid FTS + vector)",
    run: (env, q, n) => searchAtlasLive(env, q, n),
  },
  {
    id: "atlas-ledger",
    label: "Atlas Ledger",
    note: `Ledger snapshot: ${ATLAS_SNAPSHOT_DATE} — publisher revival in progress`,
    run: (env, q, n) => searchAtlasLedger(env, q, n),
  },
  {
    id: "drive",
    label: "Drive — patch exchange",
    note: "Name match over the drive-door exchange roots",
    run: (env, q, n, ctx) => searchDrive(env, q, n, ctx),
  },
  {
    id: "github",
    label: "GitHub — developing-today/code",
    note: null,
    run: (env, q, n) => searchGithub(env, q, n),
  },
  {
    id: "idgraph",
    label: "ID graph",
    note: "Not wired yet: the hosted ID graph has no HTTP search door. Follow-up in #30595.",
    run: null,
  },
  {
    id: "fleet",
    label: "Fleet queue & decisions",
    note: "Not wired yet: fleet-hosted has no PM-scoped search surface. Follow-up in #30595.",
    run: null,
  },
];

const LAUNCHPAD_USER_SHAPE = /^[A-Za-z0-9._:-]{1,128}$/;

export async function launchpadSearch(env, req, ctx) {
  if (new URL(req.url).pathname !== "/search") return json({ error: "not found" }, 404);
  if (req.method !== "POST") return json({ error: "method not allowed" }, 405);
  const response = await handleSearch(env, req, ctx, true);
  response.headers.set("cache-control", "private, no-store");
  return response;
}

async function handleSearch(env, req, ctx, bound = false) {
  const gated = await gate(env, req);
  if (gated.response) return gated.response;
  const launchpadScoped = gated.record.routes.includes(LAUNCHPAD_ROUTE);
  // The public PM route and the private ID route never share a grant.
  if (launchpadScoped !== bound || (bound && gated.record.routes.length !== 1)) {
    return json({ error: "unauthorized" }, 401);
  }
  let body;
  try {
    body = await req.json();
  } catch {
    return json({ error: "invalid json" }, 400);
  }
  const query = String(body?.query ?? "").trim();
  if (!query) return json({ error: "query required" }, 400);
  const perSource = Math.min(Math.max(Number(body?.perSource) || 8, 1), 25);

  // Only the bound ID server can supply an authenticated active ID.
  const launchpadUser = typeof body?.launchpad_user === "string" ? body.launchpad_user : null;
  if (launchpadScoped) {
    if (!launchpadUser || !LAUNCHPAD_USER_SHAPE.test(launchpadUser)) {
      return json({ error: "launchpad_user required (the signed-in user's graph identity)" }, 400);
    }
  } else if (launchpadUser !== null) {
    return json({ error: "launchpad_user is only accepted from a launchpad-scoped caller" }, 400);
  }

  const groups = await Promise.all(
    SOURCES.map(async (source) => {
      if (launchpadScoped && source.id !== "atlas-live") {
        return {
          source: source.id,
          label: source.label,
          status: "not_in_scope",
          note: "Not part of the Launchpad scope: Atlas answers Launchpad searches under the per-user classification policy (#30921).",
          results: [],
        };
      }
      if (!source.run) {
        return { source: source.id, label: source.label, status: "not_wired", note: source.note, results: [] };
      }
      try {
        const results =
          source.id === "atlas-live"
            ? await searchAtlasLive(env, query, perSource, launchpadUser ?? undefined)
            : await source.run(env, query, perSource, ctx);
        return { source: source.id, label: source.label, status: "ok", note: source.note, results };
      } catch (err) {
        return {
          source: source.id,
          label: source.label,
          status: "error",
          note: launchpadScoped
            ? "Atlas search unavailable"
            : `${source.note ? source.note + " · " : ""}search failed: ${String(err?.message ?? err).slice(0, 200)}`,
          results: [],
        };
      }
    }),
  );
  return json({
    query,
    generatedAt: new Date().toISOString(),
    ...(launchpadScoped ? { launchpadUser } : {}),
    groups,
  });
}

export default {
  async fetch(req, env, ctx) {
    const url = new URL(req.url);
    if (url.pathname === "/health") {
      if (req.method !== "GET") return json({ error: "method not allowed" }, 405);
      return json({
        ok: true,
        service: SERVICE,
        version: version(env),
        sources: {
          atlasLive: Boolean(env.ATLAS_GATE_TOKEN),
          atlasLedger: Boolean(env.CF_API_TOKEN),
          drive: Boolean(env.DRIVE_DOOR_TOKEN),
          driveKv: Boolean(env.DRIVE_LISTINGS_KV),
          github: Boolean(env.GITHUB_TOKEN),
          callerTable: Boolean(env.CALLER_TOKEN_SHA256),
        },
      });
    }
    if (url.pathname === "/version") {
      if (req.method !== "GET") return json({ error: "method not allowed" }, 405);
      return json({ ok: true, service: SERVICE, version: version(env) });
    }
    if (url.pathname === "/search") {
      if (req.method !== "POST") return json({ error: "method not allowed" }, 405);
      return handleSearch(env, req, ctx);
    }
    return json({ error: "not found" }, 404);
  },
  // Keep the Drive listings snapshot fresh so a user search never has
  // to build it (#30686). Cadence matches the snapshot TTL.
  async scheduled(event, env, ctx) {
    if (env.DRIVE_LISTINGS_KV && env.DRIVE_DOOR_TOKEN) {
      ctx.waitUntil(refreshDriveSnapshot(env).catch(() => {}));
    }
  },
};
