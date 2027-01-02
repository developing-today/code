// Browser ↔ Host Graph Transport client for ID Explorer.
// Mirrors the four capability ops implemented in
// pkgs/id/crates/id-worlds/src/world_native/graph_services.rs:
//   - graph.query     -> /try/graph/api?op=query
//   - hints.suggest   -> /try/graph/api?op=hints
//   - activity.recent -> /try/graph/api?op=activity
//   - search.atlas    -> /try/graph/api?op=atlas
//
// When the host endpoint is offline, unavailable, or returns an error, each
// function degrades gracefully to localStorage cached graph triples
// (`id.app-graph-sync/v1:`) and optional live `appRecords`.

import { STORAGE_PREFIX } from "./graph-sync.mjs";

export const DEFAULT_GRAPH_API = "/try/graph/api";
export const DEFAULT_HOST_LIMIT = 16;
export const MAX_HOST_LIMIT = 64;
export const ACTIVITY_STORAGE_KEY = "id.player.activity/v1:";

const SUBJECT_PREFIX_TO_KIND = [
  ["id.issue-board/v1:issue:", "issue"],
  ["id.jira/v1:issue:", "issue"],
  ["id.workspace-pages/v1:page:", "page"],
  ["id.notion/v1:page:", "page"],
  ["id.vault/v1:note:", "note"],
  ["id.obsidian/v1:note:", "note"],
  ["id.bookmarks/v1:bookmark:", "bookmark"],
  ["id.checklist/v1:item:", "item"],
  ["id.todo/v1:task:", "task"],
  ["id.notebook/v1:cell:", "cell"],
  ["id.sheets/v1:sheet:", "sheet"],
  ["id.contacts/v1:contact:", "contact"],
  ["id.cal-personal/v1:event:", "event"],
  ["id.timers/v1:timer:", "timer"],
  ["id.sticky-didit/v1:sticky:", "sticky"],
  ["id.paste-vault/v1:paste:", "paste"],
  ["id.pastebin/v1:paste:", "paste"],
  ["id.pastebin-snippet/v1:paste:", "paste"],
  ["id.qotd/v1:quote:", "quote"],
  ["id.qotd/v1:daily:", "daily"],
  ["id.forums/v1:thread:", "thread"],
  ["id.phpbb/v1:thread:", "thread"],
  ["id.microblog/v1:post:", "post"],
  ["id.twitter/v1:post:", "post"],
  ["id.irc/v1:room:", "room"],
  ["id.irc/v1:message:", "message"],
  ["id.photo-feed/v1:photo:", "photo"],
  ["id.instagram/v1:photo:", "photo"],
  ["id.decks/v1:deck:", "deck"],
  ["id.study/v1:card:", "card"],
  ["id.default-view/v1:view:", "view"],
  ["id.core-graph/v1:node:", "node"],
  ["id.lounge/v1:room:", "room"],
  ["id.guildhall-frontier/v1:quest:", "quest"],
  ["id.atlas-notes/v1:note:", "atlas-note"],
  ["id.meeting-planner/v1:meeting:", "meeting"],
];

function clampLimit(raw, fallback = DEFAULT_HOST_LIMIT) {
  const n = Number(raw);
  if (!Number.isFinite(n) || n <= 0) return Math.min(fallback, MAX_HOST_LIMIT);
  return Math.max(1, Math.min(MAX_HOST_LIMIT, Math.floor(n)));
}

function getStorage(options) {
  if (options && "storage" in options) return options.storage;
  try {
    return typeof localStorage !== "undefined" ? localStorage : null;
  } catch {
    return null;
  }
}

function getFetch(options) {
  if (options && "fetchImpl" in options) return options.fetchImpl;
  return typeof fetch === "function" ? fetch.bind(globalThis) : null;
}

function compactRef(subject) {
  const s = String(subject || "").trim();
  for (const [prefix, kind] of SUBJECT_PREFIX_TO_KIND) {
    if (s.startsWith(prefix)) {
      return `${kind}:${s.slice(prefix.length)}`;
    }
  }
  return s;
}

