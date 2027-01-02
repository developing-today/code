/**
 * Live popup Auto-Hints overlay triggered when typing `[[...` or `@ref(...`
 * in text inputs.
 *
 * Sources follow WANTS_PROTOCOL.md §6.2:
 *   cache -> activity -> atlas -> graph -> board
 *
 * Pure helpers are exported for Node unit tests alongside `attachAutoHints`.
 */

import { fetchHintsSuggest } from "./graph-client.mjs";

const SOURCE_ORDER = new Map([
  ["cache", 0],
  ["activity", 1],
  ["atlas", 2],
  ["graph", 3],
  ["board", 4],
]);

/**
 * Detect an open `[[...` reference token immediately before `cursorPos`.
 * Returns `{ start, end, prefix, kind }` or `null` if no open trigger is active.
 */
export function extractBracketQuery(text, cursorPos = String(text || "").length) {
  const s = String(text || "");
  const pos = Math.max(0, Math.min(s.length, Number(cursorPos) || 0));
  const before = s.slice(0, pos);
  const open = before.lastIndexOf("[[");
  if (open < 0) return null;
  if (open > 0 && before[open - 1] === "\\") return null;
  const inside = before.slice(open + 2);
  if (inside.includes("]]") || inside.includes("\n")) return null;
  const colon = inside.indexOf(":");
  const kind = colon > 0 ? inside.slice(0, colon) : "any";
  return {
    start: open,
    end: pos,
    prefix: inside,
    kind,
  };
}

/**
 * Detect an open `@ref(...` directive immediately before `cursorPos`.
 * Supports `@ref(`, `@ref(iss`, and `@ref(target="iss`.
 * Returns `{ start, end, prefix, kind, mode: "atref", hasTargetKey }` or `null`.
 */
export function extractAtRefQuery(text, cursorPos = String(text || "").length) {
  const s = String(text || "");
  const pos = Math.max(0, Math.min(s.length, Number(cursorPos) || 0));
  const before = s.slice(0, pos);
  const open = before.lastIndexOf("@ref(");
  if (open < 0) return null;
  if (open > 0 && before[open - 1] === "\\") return null;
  const inside = before.slice(open + 5);
  if (inside.includes(")") || inside.includes("\n") || inside.includes("\r")) {
    return null;
  }
  const targetMatch = /^target\s*=\s*"?([^",)]*)$/.exec(inside.trim());
  const hasTargetKey = Boolean(targetMatch);
  const prefix = targetMatch ? targetMatch[1] : inside.trim();
  const colon = prefix.indexOf(":");
  const kind = colon > 0 ? prefix.slice(0, colon) : "any";
  return {
    start: open,
    end: pos,
    prefix,
    kind,
    mode: "atref",
    hasTargetKey,
  };
}

/**
 * Detect the most recent active trigger (`[[` or `@ref(`) before `cursorPos`.
 * Returns `{ start, end, prefix, kind, mode: "wikilink" | "atref" }` or `null`.
 */
export function extractHintTrigger(text, cursorPos = String(text || "").length) {
  const bracket = extractBracketQuery(text, cursorPos);
  const atRef = extractAtRefQuery(text, cursorPos);
  if (!bracket && !atRef) return null;
  if (bracket && !atRef) return { ...bracket, mode: "wikilink" };
  if (atRef && !bracket) return atRef;
  return atRef.start > bracket.start ? atRef : { ...bracket, mode: "wikilink" };
}

/**
 * Filter, rank by source priority (`cache`, `activity`, `atlas`, `graph`,
 * `board`), and deduplicate hint candidates by canonical `ref`.
 */
export function rankAutoHints(candidates, prefix = "", { kind = "any", limit = 8 } = {}) {
  const q = String(prefix || "").trim().toLowerCase();
  const max = Math.max(1, Math.min(64, Number(limit) || 8));

  const sorted = (candidates || [])
    .filter((c) => c && typeof c.ref === "string" && c.ref.trim())
    .map((c) => ({
      ref: c.ref.trim(),
      label: String(c.label || c.ref).trim(),
      source: SOURCE_ORDER.has(c.source) ? c.source : "graph",
      detail: c.detail ? String(c.detail) : "",
    }))
    .filter((c) => {
      if (kind && kind !== "any") {
        const refKind = c.ref.split(":")[0];
        if (refKind !== kind) return false;
      }
      if (!q) return true;
      return (
        c.ref.toLowerCase().includes(q) ||
        c.label.toLowerCase().includes(q) ||
        c.detail.toLowerCase().includes(q)
      );
    })
    .sort((a, b) => {
      const ra = SOURCE_ORDER.get(a.source) ?? 9;
      const rb = SOURCE_ORDER.get(b.source) ?? 9;
      if (ra !== rb) return ra - rb;
      return a.ref.localeCompare(b.ref);
    });

  const seen = new Set();
  const out = [];
  for (const item of sorted) {
    if (seen.has(item.ref)) continue;
    seen.add(item.ref);
    out.push(item);
    if (out.length >= max) break;
  }
  return out;
}

