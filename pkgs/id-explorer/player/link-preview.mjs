/**
 * Lightweight mini preview popover window (`.id-link-preview`) for rendered
 * `[[ref]]` and `@ref(...)` tokens.
 *
 * Triggered on hover, focus, or click. Displays title, kind badge, snippet text,
 * SHA/version chip, and action buttons: `Open`, `Pin Snapshot`, `Inspect in Graph`.
 * Backed by `graph-client.mjs` cache with graceful offline fallback.
 */

import { fetchGraphQuery, readLocalCachedGraph } from "./graph-client.mjs";
import { parseDirectives, digestStr } from "./transclude.mjs";

/**
 * Normalize a raw link token (`[[ref]]`, `![[ref]]`, `@ref(target="...")`, or
 * bare `issue:ID-1`) into `{ ref, kind, targetSha, args }`.
 */
export function normalizePreviewTarget(raw) {
  const s = String(raw || "").trim();
  if (!s) return { ref: "", kind: "unknown", targetSha: "", args: [] };

  const parsed = parseDirectives(s);
  if (parsed.ok && parsed.directives.length > 0) {
    const d = parsed.directives[0];
    const shaArg = (d.args || []).find((a) => a.key === "sha");
    const colon = d.target.indexOf(":");
    const kind = colon > 0 ? d.target.slice(0, colon) : d.kind === "Embed" ? "embed" : "ref";
    return {
      ref: d.target,
      kind,
      targetSha: shaArg ? shaArg.value : "",
      args: d.args || [],
    };
  }

  const colon = s.indexOf(":");
  const kind = colon > 0 ? s.slice(0, colon) : "ref";
  return { ref: s, kind, targetSha: "", args: [] };
}

function getStorageSafe(options) {
  if (options && "storage" in options) return options.storage;
  try {
    return typeof localStorage !== "undefined" ? localStorage : null;
  } catch {
    return null;
  }
}

function lookupLocalRecord(ref, localRecords) {
  if (!localRecords || typeof localRecords !== "object") return null;
  const bareId = ref.includes(":") ? ref.slice(ref.indexOf(":") + 1) : ref;
  const collections = [
    { key: "notes", kind: "note", app: "vault" },
    { key: "issues", kind: "issue", app: "issue-board" },
    { key: "pages", kind: "page", app: "workspace-pages" },
    { key: "bookmarks", kind: "bookmark", app: "bookmarks" },
    { key: "items", kind: "item", app: "checklist" },
    { key: "cells", kind: "cell", app: "notebook" },
    { key: "quotes", kind: "quote", app: "qotd" },
    { key: "threads", kind: "thread", app: "forums" },
    { key: "posts", kind: "post", app: "microblog" },
    { key: "messages", kind: "message", app: "irc" },
    { key: "photos", kind: "photo", app: "photo-feed" },
    { key: "contacts", kind: "contact", app: "contacts" },
    { key: "timers", kind: "timer", app: "timers" },
    { key: "events", kind: "event", app: "cal-personal" },
    { key: "stickies", kind: "sticky", app: "sticky-didit" },
    { key: "pastes", kind: "paste", app: "paste-vault" },
    { key: "decks", kind: "deck", app: "decks" },
    { key: "cards", kind: "card", app: "study" },
  ];
  for (const col of collections) {
    const list = localRecords[col.key];
    if (!Array.isArray(list)) continue;
    for (const item of list) {
      if (!item || typeof item !== "object") continue;
      const itemId = String(item.id ?? item.name ?? "");
      if (itemId && (itemId === bareId || `${col.kind}:${itemId}` === ref)) {
        const snippet = String(
          item.content || item.body || item.summary || item.description || item.url || "",
        )
          .replace(/\s+/g, " ")
          .trim()
          .slice(0, 180);
        return {
          ref: `${col.kind}:${itemId}`,
          title: String(item.title || item.name || itemId),
          kind: col.kind,
          app: col.app,
          snippet: snippet || `Stored ${col.kind} in ${col.app}.`,
          sha: String(item.sha || item.targetSha || digestStr(snippet || itemId).slice(0, 12)),
          source: "local",
          offline: false,
        };
      }
    }
  }
  return null;
}

/**
 * Resolve preview metadata for `rawRef` using cache, local records,
 * `readLocalCachedGraph()`, and optional live `fetchGraphQuery`.
 */