function inferApp(subject) {
  const s = String(subject || "");
  if (s.startsWith("id.issue-board/") || s.startsWith("id.jira/")) return "issue-board";
  if (s.startsWith("id.workspace-pages/") || s.startsWith("id.notion/")) return "workspace-pages";
  if (s.startsWith("id.vault/") || s.startsWith("id.obsidian/")) return "vault";
  if (s.startsWith("id.bookmarks/")) return "bookmarks";
  if (s.startsWith("id.checklist/")) return "checklist";
  if (s.startsWith("id.todo/")) return "todo";
  if (s.startsWith("id.notebook/")) return "notebook";
  if (s.startsWith("id.sheets/")) return "sheets";
  if (s.startsWith("id.contacts/")) return "contacts";
  if (s.startsWith("id.cal-personal/")) return "cal-personal";
  if (s.startsWith("id.timers/")) return "timers";
  if (s.startsWith("id.sticky-didit/")) return "sticky-didit";
  if (s.startsWith("id.paste-vault/") || s.startsWith("id.pastebin/") || s.startsWith("id.pastebin-snippet/")) return "paste-vault";
  if (s.startsWith("id.qotd/")) return "qotd";
  if (s.startsWith("id.forums/") || s.startsWith("id.phpbb/")) return "forums";
  if (s.startsWith("id.microblog/") || s.startsWith("id.twitter/")) return "microblog";
  if (s.startsWith("id.irc/")) return "irc";
  if (s.startsWith("id.photo-feed/") || s.startsWith("id.instagram/")) return "photo-feed";
  if (s.startsWith("id.decks/")) return "decks";
  if (s.startsWith("id.study/")) return "study";
  if (s.startsWith("id.default-view/")) return "default-view";
  if (s.startsWith("id.core-graph/")) return "core-graph";
  if (s.startsWith("id.lounge/")) return "lounge";
  if (s.startsWith("id.guildhall-frontier/")) return "guildhall-frontier";
  if (s.startsWith("id.atlas-notes/")) return "atlas-notes";
  if (s.startsWith("id.meeting-planner/")) return "meeting-planner";
  return "graph";
}

function parseJsonString(raw) {
  try {
    const parsed = JSON.parse(raw);
    return typeof parsed === "string" ? parsed : String(parsed ?? "");
  } catch {
    return String(raw ?? "").replace(/^"|"$/g, "");
  }
}

/**
 * Read cached triples from `localStorage` under `id.app-graph-sync/v1:` and
 * normalize them into `{ nodes, edges }`.
 */
export function readLocalCachedGraph(storage) {
  const nodeMap = new Map();
  const edges = [];
  if (!storage || typeof storage.length !== "number" || typeof storage.key !== "function") {
    return { nodes: [], edges: [] };
  }
  const ingestLine = (line) => {
    const trimmed = String(line || "").trim();
    if (!trimmed) return;
    const parts = trimmed.split("\t");
    if (parts.length < 3) return;
    const [subject, predicate, ...rest] = parts;
    const objRaw = rest.join("\t");
    const app = inferApp(subject);
    if (!nodeMap.has(subject)) {
      nodeMap.set(subject, {
        id: subject,
        ref: compactRef(subject),
        label: compactRef(subject),
        app,
        source: "cache",
      });
    }
    const node = nodeMap.get(subject);
    if (predicate === "title" || predicate === "label" || predicate === "name") {
      const val = parseJsonString(objRaw);
      if (val) node.label = val;
    } else if (predicate === "links_to" || predicate === "depends_on" || predicate === "tagged") {
      const target = parseJsonString(objRaw);
      if (target) {
        edges.push({ from: subject, predicate, to: target });
      }
    }
  };
  try {
    for (let i = 0; i < storage.length; i += 1) {
      const k = storage.key(i);
      if (!k || !k.startsWith(STORAGE_PREFIX)) continue;
      const val = storage.getItem(k);
      if (!val) continue;
      let lines = [];
      try {
        const parsed = JSON.parse(val);
        if (Array.isArray(parsed)) {
          lines = parsed;
        } else if (typeof parsed?.snapshot === "string") {
          lines = parsed.snapshot.split(/\r?\n/);
        } else if (typeof parsed?.records === "string") {
          lines = parsed.records.split(/\r?\n/);
        } else if (typeof parsed === "string") {
          lines = parsed.split(/\r?\n/);
        }
      } catch {
        lines = val.split(/\r?\n/);
      }
      for (const line of lines) ingestLine(line);
    }
  } catch {
    // ignore storage access errors
  }
  return { nodes: Array.from(nodeMap.values()), edges };
}