/**
 * Merge local and remote hint candidates, then rank and deduplicate them.
 */
export function mergeHintCandidates(
  localItems = [],
  remoteItems = [],
  prefix = "",
  options = {},
) {
  const combined = [
    ...(Array.isArray(localItems) ? localItems : []),
    ...(Array.isArray(remoteItems) ? remoteItems : []),
  ];
  return rankAutoHints(combined, prefix, options);
}

/**
 * Replace an active `[[...` or `@ref(...` span with `[[<ref>]]` or
 * `@ref(target="<ref>")`. Returns `{ value, cursorPos }`.
 */
export function applyHintInsertion(
  text,
  bracketStart,
  cursorPos,
  refId,
  mode = "wikilink",
) {
  const s = String(text || "");
  const start = Math.max(0, Math.min(s.length, bracketStart));
  const end = Math.max(start, Math.min(s.length, cursorPos));
  const cleanRef = String(refId || "").trim();
  const insert =
    mode === "atref"
      ? `@ref(target="${cleanRef.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}")`
      : `[[${cleanRef}]]`;
  const value = s.slice(0, start) + insert + s.slice(end);
  return { value, cursorPos: start + insert.length };
}

/**
 * Wrap keyboard selection index cleanly within `[0, count - 1]`.
 */
export function nextSelectionIndex(current, delta, count) {
  if (count <= 0) return -1;
  const base = current < 0 ? 0 : current;
  return (base + delta + count) % count;
}

/**
 * Attach live `[[...` and `@ref(...` auto-hint popup autocomplete to an
 * input/textarea. Supports both sync/async `fetchHints` and optional live
 * `graph-client.mjs` merging (`useGraphClient: true`).
 *
 * @param {HTMLInputElement|HTMLTextAreaElement} inputEl
 * @param {object} [options]
 * @param {(req: {prefix: string, kind: string, limit: number, mode: string}) => Promise<Array>|Array} [options.fetchHints]
 * @param {boolean} [options.useGraphClient=false]
 * @param {object} [options.graphClientOptions]
 * @param {number} [options.limit=8]
 * @param {(item: object) => void} [options.onSelect]
 */