export async function resolvePreviewData(rawRef, options = {}) {
  const norm = normalizePreviewTarget(rawRef);
  const ref = norm.ref;
  if (!ref) {
    return {
      ref: "",
      title: "Unknown reference",
      kind: "unknown",
      app: "unknown",
      snippet: "No target specified.",
      sha: "",
      source: "none",
      offline: true,
    };
  }

  // 1. Explicit caller cache (Map or plain object)
  if (options.cache) {
    const hit =
      options.cache instanceof Map
        ? options.cache.get(ref)
        : typeof options.cache === "object"
          ? options.cache[ref]
          : null;
    if (hit && typeof hit === "object") {
      return {
        ref,
        title: String(hit.title || hit.label || ref),
        kind: String(hit.kind || norm.kind || "ref"),
        app: String(hit.app || "graph"),
        snippet: String(hit.snippet || hit.detail || hit.content || "").slice(0, 180),
        sha: String(norm.targetSha || hit.sha || hit.targetSha || ""),
        source: String(hit.source || "cache"),
        offline: Boolean(hit.offline),
      };
    }
  }

  // 2. Live local app records (notes, issues, pages, bookmarks)
  const localHit = lookupLocalRecord(ref, options.localRecords);
  if (localHit) {
    return {
      ...localHit,
      sha: norm.targetSha || localHit.sha,
    };
  }

  // 3. Cached graph triples in localStorage (`id.app-graph-sync/v1:`)
  const cached = readLocalCachedGraph(getStorageSafe(options));
  const cachedNode = cached.nodes.find((n) => n.ref === ref || n.id === ref);
  if (cachedNode) {
    return {
      ref: cachedNode.ref,
      title: cachedNode.label || cachedNode.ref,
      kind: norm.kind || cachedNode.app || "graph",
      app: cachedNode.app || "graph",
      snippet: `Cached node from ${cachedNode.app}.`,
      sha: norm.targetSha || digestStr(cachedNode.ref).slice(0, 12),
      source: "cache",
      offline: Boolean(options.offline),
    };
  }

  // 4. Optional live host query via graph-client.mjs
  if (!options.offline && options.useHost !== false) {
    const queryFn =
      typeof options.fetchGraphQuery === "function"
        ? options.fetchGraphQuery
        : fetchGraphQuery;
    try {
      const res = await queryFn(
        { q: ref, limit: 4 },
        {
          storage: getStorageSafe(options),
          appRecords: options.localRecords,
          apiBase: options.apiBase,
          fetchImpl: options.fetchImpl,
          timeoutMs: options.timeoutMs ?? 2500,
        },
      );
      const node = (res?.nodes || []).find(
        (n) => n.ref === ref || n.id === ref || n.label === ref,
      );
      if (node) {
        return {
          ref: String(node.ref || node.id || ref),
          title: String(node.label || node.title || ref),
          kind: String(node.kind || norm.kind || "graph"),
          app: String(node.app || "graph"),
          snippet: String(node.snippet || node.detail || `Graph node in ${node.app || "host"}.`).slice(0, 180),
          sha: String(norm.targetSha || node.sha || digestStr(String(node.ref || ref)).slice(0, 12)),
          source: res.offline ? "cache" : "host",
          offline: Boolean(res.offline),
        };
      }
    } catch {
      // Graceful offline fallback below.
    }
  }

  // 5. Graceful offline fallback
  return {
    ref,
    title: ref,
    kind: norm.kind || "ref",
    app: "unknown",
    snippet: "Preview unavailable offline.",
    sha: norm.targetSha || "",
    source: "offline",
    offline: true,
  };
}

/**
 * Create a lightweight mini preview popover controller (`.id-link-preview`).
 */
