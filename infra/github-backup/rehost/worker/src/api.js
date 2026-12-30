// Freshness-tagged JSON query API (/api/v1/*) for fleet-git-rehost
// (#32234, IC-1 contract). Pure read-only views over the R2 manifests
// written by the publisher (refs.json, generations/<id>/manifest.json,
// and optional pulls.json). Zero npm dependencies.

import {
  buildTombstoneSet,
  classifyRef,
  computePackBytes,
  eligibleRefs,
  isSafeSegment,
} from "./protocol.js";

const JSON_HEADERS = {
  "content-type": "application/json; charset=utf-8",
  "cache-control": "public, max-age=15",
  "referrer-policy": "no-referrer",
};

const ERROR_HEADERS = {
  "content-type": "application/json; charset=utf-8",
  "cache-control": "no-store",
  "referrer-policy": "no-referrer",
};

const DEFAULT_SYNC_STALE_AFTER_SECONDS = 3600;
const DEFAULT_DAILY_STALE_AFTER_SECONDS = 93600;
const DEFAULT_REFS_LIMIT = 100;
const MAX_REFS_LIMIT = 500;
const DEFAULT_PULLS_LIMIT = 50;
const MAX_PULLS_LIMIT = 100;
const DEFAULT_META_LIMIT = 50;
const MAX_META_LIMIT = 100;
const MAX_PREFIX_LENGTH = 512;
const MAX_CURSOR_LENGTH = 2048;
const VALID_PULL_STATES = new Set(["open", "closed", "all"]);
const VALID_COMMENT_KINDS = new Set(["all", "issue", "review"]);
const VALID_COMPLETENESS = new Set(["unavailable", "partial", "complete"]);
const PULL_NUMBER_RE = /^[1-9]\d*$/;
const STRICT_INT_RE = /^[1-9]\d*$/;
const HEAD_SHA_RE = /^[0-9a-f]{7,40}$/i;

const utf8Encoder = new TextEncoder();
const utf8Decoder = new TextDecoder();

export function jsonOk(body, status = 200) {
  return new Response(JSON.stringify(body), { status, headers: JSON_HEADERS });
}

export function jsonError(body, status) {
  return new Response(JSON.stringify(body), { status, headers: ERROR_HEADERS });
}

function encodeBase64Url(str) {
  const bytes = utf8Encoder.encode(str);
  let bin = "";
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]);
  }
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

function decodeBase64Url(token) {
  if (
    typeof token !== "string" ||
    token.length === 0 ||
    token.length > MAX_CURSOR_LENGTH ||
    !/^[A-Za-z0-9_-]+$/.test(token)
  ) {
    throw new Error("invalid base64url token");
  }
  const padded = token.replace(/-/g, "+").replace(/_/g, "/");
  const mod = padded.length % 4;
  if (mod === 1) throw new Error("invalid base64url length");
  const bin = atob(mod === 0 ? padded : padded + "=".repeat(4 - mod));
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) {
    bytes[i] = bin.charCodeAt(i);
  }
  return utf8Decoder.decode(bytes);
}

/**
 * Compute IC-1 staleness fields for a manifest document.
 * Rule: stale = isNaN(Date.parse(generated_at)) || ((nowMs - parsed) / 1000 > stale_after_seconds)
 * Default stale_after_seconds is 3600 for "github-hosted-sync", else 93600.
 */
export function computeFreshness(doc, nowMs = Date.now()) {
  const sourceProvenance =
    typeof doc?.source_provenance === "string" && doc.source_provenance.length > 0
      ? doc.source_provenance
      : "github-hosted-daily";
  const staleAfterSeconds =
    typeof doc?.stale_after_seconds === "number" &&
    Number.isFinite(doc.stale_after_seconds) &&
    doc.stale_after_seconds >= 0
      ? doc.stale_after_seconds
      : sourceProvenance === "github-hosted-sync"
        ? DEFAULT_SYNC_STALE_AFTER_SECONDS
        : DEFAULT_DAILY_STALE_AFTER_SECONDS;
  const generatedAt = typeof doc?.generated_at === "string" ? doc.generated_at : null;
  const parsedMs = generatedAt !== null ? Date.parse(generatedAt) : NaN;
  if (Number.isNaN(parsedMs)) {
    return {
      generated_at: generatedAt,
      age_seconds: null,
      stale_after_seconds: staleAfterSeconds,
      stale: true,
      source_provenance: sourceProvenance,
    };
  }
  const elapsedSeconds = (nowMs - parsedMs) / 1000;
  return {
    generated_at: generatedAt,
    age_seconds: Math.max(0, Math.floor(elapsedSeconds)),
    stale_after_seconds: staleAfterSeconds,
    stale: elapsedSeconds > staleAfterSeconds,
    source_provenance: sourceProvenance,
  };
}