export function attachAutoHints(inputEl, options = {}) {
  if (!inputEl) return { refresh: async () => {}, hide: () => {}, destroy: () => {} };
  const doc = inputEl.ownerDocument || document;
  const limit = options.limit || 8;
  const fetchHints =
    typeof options.fetchHints === "function" ? options.fetchHints : () => [];
  const useGraphClient = Boolean(options.useGraphClient);
  const fetchRemote =
    typeof options.fetchRemoteHints === "function"
      ? options.fetchRemoteHints
      : useGraphClient
        ? (req) =>
            fetchHintsSuggest(
              { q: req.prefix, limit: req.limit },
              options.graphClientOptions || {},
            ).then((res) => res?.hints || [])
        : null;

  const mountTarget = inputEl.parentNode || doc?.body;
  if (!mountTarget || typeof mountTarget.appendChild !== "function") {
    return { refresh: async () => {}, hide: () => {}, destroy: () => {} };
  }

  const popup = doc.createElement("div");
  popup.className = "id-autohints-popup";
  popup.setAttribute("role", "listbox");
  popup.hidden = true;
  mountTarget.appendChild(popup);

  let items = [];
  let activeIndex = -1;
  let activeTrigger = null;
  let requestSeq = 0;

  function hide() {
    popup.hidden = true;
    items = [];
    activeIndex = -1;
    activeTrigger = null;
    while (popup.firstChild) popup.removeChild(popup.firstChild);
  }

  function commitSelection(index) {
    if (!activeTrigger || index < 0 || index >= items.length) return;
    const chosen = items[index];
    const next = applyHintInsertion(
      inputEl.value,
      activeTrigger.start,
      activeTrigger.end,
      chosen.ref,
      activeTrigger.mode,
    );
    inputEl.value = next.value;
    if (typeof inputEl.setSelectionRange === "function") {
      inputEl.setSelectionRange(next.cursorPos, next.cursorPos);
    }
    inputEl.dispatchEvent(new Event("input", { bubbles: true }));
    if (typeof options.onSelect === "function") options.onSelect(chosen, activeTrigger);
    hide();
  }

  function renderPopup() {
    while (popup.firstChild) popup.removeChild(popup.firstChild);
    if (!activeTrigger) {
      popup.hidden = true;
      return;
    }
    popup.dataset.mode = activeTrigger.mode || "wikilink";
    popup.hidden = false;

    if (items.length === 0) {
      const empty = doc.createElement("div");
      empty.className = "id-ah-empty";
      empty.textContent = "No hints available";
      popup.appendChild(empty);
      return;
    }

    items.forEach((item, idx) => {
      const row = doc.createElement("div");
      row.className =
        idx === activeIndex ? "id-ah-row active" : "id-ah-row";
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", idx === activeIndex ? "true" : "false");

      const main = doc.createElement("span");
      main.className = "id-ah-ref";
      main.textContent =
        activeTrigger.mode === "atref"
          ? `@ref(target="${item.ref}")`
          : `[[${item.ref}]]`;
      row.appendChild(main);

      if (item.label && item.label !== item.ref) {
        const lbl = doc.createElement("span");
        lbl.className = "id-ah-label";
        lbl.textContent = item.label;
        row.appendChild(lbl);
      }

      const badge = doc.createElement("span");
      badge.className = `id-ah-badge id-ah-src-${item.source}`;
      badge.textContent = item.source;
      row.appendChild(badge);

      row.addEventListener("mousedown", (e) => {
        e.preventDefault();
        commitSelection(idx);
      });
      popup.appendChild(row);
    });
  }

  async function refresh() {
    const cursor = inputEl.selectionStart ?? inputEl.value.length;
    const trigger = extractHintTrigger(inputEl.value, cursor);
    if (!trigger) {
      hide();
      return;
    }
    activeTrigger = trigger;
    const seq = ++requestSeq;
    const req = {
      prefix: trigger.prefix,
      kind: trigger.kind,
      limit,
      mode: trigger.mode,
    };

    try {
      const localRaw = await fetchHints(req);
      if (seq !== requestSeq) return;
      items = rankAutoHints(localRaw, trigger.prefix, {
        kind: trigger.kind,
        limit,
      });
      activeIndex = items.length > 0 ? 0 : -1;
      renderPopup();

      if (fetchRemote) {
        try {
          const remoteRaw = await fetchRemote(req);
          if (seq !== requestSeq) return;
          if (Array.isArray(remoteRaw) && remoteRaw.length > 0) {
            items = mergeHintCandidates(localRaw, remoteRaw, trigger.prefix, {
              kind: trigger.kind,
              limit,
            });
            activeIndex = items.length > 0 ? 0 : -1;
            renderPopup();
          }
        } catch {
          // Graceful fallback to already-rendered local hints.
        }
      }
    } catch {
      if (seq !== requestSeq) return;
      items = [];
      activeIndex = -1;
      renderPopup();
    }
  }

  function onKeyDown(e) {
    if (popup.hidden) return;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      activeIndex = nextSelectionIndex(activeIndex, 1, items.length);
      renderPopup();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      activeIndex = nextSelectionIndex(activeIndex, -1, items.length);
      renderPopup();
    } else if ((e.key === "Enter" || e.key === "Tab") && activeIndex >= 0) {
      e.preventDefault();
      commitSelection(activeIndex);
    } else if (e.key === "Escape") {
      e.preventDefault();
      hide();
    }
  }

  function onBlur() {
    setTimeout(hide, 120);
  }

  inputEl.addEventListener("input", refresh);
  inputEl.addEventListener("keydown", onKeyDown);
  inputEl.addEventListener("blur", onBlur);

  return {
    refresh,
    hide,
    destroy() {
      inputEl.removeEventListener("input", refresh);
      inputEl.removeEventListener("keydown", onKeyDown);
      inputEl.removeEventListener("blur", onBlur);
      if (popup.parentNode) popup.parentNode.removeChild(popup);
    },
  };
}
