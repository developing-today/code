import {collab, getVersion, sendableSteps} from "prosemirror-collab";
import {EditorState, Selection} from "prosemirror-state";
import {Decoration, DecorationSet, EditorView} from "prosemirror-view";
import {colorCSS, colorPolicy, cursorHues} from "../player/club/identity.mjs";
import {isStreamerMode, lookupPeople, resolveDisplayIdentity} from "../community/people.mjs";
import {schema, validateDoc} from "./schema.mjs";
import {mapSelection, MAX_STEP_BYTES, outbound, receive, sizeOf} from "./collaboration.mjs";
import {formattingPlugins, toolbar} from "./formatting.mjs";
import {imageSource} from "./image.mjs";

const GRAPH_ID_RE = /^content\/raw-blake3-256\.[0-9a-f]{64}$/;
const SAFE_REF_RE = /^[a-zA-Z0-9][a-zA-Z0-9._:/-]{0,255}$/;
const EXCLUDED_WIKILINK_KINDS = new Set(["external_code", "external_doc", "code", "source", "submission", "pack", "blob"]);

export function escapeHTML(value) {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

// Detect an unclosed `[[<query>` or `![[<query>` immediately before cursor on the same line.
export function findWikilinkQuery(text, cursor) {
  if (typeof text !== "string" || !Number.isInteger(cursor) || cursor < 0) return null;
  const pos = Math.min(cursor, text.length);
  const before = text.slice(0, pos);
  const open = before.lastIndexOf("[[");
  if (open < 0) return null;
  const afterOpen = before.slice(open + 2);
  if (afterOpen.includes("]]") || afterOpen.includes("\n") || afterOpen.includes("\r")) return null;
  const embed = open > 0 && before[open - 1] === "!";
  const start = embed ? open - 1 : open;
  const trailing = text.slice(pos, pos + 2) === "]]" ? 2 : 0;
  return { start, end: pos + trailing, query: afterOpen, embed };
}

export function rankLocalPageTitles(pages, query, limit = 8) {
  if (!Array.isArray(pages)) return [];
  const term = String(query ?? "").trim().normalize("NFC").toLowerCase();
  const seen = new Set();
  const scored = [];
  for (const item of pages) {
    const title = typeof item === "string" ? item.trim() : typeof item?.title === "string" ? item.title.trim() : "";
    if (!title || seen.has(title)) continue;
    seen.add(title);
    const lower = title.normalize("NFC").toLowerCase();
    let score = -1;
    if (!term) score = 0;
    else if (lower === term) score = 100;
    else if (lower.startsWith(term)) score = 60;
    else if (lower.includes(term)) score = 30;
    if (score >= 0) scored.push({ id: typeof item?.id === "string" ? item.id : title, title, score });
  }
  scored.sort((a, b) => b.score - a.score || a.title.localeCompare(b.title));
  return scored.slice(0, limit).map(({ id, title }) => ({
    id,
    label: title,
    kind: "page",
    insert: title,
    source: "page",
  }));
}

export function filterGraphWikilinkResults(items, limit = 8) {
  if (!Array.isArray(items)) return [];
  const results = [];
  const seen = new Set();
  for (const item of items) {
    if (!item || typeof item.id !== "string" || !item.id || seen.has(item.id)) continue;
    const obj = item.object && typeof item.object === "object" ? item.object : {};
    const kind = String(obj.kind ?? item.kind ?? "").toLowerCase();
    if (EXCLUDED_WIKILINK_KINDS.has(kind)) continue;
    if (item.room === "code" || item.room === "docs" || item.external === true || obj.external === true) continue;
    const label = String(obj.label || obj.title || obj.key || item.text || item.id).replace(/\s+/g, " ").trim().slice(0, 64);
    seen.add(item.id);
    results.push({
      id: item.id,
      label: label || item.id,
      kind: kind || "graph",
      insert: item.id,
      source: "graph",
    });
    if (results.length >= limit) break;
  }
  return results;
}

export function applyWikilinkCompletion(text, match, target, embed = match?.embed) {
  const safeText = typeof text === "string" ? text : "";
  const token = (embed ? "![[" : "[[") + String(target ?? "") + "]]";
  const value = safeText.slice(0, match.start) + token + safeText.slice(match.end);
  return { value, cursor: match.start + token.length };
}

export function parseAtlasEmbed(input) {
  if (input == null) return null;
  let obj = null;
  if (typeof input === "object" && !Array.isArray(input)) {
    obj = input;
  } else if (typeof input === "string") {
    const trimmed = input.trim();
    if (!trimmed) return null;
    const transclusion = /^!\[\[([^\[\]\r\n<>'"]{1,256})\]\]$/.exec(trimmed);
    if (transclusion) {
      const ref = transclusion[1].trim();
      if (!SAFE_REF_RE.test(ref)) return null;
      return { kind: "transclusion", ref };
    }
    if (trimmed.startsWith("{") && trimmed.length <= 16384) {
      try { obj = JSON.parse(trimmed); } catch { return null; }
    } else {
      return null;
    }
  }
  if (!obj || obj.format !== "id.atlas-quote.v1") return null;
  const sourceId = typeof obj.source?.source_id === "string" ? obj.source.source_id.trim() : "";
  const revisionId = typeof obj.source?.revision_id === "string" ? obj.source.revision_id.trim() : "";
  const exact = typeof obj.selector?.exact === "string" ? obj.selector.exact : "";
  if (!sourceId || !exact || obj.selector?.type !== "TextQuoteSelector") return null;
  return {
    kind: "atlas-quote",
    sourceId: sourceId.slice(0, 256),
    revisionId: revisionId.slice(0, 64),
    provenanceId: typeof obj.provenance_id === "string" ? obj.provenance_id.trim().slice(0, 128) : "",
    sha256: typeof obj.sha256 === "string" && /^[a-f0-9]{64}$/i.test(obj.sha256) ? obj.sha256.toLowerCase() : "",
    exact: exact.slice(0, 2000),
    prefix: typeof obj.selector?.prefix === "string" ? obj.selector.prefix.slice(0, 240) : "",
    suffix: typeof obj.selector?.suffix === "string" ? obj.selector.suffix.slice(0, 240) : "",
  };
}

export function extractAtlasEmbedsFromDoc(doc, maxItems = 12) {
  const embeds = [];
  const seen = new Set();
  const add = (parsed) => {
    if (!parsed || embeds.length >= maxItems) return;
    const key = parsed.kind === "transclusion"
      ? "t:" + parsed.ref
      : "q:" + parsed.sourceId + "@" + parsed.revisionId + ":" + parsed.exact.slice(0, 80);
    if (seen.has(key)) return;
    seen.add(key);
    embeds.push(parsed);
  };
  const visitText = (str) => {
    if (typeof str !== "string" || !str) return;
    for (const m of str.matchAll(/!\[\[([^\[\]\r\n<>'"]{1,256})\]\]/g)) {
      add(parseAtlasEmbed(m[0]));
    }
    if (str.includes("id.atlas-quote.v1")) add(parseAtlasEmbed(str));
  };
  if (doc && typeof doc.descendants === "function") {
    doc.descendants((node) => {
      if (node.isTextblock) visitText(node.textContent);
      return embeds.length < maxItems;
    });
  } else if (doc && typeof doc === "object") {
    const stack = [doc];
    while (stack.length && embeds.length < maxItems) {
      const node = stack.pop();
      if (!node || typeof node !== "object") continue;
      if (typeof node.text === "string") visitText(node.text);
      if (Array.isArray(node.content)) {
        const joined = node.content.map((c) => (typeof c?.text === "string" ? c.text : "")).join("");
        if (joined.includes("id.atlas-quote.v1") || joined.includes("![[")) visitText(joined);
        for (let i = node.content.length - 1; i >= 0; i--) stack.push(node.content[i]);
      }
    }
  }
  return embeds;
}

function safeSourceHref(ref) {
  if (GRAPH_ID_RE.test(ref)) return "/try/graph/?id=" + encodeURIComponent(ref);
  return null;
}

export function renderAtlasEmbedHTML(embed, resolved = null) {
  const parsed = embed?.kind ? embed : parseAtlasEmbed(embed);
  if (!parsed) return "";
  const ref = parsed.kind === "atlas-quote" ? parsed.sourceId : parsed.ref;
  const href = safeSourceHref(ref);
  const safeRef = escapeHTML(ref);
  const sourceMarkup = href
    ? `<a class="atlas-embed-source" href="${escapeHTML(href)}" rel="noopener noreferrer"><code>${safeRef}</code></a>`
    : `<code class="atlas-embed-source">${safeRef}</code>`;
  if (parsed.kind === "atlas-quote") {
    const rev = parsed.revisionId ? ` <span class="atlas-embed-rev">@ ${escapeHTML(parsed.revisionId)}</span>` : "";
    const prefix = parsed.prefix ? `<span class="atlas-embed-ctx">${escapeHTML(parsed.prefix)}</span>` : "";
    const suffix = parsed.suffix ? `<span class="atlas-embed-ctx">${escapeHTML(parsed.suffix)}</span>` : "";
    return `<article class="atlas-embed-card" data-atlas-embed="1" data-atlas-kind="atlas-quote" data-atlas-ref="${safeRef}">`
      + `<header class="atlas-embed-head"><span class="atlas-embed-badge">Atlas Quote</span>${sourceMarkup}${rev}</header>`
      + `<blockquote class="atlas-embed-quote">${prefix}<mark>${escapeHTML(parsed.exact)}</mark>${suffix}</blockquote>`
      + `</article>`;
  }
  const hasResolved = resolved && (typeof resolved.text === "string" || typeof resolved.object?.label === "string");
  const body = hasResolved
    ? `<p class="atlas-embed-body">${escapeHTML(resolved.text || resolved.object?.label || "")}</p>`
    : `<p class="atlas-embed-body atlas-embed-placeholder">Referenced graph item unavailable offline · ${safeRef}</p>`;
  return `<article class="atlas-embed-card" data-atlas-embed="1" data-atlas-kind="transclusion" data-atlas-ref="${safeRef}">`
    + `<header class="atlas-embed-head"><span class="atlas-embed-badge">Embed</span>${sourceMarkup}</header>`
    + body
    + `</article>`;
}

export function createAtlasEmbedCard(embed, resolved = null) {
  const parsed = embed?.kind ? embed : parseAtlasEmbed(embed);
  if (!parsed) return null;
  const ref = parsed.kind === "atlas-quote" ? parsed.sourceId : parsed.ref;
  const card = document.createElement("article");
  card.className = "atlas-embed-card";
  card.dataset.atlasEmbed = "1";
  card.dataset.atlasKind = parsed.kind;
  card.dataset.atlasRef = ref;
  const head = document.createElement("header");
  head.className = "atlas-embed-head";
  const badge = document.createElement("span");
  badge.className = "atlas-embed-badge";
  badge.textContent = parsed.kind === "atlas-quote" ? "Atlas Quote" : "Embed";
  const href = safeSourceHref(ref);
  let sourceEl;
  if (href) {
    sourceEl = document.createElement("a");
    sourceEl.href = href;
    sourceEl.rel = "noopener noreferrer";
    const code = document.createElement("code");
    code.textContent = ref;
    sourceEl.append(code);
  } else {
    sourceEl = document.createElement("code");
    sourceEl.textContent = ref;
  }
  sourceEl.className = "atlas-embed-source";
  head.append(badge, sourceEl);
  card.append(head);
  if (parsed.kind === "atlas-quote") {
    if (parsed.revisionId) {
      const rev = document.createElement("span");
      rev.className = "atlas-embed-rev";
      rev.textContent = "@ " + parsed.revisionId;
      head.append(rev);
    }
    const quote = document.createElement("blockquote");
    quote.className = "atlas-embed-quote";
    if (parsed.prefix) {
      const pre = document.createElement("span");
      pre.className = "atlas-embed-ctx";
      pre.textContent = parsed.prefix;
      quote.append(pre);
    }
    const exact = document.createElement("mark");
    exact.textContent = parsed.exact;
    quote.append(exact);
    if (parsed.suffix) {
      const suf = document.createElement("span");
      suf.className = "atlas-embed-ctx";
      suf.textContent = parsed.suffix;
      quote.append(suf);
    }
    card.append(quote);
  } else {
    const body = document.createElement("p");
    body.className = "atlas-embed-body";
    const hasResolved = resolved && (typeof resolved.text === "string" || typeof resolved.object?.label === "string");
    if (hasResolved) {
      body.textContent = resolved.text || resolved.object?.label || "";
    } else {
      body.classList.add("atlas-embed-placeholder");
      body.textContent = "Referenced graph item unavailable offline · " + ref;
    }
    card.append(body);
  }
  return card;
}

function remoteCursors(state, peers, people, confirmed) {
  if (!peers.length) return DecorationSet.empty;
  const decorations = [];
  const {strict, palette} = colorPolicy();
  const streamer = isStreamerMode();
  const hues = cursorHues(peers.filter(p=>p.id).map(({id})=>({
    id,hue:people.find(row=>row.id===id)?.hue,
  })),strict);
  const local = sendableSteps(state)?.steps || [];
  for (const peer of peers) {
    if (!peer.id) continue;
    const selection = mapSelection(peer, state, confirmed, local);
    if (!selection) continue;
    const {anchor, head} = selection;
    const person = people.find(row => row.id === peer.id);
    const name = resolveDisplayIdentity(person || {id: peer.id}, {appId: "pages", streamerMode: streamer}).name;
    const tint = colorCSS(hues.get(peer.id), palette);
    if (anchor !== head) decorations.push(Decoration.inline(Math.min(head, anchor), Math.max(head, anchor),
      {class:"page-peer-range"}));
    decorations.push(Decoration.widget(head, () => {
      const cursor = document.createElement("span");
      cursor.className = "page-peer-caret";
      cursor.setAttribute("aria-hidden", "true");
      cursor.style.setProperty("--peer-color", tint);
      const flag = document.createElement("bdi");
      flag.textContent = name;
      cursor.append(flag);
      return cursor;
    }, {key:JSON.stringify([peer.id, peer.client, name, tint]), side:-1, ignoreSelection:true, stopEvent:() => true}));
  }
  return DecorationSet.create(state.doc, decorations);
}

function insertedText(state) {
  // On access loss, expose only direct text insertions by this tab to the
  // same authenticated writer. Never keep a snapshot of the old page.
  return (sendableSteps(state)?.steps || []).map(step => {
    if (step.from !== step.to || !step.slice) return "";
    const {content} = step.slice;
    return content.textBetween(0, content.size, "\n");
  }).join("");
}

function recovery(text) {
  const section = document.createElement("details");
  section.className = "page-recovery";
  const summary = document.createElement("summary");
  summary.textContent = "Recover inserted text";
  const field = document.createElement("textarea");
  field.setAttribute("aria-label", "Text from unsent edits");
  field.readOnly = true;
  field.value = text;
  field.addEventListener("focus", () => field.select());
  section.append(summary, field);
  return section;
}

export function mountEditor({mount, page, doc, viewer, api, localPages = [], onPeers, onStatus, onAccess}) {
  const client = Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, "0")).join("");
  const root = document.createElement("div");
  root.className = "page-editor";
  const note = document.createElement("div");
  note.className = "page-editor-note";
  note.setAttribute("role", "status");
  const retry = document.createElement("button");
  retry.type = "button";
  retry.textContent = "Retry";
  retry.hidden = true;
  const acBox = document.createElement("div");
  acBox.className = "page-wikilink-ac";
  acBox.setAttribute("role", "listbox");
  acBox.setAttribute("aria-label", "Graph and page references");
  acBox.hidden = true;
  const embedStrip = document.createElement("section");
  embedStrip.className = "page-atlas-embeds";
  embedStrip.setAttribute("aria-label", "Embedded references");
  embedStrip.hidden = true;
  root.append(note, retry, acBox);
  mount.replaceChildren(root);

  let stopped = false, frozen = false, tools, timer, flight, failures = 0;
  let peers = [], people = [], lookupKey = "", refreshAt = 0;
  let pendingImage = null, bookmark = null, more = false, due = Infinity, lastWrite = 0;
  let acItems = [], acIndex = 0, acMatch = null, acBlockStart = 0, acTimer = null, acAbort = null;
  let embedTimer = null, embedKey = "";
  const embedCache = new Map();
  const confirmed = [];
  const editable = () => page.canEdit && !stopped && !frozen;
  const getLocalPages = () => {
    try { return typeof localPages === "function" ? localPages() : localPages; }
    catch { return []; }
  };

  function hideAC() {
    if (acTimer) { clearTimeout(acTimer); acTimer = null; }
    if (acAbort) { acAbort.abort(); acAbort = null; }
    acItems = [];
    acIndex = 0;
    acMatch = null;
    acBox.hidden = true;
    acBox.replaceChildren();
  }

  function renderAC() {
    if (!acItems.length || !acMatch) {
      acBox.hidden = true;
      acBox.replaceChildren();
      return;
    }
    const frag = document.createDocumentFragment();
    acItems.forEach((item, idx) => {
      const opt = document.createElement("button");
      opt.type = "button";
      opt.className = "page-wikilink-opt" + (idx === acIndex ? " is-active" : "");
      opt.setAttribute("role", "option");
      opt.setAttribute("aria-selected", String(idx === acIndex));
      const label = document.createElement("span");
      label.textContent = item.label;
      const meta = document.createElement("small");
      meta.textContent = item.source === "graph" ? item.kind : "Page";
      opt.append(label, meta);
      opt.onmousedown = event => {
        event.preventDefault();
        pickAC(idx);
      };
      opt.onclick = () => pickAC(idx);
      frag.append(opt);
    });
    acBox.replaceChildren(frag);
    acBox.hidden = false;
  }

  function pickAC(idx) {
    const item = acItems[idx];
    if (!item || !acMatch || !editable()) return;
    const token = (acMatch.embed ? "![[" : "[[") + item.insert + "]]";
    const from = acBlockStart + acMatch.start;
    const to = acBlockStart + acMatch.end;
    hideAC();
    if (from >= 0 && to <= view.state.doc.content.size && from <= to) {
      view.dispatch(view.state.tr.insertText(token, from, to).scrollIntoView());
      view.focus();
    }
  }

  function updateAC() {
    if (!editable() || view.composing) { hideAC(); return; }
    const {selection} = view.state;
    if (!selection.empty || !selection.$from.parent.isTextblock) { hideAC(); return; }
    const blockText = selection.$from.parent.textContent;
    const match = findWikilinkQuery(blockText, selection.$from.parentOffset);
    if (!match) { hideAC(); return; }
    acMatch = match;
    acBlockStart = selection.$from.start();
    const localItems = rankLocalPageTitles(getLocalPages(), match.query, 8);
    acItems = localItems;
    acIndex = 0;
    renderAC();

    if (acTimer) { clearTimeout(acTimer); acTimer = null; }
    if (acAbort) { acAbort.abort(); acAbort = null; }
    const q = match.query.trim();
    const canFetch = typeof fetch === "function" && q.length >= 1 &&
      (typeof navigator !== "object" || navigator.onLine !== false);
    if (!canFetch) return;
    const snapshotQuery = match.query;
    const snapshotStart = match.start;
    acTimer = setTimeout(async () => {
      if (stopped || !acMatch || acMatch.query !== snapshotQuery || acMatch.start !== snapshotStart) return;
      const controller = typeof AbortController === "function" ? new AbortController() : null;
      acAbort = controller;
      try {
        const res = await fetch("/try/graph/api?q=" + encodeURIComponent(q) + "&scope=graph&limit=8", {
          signal: controller?.signal,
          credentials: "same-origin",
          cache: "no-store",
        });
        if (!res.ok) return;
        const data = await res.json();
        if (stopped || !acMatch || acMatch.query !== snapshotQuery || acMatch.start !== snapshotStart) return;
        const remote = filterGraphWikilinkResults(data?.items, 8)
          .filter(r => !localItems.some(l => l.insert === r.insert));
        if (remote.length) {
          acItems = [...localItems, ...remote].slice(0, 12);
          renderAC();
        }
      } catch { /* Graceful fallback to local page titles when offline. */ }
      finally { if (acAbort === controller) acAbort = null; }
    }, 150);
  }

  function renderEmbeds() {
    if (stopped) return;
    const embeds = extractAtlasEmbedsFromDoc(view.state.doc, 12);
    const key = JSON.stringify(embeds);
    if (key === embedKey && embedStrip.children.length === embeds.length) return;
    embedKey = key;
    if (!embeds.length) {
      embedStrip.hidden = true;
      embedStrip.replaceChildren();
      return;
    }
    const cards = embeds.map(embed => {
      const ref = embed.kind === "atlas-quote" ? embed.sourceId : embed.ref;
      return createAtlasEmbedCard(embed, embedCache.get(ref) ?? null);
    }).filter(Boolean);
    embedStrip.replaceChildren(...cards);
    embedStrip.hidden = cards.length === 0;
    const canFetch = typeof fetch === "function" && (typeof navigator !== "object" || navigator.onLine !== false);
    if (!canFetch) return;
    for (const embed of embeds) {
      if (embed.kind !== "transclusion" || !GRAPH_ID_RE.test(embed.ref) || embedCache.has(embed.ref)) continue;
      const ref = embed.ref;
      embedCache.set(ref, null);
      fetch("/try/graph/api?id=" + encodeURIComponent(ref), {credentials: "same-origin", cache: "no-store"})
        .then(res => res.ok ? res.json() : null)
        .then(data => {
          if (stopped || !data) return;
          embedCache.set(ref, data);
          embedKey = "";
          renderEmbeds();
        }).catch(() => { /* Keep graceful offline placeholder. */ });
    }
  }

  function scheduleEmbeds() {
    if (embedTimer) clearTimeout(embedTimer);
    embedTimer = setTimeout(renderEmbeds, 220);
  }

  const stateFor = (value, version) => EditorState.create({
    doc:validateDoc(value),
    plugins:[collab({version, clientID:client}), ...formattingPlugins(() => tools.showLink())],
  });
  const view = new EditorView(root, {
    state:stateFor(doc, page.version),
    editable,
    attributes:{role:"textbox", "aria-label":"Page content", "aria-multiline":"true"},
    decorations:state => remoteCursors(state, peers, people, confirmed),
    dispatchTransaction(tr) {
      if (stopped || (tr.docChanged && !editable())) return;
      if (tr.docChanged) {
        if (tr.steps.some(step => sizeOf(step) + 3 > MAX_STEP_BYTES) || sizeOf(tr.doc) > 900 * 1024) {
          note.textContent = "This edit is too large. Paste smaller sections or remove an image.";
          return;
        }
        note.textContent = "";
      }
      if (bookmark) bookmark = bookmark.map(tr.mapping);
      view.updateState(view.state.apply(tr));
      tools.update();
      updateAC();
      if (tr.docChanged) {
        scheduleEmbeds();
        if (!failures) onStatus("Saving…");
        schedule(130);
      } else if (tr.selectionSet && peers.length) schedule(220);
    },
    handleKeyDown(_view, event) {
      if (acBox.hidden || !acItems.length || event.isComposing) return false;
      if (event.key === "ArrowDown") {
        event.preventDefault();
        acIndex = (acIndex + 1) % acItems.length;
        renderAC();
        return true;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        acIndex = (acIndex - 1 + acItems.length) % acItems.length;
        renderAC();
        return true;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        pickAC(acIndex);
        return true;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        hideAC();
        return true;
      }
      return false;
    },
    handlePaste(_view, event) { return fileEvent(event.clipboardData); },
    handleDrop(_view, event, _slice, moved) {
      if (moved) return false;
      const pos = view.posAtCoords({left:event.clientX, top:event.clientY})?.pos;
      return fileEvent(event.dataTransfer, pos);
    },
    handleDOMEvents:{
      blur() { setTimeout(hideAC, 120); schedule(150); return false; },
      focus() { schedule(150); return false; },
      compositionend() { updateAC(); schedule(100); return false; },
    },
  });
  root.append(embedStrip);
  tools = toolbar(root, view, insertImage);
  tools.update();
  renderEmbeds();

  function fileEvent(data, pos) {
    const image = Array.from(data?.files || []).find(file => file.type.startsWith("image/"));
    if (!image) return false;
    insertImage(image, pos);
    return true;
  }

  function insertImage(file, pos) {
    if (!editable()) return;
    if (pendingImage) { note.textContent = "Finish adding this image first."; return; }
    const selection = pos == null ? view.state.selection : Selection.near(view.state.doc.resolve(pos));
    bookmark = selection.getBookmark();
    note.textContent = "Preparing image…";
    pendingImage = imageSource(file).then(src => {
      if (!editable() || !bookmark) return;
      const tr = view.state.tr.setSelection(bookmark.resolve(view.state.doc));
      view.dispatch(tr.replaceSelectionWith(schema.nodes.image.create({src}), false).scrollIntoView());
      view.focus();
    }).catch(error => {
      if (!stopped) note.textContent = error.message || "This image could not be opened.";
    }).finally(() => { pendingImage = bookmark = null; });
  }

  function dirty() { return !stopped && !!(pendingImage || sendableSteps(view.state)); }

  function setAccess(value) {
    if (stopped || value.id !== page.id) return;
    if (value.policy !== page.policy && (dirty() || view.composing)) {
      pauseForSharing(value);
      return;
    }
    page = value;
    view.setProps({editable});
    tools.update();
    if (!page.canEdit && dirty()) freeze("Write access changed. Copy any unsaved changes before leaving.");
  }

  // A clean poll can become a dirty one before the response arrives. Keep
  // those steps bound to the old audience until their author explicitly accepts.
  function pauseForSharing(value) {
    if (frozen) return;
    freeze("Sharing changed. Your pending edits are still here. Review who can see the page before saving.");
    onAccess(value);
    if (!value.canEdit || getVersion(view.state) !== value.version || pendingImage) {
      note.textContent += " Copy your changes before reopening.";
      return;
    }
    const review = document.createElement("button");
    review.type = "button";
    review.textContent = "Save to " + value.scope + " page";
    review.onclick = () => {
      if (stopped || !frozen) return;
      review.remove();
      page = value;
      frozen = false;
      note.textContent = "";
      view.setProps({editable});
      tools.update();
      void poll();
    };
    note.after(review);
  }

  function updatePage(value) {
    const changed = ["title","owner","group","scope","write","canEdit","canManage","policy","source","updated","version"]
      .some(k => page[k] !== value[k]) || ["readers","writers"].some(k => JSON.stringify(page[k]) !== JSON.stringify(value[k]));
    if (!changed) return;
    if (value.canEdit !== page.canEdit) setAccess(value);
    else page = value;
    onAccess(value);
  }

  function stop() {
    if (stopped) return;
    stopped = true;
    clearTimeout(timer);
    if (embedTimer) { clearTimeout(embedTimer); embedTimer = null; }
    hideAC();
    window.removeEventListener("online", wake);
    document.removeEventListener("visibilitychange", wake);
    view.destroy();
    root.replaceChildren();
    people = peers = [];
    bookmark = null;
  }

  function loseAccess(current) {
    if (stopped) return;
    const unsaved = dirty();
    const text = viewer && viewer === current ? insertedText(view.state) : "";
    stop();
    if (text) root.append(recovery(text));
    onPeers([], []);
    onAccess(null, {dirty:unsaved});
  }

  function freeze(message) {
    frozen = true;
    clearTimeout(timer);
    peers = people = [];
    view.setProps({editable});
    tools.update();
    note.textContent = message;
    onStatus("Changes not saved", "error");
    onPeers([], []);
  }

  function present(list) {
    peers = (list || []).filter(peer => peer.id !== viewer || peer.client !== client);
    const ids = [...new Set(peers.map(peer => peer.id).filter(Boolean))].sort().slice(0, 48);
    const key = ids.join(",");
    people = people.filter(person => ids.includes(person.id));
    onPeers(peers, people);
    if (key === lookupKey && Date.now() < refreshAt) return;
    lookupKey = key;
    refreshAt = Date.now() + 60_000;
    if (!ids.length) return;
    lookupPeople(ids).then(result => {
      if (stopped || frozen || key !== lookupKey) return;
      if (result.viewer !== viewer) return loseAccess(result.viewer);
      people = result.people;
      onPeers(peers, people);
      if (!view.composing) view.updateState(view.state);
    }).catch(() => { refreshAt = Date.now() + 12_000; });
  }

  // If another tab has compacted our base document, fetch the current head
  // only while this editor is clean. Never replay stale offsets on a new doc.
  async function reopen() {
    const latest = await api({op:"open", id:page.id, actor:viewer});
    if (stopped) return;
    if (latest.viewer !== viewer) return loseAccess(latest.viewer);
    if (dirty() || view.composing) {
      if (latest.page.policy !== page.policy) return pauseForSharing(latest.page);
      freeze("This page changed while you were away. Copy your changes before reopening it.");
      return;
    }
    confirmed.length = 0;
    view.updateState(stateFor(latest.doc, latest.page.version));
    updatePage(latest.page);
    tools.update();
    present(latest.peers);
    more = false;
    onStatus(page.canEdit ? "Saved" : "Reading", "success");
  }

  async function synchronize() {
    const state = view.state;
    const request = {op:"sync", id:page.id, actor:viewer, client, policy:page.policy, version:getVersion(state)};
    const steps = outbound(state);
    if (steps.length) {
      request.steps = steps;
      lastWrite = Date.now();
    }
    // Positions refer to the post-edit document only if we sent all local
    // steps. A peer cannot use these offsets on an earlier batch.
    if (viewer && editable() && view.hasFocus() && !document.hidden &&
        (!steps.length || steps.length === sendableSteps(state).steps.length)) {
      const {anchor, head} = state.selection;
      request.cursor = {anchor, head, version:request.version + steps.length};
    } else request.cursor = null;
    let result;
    try {
      result = await api(request);
    } catch (error) {
      if (error.status === 409 && error.reset && !stopped) return reopen();
      throw error;
    }
    if (stopped) return;
    if (result.viewer !== viewer || result.page.id !== page.id) return loseAccess(result.viewer);
    // Android IMEs may still be replacing a provisional word. The next poll
    // can retrieve this same batch once composition is committed.
    if (view.composing) return;
    if (frozen) return;
    if (result.page.policy !== page.policy && dirty()) return pauseForSharing(result.page);
    const before = view.state;
    const {next, maps, mapping, dropped} = receive(before, result, client);
    if (bookmark && mapping) bookmark = bookmark.map(mapping);
    confirmed.push(...maps);
    if (confirmed.length > 128) confirmed.splice(0, confirmed.length - 128);
    more = result.more;
    if (dropped) {
      const text = insertedText(before);
      if (text) root.prepend(recovery(text));
      note.textContent = "Someone edited the same section. Review the current text.";
    }
    present(result.peers);
    view.updateState(next);
    tools.update();
    updatePage(result.page);
    if (frozen || stopped) return;
    const status = dirty() ? "Saving…" : more ? "Catching up…" : page.canEdit ? "Saved" : "Reading";
    onStatus(status, dirty() || more ? "info" : "success");
  }

  // Exactly one request in flight. A retry starts from getVersion(state),
  // including edits made while a previous request was travelling.
  function poll() {
    if (stopped || frozen) return Promise.resolve(false);
    if (flight) return flight;
    clearTimeout(timer);
    due = Infinity;
    if (view.composing) { schedule(250); return Promise.resolve(false); }
    flight = synchronize().then(() => {
      failures = 0;
      retry.hidden = true;
      return !stopped && !frozen;
    }).catch(error => {
      if (stopped) return false;
      if ([401, 403, 404, 409].includes(error.status)) loseAccess(error.viewer);
      else if ([400, 413, 422].includes(error.status) || error instanceof RangeError) {
        freeze("The page could not be synchronized. Copy unsaved changes before reopening.");
      } else {
        failures++;
        retry.hidden = false;
        onStatus(dirty() ? "Offline · unsaved edits · retrying" : "Disconnected · retrying", "error");
      }
      return false;
    }).finally(() => {
      flight = null;
      if (stopped || frozen) return;
      const delay = failures ? Math.min(30_000, 1000 * 2 ** Math.min(failures - 1, 5))
        : view.composing ? 250 : more || sendableSteps(view.state) ? 40 : document.hidden ? 7000 : peers.length ? 380 : 2000;
      schedule(delay, true);
    });
    return flight;
  }
  function schedule(delay, force = false) {
    if (stopped || frozen || flight || (failures && !force)) return;
    // Stay below the write budget during continuous typing. Pull-only
    // requests and an explicit flush can still run immediately.
    if (sendableSteps(view.state)) delay = Math.max(delay, lastWrite + 190 - Date.now());
    const next = Date.now() + delay;
    if (!force && due <= next) return;
    due = next;
    clearTimeout(timer);
    timer = setTimeout(poll, delay);
  }
  function wake() { if (!document.hidden || dirty()) void poll(); }
  async function flush() {
    if (pendingImage) await pendingImage;
    if (flight && !await flight && dirty()) return false;
    while (dirty()) if (!await poll()) return false;
    return !stopped && !frozen;
  }

  retry.addEventListener("click", wake);
  window.addEventListener("online", wake);
  document.addEventListener("visibilitychange", wake);
  schedule(0);
  return {dirty, flush, setAccess, loseAccess, destroy() { stop(); root.remove(); }};
}