function parseStrictLimit(raw, defaultValue, maxValue) {
  if (raw === null) return { ok: true, value: defaultValue };
  if (!STRICT_INT_RE.test(raw)) return { ok: false, error: "invalid_limit" };
  const n = Number(raw);
  if (!Number.isSafeInteger(n) || n < 1 || n > maxValue) {
    return { ok: false, error: "invalid_limit" };
  }
  return { ok: true, value: n };
}

function encodeRefCursor(name, tombstoned) {
  return encodeBase64Url(JSON.stringify({ k: name, t: tombstoned ? 1 : 0 }));
}

function decodeRefCursor(raw) {
  try {
    const parsed = JSON.parse(decodeBase64Url(raw));
    if (
      !parsed ||
      typeof parsed !== "object" ||
      typeof parsed.k !== "string" ||
      (parsed.t !== 0 && parsed.t !== 1)
    ) {
      return null;
    }
    return { name: parsed.k, tombstoned: parsed.t };
  } catch {
    return null;
  }
}

function encodePullCursor(number) {
  return encodeBase64Url(JSON.stringify({ n: number }));
}

function decodePullCursor(raw) {
  try {
    const parsed = JSON.parse(decodeBase64Url(raw));
    if (!parsed || typeof parsed !== "object" || !Number.isSafeInteger(parsed.n) || parsed.n < 1) {
      return null;
    }
    return { number: parsed.n };
  } catch {
    return null;
  }
}

function compareRefEntries(a, b) {
  if (a.name < b.name) return -1;
  if (a.name > b.name) return 1;
  return (a.tombstoned ? 1 : 0) - (b.tombstoned ? 1 : 0);
}

function isPublicPull(raw) {
  if (!raw || typeof raw !== "object") return false;
  if (raw.visibility !== undefined && raw.visibility !== null && raw.visibility !== "public") {
    return false;
  }
  if (raw.private === true || raw.head_repo_private === true || raw.is_private_fork === true) {
    return false;
  }
  return true;
}

function normalizePull(raw) {
  const body = typeof raw.body === "string" ? raw.body : null;
  const visibility = typeof raw.visibility === "string" ? raw.visibility : null;
  const bodyAvailable =
    typeof raw.body_available === "boolean" ? raw.body_available : body !== null;
  return {
    number: Number(raw.number),
    title: typeof raw.title === "string" ? raw.title : "",
    body,
    body_available: bodyAvailable,
    visibility,
    state: typeof raw.state === "string" ? raw.state : "open",
    draft: Boolean(raw.draft),
    merged: Boolean(raw.merged),
    merged_at: typeof raw.merged_at === "string" ? raw.merged_at : null,
    head_ref: typeof raw.head_ref === "string" ? raw.head_ref : null,
    head_sha: typeof raw.head_sha === "string" ? raw.head_sha : null,
    head_repo: typeof raw.head_repo === "string" ? raw.head_repo : null,
    is_fork: Boolean(raw.is_fork ?? raw.fork),
    base_ref: typeof raw.base_ref === "string" ? raw.base_ref : null,
    labels: Array.isArray(raw.labels) ? raw.labels.filter((l) => typeof l === "string") : [],
    author: typeof raw.author === "string" ? raw.author : null,
    html_url: typeof raw.html_url === "string" ? raw.html_url : null,
    gh_updated_at: typeof raw.gh_updated_at === "string" ? raw.gh_updated_at : null,
  };
}

function encodeMetaCursor(sortKey, id) {
  return encodeBase64Url(JSON.stringify({ s: sortKey, i: id }));
}

function decodeMetaCursor(raw) {
  try {
    const parsed = JSON.parse(decodeBase64Url(raw));
    if (
      !parsed ||
      typeof parsed !== "object" ||
      typeof parsed.s !== "string" ||
      typeof parsed.i !== "string"
    ) {
      return null;
    }
    return { sortKey: parsed.s, id: parsed.i };
  } catch {
    return null;
  }
}