function collectRecordItems(appRecords) {
  const items = [];
  if (!appRecords || typeof appRecords !== "object") return items;
  if (Array.isArray(appRecords.issues)) {
    for (const issue of appRecords.issues) {
      if (issue && issue.id != null) {
        items.push({
          ref: `issue:${issue.id}`,
          label: String(issue.title || `Issue ${issue.id}`),
          app: "issue-board",
          source: "board",
          detail: String(issue.status || "issue-board"),
        });
      }
    }
  }
  if (Array.isArray(appRecords.notes)) {
    for (const note of appRecords.notes) {
      const noteId = note?.id ?? note?.name;
      if (noteId != null) {
        items.push({
          ref: `note:${noteId}`,
          label: String(note.title || note.name || noteId),
          app: "vault",
          source: "graph",
          detail: "vault",
        });
      }
    }
  }
  if (Array.isArray(appRecords.pages)) {
    for (const page of appRecords.pages) {
      if (page && page.id != null) {
        items.push({
          ref: `page:${page.id}`,
          label: String(page.title || `Page ${page.id}`),
          app: "workspace-pages",
          source: "graph",
          detail: "workspace-pages",
        });
      }
    }
  }
  if (Array.isArray(appRecords.bookmarks)) {
    for (const bm of appRecords.bookmarks) {
      if (bm && bm.id != null) {
        items.push({
          ref: `bookmark:${bm.id}`,
          label: String(bm.title || bm.url || bm.id),
          app: "bookmarks",
          source: "graph",
          detail: "bookmarks",
        });
      }
    }
  }
  return items;
}

function readLocalActivity(storage, limit) {
  const entries = [];
  if (!storage || typeof storage.getItem !== "function") return entries;
  try {
    const raw = storage.getItem(ACTIVITY_STORAGE_KEY);
    if (!raw) return entries;
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed)) {
      for (const row of parsed) {
        if (!row || typeof row !== "object") continue;
        entries.push({
          ts_ms: Number(row.ts_ms || row.ts || 0),
          app: String(row.app || "app"),
          ref_id: String(row.ref_id || row.ref || ""),
          device: row.device ? String(row.device) : null,
          summary: String(row.summary || row.title || row.ref_id || "Activity"),
        });
      }
    }
  } catch {
    // ignore corrupt localStorage
  }
  entries.sort((a, b) => b.ts_ms - a.ts_ms);
  return entries.slice(0, limit);
}

async function hostGetJson(op, params, options = {}) {
  const fetchImpl = getFetch(options);
  if (!fetchImpl) return null;
  const apiBase = options.apiBase || DEFAULT_GRAPH_API;
  const search = new URLSearchParams();
  search.set("op", op);
  for (const [k, v] of Object.entries(params || {})) {
    if (v !== undefined && v !== null && String(v) !== "") {
      search.set(k, String(v));
    }
  }
  const url = `${apiBase}?${search.toString()}`;
  const controller = typeof AbortController === "function" ? new AbortController() : null;
  const timeoutMs = Number.isFinite(options.timeoutMs) ? options.timeoutMs : 4000;
  let timer = null;
  if (controller && timeoutMs > 0) {
    timer = setTimeout(() => controller.abort(), timeoutMs);
  }
  try {
    const res = await fetchImpl(url, {
      method: "GET",
      headers: { Accept: "application/json" },
      cache: "no-store",
      signal: controller ? controller.signal : undefined,
    });
    if (!res || !res.ok) return null;
    const data = await res.json();
    return data && typeof data === "object" ? data : null;
  } catch {
    return null;
  } finally {
    if (timer) clearTimeout(timer);
  }
}

export async function fetchGraphQuery(params = {}, options = {}) {
  const limit = clampLimit(params.limit);
  const q = String(params.q || "").trim();
  const data = await hostGetJson("query", { ...params, q, limit }, options);
  if (data && data.ok !== false && Array.isArray(data.nodes || data.rows)) {
    return {
      ok: true,
      op: "query",
      available: data.available !== false,
      offline: false,
      source: "host",
      nodes: Array.isArray(data.nodes) ? data.nodes.slice(0, limit) : [],
      edges: Array.isArray(data.edges) ? data.edges.slice(0, limit * 2) : [],
      rows: Array.isArray(data.rows) ? data.rows.slice(0, limit) : [],
    };
  }
  const cached = readLocalCachedGraph(getStorage(options));
  const recordItems = collectRecordItems(options.appRecords);
  const ql = q.toLowerCase();
  const mergedNodes = [
    ...cached.nodes,
    ...recordItems.map((r) => ({ id: r.ref, ref: r.ref, label: r.label, app: r.app, source: r.source })),
  ].filter((n) => !ql || `${n.ref} ${n.label} ${n.app}`.toLowerCase().includes(ql));
  return {
    ok: true,
    op: "query",
    available: mergedNodes.length > 0,
    offline: true,
    source: "cache",
    nodes: mergedNodes.slice(0, limit),
    edges: cached.edges.slice(0, limit * 2),
    rows: mergedNodes.slice(0, limit),
  };
}

