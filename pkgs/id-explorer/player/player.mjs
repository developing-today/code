import { stageResistorActivity } from "./saves.mjs";
// Only entries in the build-time catalog can be loaded. The module path, host
// services, navigation targets and player IDs are all chosen by this host.
import { drawLoom, loomGuide } from "./loomdeep.mjs";
import { midway, gameKey, watchControllers, highlightBoard } from "./midway.mjs";
import { sheetsEditor, formInput, toolbarForm, wireCalculator, wireEnvelope } from "./forms.mjs";
import { readLocalPdf } from "./saves.mjs";
import { renderChecklist, confirmTaskSave, forgetTaskDrafts } from "./checklist.mjs";
import { loadChecklistLocalization } from "./checklist-localization.mjs";
import { renderVault, confirmVaultSave, forgetVaultDrafts } from "./vault.mjs";
import { notebookEditor, readNotebook } from "./notebook.mjs";
import { renderCloud } from "./cloud.mjs";
import { boardGames, boardHints, createTable } from "./boards.mjs";
import { boroughTools, renderBorough } from "./borough.mjs";
import { commandPad, commands, formatChip8StateSummary, formatControlHint, gamepadEdges, validateChip8RomHex } from "./commands.mjs";
import { gallery, modeOf, populatePicker } from "./club/gallery.mjs";
import { createAppServices, eligibleRun, hasSoloBoard, soloFinished } from "./club/app-services.mjs";
import { cabinetHistoryRow, mountScorebook } from "./club/scores.mjs";
import { clubBoard } from "./club/view.mjs";
import { identity } from "./club/profile.mjs";
import { atlas } from "./club/atlas.mjs";
import { createMotion } from "./club/motion.mjs";
import { classics } from "./club/classics.mjs";
import { mountGarden } from "./club/garden.mjs";
import { installPair } from "./club/pair.mjs";
import { hasOverride } from "../community/target.mjs";
import { startPlayerPresence } from "../community/presence.mjs";
import { installHold, installArcade, installThrust, getHoldMode, setHoldMode, isHoldCapable } from "./hold.mjs";
import { installFlight } from "./club/flight.mjs";
import { installPacifism, pacifismReplay } from "./club/pacifism.mjs";
import { checkpoints, slots } from "./checkpoints.mjs";
import { makeTiles } from "./tiles.mjs";
import { connectActivity, decodeActivity, encodeCalculatorActivity, decodeCalculatorActivity } from "./activity.mjs";
import { installSaves, portable, stageCopy, stageChecklistActivity, stageChip8Activity, stageSubnetActivity, contactsVCard, downloadLocalText } from "./saves.mjs";
import { installProgress, progressOwner, deviceOwner, gameBackupEnabled, signedInDevice } from "./progress.mjs";
import * as runtimeApi from "./runtime.mjs";
import * as rendererApi from "./renderer.mjs";
import * as liveSessionApi from "./live-session.mjs";
import { WebWasmApp, computeWasmSha256, encodeKeyEvent, parseTickIntervals, parseView, wantsPlayers } from "./runtime.mjs";
import { RunSession } from "./live-session.mjs";
import { bindSidebarToggle, loadLayoutPrefs, saveLayoutPrefs, setAppCustomButtons } from "./ui-layout-prefs.mjs";
import {
  createLocalRunStore,
  createRunSyncClient,
  isPoolExcludedId,
  localGraphFields,
  localReplayBundle,
  mountReplayPanel,
  resolveGraphRead,
  readRunConsent,
} from "./replay-viewer.mjs";
import { renderSurface } from "./renderer.mjs";
import { buildDiagnosticSnapshot, createPlayerMeasurements, observeHostedTiming, playerProfile, renderDiagnosticsDom } from "../platforms/diagnostics-panel.mjs";
import { buildRegistryFallbackNotices, loadNotices, renderNoticesDom } from "../platforms/notices-panel.mjs";
import { isFirstLoadNoticeHidden, setFirstLoadNoticeHidden, showWebNoticeToast } from "../platforms/first-load-notice.mjs";
import { createPlayerAudio } from "./audio-bridge.mjs";
import { recordAppGraphSnapshot, STORAGE_PREFIX as GRAPH_STORAGE_PREFIX } from "./graph-sync.mjs";
import { canDeliverGraph, validGraphRequest } from "./graph-read.mjs";
import { createGraphExplorer, parseGraphTriples, parseSubjectRef } from "./graph-explorer.mjs";
import { attachAutoHints } from "./auto-hints.mjs";
import { createRhythmStudio } from "./club/rhythm.mjs";
import { mountTrail } from "./run-trail.mjs";
import * as gridCanvasApi from "./club/grid-canvas.mjs";
import { createGridCanvas, usesPuzzleDeck, abyssPanel, abyssStep, extractTextGrid } from "./club/grid-canvas.mjs";
import { createTouch } from "./touch/view.mjs";
import { crossword } from "./touch/mini-crossword.mjs";
import { syncHeartsForm } from "./touch/hearts.mjs";
import { createToolForm, legacyLedFormCommand, submittedFormCommand } from "./touch/tool-form.mjs";
import {
  computeRepeatMs,
  createStickConfigControls,
  createVirtualStick,
  getPadStyle,
  getStickRepeatConfig,
  normalizeStickRepeatConfig,
  setPadStyle,
} from "./virtual-stick.mjs";
import { applyDirectTerminalResultMessage, installDeckLayout, bindSessionFilters, classifyDirectionalDeck, composeDeckCancelHold, createTerminal, deckPosition, declaredDeckUpdate, DECK_POSITION_KEY, defaultDeck, installDefaultHold, isTerminalHotkey, playControlsHidden, textBoxWanted, UBER_NAV_ITEMS } from "./default-controls.mjs";
import { fetchActivityRecent, fetchAtlasSearch, fetchGraphQuery, fetchHintsSuggest, readLocalCachedGraph } from "./graph-client.mjs";
import { attachLinkPreviews } from "./link-preview.mjs";
import { createTranscludeBar, parseDirectives, digestStr, instantiate, pinSnapshot, editTemplate, isDayRollover } from "./transclude.mjs";

const SEMANTIC_CLI_HIDDEN_APPS = new Set(["vault", "checklist", "todo", "notebook", "sheets"]);
const TAP_ONLY_STICK_APPS = new Set(["faultline", "drift-salvage", "loomdeep"]);

let graphExplorerPanel = null;
let graphExplorerInstance = null;
let activeLinkPreviewCtrl = null;
let activeTranscludeMode = "Template";
let dosMode = false;
let directTerminalGranted = false;
let directTerminalLifetime = null;
let enhanceTableFn = null;
import("../tables/table-enhance.mjs").then((m) => { enhanceTableFn = m.enhanceTable ?? null; }).catch(() => {});

const PLAYER_ACTIVITY_KEY = "id.player.activity/v1";