function compareMetaItems(a, b) {
  if (a.sortKey < b.sortKey) return -1;
  if (a.sortKey > b.sortKey) return 1;
  if (a.id < b.id) return -1;
  if (a.id > b.id) return 1;
  return 0;
}

function computeCompleteness(doc) {
  if (typeof doc?.completeness === "string" && VALID_COMPLETENESS.has(doc.completeness)) {
    return doc.completeness;
  }
  if (doc?.partial === true || doc?.truncated === true) {
    return "partial";
  }
  return "complete";
}

function isDeletedItem(raw) {
  return raw?.deleted === true || (typeof raw?.deleted_at === "string" && raw.deleted_at.length > 0);
}

function normalizeComment(raw) {
  const kind = raw.kind === "review" ? "review" : "issue";
  const createdAt = typeof raw.created_at === "string" ? raw.created_at : null;
  const updatedAt = typeof raw.updated_at === "string" ? raw.updated_at : createdAt;
  const edited =
    typeof raw.edited === "boolean"
      ? raw.edited
      : Boolean(createdAt && updatedAt && updatedAt > createdAt);
  const id = raw.id !== undefined && raw.id !== null ? raw.id : null;
  const item = {
    id,
    kind,
    body: typeof raw.body === "string" ? raw.body : null,
    author: typeof raw.author === "string" ? raw.author : null,
    html_url: typeof raw.html_url === "string" ? raw.html_url : null,
    created_at: createdAt,
    updated_at: updatedAt,
    edited,
  };
  if (kind === "review") {
    item.path = typeof raw.path === "string" ? raw.path : null;
    item.line = typeof raw.line === "number" && Number.isFinite(raw.line) ? Math.trunc(raw.line) : null;
    item.side = typeof raw.side === "string" ? raw.side : null;
    item.commit_id = typeof raw.commit_id === "string" ? raw.commit_id : null;
    item.in_reply_to_id =
      raw.in_reply_to_id !== undefined && raw.in_reply_to_id !== null ? raw.in_reply_to_id : null;
    item.thread_id = typeof raw.thread_id === "string" ? raw.thread_id : null;
    item.thread_resolved =
      typeof raw.thread_resolved === "boolean" ? raw.thread_resolved : null;
  }
  return item;
}

function normalizeReview(raw) {
  const submittedAt = typeof raw.submitted_at === "string" ? raw.submitted_at : null;
  const updatedAt = typeof raw.updated_at === "string" ? raw.updated_at : submittedAt;
  const edited =
    typeof raw.edited === "boolean"
      ? raw.edited
      : Boolean(submittedAt && updatedAt && updatedAt > submittedAt);
  return {
    id: raw.id !== undefined && raw.id !== null ? raw.id : null,
    state: typeof raw.state === "string" ? raw.state.toUpperCase() : null,
    body: typeof raw.body === "string" ? raw.body : null,
    author: typeof raw.author === "string" ? raw.author : null,
    commit_id: typeof raw.commit_id === "string" ? raw.commit_id : null,
    html_url: typeof raw.html_url === "string" ? raw.html_url : null,
    submitted_at: submittedAt,
    dismissed_at: typeof raw.dismissed_at === "string" ? raw.dismissed_at : null,
    edited,
  };
}

function normalizeCheck(raw) {
  return {
    id: raw.id !== undefined && raw.id !== null ? String(raw.id) : null,
    source: raw.source === "status" ? "status" : "check_run",
    name: typeof raw.name === "string" ? raw.name : null,
    app_slug: typeof raw.app_slug === "string" ? raw.app_slug : null,
    status: typeof raw.status === "string" ? raw.status : null,
    conclusion: typeof raw.conclusion === "string" ? raw.conclusion : null,
    summary: typeof raw.summary === "string" ? raw.summary : null,
    details_url: typeof raw.details_url === "string" ? raw.details_url : null,
    started_at: typeof raw.started_at === "string" ? raw.started_at : null,
    completed_at: typeof raw.completed_at === "string" ? raw.completed_at : null,
    updated_at: typeof raw.updated_at === "string" ? raw.updated_at : null,
    head_sha: typeof raw.head_sha === "string" ? raw.head_sha.toLowerCase() : null,
  };
}