export function createLinkPreview(options = {}) {
  const doc = options.doc || (typeof document !== "undefined" ? document : null);
  if (!doc) {
    return {
      el: null,
      show: async () => null,
      hide: () => {},
      destroy: () => {},
    };
  }

  const host = options.container || doc.body;
  if (!host) {
    return {
      el: null,
      getData: () => null,
      show: async () => null,
      hide: () => {},
      destroy: () => {},
    };
  }
  const mount = (parent, child) => {
    if (typeof parent.append === "function") parent.append(child);
    else parent.appendChild(child);
  };

  const popover = doc.createElement("div");
  popover.className = "id-link-preview";
  popover.setAttribute("role", "dialog");
  popover.setAttribute("aria-label", "Link preview");
  popover.hidden = true;
  mount(host, popover);

  let reqSeq = 0;
  let currentData = null;

  function hide() {
    popover.hidden = true;
    currentData = null;
    while (popover.firstChild) popover.removeChild(popover.firstChild);
  }

  function positionNear(anchorEl) {
    if (!anchorEl || typeof anchorEl.getBoundingClientRect !== "function") return;
    const rect = anchorEl.getBoundingClientRect();
    const top = Math.max(8, Math.round(rect.bottom + 6));
    const left = Math.max(8, Math.round(rect.left));
    if (popover.style) {
      popover.style.top = `${top}px`;
      popover.style.left = `${left}px`;
    }
  }

  function render(data) {
    while (popover.firstChild) popover.removeChild(popover.firstChild);

    const head = doc.createElement("div");
    head.className = "id-lp-head";

    const title = doc.createElement("span");
    title.className = "id-lp-title";
    title.textContent = data.title || data.ref;
    mount(head, title);

    const kind = doc.createElement("span");
    kind.className = `id-lp-kind id-lp-kind-${String(data.kind || "ref").replace(/[^a-z0-9_-]/gi, "")}`;
    kind.textContent = data.kind || "ref";
    mount(head, kind);

    const closeBtn = doc.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "id-lp-close";
    closeBtn.textContent = "×";
    closeBtn.setAttribute("aria-label", "Close preview");
    closeBtn.addEventListener("click", hide);
    mount(head, closeBtn);

    mount(popover, head);

    const meta = doc.createElement("div");
    meta.className = "id-lp-meta";

    const refChip = doc.createElement("span");
    refChip.className = "id-lp-ref";
    refChip.textContent = data.ref;
    mount(meta, refChip);

    if (data.sha) {
      const shaChip = doc.createElement("span");
      shaChip.className = "id-lp-sha";
      shaChip.textContent = `sha:${data.sha.slice(0, 8)}`;
      shaChip.title = data.sha;
      mount(meta, shaChip);
    }

    if (data.offline) {
      const offChip = doc.createElement("span");
      offChip.className = "id-lp-offline";
      offChip.textContent = "offline";
      mount(meta, offChip);
    }
    mount(popover, meta);

    const snippet = doc.createElement("p");
    snippet.className = "id-lp-snippet";
    snippet.textContent = data.snippet || "No preview text available.";
    mount(popover, snippet);

    const actions = doc.createElement("div");
    actions.className = "id-lp-actions";

    const mkBtn = (label, cls, cb) => {
      const btn = doc.createElement("button");
      btn.type = "button";
      btn.className = `id-lp-btn ${cls}`;
      btn.textContent = label;
      btn.addEventListener("click", () => {
        if (typeof cb === "function") cb(data);
        hide();
      });
      return btn;
    };

    mount(actions, mkBtn("Open", "id-lp-open", options.onOpen));
    mount(actions, mkBtn("Pin Snapshot", "id-lp-pin", options.onPin));
    mount(
      actions,
      mkBtn("Inspect in Graph", "id-lp-graph", options.onInspectGraph),
    );
    mount(popover, actions);

    popover.hidden = false;
  }

  async function show(anchorEl, rawRef, extraOptions = {}) {
    const seq = ++reqSeq;
    positionNear(anchorEl);
    const mergedOpts = { ...options, ...extraOptions };
    const data = await resolvePreviewData(rawRef, mergedOpts);
    if (seq !== reqSeq) return null;
    currentData = data;
    render(data);
    return data;
  }

  return {
    el: popover,
    getData: () => currentData,
    show,
    hide,
    destroy() {
      hide();
      if (popover.parentNode) popover.parentNode.removeChild(popover);
    },
  };
}

/**
 * Wire hover, focus, and click link previews onto matching token elements inside
 * `containerEl`. Matches `[data-link-ref]`, `[data-link]`, `[data-backlink]`,
 * and `.id-ref-token`.
 */
export function attachLinkPreviews(containerEl, options = {}) {
  if (!containerEl) return { destroy() {}, hide() {} };
  const doc = containerEl.ownerDocument || (typeof document !== "undefined" ? document : null);
  const preview = createLinkPreview({ ...options, doc });
  let hoverTimer = null;

  function findRefTarget(evTarget) {
    if (!evTarget || typeof evTarget.closest !== "function") return null;
    const el = evTarget.closest(
      "[data-link-ref], [data-link], [data-backlink], .id-ref-token",
    );
    if (!el || !containerEl.contains(el)) return null;
    const ref =
      el.dataset?.linkRef ||
      el.dataset?.link ||
      el.dataset?.backlink ||
      el.textContent ||
      "";
    return ref.trim() ? { el, ref: ref.trim() } : null;
  }

  function onMouseOver(e) {
    const hit = findRefTarget(e.target);
    if (!hit) return;
    if (hoverTimer) clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => {
      hoverTimer = null;
      preview.show(hit.el, hit.ref);
    }, 180);
  }

  function onFocusIn(e) {
    const hit = findRefTarget(e.target);
    if (!hit) return;
    preview.show(hit.el, hit.ref);
  }

  function onClick(e) {
    const hit = findRefTarget(e.target);
    if (!hit) return;
    if (options.interceptClick) {
      e.preventDefault();
    }
    preview.show(hit.el, hit.ref);
  }

  function onKeyDown(e) {
    if (e.key === "Escape") {
      preview.hide();
    }
  }

  containerEl.addEventListener("mouseover", onMouseOver);
  containerEl.addEventListener("focusin", onFocusIn);
  containerEl.addEventListener("click", onClick);
  containerEl.addEventListener("keydown", onKeyDown);

  return {
    preview,
    hide: () => preview.hide(),
    destroy() {
      if (hoverTimer) clearTimeout(hoverTimer);
      containerEl.removeEventListener("mouseover", onMouseOver);
      containerEl.removeEventListener("focusin", onFocusIn);
      containerEl.removeEventListener("click", onClick);
      containerEl.removeEventListener("keydown", onKeyDown);
      preview.destroy();
    },
  };
}