function readLocalPlayerActivity() {
  try {
    const raw = localStorage.getItem(PLAYER_ACTIVITY_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function recordPlayerActivity(appId, refId, summary) {
  if (!appId) return;
  const entry = {
    ts_ms: Date.now(),
    app: String(appId),
    ref_id: String(refId || `${appId}:session`),
    device: typeof navigator !== "undefined" ? String(navigator.platform || "web") : "web",
    summary: String(summary || `Opened ${appId}`),
  };
  try {
    const list = readLocalPlayerActivity().filter((e) => e && e.ref_id !== entry.ref_id);
    list.unshift(entry);
    localStorage.setItem(PLAYER_ACTIVITY_KEY, JSON.stringify(list.slice(0, 48)));
  } catch {}
  if (typeof fetch === "function" && typeof navigator !== "undefined" && navigator.onLine !== false && /^https?:$/.test(location.protocol)) {
    fetch("/try/graph/api?op=activity", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(entry),
      credentials: "same-origin",
      keepalive: true,
    }).catch(() => {});
  }
}

function applyLayoutPrefs(prefs) {
  if (!prefs || typeof document === "undefined" || !document.body) return;
  const dockTop = prefs.controlDock === "top";
  document.body.classList.toggle("deck-top", dockTop);
  document.body.dataset.leftHanded = prefs.leftHanded ? "1" : "0";
  document.body.dataset.compactMode = prefs.compactMode ? "1" : "0";
  document.documentElement?.style?.setProperty?.("--control-scale", String(prefs.controlScale ?? 1));
  try {
    localStorage.setItem(DECK_POSITION_KEY, dockTop ? "top" : "bottom");
  } catch {}
}

function playerTranscludeKey(appId, docKey = "default") {
  return `id.transclude.snap.v1:${encodeURIComponent(appId || "app")}:${encodeURIComponent(docKey)}`;
}

function loadPlayerTranscludeSnap(appId, docKey) {
  try {
    const raw = localStorage.getItem(playerTranscludeKey(appId, docKey));
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    return parsed && parsed.manifest && typeof parsed.sourceBody === "string" ? parsed : null;
  } catch {
    return null;
  }
}

function savePlayerTranscludeSnap(appId, docKey, snap) {
  try {
    localStorage.setItem(playerTranscludeKey(appId, docKey), JSON.stringify(snap));
  } catch {}
}

function resolvePlayerDirectives(text, rec, todayIso) {
  const parsed = parseDirectives(String(text || ""));
  if (!parsed.ok || !parsed.directives.length) return [];
  const cached = (() => {
    try { return readLocalCachedGraph(localStorage); } catch { return { nodes: [] }; }
  })();
  const resolved = [];
  for (const d of parsed.directives) {
    if (d.kind === "Wikilink") continue;
    const target = d.target;
    const bare = target.includes(":") ? target.slice(target.indexOf(":") + 1) : target;
    let content = null;
    if (target === "quote:today" || target === "qotd:today" || target === "qotd") {
      content = `Quote of the day (${todayIso})`;
    }
    if (content == null && rec && typeof rec === "object") {
      for (const col of ["notes", "pages", "issues", "bookmarks", "quotes"]) {
        const list = rec[col];
        if (!Array.isArray(list)) continue;
        const found = list.find((x) => x && (String(x.id ?? x.name ?? "") === bare || `${col.slice(0, -1)}:${x.id ?? x.name}` === target));
        if (found) {
          content = String(found.content || found.body || found.text || found.title || found.name || target);
          break;
        }
      }
    }
    if (content == null) {
      const hit = (cached.nodes || []).find((n) => n.ref === target || n.id === target || n.label === bare);
      if (hit) content = String(hit.label || hit.ref || target);
    }
    if (content != null) {
      resolved.push({
        ref: target,
        targetSha: digestStr(content),
        args: d.args || [],
        content,
      });
    }
  }
  return resolved;
}

function hasLiveGraphRecords() {
  try {
    const rec = app?.records?.();
    return Boolean(typeof rec?.graph_records === "string" && rec.graph_records.trim());
  } catch {
    return false;
  }
}

function extractBracketLinks(text) {
  const refs = [];
  const re = /\[\[([^\[\]\r\n]+)\]\]/g;
  let m;
  while ((m = re.exec(String(text || ""))) !== null) {
    const raw = m[1].trim();
    if (raw) refs.push(raw);
  }
  return refs;
}

function readCachedGraphTriples() {
  const lines = [];
  try {
    const storage = globalThis.localStorage;
    if (!storage) return lines;
    for (let i = 0; i < storage.length; i++) {
      const k = storage.key(i);
      if (!k || !k.startsWith(GRAPH_STORAGE_PREFIX)) continue;
      const raw = storage.getItem(k);
      if (!raw) continue;
      const parsed = JSON.parse(raw);
      if (parsed && Array.isArray(parsed.triples)) {
        for (const t of parsed.triples) {
          if (t && t.subject && t.predicate && t.objectJson) {
            lines.push(`${t.subject}\t${t.predicate}\t${t.objectJson}`);
          }
        }
      }
    }
  } catch {}
  return lines;
}

function collectLocalGraphData() {
  const nodeMap = new Map();
  const edges = [];
  const edgeSeen = new Set();

  const addNode = (rawId, defaults = {}) => {
    const parsed = parseSubjectRef(rawId);
    const key = parsed.ref;
    if (!key) return null;
    if (!nodeMap.has(key)) {
      nodeMap.set(key, {
        id: key,
        subject: rawId,
        app: defaults.app || parsed.app,
        kind: defaults.kind || parsed.kind,
        label: defaults.label || parsed.id || key,
        meta: {},
      });
    } else if (defaults.label && nodeMap.get(key).label === parsed.id) {
      nodeMap.get(key).label = defaults.label;
    }
    return nodeMap.get(key);
  };

  const addEdge = (from, to, rel = "links_to") => {
    if (!from || !to) return;
    const edgeKey = `${from}|${rel}|${to}`;
    if (edgeSeen.has(edgeKey)) return;
    edgeSeen.add(edgeKey);
    edges.push({ from, to, rel });
  };

  // 1. Cached cross-app triples recorded by graph-sync.mjs
  const cachedLines = readCachedGraphTriples();
  if (cachedLines.length > 0) {
    const cached = parseGraphTriples(cachedLines.join("\n"));
    for (const n of cached.nodes) addNode(n.subject || n.id, n);
    for (const e of cached.edges) addEdge(e.from, e.to, e.rel);
  }

  // 2. Live records from the currently running app
  try {
    const rec = app?.records?.();
    if (rec && typeof rec === "object") {
      if (typeof rec.graph_records === "string" && rec.graph_records.trim()) {
        const live = parseGraphTriples(rec.graph_records);
        for (const n of live.nodes) addNode(n.subject || n.id, n);
        for (const e of live.edges) addEdge(e.from, e.to, e.rel);
      }
      if (Array.isArray(rec.issues)) {
        for (const issue of rec.issues) {
          if (!issue || issue.id == null) continue;
          const ref = `issue:${issue.id}`;
          addNode(ref, { app: "issue-board", kind: "issue", label: String(issue.title || ref) });
          for (const link of extractBracketLinks(`${issue.title || ""}\n${issue.body || ""}\n${issue.description || ""}`)) {
            const tgt = addNode(link);
            if (tgt) addEdge(ref, tgt.id, "links_to");
          }
        }
      }
      if (Array.isArray(rec.notes)) {
        for (const note of rec.notes) {
          if (!note || (note.id == null && !note.name)) continue;
          const noteId = note.id ?? note.name;
          const ref = `note:${noteId}`;
          addNode(ref, { app: "vault", kind: "note", label: String(note.title || note.name || ref) });
          for (const link of extractBracketLinks(`${note.title || ""}\n${note.content || ""}\n${note.body || ""}`)) {
            const tgt = addNode(link);
            if (tgt) addEdge(ref, tgt.id, "links_to");
          }
        }
      }
      if (Array.isArray(rec.pages)) {
        for (const page of rec.pages) {
          if (!page || page.id == null) continue;
          const ref = `page:${page.id}`;
          addNode(ref, { app: "workspace-pages", kind: "page", label: String(page.title || ref) });
          for (const link of extractBracketLinks(`${page.title || ""}\n${page.content || ""}\n${page.body || ""}`)) {
            const tgt = addNode(link);
            if (tgt) addEdge(ref, tgt.id, "links_to");
          }
        }
      }
      if (Array.isArray(rec.bookmarks)) {
        for (const bm of rec.bookmarks) {
          if (!bm || bm.id == null) continue;
          const ref = `bookmark:${bm.id}`;
          addNode(ref, { app: "bookmarks", kind: "bookmark", label: String(bm.title || bm.url || ref) });
        }
      }
      const extraCollections = [
        { key: "items", app: "checklist", kind: "item", labelKeys: ["title", "text", "name"] },
        { key: "cells", app: "notebook", kind: "cell", labelKeys: ["title", "name", "content"] },
        { key: "quotes", app: "qotd", kind: "quote", labelKeys: ["author", "text", "title"] },
        { key: "threads", app: "forums", kind: "thread", labelKeys: ["title", "subject"] },
        { key: "posts", app: "microblog", kind: "post", labelKeys: ["title", "text", "body"] },
        { key: "messages", app: "irc", kind: "message", labelKeys: ["text", "body"] },
        { key: "photos", app: "photo-feed", kind: "photo", labelKeys: ["title", "caption"] },
        { key: "contacts", app: "contacts", kind: "contact", labelKeys: ["name", "title", "email"] },
        { key: "timers", app: "timers", kind: "timer", labelKeys: ["label", "name", "title"] },
        { key: "events", app: "cal-personal", kind: "event", labelKeys: ["title", "summary", "name"] },
        { key: "stickies", app: "sticky-didit", kind: "sticky", labelKeys: ["title", "text", "body"] },
        { key: "pastes", app: "paste-vault", kind: "paste", labelKeys: ["title", "name"] },
        { key: "decks", app: "decks", kind: "deck", labelKeys: ["title", "name"] },
        { key: "cards", app: "study", kind: "card", labelKeys: ["front", "title", "prompt"] },
      ];
      for (const col of extraCollections) {
        const list = rec[col.key];
        if (!Array.isArray(list)) continue;
        for (const item of list) {
          const itemId = item?.id ?? item?.name ?? item?.slug;
          if (!item || itemId == null) continue;
          const ref = `${col.kind}:${itemId}`;
          const label = col.labelKeys.map((k) => item[k]).find((v) => v != null && String(v).trim()) || ref;
          addNode(ref, { app: col.app, kind: col.kind, label: String(label).slice(0, 80) });
          const text = `${item.title || ""}\n${item.text || ""}\n${item.body || ""}\n${item.content || ""}\n${item.caption || ""}`;
          for (const link of extractBracketLinks(text)) {
            const tgt = addNode(link);
            if (tgt) addEdge(ref, tgt.id, "links_to");
          }
        }
      }
    }
  } catch {}

  return { nodes: Array.from(nodeMap.values()), edges };
}

let remoteAutoHints = [];
let remoteHintsInFlight = null;
let lastRemoteHintsAt = 0;
function refreshRemoteAutoHints(query = "") {
  const now = Date.now();
  if (remoteHintsInFlight || (now - lastRemoteHintsAt < 5000 && !query)) return remoteHintsInFlight;
  lastRemoteHintsAt = now;
  const appRecords = (() => { try { return app?.records?.() ?? null; } catch { return null; } })();
  remoteHintsInFlight = Promise.all([
    fetchHintsSuggest({ q: query, limit: 24 }, { appRecords }).catch(() => null),
    fetchActivityRecent({ limit: 16 }, { appRecords }).catch(() => null),
    fetchAtlasSearch({ q: query, limit: 12 }).catch(() => null),
  ])
    .then(([hintsRes, actRes, atlasRes]) => {
      const merged = [];
      const seen = new Set();
      const addHint = (ref, label, source, detail = "") => {
        const cleanRef = String(ref || "").trim();
        if (!cleanRef || seen.has(`${source}|${cleanRef}`)) return;
        seen.add(`${source}|${cleanRef}`);
        merged.push({ ref: cleanRef, label: String(label || cleanRef), source, detail });
      };
      if (hintsRes && Array.isArray(hintsRes.hints)) {
        for (const h of hintsRes.hints) {
          if (h?.ref) addHint(h.ref, h.label, h.source || "graph", h.detail || "");
        }
      }
      if (actRes && Array.isArray(actRes.entries)) {
        for (const e of actRes.entries) {
          if (e?.ref_id || e?.summary) {
            addHint(e.ref_id || `${e.app || "activity"}:${e.ts_ms || ""}`, e.summary || e.ref_id, "activity", e.app || e.device || "activity");
          }
        }
      }
      if (atlasRes && Array.isArray(atlasRes.hits)) {
        for (const hit of atlasRes.hits) {
          if (hit?.ref_id || hit?.id) {
            addHint(hit.ref_id || hit.id, hit.title || hit.ref_id || hit.id, "atlas", hit.app || "atlas");
          }
        }
      }
      if (merged.length > 0) remoteAutoHints = merged;
      return remoteAutoHints;
    })
    .catch(() => remoteAutoHints)
    .finally(() => { remoteHintsInFlight = null; });
  return remoteHintsInFlight;
}

function collectLocalAutoHints() {
  const candidates = [];
  const seen = new Set();
  const push = (ref, label, source, detail = "") => {
    const cleanRef = String(ref || "").trim();
    if (!cleanRef) return;
    const key = `${source}|${cleanRef}`;
    if (seen.has(key)) return;
    seen.add(key);
    candidates.push({ ref: cleanRef, label: String(label || cleanRef), source, detail });
  };

  // 1. Cached accessed data from localStorage graph snapshots
  const cachedLines = readCachedGraphTriples();
  if (cachedLines.length > 0) {
    const cached = parseGraphTriples(cachedLines.join("\n"));
    for (const n of cached.nodes) {
      push(n.id, n.label, "cache", n.app);
    }
  }

  // 2. Live records in the active app
  try {
    const rec = app?.records?.();
    if (rec && typeof rec === "object") {
      if (Array.isArray(rec.issues)) {
        for (const issue of rec.issues) {
          if (issue && issue.id != null) {
            push(`issue:${issue.id}`, String(issue.title || `Issue ${issue.id}`), "board", "issue-board");
          }
        }
      }
      if (Array.isArray(rec.notes)) {
        for (const note of rec.notes) {
          const noteId = note?.id ?? note?.name;
          if (noteId != null) {
            push(`note:${noteId}`, String(note.title || note.name || noteId), "graph", "vault");
          }
        }
      }
      if (Array.isArray(rec.pages)) {
        for (const page of rec.pages) {
          if (page && page.id != null) {
            push(`page:${page.id}`, String(page.title || `Page ${page.id}`), "graph", "workspace-pages");
          }
        }
      }
      if (Array.isArray(rec.bookmarks)) {
        for (const bm of rec.bookmarks) {
          if (bm && bm.id != null) {
            push(`bookmark:${bm.id}`, String(bm.title || bm.url || bm.id), "graph", "bookmarks");
          }
        }
      }
      const extraHintCols = [
        { key: "items", app: "checklist", kind: "item", labelKeys: ["title", "text", "name"] },
        { key: "cells", app: "notebook", kind: "cell", labelKeys: ["title", "name", "content"] },
        { key: "quotes", app: "qotd", kind: "quote", labelKeys: ["author", "text", "title"] },
        { key: "threads", app: "forums", kind: "thread", labelKeys: ["title", "subject"] },
        { key: "posts", app: "microblog", kind: "post", labelKeys: ["title", "text", "body"] },
        { key: "messages", app: "irc", kind: "message", labelKeys: ["text", "body"] },
        { key: "photos", app: "photo-feed", kind: "photo", labelKeys: ["title", "caption"] },
        { key: "contacts", app: "contacts", kind: "contact", labelKeys: ["name", "title", "email"] },
        { key: "timers", app: "timers", kind: "timer", labelKeys: ["label", "name", "title"] },
        { key: "events", app: "cal-personal", kind: "event", labelKeys: ["title", "summary", "name"] },
        { key: "stickies", app: "sticky-didit", kind: "sticky", labelKeys: ["title", "text", "body"] },
        { key: "pastes", app: "paste-vault", kind: "paste", labelKeys: ["title", "name"] },
        { key: "decks", app: "decks", kind: "deck", labelKeys: ["title", "name"] },
        { key: "cards", app: "study", kind: "card", labelKeys: ["front", "title", "prompt"] },
      ];
      for (const col of extraHintCols) {
        const list = rec[col.key];
        if (!Array.isArray(list)) continue;
        for (const item of list) {
          const itemId = item?.id ?? item?.name ?? item?.slug;
          if (!item || itemId == null) continue;
          const label = col.labelKeys.map((k) => item[k]).find((v) => v != null && String(v).trim()) || `${col.kind}:${itemId}`;
          push(`${col.kind}:${itemId}`, String(label).slice(0, 80), "graph", col.app);
        }
      }
      if (typeof rec.graph_records === "string" && rec.graph_records.trim()) {
        const live = parseGraphTriples(rec.graph_records);
        for (const n of live.nodes) {
          push(n.id, n.label, "graph", n.app);
        }
      }
    }
  } catch {}

  // 3. Local cross-session player activity log
  for (const act of readLocalPlayerActivity()) {
    if (act && act.ref_id) {
      push(act.ref_id, act.summary || act.ref_id, "activity", act.app || "activity");
    }
  }

  // 4. Previously fetched live host hints, activity, and Atlas hits from graph-client.mjs
  for (const h of remoteAutoHints) {
    if (h && h.ref) push(h.ref, h.label, h.source || "graph", h.detail || "");
  }

  return candidates;
}

function closeGraphExplorer() {
  graphExplorerInstance?.destroy?.();
  graphExplorerInstance = null;
  graphExplorerPanel?.remove?.();
  graphExplorerPanel = null;
  const btn = document.getElementById("graph-explorer-toggle");
  if (btn) {
    btn.setAttribute("aria-pressed", "false");
    btn.textContent = "Graph";
  }
}

function toggleGraphExplorer() {
  if (graphExplorerPanel) {
    closeGraphExplorer();
    return;
  }
  const host = document.createElement("section");
  host.id = "graph-explorer-panel";
  host.setAttribute("aria-label", "Interactive Graph Explorer");
  const anchor = $("surface");
  if (anchor?.after) anchor.after(host);
  else document.body.append(host);

  graphExplorerPanel = host;
  graphExplorerInstance = createGraphExplorer(host, {
    graph: collectLocalGraphData(),
    attachHints: (el) => attachAutoHints(el, {
      fetchHints: () => {
        void refreshRemoteAutoHints();
        return collectLocalAutoHints();
      },
      useGraphClient: true,
    }),
    onJump(node) {
      if (!node || !node.id) return;
      if (node.app && node.app !== id && node.app !== "unknown") {
        const nextUrl = new URL(location.href);
        nextUrl.searchParams.set("app", node.app);
        nextUrl.searchParams.set("ref", node.id);
        location.href = nextUrl.toString();
        return;
      }
      const colon = node.id.indexOf(":");
      const targetId = colon > 0 ? node.id.slice(colon + 1) : node.id;
      if (hasLiveGraphRecords()) {
        input(`open ${targetId}`);
      } else if ($("command")) {
        $("line").hidden = false;
        document.body.dataset.cmdOpen = "1";
        $("command").value = `[[${node.id}]]`;
        $("command").focus();
      }
    },
    onClose: closeGraphExplorer,
  });

  const btn = document.getElementById("graph-explorer-toggle");
  if (btn) {
    btn.setAttribute("aria-pressed", "true");
    btn.textContent = "Hide Graph";
  }
}

/**
 * Compute held joystick repeat interval for player.mjs directional decks.
 * Adapted directional games repeat continuously in hold mode unless explicitly
 * listed in TAP_ONLY_STICK_APPS.
 */
export function computePlayerStickRepeatMs({
  id = "",
  mode = "4way",
  holdMode = "hold",
  state = null,
  config = getStickRepeatConfig(),
} = {}) {
  if (holdMode !== "hold" || TAP_ONLY_STICK_APPS.has(id)) return 0;
  const cfg = normalizeStickRepeatConfig(config);
  const baseOverride = mode === "2way-x" ? { baseMs: Math.round(cfg.baseMs * 1.2) } : {};
  return computeRepeatMs(state, cfg, baseOverride);
}

/**
 * Return true when the player should hide the raw CLI #line bar for an app
 * that provides a dedicated graphical form UI.
 */
export function shouldHideCommandLine(appId) {
  return SEMANTIC_CLI_HIDDEN_APPS.has(appId);
}

/**
 * Convert raw guest stdio/telemetry status strings into concise user-facing text.
 * Preserves meaningful non-telemetry status and error messages unchanged.
 */
export function cleanSemanticStatus(text, appId = "") {
  if (typeof text !== "string") return "";
  const raw = text.trim();
  if (!raw) return "";

  const statusPrefixMatch = raw.match(/^(Status:\s*)(.+)$/i);
  const statusPrefix = statusPrefixMatch ? statusPrefixMatch[1] : "";
  const body = (statusPrefixMatch ? statusPrefixMatch[2] : raw).trim();
  const wrap = value => (value ? statusPrefix + value : "");

  // Keep explicit error messages untouched (even if preceded by telemetry after "|").
  if (body.includes(" | ")) {
    const segments = body.split(/\s*\|\s*/).filter(Boolean);
    const errorSeg = segments.find(seg => /^ERROR\b/i.test(seg));
    if (errorSeg) return wrap(errorSeg.trim());
    const cleanedSegments = segments.map(seg => cleanSemanticStatus(seg, appId)).filter(Boolean);
    if (cleanedSegments.length >= 2) {
      const first = cleanedSegments[0];
      const last = cleanedSegments.at(-1);
      if (/^Ready\b/i.test(last)) return wrap(first);
      if (/^(Saved|Cleared)\b/i.test(last) || /^[A-Z]+\d+\s*=/.test(last)) return wrap(last);
      return wrap([...new Set(cleanedSegments)].join(" · "));
    }
    return wrap(cleanedSegments[0] ?? "");
  }

  // Preserve non-telemetry errors/warnings verbatim.
  if (/^(ERROR|ERR|SYNTAX|OVERFLOW|CANCELLED)\b/i.test(body)) {
    return wrap(body);
  }

  const plural = (count, singular, many = singular + "s") => {
    const n = Number(count);
    return `${count} ${n === 1 ? singular : many}`;
  };

  // Spreadsheet replies: SET_OK A1=40, UNSET_OK A1, VAL B1=80.
  const setOk = body.match(/^SET_OK\s+([A-Z]+[0-9]+)=(.+)$/i);
  if (setOk) return wrap(`Saved ${setOk[1]} = ${setOk[2]}`);
  const unsetOk = body.match(/^UNSET_OK\s+([A-Z]+[0-9]+)$/i);
  if (unsetOk) return wrap(`Cleared ${unsetOk[1]}`);
  const valReply = body.match(/^VAL\s+([A-Z]+[0-9]+)=(.+)$/i);
  if (valReply) return wrap(`${valReply[1]} = ${valReply[2]}`);

  // Sanitizer reply from html-viewer.
  if (/^SANITIZED\s+/i.test(body) && /=/.test(body)) {
    const kv = new Map();
    for (const [, k, v] of body.matchAll(/\b([a-z_]+)=([^\s]+)/gi)) kv.set(k.toLowerCase(), v);
    const parts = [];
    if (kv.has("scripts") && Number(kv.get("scripts")) > 0) parts.push(plural(kv.get("scripts"), "script") + " stripped");
    if (kv.has("handlers") && Number(kv.get("handlers")) > 0) parts.push(plural(kv.get("handlers"), "handler") + " stripped");
    if (kv.has("urls") && Number(kv.get("urls")) > 0) parts.push(plural(kv.get("urls"), "URL") + " neutralized");
    if (kv.has("links")) parts.push(plural(kv.get("links"), "link"));
    return wrap(parts.length ? parts.join(" · ") : "Sanitized");
  }

  // Raw READY / WHITEBOARD telemetry prefixes and pure key=value status bars.
  const isReady = /^READY(?:\s|$)/i.test(body);
  const isWhiteboard = /^WHITEBOARD(?:\s|$)/i.test(body);
  const kvMatches = [...body.matchAll(/\b([a-z_][a-z0-9_]*)=([^\s]+)/gi)];
  const telemetryKeys = new Set([
    "theme", "vp", "order", "stripped_scripts", "stripped_handlers",
    "neutralized_urls", "ops", "clock", "audit", "viewer",
    "links", "boards", "topics", "notes", "frames", "cells", "path",
  ]);
  const hasTelemetryKv = kvMatches.some(([, k]) => telemetryKeys.has(k.toLowerCase()));

  if (isReady || isWhiteboard || hasTelemetryKv) {
    const residual = body
      .replace(/^(?:READY|WHITEBOARD)(?:\s+\S+)?/i, "")
      .replace(/\b[a-z_][a-z0-9_]*=[^\s]+/gi, "")
      .trim();

    if (residual === "") {
      const kv = new Map();
      for (const [, k, v] of kvMatches) kv.set(k.toLowerCase(), v);
      const parts = [];
      if (kv.has("path")) parts.push(kv.get("path"));
      if (kv.has("cells")) parts.push(plural(kv.get("cells"), "cell"));
      if (kv.has("boards")) parts.push(plural(kv.get("boards"), "board"));
      if (kv.has("topics")) parts.push(plural(kv.get("topics"), "topic"));
      if (kv.has("notes")) parts.push(plural(kv.get("notes"), "note"));
      if (kv.has("frames")) parts.push(plural(kv.get("frames"), "frame"));
      if (kv.has("links")) parts.push(plural(kv.get("links"), "link"));
      if (kv.has("stripped_scripts") && Number(kv.get("stripped_scripts")) > 0) {
        parts.push(plural(kv.get("stripped_scripts"), "script") + " stripped");
      }
      if (kv.has("stripped_handlers") && Number(kv.get("stripped_handlers")) > 0) {
        parts.push(plural(kv.get("stripped_handlers"), "handler") + " stripped");
      }
      if (kv.has("neutralized_urls") && Number(kv.get("neutralized_urls")) > 0) {
        parts.push(plural(kv.get("neutralized_urls"), "URL") + " neutralized");
      }
      if (isReady && appId === "html-viewer") return wrap("Ready");
      if (parts.length > 0) return wrap(parts.join(" · "));
      return wrap("Ready");
    }
  }

  return wrap(body);
}

/**
 * Remove consecutive stacked identical headings inside semantic containers and
 * deduplicate repeated action buttons with identical normalized labels inside
 * the same semantic view (preserving per-row controls inside tables and lists).
 */
export function dedupeSemanticSurface(root, appId = "", opts = {}) {
  if (!root || typeof root.querySelectorAll !== "function") return;
  void appId;
  const norm = value => String(value ?? "").trim().replace(/\s+/g, " ").toLowerCase();

  // 1. Collapse consecutive identical headings within each semantic container.
  const containers = [
    root,
    ...root.querySelectorAll(".semantic-view, .sem-page, .sem-card, .sem-section, .sem-panel"),
  ];
  const seenContainers = new Set();
  for (const container of containers) {
    if (!container || seenContainers.has(container)) continue;
    seenContainers.add(container);
    const children = container.children ? [...container.children] : [];
    let prevHeading = null;
    for (const child of children) {
      const tag = String(child?.tagName ?? "").toUpperCase();
      if (/^H[1-6]$/.test(tag)) {
        const key = norm(child.textContent);
        if (key && key === prevHeading) {
          child.remove?.();
        } else {
          prevHeading = key || null;
        }
      } else {
        prevHeading = null;
      }
    }
  }

  // 2. Deduplicate repeated action buttons with identical normalized labels.
  const matchAncestor = (el, selector, tags, classRe) => {
    if (typeof el.closest === "function") return Boolean(el.closest(selector));
    let cur = el.parentElement;
    while (cur && cur !== root) {
      const tag = String(cur.tagName ?? "").toUpperCase();
      const cls = String(cur.className ?? "");
      if ((tags && tags.includes(tag)) || (classRe && classRe.test(cls))) return true;
      cur = cur.parentElement;
    }
    return false;
  };
  const inCollection = el => matchAncestor(
    el,
    "table, ul, ol, dl, .sem-list, .local-channels",
    ["TABLE", "UL", "OL", "DL"],
    /\b(sem-list|local-channels)\b/,
  );
  const inToolbar = el => matchAncestor(
    el,
    ".sem-doc-actions, .sem-toolbar",
    null,
    /\b(sem-doc-actions|sem-toolbar)\b/,
  );
  const inForm = el => matchAncestor(el, "form", ["FORM"], null);

  const externalLabels = new Set(
    Array.isArray(opts?.externalActionLabels)
      ? opts.externalActionLabels.map(norm).filter(Boolean)
      : [],
  );

  const buttons = [...root.querySelectorAll("button")].filter(btn => !inCollection(btn));
  // Prefer keeping form buttons over toolbar duplicates when labels collide.
  const ordered = [
    ...buttons.filter(btn => inForm(btn)),
    ...buttons.filter(btn => !inForm(btn) && !inToolbar(btn)),
    ...buttons.filter(btn => !inForm(btn) && inToolbar(btn)),
  ];
  const seenLabels = new Set();
  for (const btn of ordered) {
    const label = norm(btn.textContent);
    if (!label) continue;
    if (seenLabels.has(label) || (inToolbar(btn) && externalLabels.has(label))) {
      btn.remove?.();
    } else {
      seenLabels.add(label);
    }
  }

  for (const bar of root.querySelectorAll(".sem-doc-actions, .sem-toolbar")) {
    if (!bar.children || bar.children.length === 0) bar.remove?.();
  }
}

/**
 * Serialize a multiline paste draft into pastebin guest commands,
 * escaping dot-lines (`.`, `..*`, `.cancel`) and terminating with `.`.
 */
export function serializePastebinCommands(text, title = "") {
  if (typeof text !== "string") return [];
  const rawLines = text.replace(/\r\n?/g, "\n").split("\n");
  if (rawLines.every(line => line.length === 0)) return [];
  const cleanTitle = typeof title === "string" ? title.trim().replace(/[\r\n]+/g, " ") : "";
  const startCmd = cleanTitle ? `paste ${cleanTitle}` : "paste";
  const escaped = rawLines.map(line =>
    line === "." || line.startsWith("..") || line.trim() === ".cancel" ? "." + line : line,
  );
  return [startCmd, ...escaped, "."];
}

const $ = id => document.getElementById(id);
// Only the offline build embeds this constant. Its modules are the same
// repository-built files shipped in the player, with no user content.
const edition = typeof MIDWAY_EDITION === "undefined" ? null : MIDWAY_EDITION;
const queryId = new URL(location.href).searchParams.get("app");
if (new URL(location.href).searchParams.get("embed") === "cabinet" && typeof document !== "undefined") {
  document.body.dataset.embed = "cabinet";
}
const cabinet = edition && location.pathname === "/try/player/" && /^https?:$/.test(location.protocol);
const selected = location.hash.slice(1) || (cabinet ? queryId : "");
const aliases = new Map([
  ["chat", "irc"],
  ["phpbb", "forums"],
  ["obsidian", "vault"],
  ["jira", "issue-board"],
  ["notion", "workspace-pages"],
  ["instagram", "photo-feed"],
  ["twitter", "microblog"],
  ["pastebin", "paste-vault"],
  ["pastebin-snippet", "snippet-share"],
]);
const id = edition ? (midway.has(selected) || classics.has(selected) ? selected : "switchback") :
  aliases.get(queryId) || queryId;
// Keep explicit destinations on same-page app switches, including an
// empty or unusable peer selection. Never fall back to public by accident.
function isReturnToSuper() {
  if (presentation.get("return") === "super") return true;
  try {
    const ref = new URL(document.referrer);
    return ref.origin === location.origin && ref.pathname.startsWith("/try/super/");
  } catch { return false; }
}
function isSuperCabinet() {
  return window.parent !== window && (presentation.get("cabinet")==="1" || isReturnToSuper());
}
function navigatePlayer(url) {
  if (immersive || isReturnToSuper() || isSuperCabinet()) location.replace(url);
  else location.assign(url);
}
const isPoolApp = isPoolExcludedId;
function appLink(appId) {
  const url = new URL(location.href);
  url.searchParams.set("app", appId);
  if (isReturnToSuper()) url.searchParams.set("return", "super");
  if (presentation.get("cabinet")==="1") url.searchParams.set("cabinet", "1");
  if (appId!==id) url.searchParams.delete("sprite");
  if (url.hash.startsWith("#peer=")) url.hash="";
  if (appId!==id && (midway.has(id) || id==="pacifism")) url.searchParams.delete("seed");
  if (appId!==id && id==="pacifism") {
    url.searchParams.delete("walls");
    url.searchParams.delete("curve");
  }
  return url.href;
}
const surface = $("surface");
// The local pad and paired input validator must accept the same commands.
const definition = midway.get(id);
const game = id === "crest-tricks" ? {
  ...definition,
  keys: [...definition.keys, ["help","Help"], ["c","Concede"]],
} : definition;
const classic = classics.get(id);
const playable = game || classic;
const dedicatedUtilityApps = new Set(["awg-wire-drop", "vault", "checklist", "todo", "notebook"]);
const nonGameUtilityApps = new Set([...dedicatedUtilityApps, "coffee-brew-ratio", "race-pace-splits"]);
const isDedicatedUtility = dedicatedUtilityApps.has(id);
const isNonGameUtility = nonGameUtilityApps.has(id);
const formatList = items => {
  if (!Array.isArray(items) || !items.length) return "";
  if (items.length === 1) return items[0];
  if (items.length === 2) return items[0] + " and " + items[1];
  return items.slice(0, -1).join(", ") + ", and " + items.at(-1);
};
const isTouchUI = () => {
  try {
    return matchMedia("(pointer: coarse)").matches ||
      (matchMedia("(any-pointer: coarse)").matches && !matchMedia("(hover: hover)").matches);
  } catch { return false; }
};
// Narrow layout (#26274): drive it from the visual viewport width so
// pinch-zoom / split-screen narrowings count, not only the layout viewport
// the CSS media queries see. player.css keys 44px targets and fluid widths
// off .narrow-viewport as well as its max-width media queries.
export function isNarrowViewport(width) {
  return Number.isFinite(width) && width > 0 && width <= 480;
}
function syncNarrowViewport() {
  const width = window.visualViewport?.width ?? innerWidth;
  document.documentElement.classList.toggle("narrow-viewport", isNarrowViewport(width));
}
syncNarrowViewport();
window.visualViewport?.addEventListener?.("resize", syncNarrowViewport);
addEventListener("resize", syncNarrowViewport);
let holdMode = getHoldMode();
// Domino placement needs discrete cells. Keep named buttons visible unless the player chose a stick.
let padStyle = getPadStyle(undefined, id === "domino-topple" ? "dpad" : "stick");
function syncRetryEmphasis() {
  const btn = keyPad?.querySelector?.('[data-key="reset"], [data-key="restart"]');
  if (!btn || !app) return;
  let ended = false;
  try {
    const rec = app.records();
    const phase = String(rec?.phase ?? rec?.app_result?.outcome ?? "");
    ended = ["lost", "crashed", "grounded", "flooded", "won", "landed", "complete"].includes(phase);
  } catch {}
  if (ended) {
    btn.dataset.emphasis = "retry";
    btn.classList.add("primary");
  } else {
    delete btn.dataset.emphasis;
    btn.classList.remove("primary");
  }
}
// A cabinet is a presentation choice, separate from the offline edition.
// Keep normal links, invitations and explicit peer destinations untouched.
const presentation = new URL(location.href).searchParams;
const recoveryApps = new Set(["chip8","resistor-code","ohms-led-divider"]);
const recoveryPrefix = recoveryApps.has(id) ? id+"-recovery-" : "";
const localToken = presentation.getAll("local").length===1 ? presentation.get("local") ?? "" : "";
const separateRecovery = recoveryPrefix && localToken.startsWith(recoveryPrefix) &&
  /^[a-f0-9]{32}$/.test(localToken.slice(recoveryPrefix.length)) ? localToken : "";
const originalRecoveryUrl = ()=>new URL(location.pathname+"?app="+encodeURIComponent(id), location.origin);
function storePlayer() {
  try {
    return window.frameElement?.id==="session" && !!parent.document.querySelector("#player.immersive");
  } catch { return false; }
}
let immersive = window.parent !== window && presentation.get("cabinet")==="1" &&
  presentation.getAll("cabinet").length===1 && !hasOverride(presentation) &&
  id===queryId && !["irc","forums","midway","launchpad"].includes(id);
if (immersive) document.body.dataset.cabinet="play";
const motion = playable ? createMotion(id) : null;
// The live camera and the input adapters use the same quarter-turn.
// Store snapshots, peer data, rules and replay inputs stay in world coordinates.
const verticalFlight=()=>immersive && illustrated && (id==="asteroids" || id==="pacifism") &&
  innerHeight>innerWidth*1.3;
const drawClassic = classic ? atlas(id,input,verticalFlight) : null;
let pair, profile, notebook, notebookNodes, notebookSource, progress, checklistFactory, playerPresence;
let browsing = false, trail;
function moveGuest(seat,key) {
  app.update(seat,key);
  trail?.accept(key);
}
function sendKeys(keys) {
  if (replayActive || !keys || pair?.input([...keys])) return;
  update(()=>{
    join();
    for (const key of keys) moveGuest(player,key);
  });
  surface.focus({preventScroll:true});
}
// A touch screen's button can stand for several commands. Deliver them as one
// move, and let the first press start a game that is waiting for its player.
function sendCommands(list) {
  if (!list.length || replayActive || browsing || restoring || pair?.input(list)) return;
  if (awaitingStart) $("pause").click();
  playerAudio?.onInput(list[0], { isCalculator: false, isNote: false });
  update(()=>{
    join();
    for (const command of list) moveGuest(player,command);
  });
}
const drawClub = game?.family ? clubBoard(id,sendKeys) : null;
const drawTiles = game && makeTiles(sendKeys);
let illustrated = true, guided = true;
const kartActions = new Map([
  ["circuit","Change circuit"], ["rival","Change rival"], ["hint","Hint (−10 A points, +1 debt)"],
  ["help","Help"], ["resume","Resume"], ["next","Next circuit"], ["quit","Quit (forfeit)"],
]);
const dockyardActions = new Map([["solo", "Solo"], ["launch", "Launch"], ["next", "Next"]]);
const orchardActions = {
  a:"left", w:"up", s:"down", d:"right", x:"pane-x", z:"pane-z", p:"pair", h:"hint",
};
const pad = id === "ice-crown" ? {
  ...game,
  hint: game.hint+" Hint selects a slide and Auto plays it. Each costs 8 grade points. Undo costs 5. Reset after play costs 10.",
  keys: [...game.keys, ["h","Hint −8"], ["b","Auto −8"], ["c","CPU"], ["z","Undo −5"], ["next","Rematch"]],
} : id === "euchre-table" ? {
  ...game,
  hint: game.hint+" Auto and Hint each spend one assist. Using an assist or Undo caps your grade at B.",
  keys: [...game.keys, ["c","CPU (free)"], ["b","Auto (1 assist)"], ["h","Hint (1 assist)"],
    ["w","Undo (1 undo)"], ["n","Next"]],
} : id === "glass-orchard" ? {
  ...game,
  hint: "Move the cursor with arrows or WASD. Place a pane with X or Z. Each hint raises the grade bar by 2. Concede forfeits the match.",
  keys: [...game.keys.slice(0,4), ["x","Place →"], ["z","Place ↓"], ["p","Pair"], ["cpu","CPU"],
    ["h","Hint"], ["concede","Concede"], ["next","Next"]],
} : id === "lantern-karts" ? {
  ...game,
  hint: game.hint+" Start with A fast or B fast. Any input for the CPU kart takes it over. Hint debt affects grade and survives reset.",
  keys: [...game.keys, ...kartActions],
} : id === "dockyard-dash" ? {
  ...game,
  hint: "Solo races the CPU. Launch starts two-player. A uses WASD and X, B uses IJKL and M.",
  keys: [...game.keys, ...dockyardActions],
} : id === "honey-run" ? {
  ...game,
  hint: game.hint+" Hint (H) queues a move for 10 points. Pause to use Tick for one beat.",
  keys: [...game.keys, ["h","Hint −10 pts"], ["tick","Tick"]],
} : id === "wildfire-spread" ? {
  ...game,
  keys: [...game.keys, ["h","Hint −50"], ["help","Help"], ["next","Next"]],
} : game || commandPad(id);
const knownId = value => typeof value === "string" && /^[a-z0-9][a-z0-9-]{0,79}$/.test(value);
let app, catalog, meta, scorebook, cpuTimer, table, checklistLocalization, playerAudio, rhythmView, gridCanvas, touch;
let player = 1;
let pilotChoice = 0, skinPicker;
function clearSharedPilot() {
  const url=new URL(location.href);
  if (!url.searchParams.has("sprite")) return;
  url.searchParams.delete("sprite");
  try { history.replaceState(history.state,"",url); } catch {}
}
function cyclePilot() {
  pilotChoice++;
  skinPicker?.forget();
  clearSharedPilot();
}
let paused = false;
let awaitingStart = false;
const boroughUndo = [];
let boroughRetryArmed = false, boroughRetryTimer = null;
const seatLimit = id==="territory" ? 8 : 4;
let cancelHold = () => {}, caveThrust, virtualStick = null;
let pilot, pilotScreen, arcadeControls, arena, gamepadControls, quakeTerminal;
let deckState = null, cancelDeckHold = () => {};
let restoring = false;
let replayActive = false;
let intervals = [];
const seated = new Set();
const clocks = new Map();
const alarms = new Map(), deadlines = new Map(), deferredAlarms = new Set();
const localCaps = new Set(["players","time.tick","layout.self","time.now","schedule.at","schedule.cancel","graph.get"]);

const restoredSessions = new WeakSet();
let runSession = null, runStore = null, runSync = null, replayPanel = null;
let runAckedSeq = 0, runStartedRemote = false, runSyncPromise = Promise.resolve();
const syncedRunIds = new Set(), verifiedRunIds = new Set(), verifyDoneRunIds = new Set();
const verifyBackoff = new Map();
const pendingLocalWrites = new Map();
let activeSyncRunId = null;
let suppressAppHook = false, lastOpponentMode, currentWasmBytes = null, currentSeed = 0n;
let currentBuildSha256 = "unpinned", runBootstrap = [], lastRunOutcome = null, bootedFromSnapshot = false;

function isRunHosted() {
  return !edition && document.body.hasAttribute("data-launchpad") && !hasOverride(new URL(location.href).searchParams);
}

function collectRunSettings() {
  const s = { appVersion: meta?.version ?? "1" };
  // Go has a board but no computer opponent, and a run refuses an undefined setting.
  const opponent = table?.mode();
  if (opponent) s.opponent = opponent;
  if (id === "pacifism" && arena) {
    const rec = (() => { try { return app?.records(); } catch { return null; } })();
    s.walls = rec?.initial?.walls ?? "classic";
    if (rec?.initial?.curve) s.curve = rec.initial.curve;
    s.feel = arena.response?.() ?? "linear";
    s.backdrop = arena.backdrop?.() ?? "grid";
  }
  return s;
}

function emitSyncState(state, { pending = 0, bytes, label } = {}) {
  try {
    const detail = { state, pending };
    if (Number.isFinite(bytes)) detail.bytes = bytes;
    if (label) detail.label = label;
    window.dispatchEvent(new CustomEvent("id-sync-state", { detail }));
  } catch {}
}

function automaticGameArchive() {
  return Boolean(isRunHosted() && (playable || boardGames.has(id) || meta?.category==="game") &&
    !isNonGameUtility && (!document.body.hasAttribute("data-private-saves") || gameBackupEnabled()));
}
function activeRunConsent() {
  if (!isRunHosted() || document.body.hasAttribute("data-private-saves") && !gameBackupEnabled()) {
    return { privateArchive: false, publicGraph: false };
  }
  const publicEligible = !isPoolApp(id);
  const auto = automaticGameArchive();
  const base = replayPanel?.getConsent?.() ?? readRunConsent({ prefix: manualPrefix, defaultPrivate: auto, publicEligible, defaultPublic: auto && publicEligible });
  return { privateArchive: Boolean(base?.privateArchive), publicGraph: Boolean(publicEligible && base?.privateArchive && base?.publicGraph !== false) };
}

async function persistLocalRun(finalized = false) {
  if (!runStore || !runSession || pair?.live) return;
  const bundle = runSession.exportBundle();
  const graphFields = localGraphFields(runSession);
  const runId = bundle.header.runId;
  await trackLocalWrite(runId, async () => {
    const READ_FAILED = Symbol("read-failed");
    let existing = null;
    if (typeof runStore.getRun === "function") {
      try { existing = await runStore.getRun(runId); }
      catch { existing = READ_FAILED; }
    }
    if (existing === READ_FAILED && bundle.summary?.lifecycle === "ended") return;
    const prev = existing === READ_FAILED ? null : existing;
    hydrateVerifyState(runId, prev);
    const synced = prev?.synced === true || syncedRunIds.has(runId);
    const verified = prev?.verified === true || verifiedRunIds.has(runId);
    const verifyDone = prev?.verifyDone === true || verifyDoneRunIds.has(runId) || verified;
    const memAttempts = verifyBackoff.get(runId)?.attempts ?? 0;
    const storedAttempts = Number.isInteger(prev?.verifyAttempts) ? prev.verifyAttempts : 0;
    const verifyAttempts = Math.max(storedAttempts, memAttempts);
    const record = {
      runId,
      appId: bundle.header.appId,
      startedAt: bundle.header.startedAt,
      updatedAt: Date.now(),
      offline: bundle.summary.offline,
      synced,
      verified,
      consent: bundle.header.consent,
      header: bundle.header,
      frames: bundle.frames,
      summary: bundle.summary,
      ...graphFields,
    };
    if (verifyDone) record.verifyDone = true;
    if (verifyAttempts > 0 || prev?.verifyAttempts !== undefined) record.verifyAttempts = verifyAttempts;
    if (prev?.verificationStatus) record.verificationStatus = prev.verificationStatus;
    if (!verifyDone && prev?.verifyAfter) record.verifyAfter = prev.verifyAfter;
    await runStore.putRun(record);
  });
  if (finalized) {
    void replayPanel?.refreshRunList?.();
    if (immersive && bundle.summary.lifecycle==="ended") {
      window.dispatchEvent(new Event("id-cabinet-finished"));
    }
  }
  void replayPanel?.refreshCacheMeter?.();
}

// A private backup key alone cannot authorize replay writes. A device
// that also holds a matching authenticated player session may sync.
let deviceSession=false;
function verifiedRunSyncOwner() {
  return !locked && (!device || deviceSession) && typeof recoveryOwner === "string" && /^u-[a-f0-9]{64}$/.test(recoveryOwner) ? recoveryOwner : null;
}

function trackLocalWrite(runId, writeFn) {
  const prev = pendingLocalWrites.get(runId);
  const run = () => {
    try { return Promise.resolve(writeFn()).catch(() => null); }
    catch { return Promise.resolve(null); }
  };
  const next = prev ? prev.catch(() => null).then(run) : run();
  pendingLocalWrites.set(runId, next);
  next.finally(() => {
    if (pendingLocalWrites.get(runId) === next) pendingLocalWrites.delete(runId);
  });
  return next;
}
async function awaitLocalWrite(runId) {
  while (pendingLocalWrites.has(runId)) {
    await pendingLocalWrites.get(runId);
  }
}
function cloneBundleRecord(runId, bundle) {
  return {
    runId,
    appId: bundle.header.appId,
    startedAt: bundle.header.startedAt,
    updatedAt: Date.now(),
    offline: bundle.summary?.offline ?? false,
    consent: bundle.header.consent ? { ...bundle.header.consent } : undefined,
    header: { ...bundle.header, consent: bundle.header.consent ? { ...bundle.header.consent } : undefined },
    frames: Array.isArray(bundle.frames) ? bundle.frames.slice() : [],
    summary: bundle.summary ? { ...bundle.summary } : undefined,
  };
}
function hydrateVerifyState(runId, record) {
  if (!record) return;
  if (record.verified === true) {
    verifiedRunIds.add(runId);
    verifyDoneRunIds.add(runId);
  } else if (record.verifyDone === true) {
    // Old clients also used "done" for a transport failure at attempt
    // three, or a temporary service verdict. Neither acknowledges a score.
    const status = record.verificationStatus;
    if (["issuer_unavailable", "board_unavailable", "rate_limited", "error", "verification_pending", "rank_pending"].includes(status) ||
        (!status && record.verifyAttempts >= 3)) {
      delete record.verifyDone;
    } else {
      verifyDoneRunIds.add(runId);
    }
  }
}
function recordVerifyFailure(runId, prevAttempts = 0) {
  const attempts = Math.min(30, Math.max(0, prevAttempts, verifyBackoff.get(runId)?.attempts ?? 0) + 1);
  const delay = 30_000 * (2 ** Math.min(attempts - 1, 4));
  verifyBackoff.set(runId, { attempts, nextAt: Date.now() + delay });
  return attempts;
}
function canRetryVerify(runId, record) {
  hydrateVerifyState(runId, record);
  if (verifiedRunIds.has(runId) || verifyDoneRunIds.has(runId)) return false;
  const now = Date.now();
  const next = record?.verifyAfter;
  // A bad wall clock must not strand the run indefinitely.
  const due = value => Number.isSafeInteger(value) && value <= now + 480_000 ? value : 0;
  return now >= Math.max(due(next), due(verifyBackoff.get(runId)?.nextAt));
}

// Frame storage, replay verification and ranking can finish independently.
// A missing answer (including a lost response) never consumes the last retry.
async function checkRunScore(runId, record, inline, request, current) {
  if (!current()) return null;
  hydrateVerifyState(runId, record);
  if (verifyDoneRunIds.has(runId)) return {};
  const attempts = Number.isSafeInteger(record?.verifyAttempts) ? record.verifyAttempts : 0;
  let data = inline;
  let status = data?.verificationStatus;
  if (data?.verified !== true && !(data?.verified === false && status)) {
    if (!request || !canRetryVerify(runId, record)) return { pending: true };
    const response = await runSync.verifyRun(runId).catch(() => null);
    if (!current()) return null;
    const rejected = response?.status === 422 && response?.data?.verified === false;
    data = response?.status === 429 ? { verified: false, status: "rate_limited" } :
      response?.ok || rejected ? response.data : null;
    status = data?.verificationStatus ?? data?.status;
  }
  if (data?.runId !== undefined && data.runId !== runId) data = null;
  if (data?.verified === true && data.ok !== false && (status == null || status === "verified") &&
      (data.syncState == null || data.syncState === "synced")) {
    verifyBackoff.delete(runId);
    verifiedRunIds.add(runId);
    verifyDoneRunIds.add(runId);
    const ranked = Number.isSafeInteger(data.rank) && data.rank > 0 &&
      Number.isSafeInteger(data.totalPlayers) && data.totalPlayers >= data.rank;
    return { status: "verified", verified: true, done: true,
      label: ranked ? `Synced · #${data.rank.toLocaleString()} of ${data.totalPlayers.toLocaleString()}` : undefined };
  }
  if (data?.verified === false && [
    "diverged", "divergent", "ineligible_practice", "ineligible_or_withdrawn", "build_mismatch",
    "ambiguous_release", "unsupported", "partial_budget", "restored_snapshot_continuation",
    "unverified_build_hash", "unverified_no_server_engine", "unverified_wasm_worker_limit",
    "incomplete", "offline_replayed", "self_reported",
  ].includes(status)) {
    verifyBackoff.delete(runId);
    verifyDoneRunIds.add(runId);
    return { status, done: true, label: status === "offline_replayed" ? "Offline replay checked · unranked" :
      status === "divergent" || status === "diverged" ? "Score rejected · replay differs" : "Replay saved · unranked" };
  }
  const limited = data?.verified === false && status === "rate_limited";
  if (limited) verifyBackoff.set(runId, { attempts, nextAt: Date.now() + 60_000 });
  else recordVerifyFailure(runId, attempts);
  const retry = verifyBackoff.get(runId);
  return { pending: true, attempts: retry.attempts, nextAt: retry.nextAt,
    status: limited ? "rate_limited" : data?.verified === true ? "rank_pending" : "verification_pending" };
}

function saveRunScore(record, result) {
  record.synced = true;
  if (!result.verified && record.verified === true) return;
  if (result.status) record.verificationStatus = result.status;
  if (result.verified) record.verified = true;
  if (result.done) {
    record.verifyDone = true;
    delete record.verifyAfter;
  } else if (result.pending) {
    delete record.verifyDone;
    record.verificationStatus ??= "verification_pending";
    if (result.nextAt) record.verifyAfter = result.nextAt;
    if (Number.isInteger(result.attempts)) record.verifyAttempts = result.attempts;
  }
}

function flushRunToServer({ keepalive = false } = {}) {
  if (!runSync || !runSession || pair?.live || !isRunHosted() || !verifiedRunSyncOwner()) return Promise.resolve();
  const owner = verifiedRunSyncOwner();
  const session = runSession;
  if (!activeRunConsent().privateArchive) return Promise.resolve();
  runSyncPromise = runSyncPromise.then(async () => {
    if (runSession !== session || verifiedRunSyncOwner() !== owner) return;
    const consent = activeRunConsent();
    const bundle = runSession.exportBundle();
    if (!consent.privateArchive || bundle.header.consent?.privateArchive !== true) return;
    consent.publicGraph = consent.publicGraph && bundle.header.consent.publicGraph === true;
    if (!bundle.frames.length) return;
    const runId = bundle.header.runId;
    const pending = bundle.frames.filter((f) => f.seq > runAckedSeq);
    const ended = runSession.lifecycle === "ended";
    const pool = isPoolApp(bundle.header.appId);
    if (ended && runStore) await awaitLocalWrite(runId);
    const storedBefore = (ended && runStore) ? await runStore.getRun(runId).catch(() => null) : null;
    hydrateVerifyState(runId, storedBefore);
    const alreadySynced = syncedRunIds.has(runId) || storedBefore?.synced === true;
    const needsVerify = ended && !pool && !keepalive && !storedBefore?.verified && !storedBefore?.verifyDone && canRetryVerify(runId, storedBefore);
    if (ended ? alreadySynced && !needsVerify : !pending.length) return;
    if (navigator.onLine === false) {
      const stats = await runStore?.stats?.().catch(() => null);
      emitSyncState("queued", { pending: stats?.unsyncedCount ?? pending.length, bytes: stats?.unsyncedBytes, label: "Queued offline — syncing when online" });
      return;
    }
    activeSyncRunId = runId;
    try {
      emitSyncState("uploading", { pending: pending.length || 1, label: "Syncing to Cloudflare…" });
      let inlineVerify = null;
      if (!alreadySynced) {
        if (!runStartedRemote) {
          if (runSession !== session || verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
          const startRes = await runSync.startRun({ ...bundle.header, consent }, { keepalive });
          if (runSession !== session || verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
          if (!startRes.ok) {
            const stats = await runStore?.stats?.().catch(() => null);
            emitSyncState("queued", { pending: stats?.unsyncedCount ?? 1, bytes: stats?.unsyncedBytes, label: "Queued offline — syncing when online" });
            return;
          }
          runStartedRemote = true;
        }
        if (pending.length) {
          if (runSession !== session || verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
          const res = await runSync.flushFrames(runId, pending, { keepalive });
          if (runSession !== session || verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
          if (!res.ok) {
            const stats = await runStore?.stats?.().catch(() => null);
            emitSyncState("queued", { pending: stats?.unsyncedCount ?? pending.length, bytes: stats?.unsyncedBytes, label: "Queued offline — syncing when online" });
            return;
          }
          runAckedSeq = pending.at(-1).seq;
          inlineVerify = res.data ?? null;
        }
      }
      if (ended) {
        syncedRunIds.add(runId);
        const current = () => runSession === session && verifiedRunSyncOwner() === owner && activeRunConsent().privateArchive;
        const result = pool ? {} : await checkRunScore(runId, storedBefore, inlineVerify, needsVerify, current);
        if (!result || !current()) return;
        if (runStore) {
          await awaitLocalWrite(runId);
          const stored = await runStore.getRun(runId).catch(() => null);
          if (!current()) return;
          const record = stored ?? cloneBundleRecord(runId, bundle);
          saveRunScore(record, result);
          await runStore.putRun(record).catch(() => null);
          void replayPanel?.refreshRunList?.();
          void replayPanel?.refreshCacheMeter?.();
        }
        const stats = await runStore?.stats?.().catch(() => null);
        if (!current()) return;
        const rankLabel = result.label ?? "Synced to Cloudflare";
        if (result.pending) {
          emitSyncState("queued", { pending: stats?.unsyncedCount || 1, bytes: stats?.unsyncedBytes, label: "Uploaded · rank check retrying" });
        } else {
          const rem = stats?.unsyncedCount ?? 0;
          emitSyncState(rem > 0 ? "queued" : "synced", { pending: rem, bytes: stats?.unsyncedBytes, label: rem > 0 ? `${rem} queued offline` : rankLabel });
        }
      } else {
        const stats = await runStore?.stats?.().catch(() => null);
        const rem = stats?.unsyncedCount ?? 0;
        emitSyncState(rem > 0 ? "queued" : "synced", { pending: rem, bytes: stats?.unsyncedBytes, label: rem > 0 ? `${rem} queued offline` : "Synced to Cloudflare" });
      }
    } finally {
      if (activeSyncRunId === runId) activeSyncRunId = null;
    }
  }).catch(async () => {
    const stats = await runStore?.stats?.().catch(() => null);
    emitSyncState("queued", { pending: stats?.unsyncedCount ?? 1, bytes: stats?.unsyncedBytes, label: "Queued offline — syncing when online" });
  });
  return runSyncPromise;
}

let queueFlushing = false;
function flushQueuedRuns() {
  if (queueFlushing || !runStore || !runSync || !isRunHosted() || navigator.onLine === false ||
      !activeRunConsent().privateArchive) return Promise.resolve();
  const owner = verifiedRunSyncOwner();
  if (!owner) return Promise.resolve();
  queueFlushing = true;
  runSyncPromise = runSyncPromise.then(async () => {
    try {
      if (verifiedRunSyncOwner() !== owner || navigator.onLine === false) return;
      // Scan the whole bounded cache before filtering by owner or sync state.
      // Otherwise fifty recent synced runs can permanently hide older work.
      const all = await runStore.listRuns({ limit: Infinity }).catch(() => []);
      if (verifiedRunSyncOwner() !== owner) return;
      const pendingRuns = all.filter((r) => {
        const p0 = r?.header?.participants?.[0]?.playerId;
        if (p0 !== owner) return false;
        const savedConsent = r?.header?.consent ?? r?.consent;
        if (savedConsent?.privateArchive !== true) return false;
        const ended = r?.summary?.lifecycle === "ended";
        if (!r.synced) return true;
        hydrateVerifyState(r.runId, r);
        return ended && !isPoolApp(r.appId) && !r.verified && !r.verifyDone && canRetryVerify(r.runId, r);
      });
      if (!pendingRuns.length) return;
      emitSyncState("uploading", { pending: pendingRuns.length, label: `Syncing ${pendingRuns.length} queued run${pendingRuns.length === 1 ? "" : "s"}…` });
      let verifyPending = 0;
      let rankLabel = "Synced to Cloudflare";
      for (const row of pendingRuns) {
        if (verifiedRunSyncOwner() !== owner || navigator.onLine === false) break;
        await awaitLocalWrite(row.runId);
        const full = await runStore.getRun(row.runId).catch(() => null);
        if (!full?.header || !Array.isArray(full.frames) || !full.frames.length) continue;
        if (verifiedRunSyncOwner() !== owner || navigator.onLine === false) break;
        const runId = full.header.runId;
        if (runId !== row.runId || full.header.participants?.[0]?.playerId !== owner) continue;
        if (runId === activeSyncRunId) continue;
        if (runId === runSession?.exportBundle?.()?.header?.runId && runSession?.lifecycle !== "ended") continue;
        const savedConsent = full.header.consent ?? full.consent;
        if (savedConsent?.privateArchive !== true) continue;
        const current = activeRunConsent();
        if (!current.privateArchive) return;
        const pool = isPoolApp(full.header.appId);
        const runConsent = {
          privateArchive: true,
          publicGraph: !pool && savedConsent.publicGraph === true && current.publicGraph === true,
        };
        activeSyncRunId = runId;
        try {
          let inlineVerify = null;
          if (!full.synced) {
            const up = await runSync.uploadBundle({
              header: { ...full.header, consent: runConsent },
              frames: full.frames,
            }).catch(() => null);
            if (verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
            if (!up?.ok) continue;
            full.synced = true;
            syncedRunIds.add(runId);
            inlineVerify = up.data ?? null;
          }
          const allowed = () => verifiedRunSyncOwner() === owner && activeRunConsent().privateArchive;
          if (!allowed()) return;
          if (full.summary?.lifecycle === "ended" && !pool) {
            const result = await checkRunScore(runId, full, inlineVerify, true, allowed);
            if (!result || !allowed()) return;
            if (result.done && !result.verified) full.verified = false;
            saveRunScore(full, result);
            if (result.pending) verifyPending++;
            if (result.label) rankLabel = result.label;
          }
          await runStore.putRun(full).catch(() => null);
          if (verifiedRunSyncOwner() !== owner) return;
        } finally {
          if (activeSyncRunId === runId) activeSyncRunId = null;
        }
      }
      void replayPanel?.refreshRunList?.();
      void replayPanel?.refreshCacheMeter?.();
      const stats = await runStore.stats().catch(() => null);
      if (verifiedRunSyncOwner() !== owner) return;
      const remaining = stats?.unsyncedCount ?? 0;
      if (verifyPending > 0) {
        emitSyncState("queued", { pending: Math.max(remaining, verifyPending), bytes: stats?.unsyncedBytes, label: "Uploaded · rank check retrying" });
      } else if (remaining > 0) {
        emitSyncState("queued", { pending: remaining, bytes: stats?.unsyncedBytes, label: `${remaining} queued offline` });
      } else {
        emitSyncState("synced", { pending: 0, bytes: stats?.unsyncedBytes, label: rankLabel });
      }
    } finally {
      queueFlushing = false;
    }
  }).catch(() => {
    queueFlushing = false;
  });
  return runSyncPromise;
}

function startFreshRunSession({ seed = currentSeed, paused: initPaused = false, bootstrap = runBootstrap, payload = undefined } = {}) {
  if (!meta) return;
  runAckedSeq = 0;
  runStartedRemote = false;
  lastRunOutcome = null;
  lastOpponentMode = table?.mode();
  const consent = activeRunConsent();
  const owner = recoveryOwner && /^u-[a-f0-9]{64}$/.test(recoveryOwner) ? recoveryOwner : "local";
  runSession = new RunSession({
    appId: id,
    appVersion: meta.version,
    buildSha256: currentBuildSha256,
    modeRoot: "player",
    // A navigation error can select the cached edition even while the
    // system reports network access. Preserve that origin throughout replay.
    offline: Boolean(edition),
    seed,
    settings: collectRunSettings(),
    participants: [{ seat: player, playerId: owner }],
    consent,
    guest: app,
  });
  if (payload?.restoredFromSnapshot) restoredSessions.add(runSession);
  runSession.start({ paused: initPaused, bootstrap: bootstrap?.length ? bootstrap : undefined, payload });
  void persistLocalRun(true);
}

function archiveDetachedSession(prevSession, reason) {
  if (!prevSession || pair?.live) return;
  if (prevSession.lifecycle !== "ended") {
    try { prevSession.end({ reason, seat: player }); } catch {}
  }
  const bundle = prevSession.exportBundle();
  const graphFields = localGraphFields(prevSession);
  const prevAcked = runAckedSeq;
  const prevStarted = runStartedRemote;
  if (runStore && bundle.frames.length) {
    const runId = bundle.header.runId;
    void trackLocalWrite(runId, async () => {
      const READ_FAILED = Symbol("read-failed");
      let existing = null;
      if (typeof runStore.getRun === "function") {
        try { existing = await runStore.getRun(runId); }
        catch { existing = READ_FAILED; }
      }
      if (existing === READ_FAILED && bundle.summary?.lifecycle === "ended") return;
      const prev = existing === READ_FAILED ? null : existing;
      hydrateVerifyState(runId, prev);
      const synced = prev?.synced === true || syncedRunIds.has(runId);
      const verified = prev?.verified === true || verifiedRunIds.has(runId);
      const verifyDone = prev?.verifyDone === true || verifyDoneRunIds.has(runId) || verified;
      const memAttempts = verifyBackoff.get(runId)?.attempts ?? 0;
      const storedAttempts = Number.isInteger(prev?.verifyAttempts) ? prev.verifyAttempts : 0;
      const verifyAttempts = Math.max(storedAttempts, memAttempts);
      const record = {
        runId,
        appId: bundle.header.appId,
        startedAt: bundle.header.startedAt,
        updatedAt: Date.now(),
        offline: bundle.summary.offline,
        synced,
        verified,
        consent: bundle.header.consent,
        header: bundle.header,
        frames: bundle.frames,
        summary: bundle.summary,
        ...graphFields,
      };
      if (verifyDone) record.verifyDone = true;
      if (verifyAttempts > 0 || prev?.verifyAttempts !== undefined) record.verifyAttempts = verifyAttempts;
      if (prev?.verificationStatus) record.verificationStatus = prev.verificationStatus;
      if (!verifyDone && prev?.verifyAfter) record.verifyAfter = prev.verifyAfter;
      await runStore.putRun(record);
    }).then(() => {
      void replayPanel?.refreshRunList?.();
      void replayPanel?.refreshCacheMeter?.();
    });
  }
  if (runSync && isRunHosted() && verifiedRunSyncOwner() && bundle.frames.length) {
    const savedConsent = bundle.header.consent;
    if (savedConsent?.privateArchive === true) {
      const pool = isPoolApp(bundle.header.appId);
      const owner = verifiedRunSyncOwner();
      runSyncPromise = runSyncPromise.then(async () => {
        const current = activeRunConsent();
        if (!current.privateArchive || verifiedRunSyncOwner() !== owner) return;
        const consent = {
          privateArchive: true,
          publicGraph: !pool && savedConsent.publicGraph === true && current.publicGraph === true,
        };
        if (navigator.onLine === false) {
          const stats = await runStore?.stats?.().catch(() => null);
          emitSyncState("queued", { pending: stats?.unsyncedCount ?? 1, bytes: stats?.unsyncedBytes, label: "Queued offline — syncing when online" });
          return;
        }
        const runId = bundle.header.runId;
        activeSyncRunId = runId;
        try {
          let started = prevStarted;
          if (!started) {
            if (verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
            const sr = await runSync.startRun({ ...bundle.header, consent });
            if (verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
            if (!sr.ok) {
              const stats = await runStore?.stats?.().catch(() => null);
              emitSyncState("queued", { pending: stats?.unsyncedCount ?? 1, bytes: stats?.unsyncedBytes, label: "Queued offline — syncing when online" });
              return;
            }
            started = true;
          }
          const pending = bundle.frames.filter((f) => f.seq > prevAcked);
          if (!pending.length) return;
          if (verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
          const fr = await runSync.flushFrames(runId, pending);
          if (verifiedRunSyncOwner() !== owner || !activeRunConsent().privateArchive) return;
          if (!fr.ok) {
            const stats = await runStore?.stats?.().catch(() => null);
            emitSyncState("queued", { pending: stats?.unsyncedCount ?? 1, bytes: stats?.unsyncedBytes, label: "Queued offline — syncing when online" });
            return;
          }
          const inlineVerify = fr.data ?? null;
          syncedRunIds.add(runId);
          const READ_FAILED = Symbol("read-failed");
          let storedBefore = null;
          if (runStore) {
            await awaitLocalWrite(runId);
            if (typeof runStore.getRun === "function") {
              try { storedBefore = await runStore.getRun(runId); }
              catch { storedBefore = READ_FAILED; }
            }
          }
          const prevBefore = storedBefore === READ_FAILED ? null : storedBefore;
          const allowed = () => verifiedRunSyncOwner() === owner && activeRunConsent().privateArchive;
          const result = pool ? {} : await checkRunScore(runId, prevBefore, inlineVerify, storedBefore !== READ_FAILED, allowed);
          if (!result || !allowed()) return;
          if (runStore) {
            await awaitLocalWrite(runId);
            let stored = null;
            if (typeof runStore.getRun === "function") {
              try { stored = await runStore.getRun(runId); }
              catch { stored = READ_FAILED; }
            }
            if (!allowed()) return;
            if (stored !== READ_FAILED) {
              const record = stored ?? cloneBundleRecord(runId, bundle);
              saveRunScore(record, result);
              await runStore.putRun(record).catch(() => null);
              void replayPanel?.refreshRunList?.();
              void replayPanel?.refreshCacheMeter?.();
            }
          }
          const stats = await runStore?.stats?.().catch(() => null);
          if (!allowed()) return;
          const rankLabel = result.label ?? "Synced to Cloudflare";
          if (result.pending) {
            emitSyncState("queued", { pending: stats?.unsyncedCount || 1, bytes: stats?.unsyncedBytes, label: "Uploaded · rank check retrying" });
          } else {
            const rem = stats?.unsyncedCount ?? 0;
            emitSyncState(rem > 0 ? "queued" : "synced", { pending: rem, bytes: stats?.unsyncedBytes, label: rem > 0 ? `${rem} queued offline` : rankLabel });
          }
        } finally {
          if (activeSyncRunId === runId) activeSyncRunId = null;
        }
      }).catch(async () => {
        const stats = await runStore?.stats?.().catch(() => null);
        emitSyncState("queued", { pending: stats?.unsyncedCount ?? 1, bytes: stats?.unsyncedBytes, label: "Queued offline — syncing when online" });
      });
    }
  }
}

async function finishAndArchiveRun(reason = "finished", { keepalive = false } = {}) {
  if (!runSession || pair?.live) return;
  if (runSession.lifecycle !== "ended") {
    try { runSession.end({ reason, seat: player }); } catch {}
  }
  await persistLocalRun(true);
  if (edition) emitSyncState("offline", { pending: 0 });
  else if (!verifiedRunSyncOwner()) emitSyncState("local-cache", { pending: 0, label: "Cached locally · sign in to sync" });
  await flushRunToServer({ keepalive });
}

const playerMeter = createPlayerMeasurements();
const latestPlayerTiming = observeHostedTiming();

function instrumentApp(rawApp) {
  if (!rawApp || rawApp.__idRunInstrumented) return rawApp;
  playerMeter.instrument(rawApp);
  const origUpdate = rawApp.update.bind(rawApp);
  const origUpdateBytes = rawApp.updateBytes.bind(rawApp);
  const origSendHostEvent = rawApp.sendHostEvent.bind(rawApp);
  const origReset = rawApp.reset.bind(rawApp);

  const withSuppressedHook = (fn) => {
    const prevSuppress = suppressAppHook;
    suppressAppHook = true;
    try {
      return fn();
    } finally {
      suppressAppHook = prevSuppress;
    }
  };

  rawApp.update = (participant, text) => {
    withSuppressedHook(() => origUpdate(participant, text));
    if (suppressAppHook || pair?.live) return;
    if (!runSession) {
      runBootstrap.push({ seat: participant, text });
      return;
    }
    const isRestartToken =
      (id === "pacifism" && ["r", "R", "restart", "reset"].includes(text)) ||
      (id === "asteroids" && text === "restart") ||
      (id === "shogi" && text === "restart") ||
      (id === "cloud-cobbler" && text === "reset");
    if (runSession.lifecycle === "ended") {
      startFreshRunSession({
        seed: currentSeed,
        paused: id === "pacifism",
        bootstrap: isRestartToken ? [{ seat: participant, text }] : undefined,
        payload: { continuedAfterEnd: true },
      });
      if (!isRestartToken) {
        runSession.input(text, {
          seat: participant,
          actorType: table && participant === 2 && table.mode() !== "shared" ? "ai" : "human",
          aiMode: table?.mode(),
          apply: false,
        });
      }
      return;
    }
    if (isRestartToken) {
      runSession.restart({
        mode: "event",
        text,
        paused: awaitingStart,
        seat: participant,
        apply: false,
      });
    } else {
      runSession.input(text, {
        seat: participant,
        actorType: table && participant === 2 && table.mode() !== "shared" ? "ai" : "human",
        aiMode: table?.mode(),
        apply: false,
      });
    }
  };

  rawApp.updateBytes = (participant, bytes) => {
    withSuppressedHook(() => origUpdateBytes(participant, bytes));
    if (suppressAppHook || pair?.live) return;
    const text = new TextDecoder("utf-8", { fatal: false }).decode(bytes);
    if (!runSession) {
      runBootstrap.push({ seat: participant, text });
      return;
    }
    if (runSession.lifecycle !== "ended") {
      runSession.input(text, { seat: participant, apply: false });
    }
  };

  rawApp.sendHostEvent = (eventObj) => {
    withSuppressedHook(() => origSendHostEvent(eventObj));
    if (suppressAppHook || pair?.live) return;
    if (!runSession) {
      runBootstrap.push({ hostEvent: eventObj });
      return;
    }
    if (runSession.lifecycle === "ended") return;
    if (eventObj?.cap === "time.tick") {
      runSession.tick({
        interval: eventObj.interval ?? 16,
        mode: paused ? "next_tick" : "play",
        now: eventObj.now ?? Date.now(),
        apply: false,
      });
    } else {
      runSession.hostEvent(eventObj, { apply: false });
    }
  };

  rawApp.reset = (nextSeed = 0n) => {
    withSuppressedHook(() => origReset(nextSeed));
    currentSeed = BigInt.asUintN(64, BigInt(nextSeed));
    if (suppressAppHook || pair?.live || !runSession) return;
    if (runSession.lifecycle !== "ended") {
      runSession.restart({ seed: currentSeed, mode: "reinit", paused, apply: false });
    }
  };

  rawApp.__idRunInstrumented = true;
  return rawApp;
}
// Plain-language names for capabilities a local session cannot provide, so
// the status line never exposes a raw capability name (e.g. "graph.read")
// or implies the app's local data is unavailable (#25677).
const capNames = {
  "boards":"shared boards", "chat.history":"earlier chat history", "chat.say":"posting chat messages",
  "client.file.read":"files on this device", "document.put":"the shared document workspace",
  "exec.python":"a Python runtime", "feed":"the shared feed", "graph":"the shared graph workspace",
  "graph.read":"the shared graph workspace", "http.fetch":"web access", "issues":"the shared issue tracker",
  "media.put":"the shared media library", "net.connect":"network connections", "notes":"the shared notes workspace",
  "stream.post":"posting to the shared stream",
};
const capName = cap => capNames[cap] || cap.replace(/[._]+/g," ");

const examples = {
  "calc-basic":"0.1 + 0.2", "calc-graph":"plot x^2 - 2", "calc-prog":"set 0xff",
  "calc-units-fx":"1 mi to km", "calc-sci-rpn":"0.1 0.2 +", "bill-split":"split 42.50 3 18",
  "sky-courier":"buy 0",
  "floor-pack":"floor 15 12 20 36.50 10",
  "drive-time":"drive 22:15 180 60 30",
  "aurora-reach":"rescue 0",
  "power-cost":"power 1500 4 30 16.5",
  "focus-blocks":"focus 09:00 25 5 4",
  "reading-pace":"read 320 72 14 30",
  "print-fit":"print 3600 2400 10 8",
  "sale-price":"sale 80 25 5.5", "trip-cost":"trip 300 30 3.5 2",
  "shift-hours":"shift 22:30 06:15 30 4", "paint-plan":"paint 420 2 350 10",
  "unit-price":"compare 3.75 12 6.50 24", "savings-goal":"plan 500 125 8",
  "recipe-scaler":"scale 4 6 1.5 cups flour", "contacts":"add abcdefgh12345678 sky",
  "timers":"start tea 4m", "poll":"ask When should we meet?", "workspace-pages":"open p1",
  "lending":"checkout DRILL-01 BORROWER-ALICE", "checklist":"add one Buy milk",
  "forums":"topic general Weekend plans", "bridge":"bid 1C", "codenames":"as red-spymaster",
  "notebook":"add_md intro My notebook", "core-graph":"object project Summer plans",
  "mind-map":"add trip R Plan a trip", "sticky-didit":"note home Water the plants",
  "cal-personal":"add 2026-12-15 09:00 30 Planning", "cal-shared":"add team 2026-12-15 09:00 30 Stand-up",
  "sketch":"rect box 20 30", "file-explorer":"select readme.md", "issue-board":"create Plan a trip",
  "notes-wall":"add Pick up a library book", "sheets":"set A2 40", "irc":"/join #general", "launchpad":"next", "light-trails":"players 3",
};
const hints = {
  "sky-courier":"Buy food with buy 0, fly to Ember with fly 1 and sell with sell 0. Try Drift Haven in the store for illustrated routes and shared docks.",
  "vault":"Use [[double brackets]] to link notes. Save & move keeps the whole vault together.",
  "sheets":"Use the Formula Bar to edit cells, then choose Set Cell.",
  "bridge":"Start with bid 1C, then switch seats with as e and enter bid pass.",
  "codenames":"Choose as red-spymaster and give a clue such as clue river 2. Switch to as red-agent and enter guess 1.",
  "lounge":"Change seats to join as another player. The local clock updates every five seconds.",
  "backgammon":"Move with 24/18, bar/22 or 3/off.",
  "farkle":"Enter k15 to keep dice 1 and 5.",
  "go":"Enter row then column, for example 44.",
  "patience":"Try w>3, 6>f or 4>7.",
  "reversi":"Enter row then column, for example 23.",
  "yacht":"Score a category, for example full_house.",
  "light-trails":"WASD steers A. IJKL steers B.",
  "paddle-ball":"Use W/S for the left paddle and I/K for the right.",
  "trio-drop":"A/D move, W rotates, S descends and X drops.",
  "slipstream-sleds":"Choose one action for each rider; the round resolves when both have chosen.",
};
const buttons = {
  "abyss-ledger":["map","w","f","a","x","d","z","s","stairs","inv","talk","ledger","quests","shop","commands"],
  "chess":["a","w","s","d"," "], "checkers":["a","w","s","d"," "],
  "pacifism":["a","w","s","d","restart"], "asteroids":["ArrowLeft","ArrowUp","ArrowRight"," ","h","restart"],
  "space-invaders":["a","d"," ","Enter"], "territory":["h","j","k","l"," "],
  "bricks":["a","d"], "paddle-ball":["w","s","i","k"],
  "light-trails":["w","a","s","d","i","j","k","l","t","f","g","h","up","left","down","right","players 2","players 3","players 4"],
  "trio-drop":["a","d","w","s","x"], "craps":["pass","dont","roll"],
  "connect-four":[..."0123456"], "mancala":[..."123456"], "backgammon":["roll"],
  "farkle":["roll","bank"], "go":["pass"],
  "patience":["draw","auto"], "yacht":["roll",..."12345","chance"],
  "slipstream-sleds":["a","s","d","j","k","l"],
  "rhythm-lanes":["d","f","j","k"],

};
const arrowNames = ["ArrowLeft","ArrowUp","ArrowDown","ArrowRight"];
const touchLabels = {
  "rhythm-lanes":["D","F","J","K"],
  "abyss-ledger":["Map","↑","Skill","←","Wait","→","Tonic","↓","To stairs","Bag","Talk","Run history","Quests","Shop","Commands"],
  "chess":["←","↑","↓","→","Select"], "checkers":["←","↑","↓","→","Select"],
  "pacifism":["←","↑","↓","→","Restart"], "asteroids":["Turn ←","Thrust","Turn →","Fire","Jump","Restart"],
  "space-invaders":["←","→","Fire","Next"], "territory":["←","↓","↑","→","Claim"],
  "bricks":["←","→"], "paddle-ball":["Left ↑","Left ↓","Right ↑","Right ↓"],
  "light-trails":["A ↑","A ←","A ↓","A →","B ↑","B ←","B ↓","B →","C ↑","C ←","C ↓","C →","D ↑","D ←","D ↓","D →","2 riders","3 riders","4 riders"],
  "trio-drop":["←","→","Rotate","↓","Drop"], "craps":["Pass","Don't pass","Roll"],
  "connect-four":[..."1234567"],
  "slipstream-sleds":["P1 Coast","P1 Draft","P1 Boost","P2 Coast","P2 Draft","P2 Boost"],
};
const screenKeys = [...arrowNames,"Enter"," "];
const controlLabels = {ArrowLeft:"←", ArrowUp:"↑", ArrowDown:"↓", ArrowRight:"→", " ":"Space"};
function encode(key) {
  const i = arrowNames.indexOf(key);
  if(id==="space-invaders" && key==="ArrowUp") return " ";
  if(id==="light-trails" && i>=0) return ["left","up","down","right"][i];
  if (i >= 0 && Object.hasOwn(touchLabels,id)) {
    const map = id === "territory" ? ["h","k","j","l"] : id === "paddle-ball" ? ["","w","s",""] : ["a","w","s","d"];
    return map[i] || null;
  }
  if (id === "trio-drop" && key === " ") return "x";
  return encodeKeyEvent({key});
}
function configureRiders() {
  const state=app.records(), seats=state.riders??2;
  const list=$("keys").children;
  for(let i=0;i<list.length;i++) list[i].hidden=i>=16?Boolean(state.ticks)||pair?.live:i>=4*seats;
}
// A long press is gameplay input. Keep browser menus on links (including
// links inside the pad), text and form controls. The pad survives restores.
const keyPad = $("keys");
keyPad.addEventListener("contextmenu", event => {
  if (event.target.closest("button[data-key]")) event.preventDefault();
});
keyPad.addEventListener("touchstart", event => {
  // Only a successfully captured pointer has already sent its action.
  // Leave click synthesis intact for tap-only controls and capture failure.
  if (event.cancelable && event.target.closest("button[data-held]")) event.preventDefault();
}, {passive:false});

// Roc lists legal commands on the last line, including hint and reset limits.
function syncCrestControls(view) {
  const actions = view.trimEnd().split("\n").at(-1);
  for (const button of keyPad.querySelectorAll("button[data-key]")) {
    const command = button.dataset.key === "h" ? "Hint" : button.textContent;
    button.disabled = !actions.includes(`[${command}]`);
  }
}

// Read allowances from the guest so paid reveals survive reload and undo.
function syncFleetControls(view) {
  const state = app.records();
  const finished = state.app_result.outcome !== "in_progress";
  const advisor = view.includes("FLEET FIVE - TACTICAL INTEL");
  const remaining = { t: state.tacks_left, s: state.scouts_left, u: state.undos_left };
  for (const [key, label] of game.keys) {
    const button = keyPad.querySelector(`[data-key="${key}"]`);
    if (!button) continue;
    if (key === "i") {
      button.textContent = advisor ? "Close hint" : finished ? "Hint (free)" : `Hint (${state.hints_left})`;
      button.disabled = !advisor && !finished && !state.hints_left;
    } else if (key === "h" || key === "l") {
      button.textContent = view.includes("FLEET FIVE - " + label.toUpperCase()) ? "Close " + label.toLowerCase() : label;
    } else if (key !== "m" && key !== "next") {
      if (key in remaining) button.textContent = `${label} (${remaining[key]})`;
      button.disabled = finished || remaining[key] === 0 || (key === "b" && !state.cargo);
    }
  }
}

// Read the active seat's allowance from Roc, including after a restore.
function syncDominoHint(view) {
  const button = keyPad.querySelector('[data-key="hint"]');
  if (!button) return;
  const seat = /Hints left for ([A-D]): (\d+)/.exec(view);
  button.disabled = !seat || seat[2] === "0" || !view.includes("[hint]");
  button.textContent = seat ? `Hint −2 (${seat[2]})` : "Hint −2";
  button.setAttribute("aria-label", seat
    ? `Hint, costs 2 points, ${seat[2]} left for ${seat[1]}`
    : "Hint, costs 2 points, unavailable");
}

// Window Tax advertises V only while its accepted input path is empty.
// Use the guest hint so rejected moves and restored games agree with keyboard input.
function syncWindowTaxLevel(view) {
  const level = keyPad.querySelector('[data-key="v"]');
  if (level) level.disabled = !view.includes("V level before play");
}

function syncOrchardControls(view) {
  const available = new Set(view.match(/^Buttons: (.+)$/m)?.[1].split(" | "));
  for (const button of keyPad.querySelectorAll("button[data-key]")) {
    const key = button.dataset.key;
    button.hidden = !available.has(orchardActions[key] ?? key);
    if (key === "x") button.textContent = view.includes("x down-right") ? "Place ↘" : "Place →";
    if (key === "z") button.textContent = view.includes("z down-left") ? "Place ↙" : "Place ↓";
  }
}

// Only expose actions advertised for this seat. Roc owns the budgets,
// including the free dismissal of a hint after the last assist is spent.
function syncIceControls(view) {
  const legal = new Set(view.match(/^Buttons: (.+)$/m)?.[1].split(/\s+/));
  const actions = {a:"left", d:"right", x:"play", u:"humans", v:"level", h:"hint", b:"auto", c:"cpu", z:"undo"};
  for (const button of keyPad.querySelectorAll("button[data-key]")) {
    const key = button.dataset.key;
    button.hidden = !legal.has(actions[key] ?? key);
    if (key === "reset") button.textContent = legal.has("undo") ? "Reset −10" : "Reset";
    if (key === "next") delete button.dataset.bind;
    button.setAttribute("aria-label", button.textContent);
  }
}

function syncEuchreControls(view) {
  const row = view.match(/^Buttons: (.*)$/m)?.[1] ?? "";
  const { assists, undos } = app.records();
  const hint = view.includes("Hint for P");
  const action = row.match(/\[X (\w+)\]/)?.[1];
  const tokens = { a:"<", d:">", x:"X "+action, z:"Z pass", f:"F alone", u:"U humans",
    v:"V cpu", c:"C cpu", b:"B auto", h:"Hint", w:"Undo", n:"Next" };
  for (const [key,label] of pad.keys) {
    const button = keyPad.querySelector(`[data-key="${key}"]`);
    if (!button) continue;
    button.hidden = !row.includes(`[${tokens[key]}]`);
    if (key === "x" && action) button.textContent = action[0].toUpperCase()+action.slice(1);
    if (key === "h") button.textContent = hint ? "Hide hint (free)" : label;
    if (key === "b" || key === "h") button.disabled = assists >= 6 && !(key === "h" && hint);
    // EU saves have a 13-character header, then decisions, then optional |debt.
    if (key === "w") button.disabled = undos >= 3 || app.snapshot().split("|")[0].length === 13;
  }
}

function syncFaultlineControls(view) {
  // The guest lists [next] even during play. Only finished stages offer stage selection.
  const finished = view.includes("[next] [reset] [1]");
  for (const button of keyPad.querySelectorAll("button[data-key]")) {
    const key = button.dataset.key;
    button.hidden = key === "n" ? !finished : finished && key !== "reset";
  }
}

function syncWildfireControls(view) {
  const row = view.match(/^Buttons: (.*)$/m)?.[1] ?? "";
  for (const [key,label] of pad.keys) {
    const button = keyPad.querySelector(`[data-key="${key}"]`);
    if (button) button.hidden = !row.includes(`[${key === "h" ? "Hint" : label}]`);
  }
}

// Either kart can take over from the CPU. Follow the guest for boost,
// hint and race availability, including after a restored pause.
function syncKartControls(view) {
  const row = view.split("\n").find(line => line.startsWith("Buttons:")) ?? "";
  for (const button of keyPad.querySelectorAll("button[data-key]")) {
    const key = button.dataset.key;
    button.hidden = !row.includes(`[${key}]`);
    if (key === "help") button.textContent = row.includes("[esc]") ? "Close help" : "Help";
  }
}

function syncDockyardControls(view) {
  // Follow the guest after a reset, rematch or restored race.
  const row = view.split("\n").find(line => line.includes("Buttons:")) ?? "";
  const choosing = row.includes("[solo]");
  const twoPlayers = row.includes("[b-left]");
  for (const button of keyPad.querySelectorAll("button[data-key]")) {
    const key = button.dataset.key;
    if (key === "reset") continue;
    button.hidden = dockyardActions.has(key) ? !row.includes(`[${key}]`)
      : choosing || (!twoPlayers && "ijklm".includes(key));
  }
}

const castleActions = {
  hint:"Hint −50", tick:"Tick", pause:"Pause", resume:"Resume", undo:"Undo",
  solo:"Solo", classic:"Classic", clockwork:"Clockwork", master:"Master",
};

// The guest lists available commands on each paint, including spent limits.
function syncCastleControls(view) {
  const rows = view.split("\n").filter(line => line.includes("Buttons:")).join("");
  const solo = view.includes("BLUE: CPU");
  for (const button of keyPad.querySelectorAll("button[data-key]")) {
    const key = button.dataset.key;
    if (key === "reset") continue;
    if (key.length === 1) {
      button.hidden = !rows.includes("[left]") || (solo && "jklmi".includes(key));
    } else {
      button.hidden = !rows.includes(`[${key}]`);
      if (key === "solo") button.textContent = solo ? "Two players" : "Solo";
    }
  }
}

// Re-parse the actions the game declares in its own text on every paint
// and rebuild just the declared buttons when the set changes — a game
// that only mentions "Press F to fire" after the blaster pickup gets its
// Fire button then, not never. Nav/core/reset/chrome buttons are untouched.
function syncDeclaredDeck(view) {
  if (!deckState || typeof view !== "string" || view === deckState.text) return;
  deckState.text = view;
  const { changed, declared, keys } = declaredDeckUpdate(deckState.declared, view.slice(0, 12000), deckState.taken);
  if (!changed) return;
  deckState.declared = keys;
  const pad = $("keys");
  for (const stale of pad.querySelectorAll("button[data-declared]")) stale.remove();
  const anchor = pad.querySelector("button[data-deck-chrome]") ||
    [...pad.querySelectorAll("button[data-key]")].find(b => deckState.taken.includes(b.dataset.key) && (b.dataset.key === "reset" || b.dataset.key === "restart"));
  for (const [key, label] of declared) {
    const b = document.createElement("button");
    b.dataset.key = key;
    b.dataset.declared = key;
    b.textContent = label;
    b.setAttribute("aria-label", label);
    b.classList.add("default-deck-key");
    if (/^[a-z0-9]$/i.test(key)) b.setAttribute("aria-keyshortcuts", key);
    b.onclick = () => { input(key); surface.focus({preventScroll:true}); };
    const host = anchor?.parentNode ?? pad.querySelector(".virtual-deck-actions") ?? pad;
    if (anchor) host.insertBefore(b, anchor); else host.append(b);
  }
}

function canRepeatInput() {
  return !replayActive && !paused && !restoring && !browsing && !document.hidden &&
    !playControlsHidden(document.body) && document.body.dataset.state === "ready";
}

function syncHoneyControls() {
  // The pad sends the guest's tick command. Never also step the host clock.
  $("step").hidden = true;
  const beat = $("keys").querySelector('[data-key="tick"]');
  if (beat) beat.disabled = !paused || !intervals.length;
}

function syncDriftControls() {
  $("step").hidden = true;
  const tickButton = $("keys").querySelector('[data-key="tick"]');
  if (tickButton) tickButton.hidden = !paused || !intervals.length;
  const hint = $("keys").querySelector('[data-key="hint"]');
  if (hint) {
    const used = app.records().hints;
    hint.textContent = `Hint ${used}/3 used, −25 pts`;
    hint.disabled = used >= 3 || !intervals.length;
  }
}

function controls(kind) {
  // Loading a checkpoint rebuilds the buttons. Dispose old keyboard
  // listeners and pointer owners before mounting the replacement deck.
  virtualStick?.destroy();
  virtualStick = null;
  if (!pilot) {
    cancelHold?.destroy?.();
    cancelHold = () => {};
  }
  $("keys").classList.remove("grid-direction-pad", "virtual-deck");
  delete $("keys").dataset.padStyle;
  delete $("keys").dataset.deckMode;
  if (["river-crossing","tunnel-digger","chomper-maze"].includes(id)) {
    $("keys").classList.add("grid-direction-pad");
    $("line").hidden=true;
  }
  arcadeControls?.destroy();
  arcadeControls = undefined;
  caveThrust?.destroy();
  caveThrust = undefined;
  gamepadControls?.destroy();
  gamepadControls = undefined;
  // Default button deck: every game without hand-built controls (touch
  // screen, command pad, button list, club board) still gets nav + core
  // buttons, plus buttons for actions its own text declares. Buttons send
  // the keyboard's tokens, so keyboard play is unchanged.
  const hasClassicCanvas = Boolean(classic && illustrated && surface.querySelector("canvas.atlas-art"));
  const adapted = Boolean(pad || Object.hasOwn(buttons,id) || touch || table || hasClassicCanvas || game?.family);
  const viewText = (()=>{ try { return app?.view() ?? ""; } catch { return ""; } })();
  const deck = defaultDeck({ adapted, kind, utility: isDedicatedUtility || shouldHideCommandLine(id), text: viewText });
  const deckLabels = new Map((deck?.keys ?? []).map(({key,label,name,group})=>[key,{label,name,group}]));
  const keys = pad ? pad.keys.map(([key])=>key) : Object.hasOwn(buttons,id) ? buttons[id] : deck ? deck.keys.map(({key})=>key) : kind === "screen" ? screenKeys : [];
  if (id === "crank-castle") keys.push(...Object.keys(castleActions));
  const needsResetButton = Boolean(game) && !keys.includes("reset") && !keys.includes("restart");
  const allKeys = needsResetButton ? [...keys, "reset"] : keys;
  if (id==="abyss-ledger") {
    $("line").hidden=true;
    $("keys").classList.add("abyss-controls");
    surface.classList.add("abyss-surface");
  }
  if (id === "chip8" && pad?.layout === "chip8-debugger") {
    const hoverTip = matchMedia("(hover: hover)").matches && !matchMedia("(any-pointer: coarse)").matches;
    const makeChip8Button = ([key, label], isHex = false) => {
      const b = document.createElement("button");
      b.type = "button";
      b.dataset.key = key;
      b.textContent = label;
      b.setAttribute("aria-label", isHex ? `Hex key ${label}` : label);
      const shortcut = key === " " ? "Space" : key;
      if (/^[a-z0-9]$/i.test(key)) b.setAttribute("aria-keyshortcuts", shortcut);
      if (hoverTip) b.title = isHex ? `Hex key ${label} (${shortcut})` : label;
      b.onclick = () => {
        input(key);
        surface.focus({preventScroll:true});
      };
      return b;
    };
    const toolbar = document.createElement("div");
    toolbar.className = "chip8-toolbar";
    toolbar.setAttribute("role", "toolbar");
    toolbar.setAttribute("aria-label", "CHIP-8 debugger controls");
    toolbar.replaceChildren(...pad.toolbarKeys.map(item => makeChip8Button(item, false)));

    const keypad = document.createElement("div");
    keypad.className = "chip8-hex-keypad";
    keypad.setAttribute("role", "group");
    keypad.setAttribute("aria-label", "CHIP-8 hex keypad");
    keypad.replaceChildren(...pad.keypadRows.flat().map(item => makeChip8Button(item, true)));

    const stateSummary = document.createElement("p");
    stateSummary.id = "chip8-state-summary";
    stateSummary.className = "chip8-state-summary";
    stateSummary.setAttribute("role", "status");
    stateSummary.setAttribute("aria-live", "polite");
    stateSummary.textContent = formatChip8StateSummary((() => { try { return app?.records(); } catch { return {}; } })());

    const romForm = document.createElement("form");
    romForm.className = "chip8-rom-form";
    romForm.setAttribute("novalidate", "");
    romForm.setAttribute("aria-label", "Load CHIP-8 ROM hex");
    const romLabel = document.createElement("label");
    romLabel.className = "chip8-rom-label";
    romLabel.setAttribute("for", "chip8-rom-hex");
    romLabel.textContent = "ROM hex bytes";
    const romInput = document.createElement("input");
    romInput.id = "chip8-rom-hex";
    romInput.type = "text";
    romInput.autocomplete = "off";
    romInput.spellcheck = false;
    romInput.placeholder = "e.g. 00E06004610EA212D014";
    romInput.setAttribute("aria-label", "CHIP-8 ROM hex bytes");
    romInput.setAttribute("aria-describedby", "chip8-rom-help chip8-rom-error");
    const romSubmit = document.createElement("button");
    romSubmit.type = "submit";
    romSubmit.className = "chip8-rom-load primary";
    romSubmit.textContent = "Load ROM";
    const romHelp = document.createElement("p");
    romHelp.id = "chip8-rom-help";
    romHelp.className = "chip8-rom-help";
    romHelp.textContent = "Paste even-length hexadecimal bytes (spaces ignored, up to 3,584 bytes). Invalid input leaves the current VM state unchanged.";
    const romError = document.createElement("p");
    romError.id = "chip8-rom-error";
    romError.className = "chip8-rom-error";
    romError.setAttribute("role", "alert");
    romError.setAttribute("aria-live", "polite");
    romForm.onsubmit = event => {
      event.preventDefault();
      const check = validateChip8RomHex(romInput.value);
      if (!check.ok) {
        romError.textContent = check.error;
        romInput.setAttribute("aria-invalid", "true");
        romInput.focus({preventScroll:true});
        return;
      }
      romError.textContent = "";
      romInput.removeAttribute("aria-invalid");
      input(check.command);
      surface.focus({preventScroll:true});
    };
    romForm.replaceChildren(romLabel, romInput, romSubmit, romHelp, romError);

    $("keys").classList.add("keypad", "chip8-debugger");
    $("keys").replaceChildren(toolbar, keypad, stateSummary, romForm);
  } else {
  $("keys").classList.remove("chip8-debugger");
  $("keys").replaceChildren(...allKeys.map((key,i)=>{
    const isAddedReset = needsResetButton && i === allKeys.length - 1;
    const b = document.createElement("button");
    b.dataset.key = key;
    b.textContent = isAddedReset ? "Reset" : (pad?.keys[i]?.[1] || (id === "crank-castle" && castleActions[key]) || touchLabels[id]?.[i] || deckLabels.get(key)?.label || controlLabels[key] || key);
    if (deckLabels.has(key)) {
      b.setAttribute("aria-label", deckLabels.get(key).name);
      b.classList.add("default-deck-key");
      if (deckLabels.get(key).group === "nav") b.dataset.deckNav = "";
      if (deckLabels.get(key).group === "declared") b.dataset.declared = key;
    }
    if (id === "connect-four" && !isAddedReset && /^[0-6]$/.test(key)) {
      b.setAttribute("aria-label", "Column " + (Number(key) + 1));
    }
    if (id === "crest-tricks") b.setAttribute("aria-label", b.textContent);
    if (game?.family && !isAddedReset && !(id === "wildfire-spread" && key.length > 1) && !(id === "honey-run" && key === "tick") && !(["crown-crossing","crest-tricks"].includes(id) && key === "help") && !(id === "crank-castle" && Object.hasOwn(castleActions,key))) b.dataset.bind=key.toUpperCase();
    const shortcut = id === "crest-tricks" && key === "help" ? "?" : key === " " ? "Space" : key;
    if (shortcut === "?" || screenKeys.includes(key) || /^[a-z0-9]$/i.test(key)) b.setAttribute("aria-keyshortcuts",shortcut);
    if (matchMedia("(hover: hover)").matches && !matchMedia("(any-pointer: coarse)").matches) b.title = shortcut;
    // After a swipe, some touch browsers suppress the next compatibility
    // click. Activate the Abyss pad on a release inside its button, and
    // swallow only the duplicate click for that physical touch.
    let touched=false;
    // A click waits for the finger to lift, which is late for a beat.
    const lane = id==="rhythm-lanes" ? buttons[id].indexOf(key) : -1;
    if (lane>=0) {
      b.dataset.lane = lane;
      b.setAttribute("aria-label", "Lane "+(lane+1)+", key "+key.toUpperCase());
      b.onpointerdown = e => {
        if (e.button) return;
        touched = true;
        input(key);
      };
      b.onpointercancel = () => { touched = false; };
    }
    if(id==="abyss-ledger"){
      b.onpointerdown=()=>{touched=false};
      b.onpointerup=e=>{
        if(e.pointerType!=="touch" || !e.isPrimary)return;
        const rect=b.getBoundingClientRect();
        if(e.clientX<rect.left||e.clientX>rect.right||e.clientY<rect.top||e.clientY>rect.bottom)return;
        touched=true;
        b.click();
      };
    }
    b.onclick = event => {
      if (lane>=0 && touched) { touched=false; return; }
      if (id==="abyss-ledger") {
        if(touched&&event?.detail){touched=false;return}
        if (key==="commands") {
          $("line").hidden=!$("line").hidden;
          if (!$("line").hidden) $("command").focus();
          return;
        }
        if (key==="stairs") {
          const rows=extractTextGrid(app.view())?.rows;
          if (!rows) { input("map"); return; }
          const y=rows.findIndex(row=>row.includes(">"));
          const step=y<0 ? "" : abyssStep(rows,rows[y].indexOf(">"),y);
          if (step) input(step);
          else $("keys").querySelector('[data-key="stairs"]').textContent="Path blocked";
          return;
        }
      }
      if (id==="basalt-borough") {
        if (key==="retry") {
          if (!boroughRetryArmed) {
            boroughRetryArmed=true;
            b.textContent="Confirm retry?";
            clearTimeout(boroughRetryTimer);
            boroughRetryTimer=setTimeout(()=>{
              boroughRetryArmed=false;
              if (b.isConnected) b.textContent="Retry";
            },4000);
            return;
          }
          clearTimeout(boroughRetryTimer);
          boroughRetryArmed=false;
          b.textContent="Retry";
        } else if (boroughRetryArmed) {
          clearTimeout(boroughRetryTimer);
          boroughRetryArmed=false;
          const rb=$("keys").querySelector('[data-key="retry"]');
          if (rb) rb.textContent="Retry";
        }
      }
      input(!pad && (screenKeys.includes(key) || (deckLabels.has(key) && !deck.declared.includes(key))) ? encode(key) : key);
      surface.focus({preventScroll:true});
    };
    return b;
  }));
  }
  $("keys").classList.toggle("lane-pads", id==="rhythm-lanes");
  if (id === "dockyard-dash") syncDockyardControls(viewText);
  if (id === "ice-crown") syncIceControls(viewText);
  if (id === "lantern-karts") syncKartControls(viewText);
  if (id === "euchre-table") syncEuchreControls(viewText);
  if (id === "faultline") syncFaultlineControls(viewText);
  if (id === "wildfire-spread") syncWildfireControls(viewText);
  if (id === "glass-orchard") syncOrchardControls(viewText);
  pilot?.mount();
  quakeTerminal?.destroy(); quakeTerminal = undefined;
  document.body.classList.toggle("deck-top", deckPosition(localStorage.getItem(DECK_POSITION_KEY)) === "top");
  const getSafeRecords = () => { try { return app?.records?.() ?? null; } catch { return null; } };
  let sharedAudioRef = null;
  import("../community/audio.mjs").then((m) => { try { sharedAudioRef = m.getSharedAudio?.() ?? null; } catch {} }).catch(() => {});
  const isEmbeddedCabinet = Boolean(cabinet || (typeof window !== "undefined" && window.self !== window.top));
  if (isEmbeddedCabinet && !window.__idDirectTerminalListenerBound) {
    window.__idDirectTerminalListenerBound = true;
    window.addEventListener("message", (event) => {
      applyDirectTerminalResultMessage(event, {
        expectedOrigin: typeof location !== "undefined" ? location.origin : "",
        expectedSource: typeof window !== "undefined" ? window.parent : null,
        onGrant: (lifetime) => {
          directTerminalGranted = true;
          directTerminalLifetime = lifetime;
          quakeTerminal?.setSandboxed?.(false);
        },
        onDeny: () => {
          directTerminalGranted = false;
          directTerminalLifetime = null;
          quakeTerminal?.setSandboxed?.(true);
        },
      });
    });
  }
  quakeTerminal = createTerminal({
    send: command => typed(command),
    view: () => { try { return app?.view() ?? ""; } catch { return ""; } },
    title: "Cmd",
    appId: id,
    sandboxed: isEmbeddedCabinet && !directTerminalGranted,
    onClose: () => {
      if (directTerminalLifetime === "once") {
        directTerminalGranted = false;
        directTerminalLifetime = null;
        quakeTerminal?.setSandboxed?.(true);
      }
    },
    onRequestDirectTerminal: () => {
      try {
        window.parent?.postMessage({
          type: "id-terminal-direct-request",
          reason: `Requested Direct Terminal access from ${id || "app"}`,
        }, location.origin || "*");
      } catch {}
    },
    onLayoutPrefsChange: (prefs) => applyLayoutPrefs(prefs),
    navItems: UBER_NAV_ITEMS,
    loadCatalog: () => fetch("/try/store/api", { cache: "no-store", referrerPolicy: "no-referrer" })
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => (Array.isArray(d?.listings) ? d.listings.filter((x) => !x.hidden) : []))
      .catch(() => []),
    getRecents: () => {
      try {
        const raw = localStorage.getItem("id.recents/v1");
        const parsed = raw ? JSON.parse(raw) : [];
        return Array.isArray(parsed) ? parsed : [];
      } catch { return []; }
    },
    fetchActivity: (params) => fetchActivityRecent(params, { appRecords: getSafeRecords() }),
    fetchGraph: (params) => fetchGraphQuery(params, { appRecords: getSafeRecords() }),
    fetchAtlas: (params) => fetchAtlasSearch(params),
    onOpenGraph: () => toggleGraphExplorer(),
    onOpenDiscussion: (mountEl, room) => import("../community/embed.mjs")
      .then((m) => m.mountDiscussion?.(mountEl, { target: "id:app/" + (room || id || "general") })),
    onAttachHints: (el) => attachAutoHints(el, {
      fetchHints: () => {
        void refreshRemoteAutoHints();
        return collectLocalAutoHints();
      },
      useGraphClient: true,
    }),
    getAudio: () => sharedAudioRef,
  });
  if (!window.__idUberHotkeyBound) {
    window.__idUberHotkeyBound = true;
    document.addEventListener("keydown", (event) => {
      if (!isTerminalHotkey(event) || event.defaultPrevented) return;
      if (!quakeTerminal) return;
      event.preventDefault();
      quakeTerminal.toggle();
    });
  }
  if (deck) {
    $("keys").classList.add("default-deck");
    // Text stays available beside the buttons; text-centric games get
    // their command box back even if an earlier screen hid it.
    if (textBoxWanted({ kind, text: viewText, deck })) $("line").hidden = false;
    const terminalBtn = document.createElement("button");
    terminalBtn.type = "button";
    terminalBtn.textContent = "Terminal";
    terminalBtn.setAttribute("aria-label", "Pop out the terminal console");
    terminalBtn.onclick = () => quakeTerminal?.toggle();
    const positionBtn = document.createElement("button");
    positionBtn.type = "button";
    const syncPosition = () => { positionBtn.textContent = document.body.classList.contains("deck-top") ? "Controls: top" : "Controls: bottom"; };
    syncPosition();
    positionBtn.setAttribute("aria-label", "Move the button controls to the top or bottom");
    positionBtn.onclick = () => {
      const top = !document.body.classList.contains("deck-top");
      document.body.classList.toggle("deck-top", top);
      try { localStorage.setItem(DECK_POSITION_KEY, top ? "top" : "bottom"); } catch {}
      syncPosition();
      surface.focus({preventScroll:true});
    };
    terminalBtn.dataset.deckChrome = "";
    positionBtn.dataset.deckChrome = "";
    $("keys").append(terminalBtn, positionBtn);
    // Declared actions are re-parsed on every paint (syncDeclaredDeck):
    // games declare new actions mid-game, and the deck follows.
    deckState = { declared: [...deck.declared], taken: allKeys.filter(key => !deck.declared.includes(key)), text: viewText };
    // Hold-to-repeat on the nav pad only; Confirm/Action/Back and
    // declared actions stay tap-only. Respects the hold/tap preference.
    cancelDeckHold?.destroy?.();
    cancelDeckHold();
    cancelDeckHold = installDefaultHold($("keys"), key => input(encode(key)), canRepeatInput,
      { mode: () => holdMode });
  } else {
    $("keys").classList.remove("default-deck");
    deckState = null;
    cancelDeckHold?.destroy?.();
    cancelDeckHold();
    cancelDeckHold = () => {};
  }
  const deckEntries = (id === "chip8" && pad?.layout === "chip8-debugger")
    ? []
    : [...$("keys").querySelectorAll("button[data-key]")].map(b => ({ key: b.dataset.key, label: b.textContent }));
  const dirSpec = classifyDirectionalDeck(deckEntries, {
    id,
    holdCapable: isHoldCapable(id),
    isDefaultDeck: Boolean(deck),
  });
  if (dirSpec) {
    $("keys").classList.remove("grid-direction-pad");
    $("keys").classList.add("virtual-deck");
    $("keys").dataset.padStyle = padStyle;
    $("keys").dataset.deckMode = dirSpec.mode;
    const dirOrder = dirSpec.mode === "2way-x" ? ["w", "e"] : ["n", "w", "s", "e"];
    const dirLookup = new Map(dirSpec.dirKeys.map((k, idx) => [k, dirOrder[idx]]));
    const leftWrap = document.createElement("div");
    leftWrap.className = "virtual-deck-left";
    const stickSlot = document.createElement("div");
    stickSlot.className = "virtual-stick-slot";
    const dpadEl = document.createElement("div");
    dpadEl.className = "virtual-dpad";
    dpadEl.dataset.mode = dirSpec.mode;
    const actionsEl = document.createElement("div");
    actionsEl.className = "virtual-deck-actions";
    const children = [...$("keys").children];
    for (const child of children) {
      const d = child.dataset?.key ? dirLookup.get(child.dataset.key) : undefined;
      if (d) {
        child.dataset.dir = d;
        dpadEl.append(child);
      } else {
        actionsEl.append(child);
      }
    }
    leftWrap.append(stickSlot, dpadEl);
    $("keys").replaceChildren(...(actionsEl.childNodes.length ? [leftWrap, actionsEl] : [leftWrap]));
    virtualStick = createVirtualStick({
      container: stickSlot,
      mode: dirSpec.mode,
      labels: dirSpec.mode === "2way-x" ? { w: "◀", e: "▶" } : { n: "▲", w: "◀", s: "▼", e: "▶" },
      active: canRepeatInput,
      initialDelayMs: () => getStickRepeatConfig().initialDelayMs,
      repeatMs: state => computePlayerStickRepeatMs({
        id,
        mode: dirSpec.mode,
        holdMode,
        state,
        config: getStickRepeatConfig(),
      }),
      onStep: sector => {
        const key = dirSpec.map[sector];
        if (!key) return;
        const token = !pad && (screenKeys.includes(key) || (deckLabels.has(key) && !deck.declared.includes(key))) ? encode(key) : key;
        input(token);
        surface.focus({ preventScroll: true });
      },
    });
  }
  if (id==="cave-copter") {
    caveThrust=installThrust($("keys").querySelector('[data-key="x"]'),input,canRepeatInput,
      { mode: () => holdMode });
    cancelHold=()=>{ caveThrust?.cancel?.(); virtualStick?.reset(); };
  }
  syncRetryEmphasis();
  document.querySelector(".pad-mode-bar")?.remove();
  document.getElementById("hold-mode-toggle")?.remove();
  document.getElementById("pad-style-toggle")?.remove();
  document.getElementById("cmd-bar-toggle")?.remove();
  const modeBarButtons = [];
  if ((isHoldCapable(id) || deck || dirSpec) && allKeys.length) {
    const modeBtn = document.createElement("button");
    modeBtn.type = "button";
    modeBtn.id = "hold-mode-toggle";
    const syncModeBtn = () => {
      modeBtn.setAttribute("aria-pressed", String(holdMode === "hold"));
      modeBtn.textContent = holdMode === "hold" ? "Input: Hold to move" : "Input: Tap per step";
    };
    syncModeBtn();
    modeBtn.onclick = () => {
      cancelHold();
      cancelDeckHold();
      holdMode = setHoldMode(holdMode === "hold" ? "tap" : "hold");
      syncModeBtn();
      surface.focus({preventScroll:true});
    };
    modeBarButtons.push(modeBtn);
  }
  if (dirSpec) {
    const padBtn = document.createElement("button");
    padBtn.type = "button";
    padBtn.id = "pad-style-toggle";
    const syncPadBtn = () => {
      padBtn.setAttribute("aria-pressed", String(padStyle === "stick"));
      padBtn.textContent = padStyle === "stick" ? "Pad: Stick" : "Pad: D-pad";
      $("keys").dataset.padStyle = padStyle;
    };
    syncPadBtn();
    padBtn.onclick = () => {
      virtualStick?.reset();
      cancelHold();
      cancelDeckHold();
      padStyle = setPadStyle(padStyle === "stick" ? "dpad" : "stick");
      syncPadBtn();
      surface.focus({ preventScroll: true });
    };
    modeBarButtons.push(padBtn);
    const stickConfig = createStickConfigControls(document, {
      onFocusReturn: () => surface.focus({ preventScroll: true }),
    });
    modeBarButtons.push(stickConfig.wrap);
  }
  if (id==="window-tax" || id==="river-crossing") syncWindowTaxLevel(app.view());
  if (id==="domino-docks") syncDominoHint(app.view());
  if (id==="fleet-five") syncFleetControls(app.view());
  if (id==="drift-salvage") syncDriftControls();
  if (isDedicatedUtility || shouldHideCommandLine(id)) $("line").hidden=true;
  if ($("line")?.hidden && id !== "abyss-ledger") {
    const cmdBtn = document.createElement("button");
    cmdBtn.type = "button";
    cmdBtn.id = "cmd-bar-toggle";
    cmdBtn.setAttribute("aria-label", "Toggle custom command input");
    const syncCmdBtn = () => {
      const open = !$("line").hidden;
      cmdBtn.setAttribute("aria-pressed", String(open));
      cmdBtn.textContent = open ? "Hide Input" : "Input";
      document.body.dataset.cmdOpen = open ? "1" : "0";
    };
    syncCmdBtn();
    cmdBtn.onclick = () => {
      $("line").hidden = !$("line").hidden;
      syncCmdBtn();
      if (!$("line").hidden) $("command")?.focus?.();
      else surface.focus({ preventScroll: true });
    };
    modeBarButtons.push(cmdBtn);
  }
  document.getElementById("uber-cmd-toggle")?.remove();
  const uberCmdBtn = document.createElement("button");
  uberCmdBtn.type = "button";
  uberCmdBtn.id = "uber-cmd-toggle";
  uberCmdBtn.setAttribute("aria-label", "Toggle Universal Cmd Uber Terminal (` or Ctrl+K)");
  uberCmdBtn.setAttribute("aria-pressed", String(Boolean(quakeTerminal?.open)));
  uberCmdBtn.textContent = "Cmd";
  uberCmdBtn.title = "Universal Cmd (` or Ctrl+K / Cmd+K)";
  uberCmdBtn.onclick = () => {
    const open = quakeTerminal?.toggle();
    uberCmdBtn.setAttribute("aria-pressed", String(Boolean(open)));
  };
  modeBarButtons.push(uberCmdBtn);
  document.getElementById("graph-explorer-toggle")?.remove();
  {
    const graphBtn = document.createElement("button");
    graphBtn.type = "button";
    graphBtn.id = "graph-explorer-toggle";
    graphBtn.setAttribute("aria-label", "Toggle Graph Explorer");
    graphBtn.setAttribute("aria-pressed", String(Boolean(graphExplorerPanel)));
    graphBtn.textContent = graphExplorerPanel ? "Hide Graph" : "Graph";
    graphBtn.onclick = () => toggleGraphExplorer();
    modeBarButtons.push(graphBtn);
  }
  if (modeBarButtons.length) {
    const modeBar = document.createElement("div");
    modeBar.className = "pad-mode-bar";
    modeBar.append(...modeBarButtons);
    $("keys").after(modeBar);
  }
  if (id==="window-tax" || id==="river-crossing") syncWindowTaxLevel(app.view());
  if (id==="domino-docks") syncDominoHint(app.view());
  if (id==="crest-tricks") syncCrestControls(app.view());
  if (id==="fleet-five") syncFleetControls(app.view());
  if (id==="honey-run") syncHoneyControls();
  if (id==="drift-salvage") syncDriftControls();
  if (isDedicatedUtility || shouldHideCommandLine(id)) $("line").hidden=true;
  if (id==="pacifism") {
    for (const [key, title] of [["c","Pilot"],["v","Palette"]]) {
      const b=document.createElement("button");
      b.textContent=title;
      b.onclick=()=>{ if (replayActive) return; update(()=>{if(key==="c")cyclePilot();moveGuest(player,key);},false,false,"settings"); };
      $("keys").append(b);
    }
    const file=document.createElement("input");
    file.type="file";
    file.accept=".json";
    file.hidden=true;
    const load=document.createElement("button");
    load.textContent="Load pilot diff";
    load.onclick=()=>file.click();
    file.onchange=async()=>{
      const selected=file.files[0];
      file.value="";
      if (!selected || replayActive) return;
      const generation=++pilotChoice;
      try {
        if (selected.size>24576) throw Error();
        const raw=await selected.text();
        if (replayActive || generation!==pilotChoice || !file.isConnected || restoring) return;
        const patch=JSON.parse(raw);
        if (patch.v!=="IDSP1" || Object.hasOwn(patch,"cap")) throw Error();
        update(()=>app.update(player,raw),false,false,"settings");
        if (JSON.parse(app.snapshot()).skin_patch!==raw) throw Error();
        skinPicker?.forget();
        clearSharedPilot();
        $("hint").textContent="Custom pilot loaded. Choose Pilot to return to built-in artwork.";
      } catch {
        if (generation!==pilotChoice || !file.isConnected) return;
        $("hint").textContent="Choose a Sprite Studio hero diff with eight frames and stock inks, up to 24 KiB.";
      }
    };
    $("keys").append(load,file);
    if (document.body.hasAttribute("data-launchpad")) {
      const studio=document.createElement("a");
      studio.href="/try/sprites/";
      studio.textContent="Draw a pilot";
      const choose=document.createElement("button");
      choose.textContent="Customize pilot";
      const saved=document.createElement("button");
      saved.textContent="My sprites";
      saved.id="mySprites";
      saved.disabled=true;
      saved.onclick=()=>skinPicker?.open("device");
      saved.setAttribute("aria-haspopup","dialog");
      choose.className="primary";
      $("keys").prepend(saved,choose);
      $("keys").append(studio);
      const revision=new URL(location.href).searchParams.get("sprite");
      skinPicker?.destroy();
      skinPicker=null;
      const first=!pilotChoice;
      const generation=++pilotChoice;
      let pausedBefore=false;
      const notify=text=>{ $("hint").textContent=text; };
      const apply=(raw,choice)=>{
        if (replayActive || restoring || !choose.isConnected || document.body.dataset.state!=="ready") return false;
        update(()=>app.update(player,raw),false,false,"settings");
        const accepted=JSON.parse(app.snapshot()).skin_patch===raw;
        if (accepted && choice) clearSharedPilot();
        return accepted;
      };
      choose.disabled=true;
      (async()=>{
        const url=new URL("/try/sprites/pilot.mjs",location.href);
        const {referenceSprite,mountPicker,pilotPatch,sharedPilot,localPilot,pilotPacks}=await import(url.href);
        if (!choose.isConnected) return;
        skinPicker=mountPicker(choose,{
          base:"hero/pilot",key:"pacifism/pilot",label:"pilot",prepare:pilotPatch,
          adaptDevice:localPilot,packs:pilotPacks,
          apply,reference:referenceSprite,notify,
          onOpen(){ pilotChoice++;cancelHold();pausedBefore=paused;paused=true;syncClocks(); },
          onClose(){ paused=pausedBefore;syncClocks(); },
        });
        choose.disabled=saved.disabled=false;
        if (!first || generation!==pilotChoice || restoring) return;
        if (!revision && (location.hash==="#localSprite" || location.hash==="#pack")) {
          const source=location.hash==="#pack"?"pack":"device";
          let query="";
          try {
            query=sessionStorage.getItem("id.studio.pilot.v1")||"";
            sessionStorage.removeItem("id.studio.pilot.v1");
            history.replaceState(history.state,"",location.pathname+location.search);
          } catch {}
          skinPicker.open(source,query);
          return;
        }
        if (!revision) {
          if (!JSON.parse(app.snapshot()).skin_patch) await skinPicker.restore();
          return;
        }
        try {
          const raw=await sharedPilot(revision);
          if (generation!==pilotChoice || !choose.isConnected) return;
          if (!apply(raw)) throw Error();
          notify("Playing with a shared pilot. Customize to choose your own.");
        } catch {
          if (pilotChoice===generation) notify("Shared pilot unavailable or incompatible. Choose an eight-frame 24 × 24 hero.");
        }
      })().catch(()=>{choose.hidden=saved.hidden=true;notify("Pilot gallery unavailable. You can still load a pilot diff.");});
    }
  }
  const note = notebook ? "Ctrl/⌘ + Enter runs all cells. Ctrl/⌘ + S saves a named notebook. Save here keeps one separate checkpoint." : table ? boardHints[id] : Object.hasOwn(hints,id) ? hints[id] :
    Object.hasOwn(examples,id) ? "Try “" + examples[id] + "”." :
    keys.length ? "Tap a control or focus the app to use your keyboard." : "";
  const touchUI = isTouchUI();
  if (id !== "chip8") {
    const rawHint = pad?.hint || (table ? note : classic?.hint) || note;
    $("hint").textContent = formatControlHint(rawHint, touchUI && allKeys.length > 0);
  }
  $("command").placeholder = Object.hasOwn(examples,id) ? examples[id] : "Enter a command";
  if (id === "loomdeep") {
    $("command").placeholder = "FMFMBJMGFMPJ";
    $("command").pattern = "[FfMmBbGgSsPpCcJjHh?NnOoVvDd]{12}";
    $("command").title = "Enter exactly 12 instructions from F M B G S P C J H ? N O V D";
    $("command").spellcheck = false;
    $("command").setAttribute("aria-label","12 instruction program");
    document.querySelector(".ld-manual")?.remove();
    $("line").after(loomGuide());
  }
  if (game?.playhouse) {
    $("hint").textContent+=" Before your first move, tap Level to choose difficulty"+
      (game.mode==="Solo" ? "." : " and Players to set 1–4 people. Computers fill the remaining seats.");
  }
  if (classic) {
    const active=()=>!replayActive && !restoring && !browsing && !document.hidden && !playControlsHidden(document.body) && document.body.dataset.state==="ready";
    arcadeControls=installArcade({
      id,pad:$("keys"),surface,encode,response:arena?.response,vertical:verticalFlight,
      begin(){
        if (!active()) return false;
        // Starting the first movement also starts a fresh round. A deliberate
        // pause remains a pause and preserves the single-step controls.
        if (awaitingStart) {
          paused=awaitingStart=false;
          if (runSession && runSession.lifecycle === "paused" && !pair?.live) {
            runSession.resume({ seat: player, reason: "begin_input" });
          }
          syncClocks();
        }
        return !paused;
      },
      active:()=>active() && !paused,
      send(key,repeating) {
        if (replayActive) return;
        if (id==="pacifism") update(()=>moveGuest(1,key),repeating,true);
        else input(key,repeating);
      },
    });
    if (arcadeControls) cancelHold = () => { arcadeControls.cancel(); virtualStick?.reset(); };
  }
  if (!deck && !arcadeControls && id !== "asteroids" && id !== "cave-copter") {
    if (isHoldCapable(id)) {
      const holdCancel = installHold($("keys"), id, input, canRepeatInput,
        { mode: () => holdMode });
      const wrappedCancel = () => { holdCancel(); virtualStick?.reset(); };
      wrappedCancel.destroy = () => { holdCancel.destroy?.(); virtualStick?.destroy(); };
      cancelHold = wrappedCancel;
    } else if (virtualStick) {
      const wrappedCancel = () => { virtualStick?.reset(); };
      wrappedCancel.destroy = () => { virtualStick?.destroy(); };
      cancelHold = wrappedCancel;
    }
  } else if (deck) {
    cancelHold = composeDeckCancelHold(cancelDeckHold, virtualStick, arcadeControls);
  }
  if (pad?.keys.length && !game && navigator.getGamepads) {
    // Gamepad parity (#26276): poll the first connected standard pad and
    // feed newly pressed tokens through input(), the keyboard's own path.
    // Embedded players may deny the gamepad permission; fail silent.
    let held;
    const timer = setInterval(() => {
      let padState;
      try {
        padState = Array.from(navigator.getGamepads()).find(p => p?.connected && p.mapping === "standard");
      } catch { padState = null; }
      if (!padState) { held = undefined; return; }
      const edges = gamepadEdges(held, padState, id);
      held = edges.held;
      // Remember held buttons while a dialog has focus so closing it cannot
      // replay the action in the underlying game.
      if (!edges.pressed.length || replayActive || browsing || restoring || document.hidden ||
          !document.hasFocus() || document.body.dataset.state !== "ready" || playControlsHidden(document.body) ||
          document.querySelector("dialog[open]") ||
          document.activeElement?.closest("input,textarea,select,[contenteditable=true]")) return;
      for (const token of edges.pressed) input(token);
    }, 50);
    gamepadControls = { destroy() { clearInterval(timer); } };
  }
  $("controls").hidden = false;
  if(id==="light-trails") configureRiders();
}

function clearTimers() {
  clearTimeout(cpuTimer);
  for (const handle of clocks.values()) clearInterval(handle);
  for (const handle of alarms.values()) clearTimeout(handle);
  clocks.clear();
  alarms.clear();
  deadlines.clear();
  deferredAlarms.clear();
}
function fail(error) {
  playerPresence?.stop();
  clearTimers();
  document.body.dataset.state = "error";
  $("status").textContent = "Unable to run this app. " + error.message;
  if (!edition && !isSuperCabinet() && !document.querySelector(".fail-actions")) {
    const row = document.createElement("p");
    row.className = "row fail-actions";
    const retry = document.createElement("button");
    retry.type = "button";
    retry.textContent = "Try again";
    retry.onclick = () => location.reload();
    const browse = document.createElement("a");
    browse.className = "button";
    browse.href = isReturnToSuper() ? "/try/super/" : "/try/store/";
    browse.textContent = isReturnToSuper() ? "Back to Super" : "Browse apps";
    row.append(retry, browse);
    $("status").after(row);
  }
  $("controls").hidden = $("pause").hidden = $("step").hidden = true;
}
function update(fn,timer=false,steering=false,kind="input",interval=0) {
  if (replayActive || restoring || document.body.dataset.state !== "ready") return;
  try {
    const owner = playerMeter.begin(kind);
    try {
      fn();
      paint(false,steering);
      if (owner) recordPlayerFrame();
    } finally {
      if (owner) playerMeter.cancel();
    }
    trail?.frame(kind,interval);
    if (playerAudio) {
      try {
        playerAudio.onFrame(app.records(), { timer, steering, isCalculator: calculators.has(id) });
      } catch {}
    }
    activity?.save(timer);
    if (!pair?.live) progress?.changed(timer);
    if (runSession && !pair?.live) {
      if (table && table.mode() !== lastOpponentMode && runSession.lifecycle !== "ended") {
        lastOpponentMode = table.mode();
        runSession.setting({ opponent: lastOpponentMode }, { delta: { opponent: lastOpponentMode }, merge: true, seat: player, apply: false });
      }
      const rec = (() => { try { return app.records(); } catch { return null; } })();
      const outcome = hasSoloBoard(id) ? (soloFinished(id,rec) ? rec.app_result.outcome : null) :
        rec?.app_result?.outcome && rec.app_result.outcome !== "in_progress"
        ? rec.app_result.outcome
        : (rec?.phase === "lost" || rec?.phase === "won" || rec?.phase === "complete") ? rec.phase : null;
      if (outcome && outcome !== lastRunOutcome) {
        lastRunOutcome = outcome;
        if (runSession.lifecycle !== "ended") {
          void finishAndArchiveRun(String(outcome));
        }
      } else if (!timer) {
        void persistLocalRun(false);
      }
    }
  } catch (error) { fail(error); }
}
// Restarts replace the guest state directly, outside update(). Commit the
// replacement while it is still pristine, even when no more inputs arrive.
// preserveBeforeNewRun() has already saved the old position for recovery.
function commitFreshRun() {
  paint();
  progress?.changed();
  progress?.flush();
}
function showPacifismToast(message) {
  const host = document.body?.hasAttribute("data-pacifism-full") ? (document.querySelector("main") || document.body) : null;
  if (!host) return;
  let toast = document.getElementById("pacifism-inline-toast");
  if (!toast) {
    toast = document.createElement("div");
    toast.id = "pacifism-inline-toast";
    toast.className = "pacifism-inline-toast";
    toast.setAttribute("role", "alert");
    host.append(toast);
  }
  toast.textContent = message;
  toast.hidden = false;
  clearTimeout(showPacifismToast._timer);
  showPacifismToast._timer = setTimeout(() => { if (toast) toast.hidden = true; }, 4500);
}
async function newPacifismRun(event) {
  if (replayActive || locked || restoring || pair?.live || document.body.dataset.state!=="ready") return;
  cancelHold();
  restoring=true;
  syncClocks();
  try {
    if (progress && !await progress.preserveBeforeNewRun(!awaitingStart)) {
      const msg = "Could not keep the current run. Your game is unchanged.";
      if (!locked) {
        $("status").textContent = msg;
        showPacifismToast(msg);
      }
      return;
    }
    await finishAndArchiveRun("new_run");
  } finally {
    restoring=false;
    syncClocks();
  }
  if (locked || pair?.live) return;
  document.body.removeAttribute("data-flight-over");
  paused=awaitingStart=false;
  suppressAppHook = true;
  try {
    app.update(1, event);
    startFreshRunSession({ seed: currentSeed, paused: false, bootstrap: [{ seat: 1, text: event }] });
  } finally {
    suppressAppHook = false;
  }
  commitFreshRun();
  trail?.frame("restart", 0);
  syncClocks();
  void persistLocalRun(false);
  surface.focus({preventScroll:true});
}
function input(text,repeating=false,computerSeat) {
  if (replayActive || typeof text !== "string") return;
  if (id === "crest-tricks") {
    const key = gameKey(text);
    if (key === "c" || key === "n") {
      if (keyPad.querySelector(`[data-key="${key}"]`)?.disabled) return;
      if (key === "c" && !confirm("Concede this match? You will lose and incur 10 points of debt.")) return;
    }
  }
  if (id === "honey-run") {
    if (gameKey(text) === "h") text = "hint";
    if (text === "tick" && (!paused || !intervals.length)) return;
  }
  if (id === "lantern-karts") {
    const key = gameKey(text);
    if (text === "quit" && !confirm("Forfeit this race and receive grade F?")) return;
    if ((key === "reset" || key === "r") && app.view().includes("[quit]") &&
        !confirm("Reset this race? You will lose progress and incur an attempt penalty.")) return;
  }
  if (pair?.input(text) || table?.busy()) return;
  if (id==="tunnel-digger" && awaitingStart && !["restart","reset"].includes(text)) $("pause").click();
  playerAudio?.onInput(text, {
    isCalculator: calculators.has(id),
    isNote: id === "vault" || id === "notebook" || id === "checklist",
  });
  update(()=>{
    if (id==="pacifism") {
      if (text.toLowerCase()==="c") cyclePilot();
      if (["r","R","restart","reset"].includes(text)) {
        cancelHold();
        paused=awaitingStart=true;
        document.body.removeAttribute("data-flight-over");
      }
    }
    if (id==="basalt-borough" && text==="undo") {
      const prev=boroughUndo.pop();
      if (prev) app.restore(prev);
      return;
    }
    if (computerSeat===2 && table && table.mode()!=="shared") {
      player=computerSeat;
      $("seat").value=String(player);
    }
    join();
    if (game) {
      const key = id === "lantern-karts" && (kartActions.has(text) || text === "esc") ? text
        : id === "dockyard-dash" && dockyardActions.has(text) ? text
        : id === "crank-castle" && Object.hasOwn(castleActions,text) ? text
        : id==="glass-orchard" && (text === "cpu" || text === "concede" || /^(?:[1-9]|1[0-2])[xz](?:[0-9]|1[0-9]|2[0-4])$/.test(text))
        ? text : id === "loomdeep" && /^[FMBGSPCJH?NOVD]{12}$/i.test(text)
          ? text.toUpperCase() : id === "loomdeep" && /^slot (?:[0-9]|1[01])$/.test(text)
            ? text : id==="cave-copter" && (text==="thrust-on" || text==="thrust-off") ? text : gameKey(text);
      if (id === "ice-crown" && key === "b") {
        if (/^Buttons: .*\bauto\b/m.test(app.view())) moveGuest(player,key);
        return;
      }
      // Euchre meters human Auto as an assist and caps the match grade.
      // Never let a late Auto activation step the next CPU seat instead.
      if (id === "euchre-table" && key === "b") {
        if (app.view().includes("[B auto]")) moveGuest(player,key);
        return;
      }
      // Other Playhouse games reserve the practice shortcut for replay tests.
      if (key && !(game.playhouse && key==="b")) moveGuest(player,key);
    } else if (pad) {
      const before = id==="basalt-borough" ? app.snapshot() : null;
      const evs = commands(id,text,app.records());
      for (const event of evs) moveGuest(player,event);
      if (id==="basalt-borough" && evs.length) {
        if (text==="retry" || text==="descend") boroughUndo.length=0;
        else if (before && app.snapshot()!==before) {
          boroughUndo.push(before);
          if (boroughUndo.length>64) boroughUndo.shift();
        }
      }
    } else {
      moveGuest(player,text);
      if (calculators.has(id)) lastCalculation=text;
      if (id==="chess" || id==="checkers") {
        // Follow the guest through a local hand-off, including forced jumps.
        const state=JSON.parse(app.snapshot());
        const next=state[state.turn+"_pid"];
        if(state.phase==="playing" && next && seated.has(next)) {
          player=next;
          $("seat").value=String(next);
        }
      }
    }
    if (id === "launchpad" && text === "launch") {
      const next = app.records()?.launch;
      if (next && next !== id && catalog.some(item=>item.id === next)) {
        navigatePlayer(appLink(next));
      }
    }
  },repeating);
}
function presence(event) {
  app.sendHostEvent({cap:"players",event,participant:{id:player,name:"p"+player}});
}
function join() {
  if (!seated.has(player) && wantsPlayers(app.wants())) {
    presence("joined");
    seated.add(player);
  }
}
function tick(ms, modeOrManual = "play") {
  const manual = modeOrManual === true || modeOrManual === "next_tick";
  const tickMode = manual ? "next_tick" : "play";
  if (replayActive || pair?.tick(ms)) return;
  update(()=>{
    const preInputs = [];
    suppressAppHook = true;
    try {
      const now = runSession ? Math.max(runSession.lastAtMs, Date.now()) : Date.now();
      if (runSession && runSession.lifecycle !== "ended") {
        if (tickMode === "next_tick") {
          awaitingStart = false;
          paused = true;
          if (runSession.lifecycle === "playing") runSession.pause({ seat: player, reason: "step_sync", nowMs: now });
        } else if (runSession.lifecycle === "paused") {
          runSession.resume({ seat: player, reason: "clock_sync", nowMs: now });
        }
      }
      if (pilot) {
        for (const key of pilot.sample()) {
          moveGuest(player, key);
          preInputs.push({ seat: player, text: key });
        }
      }
      app.sendHostEvent({ cap: "time.tick", interval: ms, now });
      if (runSession && runSession.lifecycle !== "ended") {
        runSession.tick({
          interval: ms,
          mode: tickMode,
          now,
          preInputs: preInputs.length ? preInputs : undefined,
          apply: false,
        });
      }
    } finally {
      suppressAppHook = false;
    }
  }, true, false, manual ? "nextTick" : "tick", ms);
}
// One visible turn per timer lets players watch each opponent. Resume
// from guest records after a load, tab switch, or return from the shelf.
function syncComputer() {
  clearTimeout(cpuTimer);
  if (!game?.playhouse || paused || locked || pair?.live || restoring || replayActive || browsing || document.hidden || !app.records().cpu) return;
  cpuTimer=setTimeout(()=>{
    if (!game?.playhouse || paused || locked || pair?.live || restoring || replayActive || browsing || document.hidden || !app.records().cpu) return;
    const before=app.snapshot();
    input("c");
    if (app.snapshot()===before) {
      clearTimeout(cpuTimer);
      $("status").textContent="Computer turn stopped. Load a checkpoint or restart.";
    }
  },480);
}
function syncClocks() {
  if (locked) return;
  syncComputer();
  intervals = [...new Set(parseTickIntervals(app.wants()))].slice(0,8);
  if (id === "loomdeep" && !intervals.length) paused = false;
  const gameOver = (id === "pacifism" || id === "asteroids") && document.body.hasAttribute("data-flight-over");
  $("pause").hidden = $("step").hidden = intervals.length === 0;
  if (id === "honey-run") syncHoneyControls();
  if (id === "drift-salvage") syncDriftControls();
  $("pause").disabled = gameOver;
  $("step").disabled = gameOver;
  $("pause").textContent = gameOver ? "Game over" : paused ? (awaitingStart?"Start":"Resume") : "Pause";
  motion?.pause(paused || browsing || restoring || replayActive || document.hidden || gameOver);
  playerAudio?.syncPaused(paused || browsing || restoring || replayActive || document.hidden || Boolean(pair?.guest) || gameOver);
  rhythmView?.syncPaused(paused || browsing || restoring || replayActive || document.hidden || Boolean(pair?.guest) || gameOver);
  trail?.clock(paused || browsing || restoring || replayActive || document.hidden || gameOver, awaitingStart);
  const wanted = paused || browsing || restoring || replayActive || document.hidden || pair?.guest || gameOver ? [] : intervals;
  for (const [ms,handle] of clocks) {
    if (!wanted.includes(ms)) {
      clearInterval(handle);
      clocks.delete(ms);
    }
  }
  for (const ms of wanted) {
    if (!clocks.has(ms)) clocks.set(ms,setInterval(()=>tick(ms, "play"),Math.max(16,Math.min(ms,2147483647))));
  }
}
function schedule(id,at) {
  deferredAlarms.delete(id);
  deadlines.set(id,at);
  clearTimeout(alarms.get(id));
  alarms.set(id,setTimeout(()=>{
    if (Date.now() < at) return schedule(id,at);
    alarms.delete(id);
    if (replayActive) {
      deferredAlarms.add(id);
      return;
    }
    deadlines.delete(id);
    playerAudio?.onAlarm(id);
    update(()=>app.sendHostEvent({cap:"schedule",event:"fired",id}),false,false,"alarm");
  },Math.max(0,Math.min(at-Date.now(),2147483647))));
}

// The hashing module loads only for an app that reads the graph.
let graphReader;
const graphAnswers = [];
function askGraph(args, onBinding) {
  // The installed player has an APK-only HTTPS origin. Do not try a
  // hosted graph endpoint when its local adapter or a dependency is absent.
  graphReader ??= location.origin === "https://appassets.androidplatform.net"
    ? import(new URL("../graph/android-ordered.mjs", location.href).href).then(m => m.androidGraphReader())
    : import("../graph/browser-ordered.mjs").then(m => m.browserGraphReader({ offline: Boolean(edition) }));
  return graphReader.then(read => read(args, onBinding));
}
// Hand each request to the graph and carry on. The recorder keeps the exact
// answer with the run, so replaying or checking it needs no graph at all.
function readGraph() {
  const session = runSession;
  if (graphAnswers.length) queueMicrotask(deliverGraph);
  let left = 16;
  const calls = session.issueEffects(r => r.cap === "graph.get" &&
    Object.keys(r).every(k => ["cap", "id", "args"].includes(k)) && left-- > 0);
  for (const call of calls) {
    const { args } = call.request;
    let binding;
    const ask = validGraphRequest(args) ? askGraph(args, row => { binding = row; }) : Promise.reject({ code: "bad_args" });
    void ask.then(
      value => ({ value, binding }), error => ({ error: typeof error?.code === "string" ? error.code : "failed" }),
    ).then(answer => {
      graphAnswers.push({ session, call, ...answer });
      deliverGraph();
    });
  }
}
function deliverGraph() {
  // Hold answers while a replay or an older save is on screen.
  if (replayActive || restoring) return;
  for (const { session, call, value, binding, error } of graphAnswers.splice(0)) {
    // The app may have restarted or withdrawn its request since it asked.
    if (session !== runSession || !session.recordsGuest(app) || !call.waiting()) continue;
    if (!canDeliverGraph(meta.permissions, call.request, app.wants().requests,
      liveSessionApi.canonicalRunJson)) continue;
    update(() => {
      const before = suppressAppHook;
      suppressAppHook = true;
      try {
        if (value) resolveGraphRead(session, call, value, binding, liveSessionApi);
        else call.reject({ error });
      } finally {
        suppressAppHook = before;
      }
    }, false, false, "graph");
  }
}

// Only local clocks are fulfilled, and only when declared in the package.
// Timer requests can be chained, so cap the number resolved in one paint.
function settle() {
  if (!runSession || !runSession.recordsGuest(app) || pair?.live || restoring) return;
  const supported = ["time.now", "schedule.at", "schedule.cancel"];
  if (meta.permissions?.includes("graph.get")) readGraph();
  if (!supported.some(cap => meta.permissions?.includes(cap))) return;
  const answered = new Set();
  const permitted = r => supported.includes(r.cap) &&
    meta.permissions?.includes(r.cap) && !answered.has(r.id) && answered.size < 64 &&
    Object.keys(r).every(k => ["cap", "id", "args"].includes(k)) &&
    Object.keys(r.args ?? {}).every(k => r.cap !== "time.now" && (k === "id" || k === "at"));
  const collect = () => runSession.issueEffects(r => {
    if (!permitted(r)) return false;
    answered.add(r.id);
    return true;
  });
  const calls = collect();
  for (const call of calls) {
    const r = call.request;
    let value;
    if (r.cap === "time.now") value = {now:Date.now()};
    else if (typeof r.args?.id === "string") {
      const {id,at} = r.args;
      if (r.cap === "schedule.cancel") {
        clearTimeout(alarms.get(id));
        alarms.delete(id);
        deadlines.delete(id);
        value = {id};
      } else if (Number.isSafeInteger(at) && at > 0 && (alarms.has(id) || alarms.size < 256)) {
        schedule(id,at);
        value = {id,fires_at:at};
      }
    }
    // The effect handle appends the annotated result itself. Suppress
    // the ordinary host-event hook for this one synchronous delivery.
    const before = suppressAppHook;
    suppressAppHook = true;
    try {
      if (value) call.resolve(value);
      else call.reject({});
    } finally {
      suppressAppHook = before;
    }
    // An answer may create a new call before the next queued answer.
    if (answered.size < 64) calls.push(...collect());
  }
}

let wireDraft;
const syncSheets = sheetsEditor();
function submit(payload) {
  if(id==="awg-wire-drop" && payload?.form_id==="calculate" && payload.kind==="submit"){
    wireDraft=payload.values;
    input(wireEnvelope(wireDraft));
    return;
  }
  input(formInput(id,payload));
}

// Some document actions name a form or a view, not a raw text command.
// Never let a toolbar label become a chat message or replace the open note.
const commandPrompts = new Map([
  ["mind-map/add_node",["add ","Enter add <new ID> <parent ID> <name>. The root is R."]],
  ["sketch/confirm_stroke",["rect ","Enter rect <new ID> <x> <y>, or replace rect with line, circle or text."]],
  ["sketch/undo_own",["undo ","Enter undo <stroke ID>. Use copy <new ID> <stroke ID> to restore a shape."]],
  ["mind-map/add_link",["link ","Enter link <source ID> <target ID>."]],
  ["core-graph/object",["object ","Enter object <ID> <body>."]],
  ["core-graph/transclude",["transclude live ","Enter transclude live <target ID> or transclude snapshot <target ID>."]],
  ["sticky-didit/add_note",["note ","Enter note <ID> <text>."]],
  ["sticky-didit/record_didit",["didit ","Enter didit <expectation ID> [author]."]],
]);
let pasteFormOpen = false;
let pasteDraftTitle = "";
let pasteDraftBody = "";

function mountPastebinComposer(focus = false) {
  if (id !== "paste-vault" || !pasteFormOpen) return;
  const existing = surface.querySelector('form[data-form-id="pastebin_compose"]');
  if (existing) {
    if (focus) existing.querySelector("textarea")?.focus();
    return;
  }
  const form = document.createElement("form");
  form.className = "sem-form sem-paste-form";
  form.dataset.formId = "pastebin_compose";

  const titleLabel = document.createElement("label");
  titleLabel.className = "sem-field";
  const titleSpan = document.createElement("span");
  titleSpan.textContent = "Title (optional)";
  const titleInput = document.createElement("input");
  titleInput.type = "text";
  titleInput.name = "title";
  titleInput.className = "sem-field-input";
  titleInput.placeholder = "Untitled paste";
  titleInput.value = pasteDraftTitle;
  titleInput.oninput = () => { pasteDraftTitle = titleInput.value; };
  titleLabel.append(titleSpan, titleInput);

  const bodyLabel = document.createElement("label");
  bodyLabel.className = "sem-field";
  const bodySpan = document.createElement("span");
  bodySpan.textContent = "Paste text";
  const bodyArea = document.createElement("textarea");
  bodyArea.name = "body";
  bodyArea.rows = 8;
  bodyArea.required = true;
  bodyArea.className = "sem-field-input sem-paste-textarea";
  bodyArea.placeholder = "Paste or type multiple lines here…";
  bodyArea.value = pasteDraftBody;
  bodyArea.oninput = () => { pasteDraftBody = bodyArea.value; };
  bodyLabel.append(bodySpan, bodyArea);

  const actions = document.createElement("div");
  actions.className = "sem-paste-actions";
  const saveBtn = document.createElement("button");
  saveBtn.type = "submit";
  saveBtn.className = "primary";
  saveBtn.textContent = "Save paste";
  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "sem-paste-cancel";
  cancelBtn.textContent = "Cancel";
  cancelBtn.onclick = () => {
    pasteFormOpen = false;
    pasteDraftTitle = "";
    pasteDraftBody = "";
    paint(true);
    surface.focus({ preventScroll: true });
  };
  actions.append(saveBtn, cancelBtn);

  form.onsubmit = event => {
    event.preventDefault();
    if (replayActive) return;
    const cmds = serializePastebinCommands(bodyArea.value, titleInput.value);
    if (!cmds.length) {
      $("hint").textContent = "Enter at least one line to save.";
      bodyArea.focus();
      return;
    }
    pasteFormOpen = false;
    pasteDraftTitle = "";
    pasteDraftBody = "";
    update(() => {
      join();
      for (const cmd of cmds) moveGuest(player, cmd);
    });
    surface.focus({ preventScroll: true });
  };

  form.append(titleLabel, bodyLabel, actions);
  const toolbar = surface.querySelector(".sem-doc-actions");
  if (toolbar) toolbar.before(form);
  else surface.append(form);
  if (focus) bodyArea.focus();
}

function action(name) {
  if (id === "paste-vault" && name === "paste") {
    pasteFormOpen = true;
    mountPastebinComposer(true);
    return;
  }
  const form = toolbarForm(id,name);
  if (form) {
    const target = surface.querySelector('form[data-form-id="'+form+'"]');
    if (target) target.requestSubmit();
    return;
  }
  if ((id === "vault" && name === "toggle_graph") || name === "graph") {
    toggleGraphExplorer();
    return;
  }
  if (id === "irc" && name === "list_channels") {
    surface.querySelector(".local-channels button")?.focus();
    return;
  }
  if (id === "photo-feed" && name === "upload_media") {
    surface.querySelector('[name="caption"]')?.focus();
    return;
  }
  const prompt = commandPrompts.get(id+"/"+name);
  if (prompt) {
    $("command").value = prompt[0];
    $("hint").textContent = prompt[1];
    $("command").focus();
    return;
  }
  if ((id === "workspace-pages" && ["page","row"].includes(name)) || (id === "issue-board" && name === "create_issue")) {
    const entry = $("command");
    entry.value = id === "issue-board" ? "create " : name+" ";
    entry.focus();
    $("hint").textContent = name === "row" ? "Enter row <title> <status> <points>." : "Add a title and press Send.";
    return;
  }
  input(name);
}
function navigate(href) {
  if (id === "forums" && href.startsWith("/forums/board/")) {
    const board = href.slice("/forums/board/".length);
    for (const row of surface.querySelectorAll("tr")) {
      if (row.querySelector("td")) row.hidden = row.cells[1]?.textContent !== board;
    }
    surface.querySelector("table")?.scrollIntoView({block:"nearest"});
    return;
  }
  if (id === "vault") return;
  input(href);
}
// Local navigation never calls the public composer or changes its room.
function socialControls() {
  if (id === "irc") {
    const state = app.records();
    const channels = document.createElement("div");
    channels.className = "row local-channels";
    for (const {name} of state.channels) {
      const button = document.createElement("button");
      button.textContent = name;
      button.setAttribute("aria-pressed",String(name === state.active_channel));
      button.onclick = ()=>input("/join "+name);
      channels.append(button);
    }
    surface.prepend(channels);
  } else if (id === "forums") {
    // The guest's summary table only shows titles. Include the full local
    // body and an entry point to its existing reply command under each title.
    const topics = new Map(app.records().topics.map(topic=>[topic.id,topic]));
    for (const row of surface.querySelectorAll("tr")) {
      const topic = topics.get(row.cells[0]?.textContent);
      if (!topic || !row.cells[2]) continue;
      const body = document.createElement("p");
      body.textContent = topic.body;
      const reply = document.createElement("button");
      reply.textContent = "Reply locally";
      reply.onclick = ()=>{
        $("command").value = "reply "+topic.id+" ";
        $("hint").textContent = "Type your reply after the topic ID and press Send.";
        $("command").focus();
      };
      row.cells[2].append(body,reply);
    }
  }
}
let toolForm;
function recordPlayerFrame() {
  const frame = playerMeter.finish(app?.ex?.memory, intervals);
  if (!frame) return;
  const mount = $("vm-diagnostics-mount");
  if (!mount) return;
  const state = id === "chip8" ? app.records() : null;
  const snap = buildDiagnosticSnapshot({
    ...frame,
    buildId: "id-explorer-player",
    runtimeId: id === "chip8" ? "chip8-roc" : "roc-web-wasm",
    runtimeVersion: String(meta?.version || "v1"),
    systemId: id,
    profileId: playerProfile(id, state),
    remotePhases: latestPlayerTiming(),
    guestHash: currentBuildSha256 === "unpinned" ? null : currentBuildSha256,
    supportMode: "supported",
  });
  mount.replaceChildren(renderDiagnosticsDom(snap, document));
}

function paint(preserve = false, steering = false) {
  if (replayActive) return surface.dataset.kind || "text";
  const owner = playerMeter.begin("paint");
  try {
    const kind = drawPlayer(preserve, steering);
    if (owner) recordPlayerFrame();
    return kind;
  } finally {
    if (owner) playerMeter.cancel();
  }
}

function drawPlayer(preserve, steering) {
  if (replayActive) return surface.dataset.kind || "text";
  trail?.sourceChanged(app);
  settle();
  if (notebook) {
    if (notebookNodes?.length && notebookNodes.some((n) => !surface.contains(n))) {
      surface.classList.add("nb-surface");
      surface.replaceChildren(...notebookNodes);
    }
    if (!preserve) {
      notebook.refresh();
      if (notebookSource) notebook.reopen(notebookSource);
      notebookSource=undefined;
    }
    surface.dataset.kind="semantic";
    if (!notebook.pending()) $("records").textContent=app.recordsRaw();
    return "semantic";
  }
  if ((id==="checklist" && renderChecklist(surface,app,input,preserve,scope,checklistHost())) ||
      (id==="vault" && renderVault(surface,app,input,preserve,scope,{ onInspectGraph: () => { if (!graphExplorerPanel) toggleGraphExplorer(); } }))) {
    surface.dataset.kind="semantic";
    $("records").textContent=app.recordsRaw();
    return "semantic";
  }
  if (pilot && !illustrated) pilot.report(app.records());
  if ((id==="asteroids" || id==="pacifism") && illustrated) {
    // These games expose sub-cell positions in records. Reuse the canvas
    // through every input, including when a finger is being dragged.
    const raw=app.recordsRaw();
    const state=JSON.parse(raw);
    // Asteroids records count incoming threats but only its snapshot
    // has their exact positions. Leave scoring and replay records intact.
    if (id==="asteroids" && (state.ufo_active || state.ufo_shots_count)) {
      const {ufo,ufo_shots}=JSON.parse(app.snapshot());
      state.ufo=ufo;
      state.ufo_shots=ufo_shots;
    }
    pilot?.report(state);
    const over=state.phase==="lost";
    if (over!==document.body.hasAttribute("data-flight-over")) {
      document.body.toggleAttribute("data-flight-over",over);
      if (over) cancelHold();
    }
    if (id==="pacifism") {
      // Only the 100 ms guest clock and pilot changes affect the portrait.
      // Steering at 40 Hz never needs the expensive 68 × 22 terminal view.
      if (!steering || !pilotScreen) pilotScreen=JSON.parse(app.view());
      if (state.phase==="lost") cancelHold();
      state.backdrop=arena?.backdrop();
    }
    const art=drawClassic(pilotScreen || null,state);
    if (art) {
      if (surface.firstElementChild!==art) {
        surface.replaceChildren(art);
        surface.dataset.kind="screen";
        art.removeAttribute("aria-hidden");
        art.setAttribute("role","img");
        art.setAttribute("aria-label",(id==="pacifism" ? "Gate arena." : "Rock field.")+" Select Text to read the game board.");
      }
      if (id==="pacifism" && !steering) {
        const safe=state.initial?.walls==="safe";
        document.body.dataset.walls=safe ? "safe" : "classic";
        art.setAttribute("aria-label","Gate arena. "+(safe ? "Safe walls." : "Lethal posts.")+" Select Text to read the game board.");
      }
      $("graphics").hidden=false;
      $("records").textContent=raw;
      if (!steering) syncClocks();
      if (!steering || state.phase==="lost") {
        profile?.finished(state.app_result);
        if (!pair?.live) scorebook?.sync(state);
      }
      return "screen";
    }
  }
  let view = id === "layout" || id === "default-view" ? app.layout(innerWidth,innerHeight) : app.view();
  if ((!view || !String(view).trim()) && typeof app.layout === "function") {
    view = app.layout(innerWidth, innerHeight);
  }
  if (!view) throw new Error("Empty view");
  const parsed = parseView(view);
  if(id==="awg-wire-drop" && preserve && !wireDraft){
    const form=surface.querySelector(".wire-form");
    if(form)wireDraft=Object.fromEntries(new FormData(form));
  }
  // A game with a touch screen keeps its text one tap away, under Text.
  if (touch) $("graphics").hidden = false;
  const gridShown = id === "mini-crossword" && crossword(surface, app.records(), toolForm, sendCommands);
  const kind = gridShown || illustrated && touch?.paint(surface,app.records(),parsed.text || view) ? "text" : renderSurface(surface,parsed,{
    onInput:input,onAction:action,onNavigate:navigate,onFormResult:submit,onFormSubmit:submit,
    preserveFormState:preserve,
    onAttachHints: (el) => attachAutoHints(el, {
      fetchHints: () => {
        void refreshRemoteAutoHints();
        return collectLocalAutoHints();
      },
      useGraphClient: true,
    }),
    onEnhanceTable: (el) => {
      if (enhanceTableFn) {
        try { enhanceTableFn(el); } catch {}
        return;
      }
      void import("../tables/table-enhance.mjs").then((m) => {
        enhanceTableFn = m.enhanceTable ?? null;
        try { enhanceTableFn?.(el); } catch {}
      }).catch(() => {});
    },
  });
  // Panel.roc renders Ui.page as <main class="sem-page">. In cabinet/embed
  // mode, player.css applies `main:not(.bc)` rules without a child combinator,
  // stretching nested <main> to 100dvh and hiding every child with display:none
  // (causing blank viewports on Coffee Brew Ratio, Race Pace, and siblings).
  for (const nestedMain of surface.querySelectorAll("main.sem-page")) {
    const replacement = document.createElement("div");
    for (const attr of nestedMain.attributes) replacement.setAttribute(attr.name, attr.value);
    if (!replacement.getAttribute("role")) replacement.setAttribute("role", "region");
    replacement.append(...nestedMain.childNodes);
    nestedMain.replaceWith(replacement);
  }
  surface.dataset.kind = kind;
  activeLinkPreviewCtrl?.destroy?.();
  activeLinkPreviewCtrl = null;
  document.getElementById("player-transclude-bar")?.remove();
  const renderedText = String(parsed.text || view || "");
  if (hasLiveGraphRecords() || /\[\[[^\[\]\r\n]+\]\]|@ref\(/.test(renderedText) || surface.querySelector("[data-link-ref]")) {
    const rec = (() => { try { return app?.records?.() ?? null; } catch { return null; } })();
    activeLinkPreviewCtrl = attachLinkPreviews(surface, {
      localRecords: rec,
      onOpen(item) {
        if (!item?.ref) return;
        const colon = item.ref.indexOf(":");
        const targetId = colon > 0 ? item.ref.slice(colon + 1) : item.ref;
        if (item.app && item.app !== id && item.app !== "unknown" && item.app !== "graph") {
          const nextUrl = new URL(location.href);
          nextUrl.searchParams.set("app", item.app);
          nextUrl.searchParams.set("ref", item.ref);
          location.href = nextUrl.toString();
          return;
        }
        input(`open ${targetId}`);
      },
      onInspectGraph() {
        if (!graphExplorerPanel) toggleGraphExplorer();
      },
    });
    if (/@ref\(/.test(renderedText)) {
      const parsedDirs = parseDirectives(renderedText);
      if (parsedDirs.ok && parsedDirs.directives.some((d) => d.kind === "AtRef")) {
        const todayIso = new Date().toISOString().slice(0, 10);
        const docKey = String(rec?.active_page || rec?.active_note || rec?.active_id || "view");
        const prevSnap = loadPlayerTranscludeSnap(id, docKey);
        const resolvedRefs = resolvePlayerDirectives(renderedText, rec, todayIso);
        const currentSnap = prevSnap && prevSnap.mode === "Pinned"
          ? prevSnap
          : instantiate(renderedText, todayIso, "v1", resolvedRefs);
        const rollover = Boolean(prevSnap && isDayRollover(prevSnap.manifest?.date, todayIso));
        activeTranscludeMode = currentSnap.mode;
        savePlayerTranscludeSnap(id, docKey, currentSnap);
        const bar = createTranscludeBar({
          mode: currentSnap.mode,
          instantiationSha: currentSnap.manifest.instantiationSha || digestStr(renderedText),
          dayRollover: rollover,
          date: currentSnap.manifest.date || todayIso,
          onModeChange(nextMode) {
            const updated = nextMode === "Pinned"
              ? pinSnapshot(instantiate(renderedText, todayIso, "v1", resolvedRefs))
              : editTemplate(currentSnap, renderedText);
            activeTranscludeMode = updated.mode;
            savePlayerTranscludeSnap(id, docKey, updated);
            paint(true);
          },
        });
        if (bar) {
          bar.id = "player-transclude-bar";
          surface.prepend(bar);
        }
      }
    }
  }
  if (id==="window-tax" || id==="river-crossing") syncWindowTaxLevel(view);
  if (id === "dockyard-dash") syncDockyardControls(view);
  if (id === "ice-crown") syncIceControls(view);
  if (id === "lantern-karts") syncKartControls(view);
  if (id === "euchre-table") syncEuchreControls(view);
  if (id === "faultline") syncFaultlineControls(view);
  if (id === "wildfire-spread") syncWildfireControls(view);
  if (id === "glass-orchard") syncOrchardControls(view);
  if (id === "crank-castle") syncCastleControls(view);
  if (id==="domino-docks") syncDominoHint(view);
  if (id==="crest-tricks") syncCrestControls(view);
  if (id==="fleet-five") syncFleetControls(view);
  syncDeclaredDeck(view);
  if (id === "hearts" && toolForm) toolForm = syncHeartsForm(toolForm, app.records(), view, command => { if (!replayActive) typed(command); });
  toolForm?.syncViewer?.(app.records(), preserve);
  if (toolForm?.syncSubmittedForm) toolForm.syncSubmittedForm(app.snapshot());
  quakeTerminal?.note(parsed.text || view);
  if (scorebook && !pair?.live) scorebook.sync(app.records());
  if (id === "basalt-borough") {
    const state = app.records();
    renderBorough(surface,state,input);
    boroughTools($("keys"),state,boroughUndo.length>0);
  }
  if (id === "pacifism" || id === "asteroids") {
    const over = app.records()?.phase === "lost";
    if (over !== document.body.hasAttribute("data-flight-over")) {
      document.body.toggleAttribute("data-flight-over", over);
      if (over) cancelHold();
    }
  }
  surface.classList.toggle("wrap-lines",id === "bridge" || id === "codenames");
  socialControls();
  if (id === "sheets") syncSheets(surface, app.records());
  if (id === "photo-feed") {
    const upload = surface.querySelector('[data-action="upload_media"]');
    if (upload) upload.textContent = "Write a local caption";
  }
  if (kind === "semantic") {
    for (const el of surface.querySelectorAll(".sem-status-bar, .sem-alert, .sem-note")) {
      if (el.children?.length) continue;
      const cleaned = cleanSemanticStatus(el.textContent, id);
      if (cleaned && cleaned !== el.textContent) el.textContent = cleaned;
    }
    for (const el of surface.querySelectorAll(".sem-text")) {
      if (el.children?.length) continue;
      const raw = el.textContent || "";
      if (!/^Status:\s*/i.test(raw.trim())) continue;
      const cleaned = cleanSemanticStatus(raw, id);
      if (cleaned && cleaned !== raw) el.textContent = cleaned;
    }
    const restartBtn = $("restart");
    const externalActionLabels = restartBtn && !restartBtn.hidden && restartBtn.textContent
      ? [restartBtn.textContent]
      : [];
    dedupeSemanticSurface(surface, id, { externalActionLabels });
    if(id==="awg-wire-drop"){
      wireCalculator(surface,wireDraft);
      wireDraft=undefined;
    }
    if (id === "docs-viewer") {
      const preview = [...surface.querySelectorAll(".sem-alert")].find(
        el => /^Deterministic PDF 1[.]4 ready [(]/.test(el.textContent.trim()));
      if (preview && !preview.querySelector("[data-pdf-download]")) {
        const button = document.createElement("button");
        button.type = "button";
        button.dataset.pdfDownload = "";
        button.textContent = "Download PDF";
        const feedback = document.createElement("span");
        feedback.setAttribute("role", "status");
        button.addEventListener("click", async () => {
          button.disabled = true;
          feedback.textContent = "";
          let failure = "The current document could not be copied exactly.";
          try {
            const instance = app;
            const snapshot = instance.snapshot();
            const bytes = currentWasmBytes, seed = currentSeed, seat = player;
            const copy = await stageCopy(snapshot, () => WebWasmApp.instantiate(bytes, seed));
            copy.update(seat, "download_pdf_artifact");
            const artifact = copy.records();
            failure = "The app did not provide a valid PDF.";
            const pdf = readLocalPdf(artifact);
            if (pdf === null) throw new Error("Invalid PDF");
            failure = "The document changed. Export it again before downloading.";
            if (app !== instance || app.snapshot() !== snapshot) throw new Error("Document changed");
            failure = "This browser could not save the PDF file.";
            downloadLocalText(pdf, "document.pdf", "application/pdf");
          } catch {
            feedback.textContent = failure;
          } finally {
            button.disabled = false;
          }
        });
        preview.append(button, feedback);
      }
    }
    if (id === "notes-wall") {
      surface.querySelector("[data-notes-download]")?.remove();
      const state = app.records();
      if (state?.export_ready && state.notes.length) {
        const save = document.createElement("button");
        save.type = "button";
        save.dataset.notesDownload = "";
        save.textContent = "Download notes.json";
        save.addEventListener("click", () => {
          try {
            downloadLocalText(JSON.stringify(state.notes), "notes.json", "application/json;charset=utf-8");
          } catch {
            save.textContent = "Download unavailable. Copy the notes above.";
            save.disabled = true;
          }
        });
        surface.append(save);
      }
    }
    if (id === "contacts") {
      const card = [...surface.querySelectorAll(".sem-card")].find(
        el => el.querySelector(":scope > .sem-card-title")?.textContent === "vCard export");
      if (card && !card.querySelector("[data-vcard-download]")) {
        const paragraphs = [...card.querySelectorAll(":scope > .sem-text")];
        const bytes = contactsVCard(paragraphs.map(el => el.textContent));
        if (bytes !== null) {
          const copy = document.createElement("pre");
          copy.className = "plain-pre";
          copy.textContent = bytes;
          const save = document.createElement("button");
          save.type = "button";
          save.dataset.vcardDownload = "";
          save.textContent = "Download .vcf";
          save.addEventListener("click", () => downloadLocalText(bytes, "contacts.vcf", "text/vcard;charset=utf-8"));
          for (const paragraph of paragraphs) paragraph.remove();
          card.append(save, copy);
        }
      }
    }
    if (id === "paste-vault" && pasteFormOpen) mountPastebinComposer(false);
  }
  if (id === "chip8") {
    const state = app.records();
    const summaryEl = document.getElementById("chip8-state-summary");
    if (summaryEl) summaryEl.textContent = formatChip8StateSummary(state);
    if (state && typeof state === "object") {
      const pc = typeof state.pc === "number" && Number.isFinite(state.pc) ? `0x${state.pc.toString(16)}` : "?";
      const cycles = typeof state.cycles === "number" && Number.isFinite(state.cycles) ? state.cycles : "?";
      $("hint").textContent = (state.error || `Cycle ${cycles} · PC ${pc}`) + " · " + (pad?.hint || "");
    } else if (pad?.hint) {
      $("hint").textContent = pad.hint;
    }
  }
  if (kind === "screen" || kind === "text") {
    const columns = parsed.width || Math.max(1,...(parsed.text ?? "").split("\n").slice(0,500).map(x=>x.length));
    surface.style.setProperty("--columns",String(columns));
    const pre = surface.querySelector(".plain-pre");
    if (game && id!=="river-crossing") {
      const availableArt = drawClub ? drawClub(pre,id,game.family,illustrated,scorebook?.style())
        : id === "loomdeep" || drawTiles(pre,id,illustrated);
      if (id === "loomdeep" && illustrated) drawLoom(surface,app.records(),player,input);
      $("graphics").hidden = !availableArt;
      if (!availableArt || !illustrated) highlightBoard(surface,id);
    }
    // Actual monospace advances vary by OS, fallback font and zoom.
    // Fit the unwrapped grid to the content box (including Sokoban/non-game text apps).
    if (pre?.isConnected && !pre.classList.contains("illustrated")) {
      const available = pre.parentElement.clientWidth - 2;
      const width = Math.max(pre.getBoundingClientRect().width,pre.scrollWidth);
      if (width > available && available > 0) {
        const size = parseFloat(getComputedStyle(pre).fontSize);
        pre.style.fontSize = Math.floor(100 * size * available / width) / 100 + "px";
      }
    }
  }
  // Composition slots may navigate to another bundled app. Never fetch
  // a guest-supplied module URL or grant it additional capabilities.
  for (const slot of surface.querySelectorAll(".sem-embed-wasm,.sem-embed-slot")) {
    const appId = slot.getAttribute("app");
    const target = catalog.find(entry=>entry.id === appId);
    if (!target || target.id === id) continue;
    const a = document.createElement("a");
    a.href = appLink(appId);
    a.textContent = "Open "+target.title;
    slot.replaceChildren(a);
  }
  if (id==="light-trails") configureRiders();
  if (table) {
    // Keep a single live input surface. Paired games use the shared canvas
    // and send all moves through the peer session, never a local opponent.
    const toggle=$("board-style");
    toggle.hidden=!!pair?.live || !illustrated || !classic;
    toggle.textContent=guided ? "Arcade view" : "Guided board";
    $("hint").textContent=guided && illustrated && !pair?.live ? boardHints[id] : (classic?.hint ?? boardHints[id] ?? "");
    if (!pair?.live && (!guided || !illustrated)) table.sync();
  }
  if (illustrated && table && guided && !pair?.live) {
    table.draw();
    $("graphics").hidden=false;
  } else if (illustrated && id==="cloud-cobbler") {
    renderCloud(surface,app.records());
    $("graphics").hidden=false;
  } else if (classic) {
    const art=illustrated && drawClassic(view,app.records());
    if(art) {
      // Preserve native buttons, accessible text and guest-provided forms.
      // A full-size alternative view remains available via the Text switch.
      surface.prepend(art);
      // Preserve action feedback when the original text board is collapsed.
      const message=kind==="text" && view.match(/^ERROR: (.+)$/m)?.[1];
      if(message) {
        const note=document.createElement("p");
        note.className="game-notice";
        note.setAttribute("role","status");
        note.textContent=message.replaceAll("_"," ");
        surface.append(note);
      }
    }
    $("graphics").hidden=illustrated && !art;
  }
  if (!surface.querySelector(".illustrated, canvas.board-art, canvas.cloud-art, canvas.midway-scene")) {
    const rec = app.records();
    const rawText = parsed.text || surface.textContent || view;
    if (rhythmView) {
      const rhythmCanvas = rhythmView.render(rawText, rec, {
        illustrated,
        paused: paused || browsing || restoring || document.hidden,
      });
      if (rhythmCanvas) surface.prepend(rhythmCanvas);
      $("graphics").hidden = false;
    } else if (dosMode) {
      const rows = String(rawText || "").split(/\r?\n/);
      if (typeof gridCanvasApi.mountDosSurface === "function") {
        gridCanvasApi.mountDosSurface(surface, {
          id,
          rows,
          title: meta?.title || id,
          mode: "dos",
          graphAssetUrl: meta?.cabinetIcon || meta?.screenshot || "",
          onKey: (k) => input(k),
        });
      } else {
        const spec = gridCanvasApi.buildDosFrameSpec(id, rows, { title: meta?.title || id });
        const pre = document.createElement("pre");
        pre.className = "dos-surface-frame";
        pre.textContent = gridCanvasApi.renderDosTextGrid(rows, { title: spec.title });
        surface.replaceChildren(pre);
      }
      if ($("graphics")) $("graphics").hidden = false;
    } else if (gridCanvas) {
      const preEl = id==="fifteen-puzzle" || usesPuzzleDeck(id) ? surface : surface.querySelector("pre.plain-pre, pre.screen-grid");
      if (id==="abyss-ledger") {
        const stairs=$("keys").querySelector('[data-key="stairs"]');
        if (stairs) stairs.textContent="To stairs";
      }
      const panel=id==="abyss-ledger" && illustrated && abyssPanel(surface,rawText,rec,input);
      if (panel || preEl && gridCanvas(preEl, parsed.text || view, rec, illustrated, ()=>app.snapshot())) {
        $("graphics").hidden = false;
      }
    }
  }
  const raw = app.recordsRaw();
  // The internal one-shot artifact response is never a visible record.
  $("records").textContent = id === "docs-viewer" && app.records()?.format === "id.local-pdf/v1" ? "{}" : raw;
  try {
    const graphRecords = app.records()?.graph_records;
    if (typeof graphRecords === "string" && graphRecords.length > 0) {
      recordAppGraphSnapshot(id, recoveryOwner || "local", graphRecords);
      if (graphExplorerInstance) graphExplorerInstance.setGraph(collectLocalGraphData());
    }
  } catch {}
  syncRetryEmphasis();
  syncClocks();
  motion?.paint(surface,parsed.text||view,id==="loomdeep"?app.records():null);
  if(profile && !preserve && !pair?.live) profile.finished(app.records()?.app_result);
  return kind;
}

// Opt in on the public player only. No worker registration, game bundle
// download, or page writes happen simply by looking at a cabinet.
async function offlineChoice() {
  if (!document.body.hasAttribute("data-launchpad") || hasOverride(new URL(location.href).searchParams) ||
      !navigator.serviceWorker || !globalThis.caches) return;
  const cacheName = "id-player-midway-v1";
  const choice = document.createElement("button");
  choice.id="keep-games";
  choice.type="button";
  const refresh = document.createElement("button");
  refresh.id="refresh-games";
  refresh.type="button";
  refresh.textContent="Update offline games";
  const label = async ()=>{
    const saved = await caches.match("/try/midway.download",{cacheName});
    refresh.hidden=!saved;
    choice.textContent=saved ? "Remove offline games" : "Keep games offline";
    return !!saved;
  };
  await label();
  $("offline").after(refresh,choice);
  choice.onclick=()=>change(false);
  refresh.onclick=()=>change(true);
  async function change(updating){
    // The worker verifies the complete release before its single cache.put.
    // Refresh never removes the last working copy, even on a digest mismatch.
    const expected=updating||!refresh.hidden;
    const removing=expected&&!updating;
    refresh.disabled=choice.disabled=true;
    try {
      if (await label() !== expected) return;
      if (removing) {
        await caches.delete(cacheName);
      } else {
        if(updating) refresh.textContent="Updating games…";
        else choice.textContent="Downloading games…";
        const reg=await navigator.serviceWorker.register("/try/player/cabinet-sw.js",{
          scope:"/try/player/",updateViaCache:"none",
        });
        const worker=reg.installing || reg.waiting || reg.active;
        await new Promise((resolve,reject)=>{
          const channel=new MessageChannel();
          const timer=setTimeout(()=>finish(false),90000);
          function finish(ok) {
            worker.removeEventListener("statechange",check);
            channel.port1.close();
            clearTimeout(timer);
            if (ok) resolve(); else reject(Error("No offline copy"));
          }
          function check() {
            if (worker.state==="redundant") return finish(false);
            if (worker.state!=="activated") return;
            worker.removeEventListener("statechange",check);
            worker.postMessage("keep-midway",[channel.port2]);
          }
          channel.port1.onmessage=e=>finish(e.data===true);
          worker.addEventListener("statechange",check);
          check();
        });
      }
      const saved=await label();
      $("status").textContent=saved ? "Offline collection ready on this browser. Offline play is temporary." :
        "Offline games removed. Your saves are unchanged.";
    } catch {
      choice.textContent="Keep games offline";
      await label().catch(()=>{});
      $("status").textContent="Could not update offline games. Check browser storage and reconnect to retry.";
    } finally {
      refresh.textContent="Update offline games";
      refresh.disabled=choice.disabled=false;
    }
  }
}

function gameShelf(instantiate) {
  $("graphics").onclick = ()=>{
    illustrated = !illustrated;
    $("graphics").textContent = illustrated ? "Text" : "Art";
    $("graphics").title = illustrated ? "Show text board" : "Show illustrated board";
    const kind = paint();
    if (classic && !pad && !Object.hasOwn(buttons, id) && !table && !touch) controls(kind);
    surface.focus({preventScroll:true});
  };
  const picker = $("games");
  populatePicker(picker);
  picker.value = id;
  const dialog=$("game-dialog");
  const choose = target=>{
    if (target===id) return dialog.close();
    if (edition) location.hash = target;
    else navigatePlayer(appLink(target));
  };
  picker.onchange = ()=>choose(picker.value);
  dialog.onclose=()=>{
    browsing=false;
    syncClocks();
    surface.focus({preventScroll:true});
  };
  $("browse").onclick=async()=>{
    cancelHold();
    browsing=true;
    syncClocks();
    dialog.showModal();
    if (!dialog.childElementCount) {
      await gallery(dialog,{choose,current:id,close:()=>dialog.close(),download:!edition});
    }
  };
  $("offline").hidden = Boolean(edition);
  if (!edition) offlineChoice().catch(()=>{});
  $("midway").hidden = false;
  if(classic || cabinet){
    for (const name of ["slot","save","resume"]) $(name).hidden=true;
    return;
  }
  const bank = checkpoints(meta,manualStorage);
  const slot = $("slot"), save = $("save"), load = $("resume");
  for (const name of slots) slot.add(new Option(name,name));
  slot.value = slots.find(bank.exists) ?? "A";
  $("manage-slots").hidden = false;
  const forget = $("forget-slot");
  forget.onclick = ()=>{
    if (replayActive) return;
    if (!confirm("Remove checkpoint "+slot.value+"? Your open game will stay here.")) return;
    try {
      bank.forget(slot.value);
      $("status").textContent = "Removed checkpoint "+slot.value+".";
    } catch {
      $("status").textContent = "Browser storage unavailable. The checkpoint may still be saved.";
    }
    refresh();
  };
  function refresh() {
    for (const option of slot.options) {
      option.textContent = option.value + (bank.exists(option.value) ? " · saved" : " · empty");
    }
    forget.textContent = "Remove checkpoint "+slot.value;
    load.disabled = forget.disabled = !bank.exists(slot.value);
  }
  slot.onchange = refresh;
  window.addEventListener("storage",()=>{ if (!slot.disabled) refresh(); });
  window.addEventListener("id-saves-restored",e=>{ if (e.detail?.kind==="app" && !slot.disabled) refresh(); });
  refresh();
  async function checkpoint(writing) {
    if (replayActive || pair?.live) return;
    cancelHold();
    slot.disabled = save.disabled = load.disabled = forget.disabled = true;
    const name = slot.value;
    const status = $("status");
    try {
      if (writing) {
        const seed = $("deal").hidden ? undefined : new URL($("deal-url").value).searchParams.get("seed");
        const durable = await bank.save(name,app.snapshot(),seed,instantiate,scorebook.seats());
        if (durable) progress?.checkpoint();
        status.textContent = durable ? "Saved to "+name+" in this browser." :
          "Storage unavailable. "+name+" is saved only until you leave this page.";
      } else {
        restoring = true;
        syncClocks();
        const restored = await bank.load(name,instantiate);
        const previous = app, wasPaused = paused, order=scorebook.seats();
        const prevSession = runSession;
        try {
          motion?.reset();
          app = instrumentApp(restored.app);
          scorebook.restoreSeats(restored.order);
          paused = parseTickIntervals(app.wants()).length > 0;
          paint();
        } catch (error) {
          app = previous;
          paused = wasPaused;
          scorebook.restoreSeats(order);
          paint();
          throw error;
        }
        archiveDetachedSession(prevSession, "checkpoint_load");
        runSession = null;
        runBootstrap = [];
        startFreshRunSession({ seed: currentSeed, paused, bootstrap: [], payload: { restoredSlot: name, restoredFromSnapshot: true } });
        if ($("deal-url").value) {
          $("deal").hidden = !restored.seed;
          if (restored.seed) {
            const link = new URL($("deal-url").value);
            link.searchParams.set("seed",restored.seed);
            $("deal-url").value = link.href;
            $("deal-copy").textContent = "Copy link";
          }
        }
        activity?.save();
        progress?.manual();
        status.textContent = "Loaded "+name+"."+(paused ? " Resume when ready." : "");
      }
    } catch {
      status.textContent = writing ? "This position could not be saved. Slot "+name+" is unchanged." :
        "Cannot reopen "+name+". Your current game is unchanged.";
    } finally {
      restoring = false;
      syncClocks();
      slot.disabled = save.disabled = false;
      refresh();
      surface.focus({preventScroll:true});
    }
  }
  save.onclick = ()=>checkpoint(true);
  load.onclick = ()=>checkpoint(false);
}

// One explicit device save per app version with the guest snapshot, seats
// and board opponent. Form drafts, the public discussion panel and publisher
// identity never enter the save. The Midway edition keeps its own slots.
function localProgress(instantiate, boardSeed = null) {
  // Host-scheduled alarms and the launcher catalog are not guest state.
  if (meta.permissions?.includes("schedule.at") || id === "launchpad" ||
      id === "lending") return;
  const slot = "id-progress/v1/"+id+"/"+meta.version+(boardSeed===null?"":"/deal-"+boardSeed);
  const save = $("save-local"), load = $("load-local"), forget = $("forget-local");
  const notice = $("progress-note");
  let stored = null, transient = false;
  try { stored = manualStorage().getItem(slot); } catch { transient = true; }
  // Serialize cooperating tabs. Re-read inside the lock after async guest validation.
  const exclusive = fn => !transient && navigator.locks ? navigator.locks.request(manualPrefix+slot, fn) : fn();
  function unchanged() {
    if (transient) return true;
    const latest = manualStorage().getItem(slot);
    if (stored === latest) return true;
    stored = latest;
    notice.textContent = "Another tab changed this save. Your session is unchanged. Restore the latest copy or try again to replace it.";
    return false;
  }
  const busy = value => {
    save.disabled = value;
    load.disabled = forget.disabled = value || stored === null;
  };
  $("progress").hidden = false;
  busy(false);
  if (stored !== null) notice.textContent = "A save is available for this version.";
  window.addEventListener("id-saves-restored",e=>{
    if (e.detail?.kind!=="app" || save.disabled || transient || locked) return;
    try {
      const copy=manualStorage().getItem(slot);
      if (copy===stored) return;
      stored=copy;
      busy(false);
      notice.textContent="Checkpoint updated. Your open session is unchanged.";
    } catch {}
  });

  const validSeat = n=>Number.isInteger(n) && n >= 1 && n <= seatLimit;
  async function checkpoint(writing) {
    if (replayActive || pair?.live) return;
    busy(true);
    try {
      if (notebook && (notebook.busy() || (writing ? !await notebook.prepare() : !notebook.canReplace()))) {
        notice.textContent = "The open notebook has not been saved or replaced.";
        return;
      }
      if (!unchanged()) return;
      const revision = notebook?.revision();
      const unchangedDraft = () => {
        if (!notebook || (!notebook.busy() && notebook.revision() === revision)) return true;
        notice.textContent = "The notebook changed while checking the save. Please try again.";
        return false;
      };
      const value = writing ? {id,version:meta.version,player,seats:[...seated],opponent:table?.mode(),state:app.snapshot()} : JSON.parse(stored);
      if (value?.id !== id || value.version !== meta.version ||
          !validSeat(value.player) || !Array.isArray(value.seats) ||
          value.seats.length > seatLimit || !value.seats.every(validSeat) ||
          typeof value.state !== "string" || !value.state || value.state === "{}") {
        throw new Error("No usable snapshot.");
      }
      if (value.state.length > 512 * 1024 || new TextEncoder().encode(value.state).length > 512 * 1024) {
        notice.textContent = "This session is too large to save or restore here.";
        return;
      }
      // Guests may silently reset on bad input. Check canonical round-trip
      // in an isolated instance before replacing a good slot or running app.
      const candidate = await instantiate();
      candidate.restore(value.state);
      if (candidate.snapshot() !== value.state || !candidate.view()) throw new Error("Invalid snapshot.");
      if (writing) {
        await exclusive(()=>{
          if (!unchanged() || !unchangedDraft()) return;
          const next = JSON.stringify(value);
          if (stored && notebook && !confirm("Replace the saved notebook in this browser?")) return;
          if (!unchanged()) return;
          if (!transient) {
            manualStorage().setItem(slot,next);
            notebook?.saved();
            progress?.checkpoint();
          }
          stored = next;
          notice.textContent = transient ? "Saved for this session only. Browser storage is unavailable." : "Progress saved in this browser.";
        });
      } else {
        if (!unchanged() || !unchangedDraft()) return;
        const previous = {app,player,paused,awaitingStart,seats:[...seated],opponent:table?.mode()};
        const prevSession = runSession;
        try {
          runSession = null;
          runBootstrap = [];
          table?.restoreMode(value.opponent);
          awaitingStart=false;
          app = instrumentApp(candidate);
          seated.clear();
          for (player of value.seats) join();
          player = value.player;
          paused = parseTickIntervals(app.wants()).length > 0;
          if (game) paint();
          else controls(paint());
          archiveDetachedSession(prevSession, "progress_restore");
          startFreshRunSession({
            seed: currentSeed,
            paused,
            bootstrap: runBootstrap,
            payload: { restoredLocalProgress: true, restoredFromSnapshot: true },
          });
          runBootstrap = [];
          $("seat").value = String(player);
          activity?.save();
          notebook?.saved();
          progress?.manual();
          notice.textContent = paused ? "Progress restored. Tap Resume to continue." : "Progress restored.";
        } catch (error) {
          runSession = prevSession;
          runBootstrap = [];
          table?.restoreMode(previous.opponent);
          ({app,player,paused,awaitingStart} = previous);
          seated.clear();
          for (const seat of previous.seats) seated.add(seat);
          if (game) paint();
          else controls(paint());
          throw error;
        }
      }
    } catch (error) {
      notice.textContent = error.name === "QuotaExceededError" || error.name === "SecurityError" ?
        "Browser storage is unavailable. The saved copy has not been replaced." : writing ? "This app cannot save its current state." :
        "This save could not be restored. Your session is unchanged.";
    } finally {
      busy(false);
    }
  }
  save.onclick = ()=>checkpoint(true);
  load.onclick = ()=>checkpoint(false);
  forget.onclick = async ()=>{
    if (replayActive) return;
    busy(true);
    try {
      await exclusive(()=>{
        if (!unchanged() || (notebook && !confirm("Remove the browser save? The open notebook stays here."))) return;
        if (!unchanged()) return;
        if (!transient) manualStorage().removeItem(slot);
        stored = null;
        notice.textContent = "Save removed. The current session is still open.";
      });
    } catch {
      notice.textContent = "The saved copy could not be removed.";
    } finally { busy(false); }
  };
}

// Legacy one-shot calculator saves use the last command; hybrids with
// durable guest state also retain their exact snapshot. Never replay a generic app's input log.
const calculators=new Set(["bill-split","drive-time","focus-blocks","floor-pack",
  "paint-plan","power-cost","print-fit","reading-pace","sale-price","savings-goal",
  "shift-hours","trip-cost","unit-price"]);
// These non-sensitive calculators keep an exact committed form command
// in the existing private activity envelope. Other tools never persist form
// inputs here; their snapshots remain the only restore source.
const toolRestoreApps=new Set(["subnet-cidr","resistor-code","ohms-led-divider"]);
let activity, recoveryOwner, locked=false, lastCalculation="", lastToolCommand="", scope="local";
let device=false, manualPrefix="", notebookScope="";
// Only the original device ID inherits legacy device checkpoints. A web
// login and each linked ID get a separate set of manual and named saves.
function manualStorage() {
  if (locked) throw Error("Reopen the app after switching ID.");
  return {
    getItem(key) { return localStorage.getItem(manualPrefix+key); },
    setItem(key,value) {
      localStorage.setItem(manualPrefix+key,value);
      if (!separateRecovery) globalThis.idSaveChanged?.("app",key);
    },
    removeItem(key) {
      localStorage.removeItem(manualPrefix+key);
      if (!separateRecovery) globalThis.idSaveChanged?.("app",key);
    },
  };
}
async function chooseStorage() {
  if (separateRecovery) manualPrefix="id-owner/v1/"+separateRecovery+"/";
  if (edition || hasOverride(new URL(location.href).searchParams) ||
      !document.body.hasAttribute("data-launchpad") || id==="launchpad") return;
  recoveryOwner=await progressOwner();
  device=await deviceOwner(recoveryOwner);
  if (device) deviceSession=await signedInDevice(recoveryOwner);
  scope=device || recoveryOwner===null ? "local" : recoveryOwner || "unverified";
  if (document.body.hasAttribute("data-private-saves") && !device) {
    manualPrefix="id-owner/v1/"+scope+"/";
    notebookScope="/"+scope;
  }
  if (document.body.hasAttribute("data-private-saves") && recoveryOwner) {
    const note="Runs and saves sync automatically to Cloudflare; the local copy is a fast cache and offline queue.";
    const explain=(selector,text)=>{
      const target=document.querySelector(selector);
      if (target) target.textContent=text;
    };
    explain("#manage-slots p","Choose A, B or C. Saving replaces only that slot. "+note);
    explain("#progress small",note+" Each save replaces the last for this version.");
    explain("#copies p",note+" Files may include earlier edits or deleted items.");
    explain("#recovery p","Your session caches locally and syncs when online."+(device ? " Link a second ID before clearing app data to keep access to your account." : ""));
  }
}
function capture() {
  const state=calculators.has(id) ? encodeCalculatorActivity(id,lastCalculation,()=>app.snapshot()) : app.snapshot();
  if (!state || state==="{}" || state==="null") throw new Error("No state available");
  const seed=$("deal-url").value ? new URL($("deal-url").value).searchParams.get("seed") : null;
  const data=JSON.stringify({
    format:"id.activity/v1",id,version:meta.version,state,player,seats:[...seated],draft:notebook?.source(),
    order:scorebook?.seats(),opponent:table?.mode(),alarms:[...deadlines],seed,
    ...(toolRestoreApps.has(id) && lastToolCommand ? {toolCommand:lastToolCommand} : {}),
  });
  return {source:app,data};
}
function lockSession() {
  if (locked) return;
  locked = true;
  replayPanel?.clearHistory?.();
  trail?.clear();
  document.body.dataset.state = "locked";
  arena?.close();
  cancelHold();
  clearTimers();
  table?.cancel();
  rhythmView?.dispose();
  progress?.lock();
  playerPresence?.stop();
  // The public reader can still refresh and check its own viewer. Conceal
  // local work and prevent edits in this tab until a new owner is loaded.
  const area = $("local-workspace") || document.querySelector("main");
  area.inert = true;
  area.hidden = true;
  const notice = document.createElement("p");
  notice.setAttribute("role","alert");
  const reload = document.createElement("button");
  reload.textContent = "Reopen app";
  reload.onclick = ()=>location.reload();
  notice.append("Launchpad ID changed. Reopen to use the current account. ",reload);
  area.before(notice);
}
function watchOwner() {
  let checking;
  const check = ()=>{
    if (locked || document.hidden || checking) return;
    checking = progressOwner(true).then(async owner=>{
      if (owner!==undefined && owner!==recoveryOwner) { lockSession(); return; }
      if (device) {
        deviceSession=owner===recoveryOwner && await signedInDevice(recoveryOwner);
        if (deviceSession && !locked) {
          void flushRunToServer();
          void flushQueuedRuns();
          void replayPanel?.refreshRunList?.();
        }
      } else if (!locked && verifiedRunSyncOwner()) {
        void flushRunToServer();
        void flushQueuedRuns();
        void replayPanel?.refreshRunList?.();
      }
    }).finally(()=>{ checking=null; });
  };
  document.addEventListener("visibilitychange",check);
  window.addEventListener("focus",check);
  window.addEventListener("online",check);
  window.addEventListener("pageshow",e=>{ if (e.persisted) check(); });
}
async function enableRecovery(instantiate,challenge) {
  if (id==="launchpad") return;
  const params=new URL(location.href).searchParams;
  const directed=hasOverride(params);
  if (directed) {
    const hash=await crypto.subtle.digest("SHA-256",new TextEncoder().encode(params.toString()));
    scope=Array.from(new Uint8Array(hash),b=>b.toString(16).padStart(2,"0")).join("");
  }
  if (challenge) scope+=".deal-"+challenge;
  const active=()=>!replayActive && !locked && !pair?.live;
  const forgetDrafts=()=>id==="vault" ? forgetVaultDrafts(scope) :
    id==="checklist" ? forgetTaskDrafts(scope) : true;
  async function install(data,stillCurrent,initial) {
    const value=decodeActivity(data,meta,seatLimit);
    let next, command="", legacyToolCommand="", restoredCalculatorSnapshot=false;
    if (calculators.has(id)) {
      const saved=decodeCalculatorActivity(id,value.state);
      command=saved.command;
      if (saved.snapshot !== undefined) {
        next=await stageCopy(saved.snapshot,instantiate);
        restoredCalculatorSnapshot=true;
      }
      else {
        next=await instantiate();
        if (command) next.update(value.player,command);
      }
    } else if (id==="resistor-code" && value.version==="0.1.0") {
      ({candidate:next,legacyCommand:legacyToolCommand}=await stageResistorActivity(value.state,instantiate));
    } else if (id==="subnet-cidr" && value.version==="0.1.0") {
      ({candidate:next,legacyCommand:legacyToolCommand}=await stageSubnetActivity(value.state,instantiate));
    } else if (id==="chip8" && value.version==="0.1.0") {
      next=await stageChip8Activity(value.state,instantiate);
    } else if (id==="checklist" && value.version==="0.1.0") {
      next=await stageChecklistActivity(value.state,instantiate);
    } else {
      next=await stageCopy(value.state,instantiate);
    }
    // Restore only source into the editor. Imported code remains inert.
    const recovered=notebook && value.draft!=null ? readNotebook(value.draft,32*1024*1024) : undefined;
    if (!stillCurrent() || !active() || notebook?.busy()) throw new Error("This session changed.");
    const old={app,player,seats:[...seated],order:scorebook?.seats(),opponent:table?.mode(),
      alarms:[...deadlines],paused,awaitingStart,lastCalculation};
    const prevSession = runSession;
    const prevBooted = bootedFromSnapshot;
    const apply=(model,saved)=>{
      cancelHold();
      clearTimers();
      motion?.reset();
      table?.restoreMode(saved.opponent);
      scorebook?.restoreSeats(saved.order);
      app=instrumentApp(model);
      if (initial) runBootstrap = [];
      seated.clear();
      for (const n of saved.seats) seated.add(n);
      player=saved.player;
      $("seat").value=String(player);
      for (const [name,at] of saved.alarms) schedule(name,at);
    };
    try {
      apply(next,value);
      lastCalculation=command;
      lastToolCommand=toolRestoreApps.has(id) && typeof value.toolCommand==="string" ? value.toolCommand : legacyToolCommand;
      notebookSource=recovered;
      awaitingStart=false;
      paused=parseTickIntervals(app.wants()).length>0;
      if (initial && (!calculators.has(id) || restoredCalculatorSnapshot || Boolean(command))) {
        bootedFromSnapshot = true;
      }
      if (!initial) {
        archiveDetachedSession(prevSession, "activity_restore");
        startFreshRunSession({
          seed: currentSeed,
          paused,
          bootstrap: [],
          payload: { restoredActivity: true, restoredFromSnapshot: true },
        });
        if (game) paint();
        else controls(paint());
        $("command").value="";
        progress?.manual();
      }
      if (value.seed && $("deal-url").value) {
        const link=new URL($("deal-url").value);
        link.searchParams.set("seed",value.seed);
        $("deal-url").value=link.href;
      }
    } catch (error) {
      bootedFromSnapshot = prevBooted;
      notebookSource=undefined;
      apply(old.app,old);
      ({paused,awaitingStart,lastCalculation}=old);
      if (!initial) {
        if (game) paint();
        else controls(paint());
      }
      throw error;
    }
  }
  if (separateRecovery) {
    const banner=$("activity-separate-note"), back=$("activity-return-original");
    banner.hidden=false;
    back.href=originalRecoveryUrl().href;
  }
  activity=await connectActivity({
    id,key:id+(scope==="local"?"":"/"+scope),capture,install,active,forgetDrafts,
    isolated:Boolean(separateRecovery),
    openSeparate:recoveryPrefix && !separateRecovery && !edition && !directed ? ()=>{
      const url=originalRecoveryUrl();
      url.searchParams.set("local",recoveryPrefix+crypto.randomUUID().replaceAll("-",""));
      location.assign(url.href);
    } : undefined,
    committed(source) {
      if (id==="vault") confirmVaultSave(source);
      if (id==="checklist") confirmTaskSave(source);
    },
  });
}

// Calculators require their one input, and timers and calendars require the
// pending alarms. Reuse the validated activity codec only for these hosts.
function progressHost(instantiate) {
  const allowed = !edition && !hasOverride(new URL(location.href).searchParams);
  const session=calculators.has(id) || meta.permissions?.includes("schedule.at") || id==="lending";
  if (!allowed || scope.includes(".deal-") || (session && !document.body.hasAttribute("data-private-saves"))) return;
  const snapshot=capture;
  return installProgress(meta,{
    ownerAtOpen:recoveryOwner,device,lockSession,clearSession:()=>activity?.forget() ?? true,
    hosted:allowed && document.body.hasAttribute("data-launchpad"),
    capture() {
      if (pair?.live) throw Error();
      if (session) return {state:snapshot().data};
      return {
        state:app.snapshot(), player, seats:[...seated], opponent:table?.mode(),
        seed:game && !$("deal").hidden ? new URL($("deal-url").value).searchParams.get("seed") : undefined,
        order:scorebook?.seats(),
      };
    },
    async replace(value,unchanged) {
      if (replayActive || restoring || pair?.live || notebook?.busy() || (notebook && !notebook.canReplace())) throw Error();
      if (session) return activity.replace(value.state,unchanged);
      const revision = notebook?.revision();
      cancelHold();
      restoring = true;
      syncClocks();
      try {
        const candidate = await stageCopy(value.state,instantiate);
        if (!unchanged() || pair?.live || notebook?.busy() || notebook?.revision() !== revision) throw Error();
        const previous = {app,player,paused,awaitingStart,seats:[...seated],
          opponent:table?.mode(),order:scorebook?.seats()};
        const prevSession = runSession;
        function adopt(next) {
          motion?.reset();
          table?.restoreMode(next.opponent);
          scorebook?.restoreSeats(next.order);
          ({app,player,paused,awaitingStart} = next);
          app = instrumentApp(app);
          seated.clear();
          for (const seat of next.seats) seated.add(seat);
          if (game) paint();
          else controls(paint());
          $("seat").value = String(player);
        }
        try {
          adopt({...value,app:candidate,paused:parseTickIntervals(candidate.wants()).length>0,awaitingStart:false});
        } catch (error) {
          adopt(previous);
          throw error;
        }
        archiveDetachedSession(prevSession, "cloud_restore");
        runSession = null;
        runBootstrap = [];
        startFreshRunSession({
          seed: currentSeed,
          paused,
          bootstrap: [],
          payload: { restoredCloudProgress: true, restoredFromSnapshot: true },
        });
        if (game && $("deal-url").value) {
          $("deal").hidden = !value.seed;
          if (value.seed) {
            const link = new URL($("deal-url").value);
            link.searchParams.set("seed",value.seed);
            $("deal-url").value = link.href;
            $("deal-copy").textContent = "Copy link";
          }
        }
        $("command").value = "";
        $("status").textContent = paused ? "Restored. Tap Resume to play." : "Restored from autosave.";
        notebook?.saved();
        activity?.save();
      } finally {
        restoring = false;
        syncClocks();
      }
    },
  });
}

function checklistHost() {
  const original = app;
  return {
    instantiate:checklistFactory,meta,player,localization:checklistLocalization,
    commit(candidate) {
      if (replayActive || restoring || original !== app) throw Error("The list changed. Review the import again.");
      app = instrumentApp(candidate);
      try { paint(); }
      catch (error) { app = original; paint(); throw error; }
      activity?.save();
      progress?.changed();
    },
  };
}

function cabinetTools() {
  if ($("cabinet-tools")) return;
  const tools=document.createElement("button");
  tools.type="button";
  tools.id="cabinet-tools";
  tools.textContent="Options";
  tools.setAttribute("aria-expanded","false");
  tools.setAttribute("aria-controls","controls midway status autosave");
  const header=$("title").parentElement;
  header.prepend(tools);
  // In a Super cabinet the shell owns the chrome: Options lives in its "…"
  // overflow (id-cabinet-options message), so this button is hidden there
  // and no header row pushes the game's top down. Standalone/direct play
  // keeps the in-page Options button as an overlay chip.
  const inSuper=isSuperCabinet() && !edition;
  if (inSuper) document.body.dataset.superCabinet="1";
  if (inSuper) {
    const back=document.createElement("button");
    back.type="button";
    back.id="leave-game";
    back.setAttribute("aria-label","Back to Super");
    back.textContent="←";
    back.onclick=()=>window.parent.postMessage({ type: "id-cabinet-close" }, location.origin);
    header.prepend(back);
  } else if (document.body.dataset.directGame==="page") {
    if (!edition) {
      const back=document.createElement("a");
      back.id="leave-game";
      const toSuper=isReturnToSuper();
      back.href=toSuper?"/try/super/":"/try/store/";
      back.setAttribute("aria-label",toSuper?"Back to Super":"Back to Launchpad");
      back.textContent="←";
      header.prepend(back);
    }
    // Browsers require user activation. The viewport already fills the
    // window and remains usable when a browser rejects immersive mode.
    if (document.fullscreenEnabled && !/IDLaunchpadAndroid\//.test(navigator.userAgent)) {
      function enter(event) {
        if (!event.isTrusted || document.body.dataset.cabinet!=="play" ||
            !event.target.closest("#surface,#keys,#pause")) return;
        document.removeEventListener("click",enter,true);
        if (!document.fullscreenElement)
          document.documentElement.requestFullscreen({navigationUI:"hide"}).catch(()=>{});
      }
      document.addEventListener("click",enter,true);
    }
  }
  $("midway").before(header);
  if (cabinet) {
    const mark=document.createElement("span");
    mark.className="cabinet-offline";
    mark.textContent="* Offline";
    mark.title="Offline cached copy — syncs when online";
    header.append(mark);
  }
  function switchView(open) {
    if (locked || restoring) return;
    cancelHold();
    // Never suspend another player's turn. A local pause must be resumed
    // deliberately, just like the normal pause key, including in the log.
    if (open && !pair?.live && !paused && !$("pause").hidden) $("pause").click();
    document.body.dataset.cabinet=open ? "tools" : "play";
    tools.setAttribute("aria-expanded",String(open));
    tools.textContent=open ? "Back to game" : "Options";
    // Back capture: while Options is open, the first Back press closes it
    // (shell forwards id-cabinet-back) instead of exiting the cabinet. The
    // shell caps consecutive captures, so Back always regains control.
    if (inSuper) {
      window.parent.postMessage(
        { type: open ? "id-cabinet-back-arm" : "id-cabinet-back-disarm" },
        location.origin,
      );
    }
    window.scrollTo(0,0);
    if (open) tools.focus({preventScroll:true});
    else {
      paint(true);
      surface.focus({preventScroll:true});
    }
  }
  tools.onclick=()=>switchView(document.body.dataset.cabinet==="play");
  if (inSuper) {
    window.addEventListener("message",event=>{
      if (event.origin!==location.origin || event.source!==window.parent) return;
      if (event.data?.type==="id-cabinet-options") {
        switchView(document.body.dataset.cabinet==="play");
      } else if (event.data?.type==="id-cabinet-back") {
        // Captured Back: close our own back-able state (Options) only.
        if (document.body.dataset.cabinet==="tools") switchView(false);
      }
    });
  }
  document.addEventListener("keydown",event=>{
    if (event.key!=="Escape" || event.isComposing || event.defaultPrevented ||
        document.body.dataset.cabinet!=="tools" || document.querySelector("dialog[open]")) return;
    event.preventDefault();
    switchView(false);
  },true);
}

async function start() {
  if (!edition && document.body.dataset.privateSaves==="device" && window===window.top && !hasOverride(new URL(location.href).searchParams)) {
    await import(new URL("/try/store/device-id.mjs",location.href).href).then(m=>m.openDeviceSession()).catch(()=>false);
  }
  if (id==="garden" && !edition) {
    const main=document.querySelector("main");
    await mountGarden(main);
    if(!immersive && !hasOverride(new URL(location.href).searchParams)) identity(main,id);
    playerPresence = startPlayerPresence({ appId: id, edition, hasOverride: hasOverride(presentation) });
    return;
  }
  if (id==="midway" && !edition) {
    document.title="Midway · Game library";
    document.body.classList.add("arcade-library");
    const main=document.querySelector("main");
    main.classList.add("game-gallery");
    await gallery(main,{choose:key=>navigatePlayer(appLink(key)),download:true});
    identity(main.querySelector(".shelf-top"),id);
    document.body.dataset.state="library";
    return;
  }
  if (!knownId(id)) throw new Error("Choose an app in Launchpad.");
  if (edition) {
    catalog = edition.catalog;
    window.addEventListener("hashchange",()=>location.reload());
  } else {
    const response = await fetch("./catalog.json", { cache: "no-cache" });
    if (!response.ok) throw new Error("Could not read the bundled catalog.");
    catalog = (await response.json()).filter(entry=>knownId(entry.id));
  }
  meta = catalog.find(entry=>entry.id === id);
  if (!meta) throw new Error("Unknown app.");
  const directGame=(window===window.top || storePlayer()) && !hasOverride(presentation) &&
    !presentation.has("cabinet") && !presentation.has("replay") && !location.hash.startsWith("#peer=") &&
    (document.body.hasAttribute("data-launchpad") || /IDLaunchpadAndroid\//.test(navigator.userAgent)) &&
    (playable || boardGames.has(id) || meta.category==="game") &&
    !["irc","forums","launchpad"].includes(id) && !isNonGameUtility;
  if (directGame) {
    immersive=true;
    document.body.dataset.directGame=window===window.top ? "page" : "store";
    document.body.dataset.cabinet="play";
  }
  if ($("command")) {
    $("command").setAttribute("autocapitalize", "off");
    $("command").setAttribute("autocorrect", "off");
    $("command").setAttribute("spellcheck", "false");
    $("command").spellcheck = false;
  }
  if (isDedicatedUtility) document.body.dataset.utility = "1";
  if (isNonGameUtility) document.body.dataset.nonGameUtility = "1";
  if (id === "driftline") document.body.dataset.ownHeader = "1";
  document.title = $("title").textContent = meta.title;
  if (!edition && $("title")?.parentElement && !document.getElementById("app-page-link")) {
    const appPageLink = document.createElement("a");
    appPageLink.id = "app-page-link";
    appPageLink.className = "app-page-link";
    appPageLink.href = `/try/store/?id=${encodeURIComponent(id)}`;
    appPageLink.textContent = "App page";
    appPageLink.title = "View platforms, capabilities, comments, and leaderboards";
    $("title").after(appPageLink);
  }
  applyLayoutPrefs(loadLayoutPrefs());
  recordPlayerActivity(id, `${id}:open`, `Opened ${meta.title || id}`);
  checklistLocalization = id === "checklist"
    ? await loadChecklistLocalization({appVersion:meta.version}) : null;
  // Abyss stores its run ledger in the snapshot. The hosted progress
  // service packs each revision as a private graph under the active ID.
  const privateLedger=id==="abyss-ledger" && !edition && document.body.hasAttribute("data-private-saves");
  const unsupported = (meta.permissions || []).filter(cap=>!localCaps.has(cap.split(":")[0]) &&
    !(privateLedger && (cap==="graph" || cap==="graph.read")));
  const unsupportedLabels = [...new Set(unsupported.map(capName))];
  const notes = unsupportedLabels.length ? "This local session can't reach "+formatList(unsupportedLabels)+
    " — the app still works with what's saved in this browser" : "";
  $("capabilities").textContent = (meta.platforms || []).join(" · ");
  const seedQuery = new URL(location.href).searchParams.get("seed");
  const challenge = (game || boardGames.has(id) || id==="asteroids") && !edition &&
    /^\d{1,16}$/.test(seedQuery ?? "") ? seedQuery : null;
  const replay=id==="pacifism" && !edition ? pacifismReplay(new URL(location.href)) : undefined;
  const seed = replay?.seed ?? (challenge && /^\d{1,16}$/.test(challenge) ? BigInt(challenge) : BigInt(Date.now()));
  const url = "./apps/"+id+"-web.wasm";
  // Keep the bytes for an isolated candidate when reopening a save.
  let bytes, hostedDigest;
  if (edition) {
    const encoded = Uint8Array.from(atob(edition.wasm[id]),c=>c.charCodeAt(0));
    // Decode only the selected guest. Hashing and save/replay pins use the
    // original Wasm bytes, exactly as they do in the hosted player.
    if (edition.compression === "gzip") {
      const stream = new Blob([encoded]).stream().pipeThrough(new DecompressionStream("gzip"));
      bytes = new Uint8Array(await new Response(stream).arrayBuffer());
    } else {
      bytes = encoded;
    }
  } else {
    // A mutable path can still serve the prior build during rollout.
    // Retry once, keeping the original catalog decision fixed.
    const pinned = Object.hasOwn(meta, "wasmSha256");
    if (pinned && (typeof meta.wasmSha256 !== "string" || !/^[a-f0-9]{64}$/.test(meta.wasmSha256)))
      throw new Error("The app catalog has an invalid build identifier.");
    for (const cache of ["no-cache", "reload"]) {
      const response = await fetch(url, { cache });
      if (!response.ok) throw new Error("Could not load the app.");
      bytes = await response.arrayBuffer();
      hostedDigest = await computeWasmSha256(bytes);
      if (!pinned || hostedDigest === meta.wasmSha256) break;
      if (!hostedDigest) throw new Error("This browser cannot verify the app build.");
      if (cache === "reload") throw new Error("The app does not match the catalog. Try again after the update.");
    }
  }
  if (!edition && !document.querySelector('link[href="./replay.css"]')) {
    const link = document.createElement("link");
    link.rel = "stylesheet";
    link.href = "./replay.css";
    document.head.append(link);
  }
  const instantiate = (customSeed = seed) => WebWasmApp.instantiate(bytes, customSeed);
  currentWasmBytes = bytes;
  currentSeed = BigInt.asUintN(64, seed);
  currentBuildSha256 = (edition ? await computeWasmSha256(bytes) : hostedDigest) ?? "unpinned";
  app = instrumentApp(await instantiate(seed));
  await chooseStorage();
  if (id==="pacifism") {
    arena=installPacifism({
      current:()=>app.records(),cancel:()=>cancelHold(),replay,
      canLink:!edition && document.body.hasAttribute("data-launchpad") &&
        !hasOverride(new URL(location.href).searchParams),
      suspend(on) {
        if (locked) return;
        cancelHold();
        browsing=on;
        syncClocks();
        if (!on) surface.focus({preventScroll:true});
      },
      play:newPacifismRun,
      redraw() {
        if (!locked && !restoring && document.body.dataset.state==="ready") paint(true);
      },
    });
    app.update(1,arena.initial);
  }
  if (id==="checklist") checklistFactory = instantiate;
  if (id==="notebook") {
    notebook = notebookEditor(surface,{
      scope:notebookScope,
      changed:()=>activity?.save(),
      onOpen:()=>progress?.manual(),
      current:()=>app, instantiate,
      showDraft() { $("records").textContent=JSON.stringify({status:"Draft · Run all for results."}); },
      replace(candidate) {
        if (replayActive) throw new Error("Exit Replay Mode before replacing the notebook.");
        $("records").textContent=candidate.recordsRaw();
        const prevSession = runSession;
        app=instrumentApp(candidate);
        archiveDetachedSession(prevSession, "notebook_replace");
        runSession = null;
        runBootstrap = [];
        startFreshRunSession({
          seed: currentSeed,
          paused,
          bootstrap: [],
          payload: { restoredFromSnapshot: true, notebookReplace: true },
        });
        activity?.save();
        progress?.changed();
      },
    });
    notebookNodes = [...surface.childNodes];
  }
  if (boardGames.has(id)) {
    document.body.dataset.table=id;
    $("board-style").onclick=()=>{
      guided=!guided;
      paint(true);
      surface.focus({preventScroll:true});
    };
    table=createTable({
      id,surface,current:()=>app,instantiate,send:input,player:()=>player,repaint:()=>{ paint(true); activity?.save(); },
      restart:()=>($("restart").onclick ? $("restart").onclick() : location.reload()),
      selectPlayer(number) {
        $("seat").value=String(number);
        $("seat").onchange();
      },
    });
  }
  if (!game && !cabinet) {
    if (!portable.has(id)) localProgress(instantiate, boardGames.has(id)?challenge:null);
    else installSaves(meta,{
      storage:manualStorage, saved:()=>progress?.checkpoint(),
      current:()=>app, instantiate,
      replace(candidate) {
        if (replayActive) throw Error("Exit replay before loading a save.");
        const previous = app;
        const prevSession = runSession;
        app = instrumentApp(candidate);
        try { paint(); }
        catch (error) { app = previous; paint(true); throw error; }
        archiveDetachedSession(prevSession, "save_import");
        runSession = null;
        runBootstrap = [];
        startFreshRunSession({
          seed: currentSeed,
          paused,
          bootstrap: [],
          payload: { restoredSaveFile: true, restoredFromSnapshot: true },
        });
        $("command").value = "";
        activity?.save();
        progress?.manual();
      },
    });
  }
  if (id === "chip8") {
    for (const event of commands(id,"sample")) app.update(player,event);
    $("keys").className = "keypad chip8-debugger";
  }
  if (id === "launchpad") {
    for (const item of catalog) app.update(1,"add\t"+item.id+"\t"+item.title.replace(/[\t\n\r]/g," "));
  }
  $("restart").textContent = playable ? "Restart" : "Start over";
  $("restart").disabled = false;
  $("restart").onclick = async ()=>{
    if (replayActive || pair?.restart() || notebook?.busy() || restoring) return;
    if (playable && !arena && !portable.has(id) && !trail?.recording) {
      cancelHold();
      restoring = true;
      syncClocks();
      try {
        const prevRunId = runSession?.runId;
        if (progress && !await progress.preserveBeforeNewRun(!awaitingStart)) {
          if (!locked) $("status").textContent = "Could not keep the current run. Your game is unchanged.";
          return;
        }
        if (activity && !await activity.forget()) {
          if (!locked) $("status").textContent = "Another tab changed this save. Your game is unchanged.";
          return;
        }
        await finishAndArchiveRun("restart");
        runSession = null;
        runBootstrap = [];
        const nextSeed = challenge && /^\d{1,16}$/.test(challenge) ? BigInt(challenge) : BigInt(Date.now());
        currentSeed = BigInt.asUintN(64, nextSeed);
        const fresh = instrumentApp(await instantiate(nextSeed));
        motion?.reset();
        table?.restoreMode("shared");
        app = fresh;
        seated.clear();
        join();
        const freshIntervals = parseTickIntervals(app.wants());
        awaitingStart = paused = Boolean(classic && (immersive || id !== "asteroids") && freshIntervals.length > 0);
        startFreshRunSession({
          seed: currentSeed,
          paused,
          bootstrap: runBootstrap,
          payload: prevRunId ? { restartedFromRunId: prevRunId } : undefined,
        });
        runBootstrap = [];
        if (!challenge && !$("deal").hidden && $("deal-url").value) {
          const link = new URL($("deal-url").value);
          link.searchParams.set("seed", String(currentSeed));
          $("deal-url").value = link.href;
          $("deal-copy").textContent = "Copy link";
        }
        commitFreshRun();
        surface.focus({ preventScroll: true });
      } finally {
        restoring = false;
        syncClocks();
      }
      return;
    }
    if (!activity || activity.reset()) {
      await finishAndArchiveRun("reset", { keepalive: true });
      await progress?.forget();
      notebook?.discard();
      trail?.restart();
      location.reload();
    }
  };
  if (wantsPlayers(app.wants())) {
    $("seats").hidden = false;
    for (let i=1;i<=seatLimit;i++) $("seat").add(new Option("P"+i,i));
    join();
  }
  if(playable) {
    profile=identity($("player-card"),id);
    document.body.dataset.midway = id;
    if (game) watchControllers(surface, id, key => {
      if (!playControlsHidden(document.body)) input(key);
    });
    if (game || (id==="pacifism" || hasSoloBoard(id)) && !replay) {
      scorebook=mountScorebook({
        id, game:game ?? classic ?? {name:"Pacifism"}, host:$("scorebook"), redraw:()=>{ paint(true); activity?.save(); },
        services:createAppServices({
          canonicalRunJson:liveSessionApi.canonicalRunJson,
          id, hosted:!edition && document.body.dataset.league==="1" && !replay,
          params:new URL(location.href).searchParams, request:globalThis.fetch.bind(globalThis),
          active:()=>!locked && !pair?.live && !replayActive,
        }),
        eligible:()=>eligibleRun(runSession,restoredSessions.has(runSession)),
        restartForWitness:async()=>{
          if (locked || restoring || pair?.live || replayActive || trail?.recording || $("restart").disabled) return;
          const previous=runSession;
          await $("restart").onclick();
          if (previous!==runSession && !locked && !restoring && !pair?.live && !replayActive) return runSession;
        },
        exportRun:()=>runSession?.exportBundle(),
        listStoredRuns:async ()=>runStore?.listRuns({appId:id}) ?? [],
        ...(!game ? {storage:()=>globalThis.idSaveStorage ?? manualStorage()} : {}),
      });
    }
    gameShelf(instantiate);
    if (game?.family) {
      document.body.dataset.family=game.family;
      $("keys").classList.add("club-keys");
      $("keys").style.setProperty("--key-count",String(game.keys.length>5 ? Math.ceil(game.keys.length/2) : game.keys.length));
    }
    if (["cards","dice","casino"].includes(game?.family) && !edition) {
      // Share only the initial deal. Never forward saves, local state,
      // room parameters, peer addresses or other query strings.
      const replay=new URL(location.pathname,location.origin);
      replay.searchParams.set("app",id);
      replay.searchParams.set("seed",String(seed));
      $("deal-url").value=replay.href;
      $("deal").hidden=false;
      $("deal-url").onclick=e=>e.target.select();
      $("deal-copy").onclick=async()=>{
        $("deal-url").select();
        try {
          await navigator.clipboard.writeText($("deal-url").value);
          $("deal-copy").textContent="Copied";
        } catch {
          $("deal-url").focus();
          $("deal-url").select();
          $("deal-copy").textContent="Select link";
        }
      };
      $("redeal").onclick=async()=>{
        if (replayActive) return;
        if (!challenge && activity && !activity.reset()) return;
        if (!challenge) await progress?.forget();
        trail?.restart();
        const fresh=new URL(location.href);
        fresh.searchParams.delete("seed");
        navigatePlayer(fresh.href);
      };
    }
  }
  // Shared starting links open a fresh isolated run. Never autosave over
  // the player’s normal ongoing game, or resume it instead of these inputs.
  if (!replay && !cabinet) await enableRecovery(instantiate,challenge && /^\d{1,16}$/.test(challenge) ? challenge : null);
  toolForm = createToolForm(id, async list=>{
    if (replayActive) return;
    const previousToolCommand=lastToolCommand;
    if (toolRestoreApps.has(id) && list.length === 1) lastToolCommand=list[0];
    if (pad || list.length === 1) list.forEach(typed);
    else sendCommands(list);
    if (toolRestoreApps.has(id) && list.length === 1) {
      let failed = false;
      try { failed = app.records()?.ok === false; } catch { failed = true; }
      if (failed) lastToolCommand=previousToolCommand;
      await activity?.save();
    }
  }, {
    fetchHints: () => {
      void refreshRemoteAutoHints();
      return collectLocalAutoHints();
    },
    useGraphClient: true,
    initialCommand: (() => {
      if (toolRestoreApps.has(id) && lastToolCommand) return lastToolCommand;
      if (lastCalculation) return lastCalculation;
      try {
        const snapshot=app.snapshot();
        const submitted = submittedFormCommand(id, snapshot);
        if (submitted) return submitted;
        // Only the applied network from the guest's v1 header belongs in
        // the form. Keep peer and endpoint commands out of activity metadata.
        if (id==="wireguard-planner") {
          return /^wireguard-planner 1\n(subnet (?:\d{1,3}\.){3}\d{1,3}\/\d{1,2})\n/.exec(snapshot)?.[1] ?? "";
        }
        const value=JSON.parse(snapshot);
        if (id==="ohms-led-divider") return legacyLedFormCommand(value);
        return value?.app_id===id && typeof value.command==="string" ? value.command : "";
      } catch {
        try { return toolRestoreApps.has(id) ? app.snapshot() : ""; }
        catch { return ""; }
      }
    })(),
  });
  if (toolForm && id !== "mini-crossword") surface.before(toolForm);
  if((immersive && playable || classic && id!=="asteroids") && !paused && parseTickIntervals(app.wants()).length) awaitingStart=paused=true;
  if ($("graphics")) {
    $("graphics").onclick = ()=>{
      if (illustrated && !dosMode) {
        illustrated = false;
        dosMode = true;
        $("graphics").textContent = "DOS";
        $("graphics").title = "Switch to plain text board";
      } else if (dosMode) {
        dosMode = false;
        illustrated = false;
        $("graphics").textContent = "Art";
        $("graphics").title = "Show illustrated board";
      } else {
        illustrated = true;
        dosMode = false;
        $("graphics").textContent = "Text";
        $("graphics").title = "Switch to DOS view";
      }
      const kind = paint();
      if (classic && !pad && !Object.hasOwn(buttons, id) && !table && !touch) controls(kind);
      surface.focus({preventScroll:true});
    };
  }
  const studio = createRhythmStudio(id, { send: input, audioPrefs: () => playerAudio?.getPrefs() });
  rhythmView = studio.supported ? studio : null;
  touch = createTouch(id, { send: sendCommands, active: ()=>!replayActive && !browsing && !restoring && !paused });
  gridCanvas = (!classic && !table && !rhythmView && !touch && id !== "loomdeep" && id !== "cloud-cobbler")
    ? createGridCanvas(id, input)
    : null;
  if (id==="tunnel-digger" && !paused && parseTickIntervals(app.wants()).length) awaitingStart=paused=true;
  // Timer requests from the first render need a recorder too.
  startFreshRunSession({
    seed: currentSeed,
    paused,
    bootstrap: runBootstrap,
    payload: bootedFromSnapshot ? { restoredActivity: true, restoredFromSnapshot: true } : undefined,
  });
  runBootstrap = [];
  const kind = paint();
  controls(kind);
  if (id === "basalt-borough") {
    document.body.dataset.borough = "";
    boroughTools($("keys"),app.records());
  }
  if (id==="asteroids") {
    const flightReady=()=>!replayActive && !browsing && !restoring && !document.hidden &&
      document.body.dataset.state==="ready" && !playControlsHidden(document.body);
    pilot=installFlight({
      surface,pad:$("keys"),pause:$("pause"),vertical:verticalFlight,
      running:()=>flightReady() && !paused,
      begin:()=>{
        if (!flightReady()) return false;
        if (awaitingStart) $("pause").click();
        return !paused;
      },
      send:key=>{
        if (replayActive) return;
        if (key==="restart") paused=awaitingStart=false;
        input(key);
      },
    });
    pilot.report(app.records());
    cancelHold=pilot.cancel;
  }
  if (arena) {
    $("restart").textContent="New run";
    $("restart").onclick=()=>newPacifismRun(arena.newEvent());
  }
  if (immersive) cabinetTools();
  if (!replay) {
    installDeckLayout(id, () => { cancelHold(); cancelDeckHold(); });
    try {
      const savedDeckPos = localStorage.getItem(DECK_POSITION_KEY);
      if (savedDeckPos === "top" || savedDeckPos === "bottom") {
        saveLayoutPrefs({ controlDock: savedDeckPos });
      }
      const savedCustom = localStorage.getItem(`id-player-deck-layout:${id}`);
      if (savedCustom) {
        const parsedCustom = JSON.parse(savedCustom);
        if (parsedCustom && typeof parsedCustom === "object" && !Array.isArray(parsedCustom)) {
          setAppCustomButtons(id, parsedCustom);
        }
      }
    } catch {}
  }
  if (!immersive && playable && !arena) {
    const focus = $("focus-game");
    focus.hidden = false;
    focus.onclick = ()=>{
      cancelHold();
      const on = document.body.toggleAttribute("data-focus");
      focus.setAttribute("aria-pressed",String(on));
      focus.textContent = on ? "Exit focus" : "Focus";
      paint(true);
      window.scrollTo(0,0);
      surface.focus({preventScroll:true});
    };
  }
  if (recoveryOwner!==undefined || document.body.hasAttribute("data-private-saves") && id!=="launchpad") watchOwner();
  if (!replay) progress=progressHost(instantiate);
  let captionTimer;
  const captionEl = $("audio-caption");
  playerAudio = createPlayerAudio({
    id,
    family: playable?.family ?? (table ? "boards" : null),
    onCaption({ text }) {
      if (!captionEl) return;
      captionEl.textContent = text;
      captionEl.hidden = false;
      clearTimeout(captionTimer);
      captionTimer = setTimeout(() => { captionEl.hidden = true; }, 1600);
    },
  });
  try { playerAudio.onFrame(app.records(), { timer: true }); } catch {}
  const syncAudioButtons = prefs => {
    const toggle = $("audio-toggle"), settingsBtn = $("audio-settings");
    if (toggle) {
      const on = prefs.sfx || (Boolean(playerAudio.theme) && prefs.music);
      toggle.setAttribute("aria-pressed", String(on));
      toggle.textContent = on ? "Sound on" : "Muted";
      toggle.hidden = isNonGameUtility;
    }
    if (settingsBtn) settingsBtn.hidden = isNonGameUtility;
    if (!prefs.captions && captionEl) captionEl.hidden = true;
  };
  syncAudioButtons(playerAudio.getPrefs());
  playerAudio.onPrefs(syncAudioButtons);
  $("audio-toggle")?.addEventListener("click", () => playerAudio.toggleAudio());
  $("audio-settings")?.addEventListener("click", () => playerAudio.openSettings($("audio-settings")));
  $("status").textContent = playable
    ? [modeOf(id,playable),intervals.length || game?.caps?.includes("time.tick") ? "Live" : "Turn-based",
       (playable.family==="casino" || id==="craps") ? "Fictional chips only" : "",
       replay ? "Starting link · Save manually" : challenge && !$("deal").hidden && String(seed)===challenge ? "Fixed deal" : "",notes].filter(Boolean).join(" · ")
    : notebook ? "Notes and calculations · Runs Roclet locally, without a Python kernel." : notes;
  if (cabinet) $("status").textContent="* Offline · Cached copy · "+$("status").textContent;
  const cache = createLocalRunStore({
    ownerId: () => locked ? null : recoveryOwner || "local",
    // The original device ID uses local recovery slots. Backups use its
    // account ID. Directed and unverified sessions own neither namespace.
    activityScope: scope.split(".")[0],
    guestProgress: recoveryOwner === null,
  });
  runStore = {
    ...cache,
    async putRun(record) {
      const result = await cache.putRun(record).catch(() => ({ stored: false }));
      if (!locked && (!result.stored || result.evictedUnsyncedCount || cache.volatile)) {
        const warning = !result.stored ? "Could not save this replay. Check local storage before leaving." :
          cache.volatile ? "Replay storage unavailable. Runs in this tab may be lost when you leave." :
          "Storage full. An older unsynced replay was removed.";
        const status = $("cache-status");
        if (status) status.textContent = warning;
        emitSyncState("error", { label: warning });
      }
      return result;
    },
  };
  runSync = createRunSyncClient({
    enabled: () => isRunHosted(),
    canUpload: () => activeRunConsent().privateArchive,
    ownerId: () => verifiedRunSyncOwner(),
    requireOwner: true,
    scoreGame: appId => appId === "pacifism" || hasSoloBoard(appId),
  });
  replayPanel = mountReplayPanel({
    doc: document,
    controlsRoot: $("controls"),
    surface,
    bannerParent: surface.parentElement,
    appId: id,
    title: meta.title,
    deps: { ...runtimeApi, ...rendererApi, ...liveSessionApi },
    runStore,
    syncClient: runSync,
    historyOwner: verifiedRunSyncOwner,
    consentPrefix: manualPrefix,
    defaultPrivate: automaticGameArchive(),
    hosted: isRunHosted(),
    canSync: () => isRunHosted() && Boolean(verifiedRunSyncOwner()),
    getActiveBundle: () => runSession?.exportBundle() ?? null,
    getCreateGuest: (header) => (currentWasmBytes && header?.appId === id ? (s) => WebWasmApp.instantiate(currentWasmBytes, s) : null),
    getWasmBytes: (header) => header?.appId === id ? currentWasmBytes : null,
    getExpectedBuildSha256: (header) => (header?.appId === id ? currentBuildSha256 : null),
    onBeforeClearCache: () => activity?.prepareClearCache?.(),
    onAfterClearCache: ({ activityCleared }) => activity?.clearCacheSync?.(activityCleared),
    onReplayModeChange(active) {
      replayActive = active;
      if (immersive) {
        // Options hides the surface, while play hides the replay panel.
        // Give the viewer both and keep live input off the screen.
        document.body.dataset.cabinet = active ? "replay" :
          $("cabinet-tools").getAttribute("aria-expanded") === "true" ? "tools" : "play";
        if (active) $("replay-panel").open = true;
        window.scrollTo(0, 0);
        (active ? surface : $("cabinet-tools")).focus({ preventScroll: true });
      }
      cancelHold();
      syncClocks();
      if (!active && app && !locked && document.body.dataset.state === "ready") {
        paint(true);
        deliverGraph();
        const pendingAlarms = [...deferredAlarms];
        deferredAlarms.clear();
        for (const alarmId of pendingAlarms) {
          if (deadlines.has(alarmId)) schedule(alarmId, deadlines.get(alarmId));
        }
      }
    },
    onRenderReplayView(state) {
      if (!replayActive || !state.view) return;
      renderSurface(surface, parseView(state.view), { preserveFormState: false });
    },
  });
  if (immersive && !isNonGameUtility) {
    // Same-origin Super cabinets can request a bounded summary, never the
    // participant list or raw inputs. Re-check identity after async reads.
    const current=()=>locked || restoring || pair?.live ? null : recoveryOwner || "local";
    window.idCabinetHistory={
      review:scorebook && !edition ? (appId,owner)=>{
        if (appId!==id || !owner || owner!==current() || replayActive) return false;
        if (document.body.dataset.cabinet==="play") $("cabinet-tools")?.click();
        return scorebook.openStandings();
      } : null,
      async recent(appId,owner) {
        if (appId!==id || !owner || owner!==current()) return [];
        const list=await runStore.listRuns({appId:id,limit:100});
        if (owner!==current()) return [];
        return list.map(row=>cabinetHistoryRow(row,id,owner)).filter(Boolean);
      },
      async watch(appId,owner,runId) {
        if (appId!==id || !owner || owner!==current()) return false;
        const record=await runStore.getRun(runId);
        if (owner!==current() || !cabinetHistoryRow(record,id,owner)?.replayable) return false;
        const bundle = localReplayBundle(record, liveSessionApi);
        replayPanel.details.open=true;
        await replayPanel.openBundle(bundle);
        return replayPanel.isReplaying();
      },
    };
    window.dispatchEvent(new Event("id-cabinet-ready"));
  }
  if (isNonGameUtility && $("replay-panel")) $("replay-panel").hidden = true;
  void replayPanel?.refreshCacheMeter?.().then(m => {
    const statusEl = $("cache-status");
    if (!statusEl || statusEl.textContent !== "Checking local storage…") return;
    const summaryText = document.querySelector("#cache-panel > summary")?.textContent || "";
    const size = summaryText.split("·")[1]?.trim() || ((m?.totalCacheBytes ?? 0) + " B");
    statusEl.textContent = (m?.totalCacheBytes ?? 0) > 0
      ? `Ready · ${size} in local cache.`
      : "Ready · Local cache is empty.";
  }).catch(() => {
    const statusEl = $("cache-status");
    if (statusEl && statusEl.textContent === "Checking local storage…") {
      statusEl.textContent = "Local storage status unavailable.";
    }
  });
  const replayParam = !edition ? new URL(location.href).searchParams.get("replay") : null;
  if (replayParam && /^[a-zA-Z0-9_-]{8,128}$/.test(replayParam)) {
    void (async () => {
      try {
        const local = await runStore.getRun(replayParam);
        if (local) return await replayPanel.openBundle(localReplayBundle(local, liveSessionApi));
        if (isRunHosted()) {
          const remote = await runSync.fetchRun(replayParam);
          await replayPanel.openBundle(remote);
        }
      } catch {}
    })();
  }
  const safeExternalUrl = (value) => {
    if (typeof value !== "string") return null;
    const s = value.trim();
    if (!s || /[\u0000-\u001f\u007f\\\s"'<>]/.test(s)) return null;
    try {
      const parsed = new URL(s);
      if ((parsed.protocol !== "https:" && parsed.protocol !== "http:") || parsed.username || parsed.password) {
        return null;
      }
      return s;
    } catch {
      return null;
    }
  };
  const appLicense = meta.license || "MIT OR Apache-2.0";
  const appAuthor = meta.author || "developing.today LLC & contributors";
  const appCopyright = meta.copyright || "Copyright developing.today LLC & contributors to the project.";
  const appTrueSourceUrl = safeExternalUrl(meta.upstreamSourceUrl) || safeExternalUrl(meta.sourceUrl);
  const appVendorUrl = safeExternalUrl(meta.vendorUrl);
  const appSourceSection = $("app-source-license");
  if (appSourceSection) {
    appSourceSection.replaceChildren();
    const h = document.createElement("h3");
    h.textContent = "License & Source Code";
    appSourceSection.appendChild(h);
    const licP = document.createElement("p");
    licP.textContent = `License: ${appLicense}${meta.licenseSource === "repo-default" ? " (repo default)" : ""} · Author: ${appAuthor}`;
    appSourceSection.appendChild(licP);
    const copyP = document.createElement("p");
    copyP.textContent = appCopyright;
    appSourceSection.appendChild(copyP);
    if (appTrueSourceUrl || appVendorUrl) {
      const linksDiv = document.createElement("div");
      linksDiv.className = "source-links";
      linksDiv.setAttribute("data-source-links", "");
      if (appTrueSourceUrl) {
        const row = document.createElement("p");
        row.setAttribute("data-link-role", "true-source");
        row.appendChild(document.createTextNode("True Source: "));
        const a = document.createElement("a");
        a.href = appTrueSourceUrl;
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        a.setAttribute("data-notice-link", "true-source");
        a.textContent = appTrueSourceUrl;
        row.appendChild(a);
        linksDiv.appendChild(row);
      }
      if (appVendorUrl) {
        const row = document.createElement("p");
        row.setAttribute("data-link-role", "vendor-mirror");
        row.appendChild(document.createTextNode("Vendor Mirror: "));
        const a = document.createElement("a");
        a.href = appVendorUrl;
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        a.setAttribute("data-notice-link", "vendor-mirror");
        a.textContent = appVendorUrl;
        row.appendChild(a);
        linksDiv.appendChild(row);
      }
      appSourceSection.appendChild(linksDiv);
    }
    appSourceSection.hidden = false;
  }
  const hideNoticeCb = $("hide-first-load-notice");
  const syncHideNoticeCb = () => {
    if (hideNoticeCb) hideNoticeCb.checked = isFirstLoadNoticeHidden();
  };
  if (hideNoticeCb) {
    syncHideNoticeCb();
    hideNoticeCb.addEventListener("change", () => setFirstLoadNoticeHidden(hideNoticeCb.checked));
    const noticesDetails = $("third-party-notices");
    noticesDetails?.addEventListener("toggle", () => {
      if (noticesDetails.open) syncHideNoticeCb();
    });
  }
  const appNoticeEntry = {
    id,
    title: meta.title || id,
    license: appLicense,
    author: appAuthor,
    copyright: appCopyright,
    sourceUrl: meta.sourceUrl,
    upstreamSourceUrl: meta.upstreamSourceUrl,
    upstreamRevision: meta.upstreamRevision,
    sourceCommit: meta.sourceCommit,
    vendorUrl: meta.vendorUrl,
    vendorRevision: meta.vendorRevision,
    licenseSource: meta.licenseSource,
  };
  const noticesMount = $("third-party-notices-mount");
  if (noticesMount) {
    noticesMount.replaceChildren(
      renderNoticesDom(buildRegistryFallbackNotices(), document, { appNotice: appNoticeEntry }),
    );
    void loadNotices("/try/platforms/notices/")
      .then((entries) => {
        if (noticesMount.isConnected) {
          noticesMount.replaceChildren(
            renderNoticesDom(entries, document, { appNotice: appNoticeEntry }),
          );
        }
      })
      .catch(() => {});
  }
  document.body.dataset.state = "ready";
  if (!presentation.has("cabinet")) {
    showWebNoticeToast({
      container: document.body,
      title: meta.title || id,
      license: appLicense,
      licenseUrl: meta.licenseUrl || undefined,
      author: appAuthor,
      copyright: appCopyright,
      sourceUrl: appTrueSourceUrl || undefined,
      vendorUrl: appVendorUrl || undefined,
      onHideChange: () => syncHideNoticeCb(),
      onOpenNotices: () => {
        if (document.body.dataset.cabinet === "play") {
          document.querySelector("header button[aria-expanded]")?.click();
        }
        const details = $("third-party-notices");
        if (details) {
          details.open = true;
          details.scrollIntoView?.({ block: "nearest" });
        }
      },
    });
  }
  playerPresence = startPlayerPresence({ appId: id, edition, hasOverride: hasOverride(presentation) });
  if (isRunHosted() && (playable || boardGames.has(id) || meta.category==="game")) {
    void flushQueuedRuns();
    // Keep ongoing games backed up before a WebView is evicted. The
    // existing owner, consent and sequence checks also cover this timer.
    setInterval(()=>{
      if (!document.hidden && !locked && !replayActive && !pair?.live && !restoring) {
        if (runSession) {
          if (runSession.lifecycle !== "ended") void persistLocalRun(false);
          void flushRunToServer();
        }
        void flushQueuedRuns();
      }
    },30000);
  }
  if (playable) {
    trail=mountTrail({
      id,after:$("hint"),illustrate:atlas,
      // Device profiles also have a real owner. Do not share the legacy
      // "local" handoff with other IDs or place replays in private backups.
      scope:recoveryOwner ? recoveryOwner+"/"+scope : scope,
      device:recoveryOwner && !edition && !replay ? {
        account:recoveryOwner,version:meta.version,bytes,
        async verify(){
          const current=await progressOwner(true);
          if(current!==undefined && current!==recoveryOwner)lockSession();
          return current;
        },
      }:null,
      source:()=>({app,seat:player,paused:paused || browsing || restoring || replayActive || document.hidden,awaitingStart,
        available:!replayActive && !locked && !pair?.live && document.body.dataset.state==="ready"}),
      suspend(on) {
        cancelHold();
        browsing=on;
        if (locked) return;
        syncClocks();
        if (!on) surface.focus({preventScroll:true});
      },
    });
  }
  if (playable && !edition) {
    pair=installPair({id,game,version:meta.version,name:()=>profile.name(),instantiate,paint,
      busy:()=>restoring,canJoin:!hasOverride(new URL(location.href).searchParams),
      swap(next,seat){
        trail?.paired(true);
        activity?.flush();
        $("recovery").hidden=true;
        $("activity").hidden=true;
        $("autosave").hidden=true;
        progress?.flush();
        table?.cancel();
        cancelHold();motion.reset();
        const previous={app,player,paused,awaitingStart};
        // Keep the solo scorebook and its turn label with the parked game.
        const panels=[$("scorebook"),document.querySelector(".score-turn")].filter(el=>el && !el.hidden);
        for (const panel of panels) panel.hidden=true;
        app=next;player=seat;paused=awaitingStart=false;
        return ()=>{
          cancelHold();motion.reset();
          ({app,player,paused,awaitingStart}=previous);
          trail?.paired(false);
          $("recovery").hidden=false;
          $("activity").hidden=false;
          $("autosave").hidden=!progress;
          for (const panel of panels) panel.hidden=false;
        };
      }});
  }
  if (!document.querySelector("[data-public-room][data-primary]")) surface.focus({preventScroll:true});
}
$("seat").onchange = () => {
  if (replayActive) { $("seat").value = String(player); return; }
  update(()=>{cancelHold(); player = Number($("seat").value);join();},false,false,"seat");
};
$("leave").onclick = () => {
  if (replayActive) return;
  update(()=>{cancelHold(); if (seated.delete(player)) presence("left");},false,false,"seat");
};
// Send one typed command, whether from the command box or a tool's form.
function typed(text) {
  if (id === "hex-tactics" || id === "cart-runner") {
    // These forms accept guest commands, not just Midway key aliases.
    // Keep coordinates and the Cart Runner's bracketed labels intact.
    if (text.trim()) sendCommands([text]);
  } else if (id === "issue-board" && /^create\s+\S/i.test(text)) {
    const issues = app.records().issues;
    const next = issues.reduce((n,issue)=>Math.max(n,Number(issue.id)||0),0)+1;
    input(JSON.stringify({kind:"Create",id:next,title:text.replace(/^create\s+/i,"")}));
  } else input(text);
}
$("line").onsubmit = e=>{
  e.preventDefault();
  if (replayActive) return;
  typed($("command").value);
  $("command").select();
};
if ($("command")) {
  attachAutoHints($("command"), {
    fetchHints: () => {
      void refreshRemoteAutoHints();
      return collectLocalAutoHints();
    },
  });
}

$("pause").onclick = () => {
  if (replayActive) return;
  cancelHold();
  awaitingStart=false;
  paused = !paused;
  if (runSession && runSession.lifecycle !== "ended" && !pair?.live) {
    if (paused && runSession.lifecycle === "playing") runSession.pause({ seat: player });
    else if (!paused && runSession.lifecycle === "paused") runSession.resume({ seat: player });
    void persistLocalRun(false);
  }
  syncClocks();
  activity?.flush();
  if (pilot || classic) surface.focus({preventScroll:true});
};
$("step").onclick = () => {
  if (replayActive) return;
  paused = true;
  awaitingStart = false;
  intervals.forEach((ms) => tick(ms, "next_tick"));
};
if (["river-crossing","tunnel-digger","chomper-maze"].includes(id)) {
  document.addEventListener("keydown",e=>{
    if (e.target!==document.body || e.defaultPrevented || e.isComposing || e.ctrlKey || e.altKey || e.metaKey ||
        playControlsHidden(document.body) || document.querySelector("dialog[open]") ||
        !/^(Arrow(Left|Right|Up|Down)|[wasdvp. ]|Enter)$/i.test(e.key)) return;
    e.preventDefault();
    input(e.key);
  });
}
surface.onkeydown = e=>{
  if (replayActive || pilot || e.defaultPrevented || playControlsHidden(document.body)) return;
  if (e.target !== surface || e.isComposing || e.metaKey || e.ctrlKey || e.altKey || e.key === "Tab") return;
  if (id === "mini-crossword" && e.target === surface) return surface.querySelector(".mini-crossword")?.onkeydown(e);
  if (id==="abyss-ledger" && (e.key==="Escape" || e.key==="m")) {
    e.preventDefault();input("map");return;
  }
  // The shell focuses the surface on launch and after a move. Let the
  // interactive board receive the first key without a preliminary click.
  if (usesPuzzleDeck(id)) {
    const deck = surface.querySelector(".puzzle-deck");
    if (deck) {
      deck.onkeydown?.(e);
      return;
    }
  }
  if (id === "honey-run" && e.repeat && gameKey(e.key) === "h") return;
  if (id === "lantern-karts") {
    if (e.repeat && /^[rt]$/i.test(e.key)) return;
    const command = e.key === "Escape" ? "esc" : e.key === "?" ? "help"
      : e.key === "Enter" && app.view().includes("[next]") ? "next" : null;
    if (command) {
      e.preventDefault();
      if (!e.repeat) input(command);
      return;
    }
  }
  if (id === "crest-tricks" && e.repeat && gameKey(e.key) === "c") return;
  if (id === "crest-tricks" && e.key === "?") {
    e.preventDefault();
    input("help");
    return;
  }
  if (touch && illustrated && touch.key(e.key)) { e.preventDefault(); return; }
  // The vault interprets unstructured key input as a replacement note.
  if (notebook || id==="vault" || e.key==="Shift" || game && !gameKey(e.key)) return;
  const text = pad ? e.key : encode(e.key);
  if (text === null) return;
  e.preventDefault();
  input(text);
};
let resizeFrame;
window.addEventListener("resize",()=>{
  if (resizeFrame) return;
  resizeFrame = requestAnimationFrame(()=>{
    resizeFrame = null;
    if (!app || document.body.dataset.state !== "ready") return;
    try { paint(true); } catch (error) { fail(error); }
  });
});
document.addEventListener("visibilitychange",()=>{
  if (document.hidden) {
    activity?.flush();
    if (runSession && runSession.lifecycle !== "ended") void persistLocalRun(false);
    void flushRunToServer({ keepalive: true });
  }
  if (!locked && app && document.body.dataset.state === "ready") syncClocks();
});
window.addEventListener("pagehide",e=>{
  replayPanel?.clearHistory?.();
  activity?.flush();
  if (runSession && runSession.lifecycle !== "ended") void persistLocalRun(false);
  void flushRunToServer({ keepalive: true });
  if (!e.persisted) { playerAudio?.destroy(); table?.cancel(); clearTimers(); }
});
bindSessionFilters(document.body, document.querySelectorAll("#session-tabs button[data-session-tab]"), () => cancelHold());
bindSidebarToggle({
  sidebar: document.getElementById("player-room-sidebar"),
  closeButton: document.getElementById("player-sidebar-close"),
  reopenButton: document.getElementById("player-sidebar-reopen"),
  key: "player",
});
window.addEventListener("pagehide",()=>{ playerPresence?.stop(); });
start().catch(fail);