/** Detect raw path traversal or encoded separators before URL normalization masks them. */
export function hasUnsafePathChars(rawUrl) {
  if (typeof rawUrl !== "string") return true;
  const schemeEnd = rawUrl.indexOf("://");
  const pathStart = schemeEnd === -1 ? 0 : rawUrl.indexOf("/", schemeEnd + 3);
  if (pathStart === -1) return false;
  const queryStart = rawUrl.indexOf("?", pathStart);
  const hashStart = rawUrl.indexOf("#", pathStart);
  let pathEnd = rawUrl.length;
  if (queryStart !== -1 && queryStart < pathEnd) pathEnd = queryStart;
  if (hashStart !== -1 && hashStart < pathEnd) pathEnd = hashStart;
  const rawPath = rawUrl.slice(pathStart, pathEnd);
  if (rawPath.includes("\\") || rawPath.includes("\0")) return true;
  if (/(?:^|\/)\.\.(?:\/|$)/.test(rawPath)) return true;
  if (/%(?:25)*(?:2e|2f|5c|00)/i.test(rawPath)) {
    return true;
  }
  return false;
}

async function loadPullsDoc(env, owner, repo) {
  if (!env?.REHOST?.get) return null;
  let obj;
  try {
    obj = await env.REHOST.get(`${owner}/${repo}/pulls.json`);
  } catch {
    return null;
  }
  if (!obj) return null;
  try {
    const doc = await obj.json();
    if (!doc || typeof doc !== "object" || Array.isArray(doc) || !Array.isArray(doc.pulls)) {
      return null;
    }
    return doc;
  } catch {
    return null;
  }
}

async function loadPullMetaDoc(env, owner, repo, number) {
  if (!env?.REHOST?.get) return null;
  let obj;
  try {
    obj = await env.REHOST.get(`${owner}/${repo}/pulls-meta/${number}.json`);
  } catch {
    return null;
  }
  if (!obj) return null;
  try {
    const doc = await obj.json();
    if (!doc || typeof doc !== "object" || Array.isArray(doc)) {
      return null;
    }
    return doc;
  } catch {
    return null;
  }
}

export function buildStatusPayload(repo, doc, env, nowMs = Date.now()) {
  const freshness = computeFreshness(doc, nowMs);
  const eligible = eligibleRefs(doc);
  let headsCount = 0;
  let tagsCount = 0;
  let pullRefsCount = 0;
  for (const ref of eligible) {
    const kind = classifyRef(ref.name);
    if (kind === "head") headsCount += 1;
    else if (kind === "tag") tagsCount += 1;
    else if (kind === "pull") pullRefsCount += 1;
  }
  const tombstonesCount = buildTombstoneSet(doc).size;
  const offlineMode = Boolean(
    env?.OFFLINE_MODE === "true" || env?.OFFLINE_MODE === "1" || doc.offline_mode === true,
  );
  return {
    ok: true,
    repo,
    read_only: true,
    offline_mode: offlineMode,
    generation_id: typeof doc.generation_id === "string" ? doc.generation_id : null,
    head_ref: typeof doc.head_ref === "string" ? doc.head_ref : null,
    head: typeof doc.head === "string" ? doc.head : null,
    generated_at: freshness.generated_at,
    age_seconds: freshness.age_seconds,
    stale_after_seconds: freshness.stale_after_seconds,
    stale: freshness.stale,
    refs_count: eligible.length,
    heads_count: headsCount,
    tags_count: tagsCount,
    pull_refs_count: pullRefsCount,
    tombstones_count: tombstonesCount,
    source_provenance: freshness.source_provenance,
    pack_bytes: computePackBytes(doc),
    incremental: doc.incremental === true,
  };
}

/**
 * Route all /api/v1/* requests.
 * deps: { publishedRepos: string[], loadDoc: (env, owner, repo) => Promise<object|null>, now?: () => number }
 */