export async function fetchHintsSuggest(params = {}, options = {}) {
  const limit = clampLimit(params.limit);
  const q = String(params.q || "").trim();
  const data = await hostGetJson("hints", { ...params, q, limit }, options);
  if (data && data.ok !== false && Array.isArray(data.hints || data.items)) {
    const raw = Array.isArray(data.hints) ? data.hints : data.items;
    return {
      ok: true,
      op: "hints",
      available: data.available !== false,
      offline: false,
      source: "host",
      hints: raw.slice(0, limit).map((h) => ({
        ref: String(h.ref || h.ref_id || h.id || ""),
        label: String(h.label || h.title || h.ref || h.ref_id || ""),
        source: String(h.source || "graph"),
        detail: String(h.detail || h.app || ""),
      })).filter((h) => h.ref),
    };
  }
  const cached = readLocalCachedGraph(getStorage(options));
  const recordItems = collectRecordItems(options.appRecords);
  const ql = q.toLowerCase();
  const seen = new Set();
  const hints = [];
  const push = (item) => {
    const ref = String(item.ref || "").trim();
    if (!ref || seen.has(ref)) return;
    const text = `${ref} ${item.label || ""} ${item.detail || item.app || ""}`.toLowerCase();
    if (ql && !text.includes(ql)) return;
    seen.add(ref);
    hints.push({
      ref,
      label: String(item.label || ref),
      source: String(item.source || "cache"),
      detail: String(item.detail || item.app || ""),
    });
  };
  for (const n of cached.nodes) push({ ref: n.ref, label: n.label, source: "cache", detail: n.app });
  for (const r of recordItems) push(r);
  return {
    ok: true,
    op: "hints",
    available: hints.length > 0,
    offline: true,
    source: "cache",
    hints: hints.slice(0, limit),
  };
}

export async function fetchActivityRecent(params = {}, options = {}) {
  const limit = clampLimit(params.limit);
  const data = await hostGetJson("activity", { ...params, limit }, options);
  if (data && data.ok !== false && Array.isArray(data.entries || data.items)) {
    const raw = Array.isArray(data.entries) ? data.entries : data.items;
    return {
      ok: true,
      op: "activity",
      available: data.available !== false,
      offline: false,
      source: "host",
      entries: raw.slice(0, limit),
    };
  }
  const storage = getStorage(options);
  const local = readLocalActivity(storage, limit);
  if (local.length > 0) {
    return {
      ok: true,
      op: "activity",
      available: true,
      offline: true,
      source: "cache",
      entries: local,
    };
  }
  const cached = readLocalCachedGraph(storage);
  const derived = cached.nodes.slice(0, limit).map((n) => ({
    ts_ms: 0,
    app: n.app,
    ref_id: n.ref,
    device: null,
    summary: `Cached ${n.app}: ${n.label}`,
  }));
  return {
    ok: true,
    op: "activity",
    available: derived.length > 0,
    offline: true,
    source: derived.length > 0 ? "cache" : "none",
    entries: derived,
  };
}

export async function fetchAtlasSearch(params = {}, options = {}) {
  const limit = clampLimit(params.limit);
  const q = String(params.q || "").trim();
  const data = await hostGetJson("atlas", { ...params, q, limit }, options);
  if (data && data.ok !== false && Array.isArray(data.hits)) {
    return {
      ok: true,
      op: "atlas",
      available: Boolean(data.available),
      offline: false,
      source: data.available ? "host" : "none",
      hits: data.hits.slice(0, limit),
      reason: data.reason || null,
    };
  }
  return {
    ok: true,
    op: "atlas",
    available: false,
    offline: true,
    source: "none",
    hits: [],
    reason: "atlas_backend_unavailable",
  };
}