export async function handleApiV1(request, url, parts, env, deps) {
  if (request.method !== "GET") {
    return jsonError({ ok: false, error: "method_not_allowed" }, 405);
  }
  if (hasUnsafePathChars(request.url)) {
    return jsonError({ ok: false, error: "invalid_path" }, 400);
  }

  const nowMs = typeof deps.now === "function" ? deps.now() : Date.now();
  const publishedSet = new Set(deps.publishedRepos);

  // GET /api/v1/repos
  if (parts.length === 3 && parts[2] === "repos") {
    const repos = await Promise.all(
      deps.publishedRepos.map(async (repo) => {
        const [owner, name] = repo.split("/");
        const doc = await deps.loadDoc(env, owner, name);
        if (!doc) {
          return {
            repo,
            head: null,
            head_ref: null,
            generated_at: null,
            stale: true,
            read_only: true,
          };
        }
        const freshness = computeFreshness(doc, nowMs);
        return {
          repo,
          head: typeof doc.head === "string" ? doc.head : null,
          head_ref: typeof doc.head_ref === "string" ? doc.head_ref : null,
          generated_at: freshness.generated_at,
          stale: freshness.stale,
          read_only: true,
        };
      }),
    );
    return jsonOk({ ok: true, service: "fleet-git-rehost", repos });
  }

  // All remaining routes require /api/v1/<owner>/<repo>/...
  if (parts.length < 5) {
    return jsonError({ ok: false, error: "not_found" }, 404);
  }
  const owner = parts[2];
  const name = parts[3];
  if (!isSafeSegment(owner) || !isSafeSegment(name)) {
    return jsonError({ ok: false, error: "invalid_repo" }, 400);
  }
  const repo = `${owner}/${name}`;
  if (!publishedSet.has(repo)) {
    return jsonError({ ok: false, error: "repo_not_found" }, 404);
  }

  // GET /api/v1/<owner>/<repo>/status
  if (parts.length === 5 && parts[4] === "status") {
    const doc = await deps.loadDoc(env, owner, name);
    if (!doc) {
      return jsonError(
        { ok: false, error: "manifest_unavailable", stale: true, read_only: true },
        503,
      );
    }
    return jsonOk(buildStatusPayload(repo, doc, env, nowMs));
  }

  // GET /api/v1/<owner>/<repo>/refs?prefix=&cursor=&limit=&include_tombstones=1
  if (parts.length === 5 && parts[4] === "refs") {
    const prefix = url.searchParams.get("prefix") ?? "";
    if (prefix.length > MAX_PREFIX_LENGTH || prefix.includes("\0")) {
      return jsonError({ ok: false, error: "invalid_prefix" }, 400);
    }
    const limitResult = parseStrictLimit(
      url.searchParams.get("limit"),
      DEFAULT_REFS_LIMIT,
      MAX_REFS_LIMIT,
    );
    if (!limitResult.ok) {
      return jsonError({ ok: false, error: limitResult.error }, 400);
    }
    const includeTombstonesRaw = url.searchParams.get("include_tombstones");
    let includeTombstones = false;
    if (includeTombstonesRaw !== null) {
      if (includeTombstonesRaw === "1" || includeTombstonesRaw === "true") {
        includeTombstones = true;
      } else if (
        includeTombstonesRaw !== "" &&
        includeTombstonesRaw !== "0" &&
        includeTombstonesRaw !== "false"
      ) {
        return jsonError({ ok: false, error: "invalid_include_tombstones" }, 400);
      }
    }
    const cursorRaw = url.searchParams.get("cursor");
    let after = null;
    if (cursorRaw !== null && cursorRaw !== "") {
      after = decodeRefCursor(cursorRaw);
      if (!after) {
        return jsonError({ ok: false, error: "invalid_cursor" }, 400);
      }
    }

    const doc = await deps.loadDoc(env, owner, name);
    if (!doc) {
      return jsonError(
        { ok: false, error: "manifest_unavailable", stale: true, read_only: true },
        503,
      );
    }
    const freshness = computeFreshness(doc, nowMs);
    const items = eligibleRefs(doc)
      .filter((ref) => ref.name.startsWith(prefix))
      .map((ref) => ({
        name: ref.name,
        oid: ref.oid,
        kind: classifyRef(ref.name),
      }));

    if (includeTombstones && Array.isArray(doc.tombstones)) {
      for (const entry of doc.tombstones) {
        if (!entry || typeof entry !== "object" || typeof entry.ref !== "string") continue;
        if (!entry.ref.startsWith(prefix)) continue;
        items.push({
          name: entry.ref,
          oid: typeof entry.last_oid === "string" ? entry.last_oid : null,
          kind: classifyRef(entry.ref),
          tombstoned: true,
          deleted_at: typeof entry.deleted_at === "string" ? entry.deleted_at : null,
        });
      }
    }

    items.sort(compareRefEntries);
    const filtered = after ? items.filter((item) => compareRefEntries(item, after) > 0) : items;
    const page = filtered.slice(0, limitResult.value);
    const hasMore = filtered.length > limitResult.value;
    const last = page.length > 0 ? page[page.length - 1] : null;
    const nextCursor = hasMore && last ? encodeRefCursor(last.name, Boolean(last.tombstoned)) : null;

    return jsonOk({
      ok: true,
      repo,
      generation_id: typeof doc.generation_id === "string" ? doc.generation_id : null,
      generated_at: freshness.generated_at,
      stale: freshness.stale,
      refs: page,
      next_cursor: nextCursor,
    });
  }

  // GET /api/v1/<owner>/<repo>/pulls?state=open|closed|all&cursor=&limit=
  if (parts.length === 5 && parts[4] === "pulls") {
    const state = url.searchParams.get("state") ?? "open";
    if (!VALID_PULL_STATES.has(state)) {
      return jsonError({ ok: false, error: "invalid_state" }, 400);
    }
    const limitResult = parseStrictLimit(
      url.searchParams.get("limit"),
      DEFAULT_PULLS_LIMIT,
      MAX_PULLS_LIMIT,
    );
    if (!limitResult.ok) {
      return jsonError({ ok: false, error: limitResult.error }, 400);
    }
    const cursorRaw = url.searchParams.get("cursor");
    let after = null;
    if (cursorRaw !== null && cursorRaw !== "") {
      after = decodePullCursor(cursorRaw);
      if (!after) {
        return jsonError({ ok: false, error: "invalid_cursor" }, 400);
      }
    }

    const pullsDoc = await loadPullsDoc(env, owner, name);
    if (!pullsDoc) {
      return jsonOk({
        ok: true,
        repo,
        generated_at: null,
        stale: true,
        source: "unavailable",
        pulls: [],
        next_cursor: null,
      });
    }
    const freshness = computeFreshness(pullsDoc, nowMs);
    const items = pullsDoc.pulls
      .filter(
        (p) =>
          p &&
          typeof p === "object" &&
          Number.isSafeInteger(Number(p.number)) &&
          Number(p.number) > 0 &&
          isPublicPull(p),
      )
      .map(normalizePull)
      .filter((p) => state === "all" || p.state === state)
      .sort((a, b) => b.number - a.number);

    const filtered = after ? items.filter((p) => p.number < after.number) : items;
    const page = filtered.slice(0, limitResult.value);
    const hasMore = filtered.length > limitResult.value;
    const nextCursor =
      hasMore && page.length > 0 ? encodePullCursor(page[page.length - 1].number) : null;

    return jsonOk({
      ok: true,
      repo,
      generated_at: freshness.generated_at,
      stale: freshness.stale,
      source: "pulls_manifest",
      pulls: page,
      next_cursor: nextCursor,
    });
  }

  // GET /api/v1/<owner>/<repo>/pulls/<number>
  if (parts.length === 6 && parts[4] === "pulls") {
    const rawNum = parts[5];
    if (!PULL_NUMBER_RE.test(rawNum)) {
      return jsonError({ ok: false, error: "invalid_pull_number" }, 400);
    }
    const targetNum = Number(rawNum);
    if (!Number.isSafeInteger(targetNum)) {
      return jsonError({ ok: false, error: "invalid_pull_number" }, 400);
    }
    const pullsDoc = await loadPullsDoc(env, owner, name);
    if (!pullsDoc) {
      return jsonError(
        {
          ok: false,
          error: "pull_not_found",
          stale: true,
          generated_at: null,
          source_provenance: "unavailable",
        },
        404,
      );
    }
    const freshness = computeFreshness(pullsDoc, nowMs);
    const found = pullsDoc.pulls.find(
      (p) => p && typeof p === "object" && Number(p.number) === targetNum,
    );
    if (!found || !isPublicPull(found)) {
      return jsonError(
        {
          ok: false,
          error: "pull_not_found",
          stale: freshness.stale,
          generated_at: freshness.generated_at,
          source_provenance: freshness.source_provenance,
        },
        404,
      );
    }
    return jsonOk({
      ok: true,
      repo,
      ...normalizePull(found),
      stale: freshness.stale,
      generated_at: freshness.generated_at,
      source_provenance: freshness.source_provenance,
    });
  }

  // GET /api/v1/<owner>/<repo>/pulls/<number>/{comments,reviews,checks}
  if (parts.length === 7 && parts[4] === "pulls") {
    const rawNum = parts[5];
    const sub = parts[6];
    if (sub !== "comments" && sub !== "reviews" && sub !== "checks") {
      return jsonError({ ok: false, error: "not_found" }, 404);
    }
    if (!PULL_NUMBER_RE.test(rawNum)) {
      return jsonError({ ok: false, error: "invalid_pull_number" }, 400);
    }
    const targetNum = Number(rawNum);
    if (!Number.isSafeInteger(targetNum)) {
      return jsonError({ ok: false, error: "invalid_pull_number" }, 400);
    }
    const limitResult = parseStrictLimit(
      url.searchParams.get("limit"),
      DEFAULT_META_LIMIT,
      MAX_META_LIMIT,
    );
    if (!limitResult.ok) {
      return jsonError({ ok: false, error: limitResult.error }, 400);
    }
    const cursorRaw = url.searchParams.get("cursor");
    let after = null;
    if (cursorRaw !== null && cursorRaw !== "") {
      after = decodeMetaCursor(cursorRaw);
      if (!after) {
        return jsonError({ ok: false, error: "invalid_cursor" }, 400);
      }
    }

    if (sub === "comments") {
      const kind = url.searchParams.get("kind") ?? "all";
      if (!VALID_COMMENT_KINDS.has(kind)) {
        return jsonError({ ok: false, error: "invalid_kind" }, 400);
      }
      const metaDoc = await loadPullMetaDoc(env, owner, name, targetNum);
      if (!metaDoc) {
        return jsonOk({
          ok: true,
          repo,
          number: targetNum,
          kind,
          completeness: "unavailable",
          stale: true,
          source: "unavailable",
          generated_at: null,
          comments: [],
          next_cursor: null,
        });
      }
      if (!isPublicPull(metaDoc)) {
        return jsonError({ ok: false, error: "pull_not_found" }, 404);
      }
      const freshness = computeFreshness(metaDoc, nowMs);
      const rawList = Array.isArray(metaDoc.comments) ? metaDoc.comments : [];
      const items = rawList
        .filter((c) => c && typeof c === "object" && !isDeletedItem(c))
        .map(normalizeComment)
        .filter((c) => kind === "all" || c.kind === kind)
        .map((c) => ({
          sortKey: c.created_at ?? "",
          id: c.id !== null ? String(c.id) : "",
          value: c,
        }))
        .sort(compareMetaItems);
      const filtered = after ? items.filter((it) => compareMetaItems(it, after) > 0) : items;
      const page = filtered.slice(0, limitResult.value);
      const hasMore = filtered.length > limitResult.value;
      const last = page.length > 0 ? page[page.length - 1] : null;
      return jsonOk({
        ok: true,
        repo,
        number: targetNum,
        kind,
        completeness: computeCompleteness(metaDoc),
        stale: freshness.stale,
        source: "pulls_meta_manifest",
        generated_at: freshness.generated_at,
        comments: page.map((it) => it.value),
        next_cursor: hasMore && last ? encodeMetaCursor(last.sortKey, last.id) : null,
      });
    }

    if (sub === "reviews") {
      const metaDoc = await loadPullMetaDoc(env, owner, name, targetNum);
      if (!metaDoc) {
        return jsonOk({
          ok: true,
          repo,
          number: targetNum,
          completeness: "unavailable",
          stale: true,
          source: "unavailable",
          generated_at: null,
          reviews: [],
          next_cursor: null,
        });
      }
      if (!isPublicPull(metaDoc)) {
        return jsonError({ ok: false, error: "pull_not_found" }, 404);
      }
      const freshness = computeFreshness(metaDoc, nowMs);
      const rawList = Array.isArray(metaDoc.reviews) ? metaDoc.reviews : [];
      const items = rawList
        .filter((r) => r && typeof r === "object" && !isDeletedItem(r))
        .map(normalizeReview)
        .map((r) => ({
          sortKey: r.submitted_at ?? "",
          id: r.id !== null ? String(r.id) : "",
          value: r,
        }))
        .sort(compareMetaItems);
      const filtered = after ? items.filter((it) => compareMetaItems(it, after) > 0) : items;
      const page = filtered.slice(0, limitResult.value);
      const hasMore = filtered.length > limitResult.value;
      const last = page.length > 0 ? page[page.length - 1] : null;
      return jsonOk({
        ok: true,
        repo,
        number: targetNum,
        completeness: computeCompleteness(metaDoc),
        stale: freshness.stale,
        source: "pulls_meta_manifest",
        generated_at: freshness.generated_at,
        reviews: page.map((it) => it.value),
        next_cursor: hasMore && last ? encodeMetaCursor(last.sortKey, last.id) : null,
      });
    }

    // sub === "checks"
    const rawHeadSha = url.searchParams.get("head_sha");
    let requestedHeadSha = null;
    if (rawHeadSha !== null && rawHeadSha !== "") {
      if (!HEAD_SHA_RE.test(rawHeadSha)) {
        return jsonError({ ok: false, error: "invalid_head_sha" }, 400);
      }
      requestedHeadSha = rawHeadSha.toLowerCase();
    }
    const metaDoc = await loadPullMetaDoc(env, owner, name, targetNum);
    if (!metaDoc) {
      return jsonOk({
        ok: true,
        repo,
        number: targetNum,
        head_sha: null,
        requested_head_sha: requestedHeadSha,
        head_sha_mismatch: false,
        completeness: "unavailable",
        stale: true,
        source: "unavailable",
        generated_at: null,
        checks: [],
        next_cursor: null,
      });
    }
    if (!isPublicPull(metaDoc)) {
      return jsonError({ ok: false, error: "pull_not_found" }, 404);
    }
    const freshness = computeFreshness(metaDoc, nowMs);
    const mirroredHeadSha =
      typeof metaDoc.head_sha === "string" && metaDoc.head_sha.length > 0
        ? metaDoc.head_sha.toLowerCase()
        : null;
    const headShaMismatch =
      requestedHeadSha !== null &&
      (mirroredHeadSha === null ||
        !(
          mirroredHeadSha === requestedHeadSha ||
          (requestedHeadSha.length < mirroredHeadSha.length &&
            mirroredHeadSha.startsWith(requestedHeadSha))
        ));
    if (headShaMismatch) {
      return jsonOk({
        ok: true,
        repo,
        number: targetNum,
        head_sha: mirroredHeadSha,
        requested_head_sha: requestedHeadSha,
        head_sha_mismatch: true,
        completeness: computeCompleteness(metaDoc),
        stale: freshness.stale,
        source: "pulls_meta_manifest",
        generated_at: freshness.generated_at,
        checks: [],
        next_cursor: null,
      });
    }
    const rawList = Array.isArray(metaDoc.checks) ? metaDoc.checks : [];
    const items = rawList
      .filter((c) => {
        if (!c || typeof c !== "object" || isDeletedItem(c)) return false;
        if (mirroredHeadSha && typeof c.head_sha === "string") {
          return c.head_sha.toLowerCase() === mirroredHeadSha;
        }
        return true;
      })
      .map(normalizeCheck)
      .map((c) => ({
        sortKey: `${c.source}:${c.name ?? ""}`,
        id: c.id ?? "",
        value: c,
      }))
      .sort(compareMetaItems);
    const filtered = after ? items.filter((it) => compareMetaItems(it, after) > 0) : items;
    const page = filtered.slice(0, limitResult.value);
    const hasMore = filtered.length > limitResult.value;
    const last = page.length > 0 ? page[page.length - 1] : null;
    return jsonOk({
      ok: true,
      repo,
      number: targetNum,
      head_sha: mirroredHeadSha,
      requested_head_sha: requestedHeadSha,
      head_sha_mismatch: false,
      completeness: computeCompleteness(metaDoc),
      stale: freshness.stale,
      source: "pulls_meta_manifest",
      generated_at: freshness.generated_at,
      checks: page.map((it) => it.value),
      next_cursor: hasMore && last ? encodeMetaCursor(last.sortKey, last.id) : null,
    });
  }

  return jsonError({ ok: false, error: "not_found" }, 404);
}
