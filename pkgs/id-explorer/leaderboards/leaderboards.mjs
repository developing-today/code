import {
  DEFAULT_ASPECT_PRESETS,
  DEFAULT_DIFFICULTY_LEVELS,
  DEFAULT_SCALE_PRESETS,
  aspectScaleBoardId,
  buildGlobalProjection,
  difficultyBoardId,
  formatMetricValue,
  parseBoardDimensions,
} from "../src/board-specs.mjs";

const SAFE_APP_RE = /^[a-z0-9][a-z0-9_-]{0,63}(?:\/[a-z0-9][a-z0-9_-]{0,63})?$/i;

export function parseLeaderboardRoute(search = "", hash = "") {
  const params = new URLSearchParams(String(search ?? "").replace(/^\?/, ""));
  const hashStr = String(hash ?? "").replace(/^#/, "");
  const hashParams = new URLSearchParams(hashStr.includes("=") ? hashStr : "");
  const rawApp = (params.get("app") || hashParams.get("app") || "").trim();
  const appId = SAFE_APP_RE.test(rawApp) ? rawApp : null;
  const modeRaw = (params.get("mode") || hashParams.get("mode") || "global").toLowerCase();
  const mode = modeRaw === "difficulty" || modeRaw === "aspect" ? modeRaw : "global";
  const difficulty = DEFAULT_DIFFICULTY_LEVELS.includes((params.get("difficulty") || "").toLowerCase())
    ? params.get("difficulty").toLowerCase()
    : "normal";
  const rawAspect = (params.get("aspect") || "").toLowerCase().replace(/:/g, "x");
  const aspect = DEFAULT_ASPECT_PRESETS.includes(rawAspect) ? rawAspect : "3x2";
  const rawScale = (params.get("scale") || "").toLowerCase();
  const scale = DEFAULT_SCALE_PRESETS.includes(rawScale) ? rawScale : "standard";
  const boardId =
    mode === "difficulty"
      ? difficultyBoardId(difficulty)
      : mode === "aspect"
        ? aspectScaleBoardId(aspect, scale)
        : "main";
  return { appId, mode, difficulty, aspect, scale, boardId };
}

export function buildLeaderboardLinks(appId = null) {
  const valid = typeof appId === "string" && SAFE_APP_RE.test(appId.trim()) ? appId.trim() : null;
  const encoded = valid ? encodeURIComponent(valid) : "";
  return {
    appUrl: valid ? `/try/store/#app=${encoded}` : "/try/store/",
    replaysUrl: valid ? `/try/player/replays/?app=${encoded}&overlay=1` : "/try/player/replays/",
    leaderboardUrl: valid ? `/try/leaderboards/#app=${encoded}` : "/try/leaderboards/",
    superUrl: "/try/super/",
  };
}

export function groupBoardsByDimension(boardIds = []) {
  const global = [];
  const difficulty = [];
  const aspectScale = [];
  const other = [];
  for (const id of Array.isArray(boardIds) ? boardIds : []) {
    if (typeof id !== "string" || !id) continue;
    const dims = parseBoardDimensions(id);
    if (id === "main") global.push(id);
    else if (dims.difficulty) difficulty.push({ id, difficulty: dims.difficulty });
    else if (dims.aspect && dims.scale) aspectScale.push({ id, aspect: dims.aspect, scale: dims.scale });
    else other.push(id);
  }
  return { global, difficulty, aspectScale, other };
}

export function filterLeaderboardApps(listings = [], query = "") {
  const needle = String(query ?? "").trim().toLowerCase();
  return (Array.isArray(listings) ? listings : []).filter((item) => {
    if (!item || typeof item !== "object" || item.hidden) return false;
    if (!needle) return true;
    const hay = `${item.id ?? ""} ${item.name ?? ""} ${item.title ?? ""} ${item.primaryGenre ?? ""} ${item.category ?? ""}`.toLowerCase();
    return hay.includes(needle);
  });
}

export function formatUsageSummary(item = {}) {
  const playMs = Number(item.playMs ?? 0);
  const playMinutes = Number.isFinite(item.playMinutes) ? item.playMinutes : Math.floor(Math.max(0, playMs) / 60_000);
  const playHours = Number(item.playHours ?? 0);
  const parts = [];
  if (playHours >= 0.1) parts.push(`${playHours}h played`);
  else if (playMinutes > 0) parts.push(`${playMinutes}m played`);
  else if (playMs > 0) parts.push("<1m played");
  const replays = Number(item.replays ?? 0);
  if (replays > 0) parts.push(`${replays} replay${replays === 1 ? "" : "s"}`);
  const opens = Number(item.opens ?? 0);
  if (opens > 0) parts.push(`${opens} open${opens === 1 ? "" : "s"}`);
  return parts.join(" · ") || "No recorded activity yet";
}

function renderStandings(listEl, rows, { direction = "desc" } = {}) {
  listEl.replaceChildren();
  if (!Array.isArray(rows) || rows.length === 0) {
    const empty = listEl.ownerDocument.createElement("li");
    empty.textContent = "No verified entries on this board yet.";
    listEl.append(empty);
    return;
  }
  const projected = buildGlobalProjection(rows, null, { direction, dedupeByPlayer: true });
  for (const row of projected) {
    const li = listEl.ownerDocument.createElement("li");
    const rank = listEl.ownerDocument.createElement("span");
    rank.className = "lb-rank";
    rank.textContent = `#${row.rank}`;
    const name = listEl.ownerDocument.createElement("span");
    name.textContent = row.alias || row.displayName || row.playerId || "Player";
    const score = listEl.ownerDocument.createElement("span");
    score.className = "lb-score";
    score.textContent = formatMetricValue(row.globalScore, { unit: "points", precision: 0 });
    const badge = listEl.ownerDocument.createElement("span");
    badge.className = "lb-badge";
    badge.textContent = row.sourceBoardId || row.boardId || "main";
    li.append(rank, name, score, badge);
    listEl.append(li);
  }
}

export function extractLeaderboardRows(data) {
  if (!data || typeof data !== "object") return [];
  if (Array.isArray(data.rows)) return data.rows;
  if (Array.isArray(data.entries)) return data.entries;
  if (Array.isArray(data.standings)) return data.standings;
  if (Array.isArray(data.top)) return data.top;
  return [];
}

export function renderHistory(containerEl, periods) {
  containerEl.replaceChildren();
  if (!Array.isArray(periods) || periods.length === 0) {
    const empty = containerEl.ownerDocument.createElement("p");
    empty.className = "lb-meta";
    empty.textContent = "No past seasons or historical snapshots recorded for this app yet.";
    containerEl.append(empty);
    return;
  }
  for (const period of periods) {
    const card = containerEl.ownerDocument.createElement("article");
    card.className = "lb-history-period";
    const head = containerEl.ownerDocument.createElement("div");
    head.className = "lb-history-head";
    const title = containerEl.ownerDocument.createElement("h3");
    title.textContent = period.label || period.period || period.season || "Season";
    const meta = containerEl.ownerDocument.createElement("span");
    meta.className = "lb-trend";
    const count = Number(period.totalEntries ?? period.totalRuns ?? period.entriesCount ?? period.count ?? 0);
    meta.textContent = count > 0 ? `${count} run${count === 1 ? "" : "s"}` : (period.cohort || "");
    head.append(title, meta);
    card.append(head);

    const periodRows = Array.isArray(period.rows)
      ? period.rows
      : Array.isArray(period.top)
        ? period.top
        : Array.isArray(period.entries)
          ? period.entries
          : [];
    const list = containerEl.ownerDocument.createElement("ol");
    list.className = "lb-history-rows";
    if (periodRows.length === 0) {
      const li = containerEl.ownerDocument.createElement("li");
      li.textContent = "No ranked finishes recorded in this period.";
      list.append(li);
    } else {
      periodRows.slice(0, 5).forEach((entry, idx) => {
        const li = containerEl.ownerDocument.createElement("li");
        const who = containerEl.ownerDocument.createElement("span");
        const rankNum = Number.isFinite(entry.rank) ? entry.rank : idx + 1;
        const delta = Number(entry.rankDelta ?? entry.delta ?? 0);
        const trend = delta > 0 ? ` ▲${delta}` : delta < 0 ? ` ▼${Math.abs(delta)}` : "";
        who.textContent = `#${rankNum} ${entry.alias || entry.displayName || entry.playerId || "Player"}${trend}`;
        const val = containerEl.ownerDocument.createElement("span");
        val.className = "lb-score";
        const rawScore = entry.globalScore ?? entry.score ?? entry.value ?? 0;
        val.textContent = formatMetricValue(rawScore, { unit: "points", precision: 0 });
        li.append(who, val);
        list.append(li);
      });
    }
    card.append(list);
    containerEl.append(card);
  }
}

if (typeof document !== "undefined" && typeof location !== "undefined") {
  const statusEl = document.querySelector("#lb-status");
  const appSelect = document.querySelector("#app-select");
  const searchInput = document.querySelector("#app-search");
  const modeSelect = document.querySelector("#board-mode");
  const diffWrap = document.querySelector("#difficulty-wrap");
  const diffSelect = document.querySelector("#difficulty-select");
  const aspectWrap = document.querySelector("#aspect-wrap");
  const aspectSelect = document.querySelector("#aspect-select");
  const scaleWrap = document.querySelector("#scale-wrap");
  const scaleSelect = document.querySelector("#scale-select");
  const boardPanel = document.querySelector("#board-panel");
  const boardHeading = document.querySelector("#board-heading");
  const boardMeta = document.querySelector("#board-meta");
  const boardReplayLink = document.querySelector("#board-replay-link");
  const boardAppLink = document.querySelector("#board-app-link");
  const standingsList = document.querySelector("#standings-list");
  const historyPanel = document.querySelector("#history-panel");
  const historyMeta = document.querySelector("#history-meta");
  const historyList = document.querySelector("#history-list");
  const appGrid = document.querySelector("#app-grid");
  const navReplays = document.querySelector("#nav-replays");
  const navApp = document.querySelector("#nav-app");

  const initial = parseLeaderboardRoute(location.search, location.hash);
  modeSelect.value = initial.mode;
  diffSelect.value = initial.difficulty;
  aspectSelect.value = initial.aspect;
  scaleSelect.value = initial.scale;
  let allListings = [];
  let selectedAppId = initial.appId;

  function currentBoardId() {
    if (modeSelect.value === "difficulty") return difficultyBoardId(diffSelect.value);
    if (modeSelect.value === "aspect") return aspectScaleBoardId(aspectSelect.value, scaleSelect.value);
    return "global";
  }

  function syncFilterVisibility() {
    diffWrap.hidden = modeSelect.value !== "difficulty";
    aspectWrap.hidden = modeSelect.value !== "aspect";
    scaleWrap.hidden = modeSelect.value !== "aspect";
  }

  function syncNavLinks(appId) {
    const links = buildLeaderboardLinks(appId);
    navReplays.href = links.replaysUrl;
    if (appId) {
      navApp.href = links.appUrl;
      navApp.textContent = `${appId} page`;
      navApp.hidden = false;
    } else {
      navApp.hidden = true;
    }
  }

  async function loadHistory(appId) {
    if (!historyPanel || !historyList) return;
    if (!appId) {
      historyPanel.hidden = true;
      return;
    }
    historyPanel.hidden = false;
    if (historyMeta) historyMeta.textContent = `Historical seasons & weekly standings for ${appId}`;
    historyList.replaceChildren();
    const loading = document.createElement("p");
    loading.className = "lb-meta";
    loading.textContent = "Loading history…";
    historyList.append(loading);
    try {
      const qs = new URLSearchParams({ scope: appId, history: "1" });
      const res = await fetch(`/try/league/api?${qs}`, {
        credentials: "same-origin",
        cache: "no-store",
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      const periods = Array.isArray(data?.periods) ? data.periods : [];
      renderHistory(historyList, periods);
    } catch {
      historyList.replaceChildren();
      const err = document.createElement("p");
      err.className = "lb-meta";
      err.textContent = "Leaderboard history is unavailable right now on this host.";
      historyList.append(err);
    }
  }

  async function loadBoard(appId) {
    selectedAppId = appId || null;
    syncNavLinks(selectedAppId);
    if (!selectedAppId) {
      boardPanel.hidden = true;
      if (historyPanel) historyPanel.hidden = true;
      return;
    }
    const boardId = currentBoardId();
    const links = buildLeaderboardLinks(selectedAppId);
    boardPanel.hidden = false;
    boardHeading.textContent = `${selectedAppId} · ${boardId}`;
    boardReplayLink.href = links.replaysUrl;
    boardAppLink.href = links.appUrl;
    boardMeta.textContent = modeSelect.value === "global"
      ? "Global comparable projection (prefers faster scoring on harder difficulties; applies scoreMultiplier when configured)."
      : `Dedicated cohort board: ${boardId}`;
    standingsList.replaceChildren();
    const loading = document.createElement("li");
    loading.textContent = "Loading standings…";
    standingsList.append(loading);
    const historyPromise = loadHistory(selectedAppId);
    try {
      const qs = new URLSearchParams({ scope: selectedAppId, boardId });
      const res = await fetch(`/try/league/api?${qs}`, {
        credentials: "same-origin",
        cache: "no-store",
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      const rows = extractLeaderboardRows(data);
      renderStandings(standingsList, rows, { direction: data?.board?.direction ?? "desc" });
    } catch {
      standingsList.replaceChildren();
      const err = document.createElement("li");
      err.textContent = "Standings are unavailable right now on this host. Replays and app details are still linked above.";
      standingsList.append(err);
    }
    await historyPromise;
  }

  function renderGrid() {
    const filtered = filterLeaderboardApps(allListings, searchInput.value);
    appGrid.replaceChildren();
    for (const item of filtered) {
      const links = buildLeaderboardLinks(item.id);
      const card = document.createElement("article");
      card.className = "lb-card";
      const h3 = document.createElement("h3");
      h3.textContent = item.name || item.title || item.id;
      const stats = document.createElement("p");
      stats.className = "lb-card-stats";
      stats.textContent = formatUsageSummary(item);
      const actions = document.createElement("div");
      actions.className = "lb-card-actions";
      const viewBtn = document.createElement("button");
      viewBtn.type = "button";
      viewBtn.textContent = "View board";
      viewBtn.onclick = () => {
        appSelect.value = item.id;
        loadBoard(item.id);
      };
      const replayLink = document.createElement("a");
      replayLink.href = links.replaysUrl;
      replayLink.textContent = "Replays";
      const appLink = document.createElement("a");
      appLink.href = links.appUrl;
      appLink.textContent = "App page";
      actions.append(viewBtn, replayLink, appLink);
      card.append(h3, stats, actions);
      appGrid.append(card);
    }
  }

  async function init() {
    syncFilterVisibility();
    syncNavLinks(selectedAppId);
    try {
      const res = await fetch("/try/store/api", { credentials: "same-origin", cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const catalog = await res.json();
      allListings = Array.isArray(catalog?.listings) ? catalog.listings.filter((l) => !l.hidden) : [];
      for (const item of allListings) {
        const opt = document.createElement("option");
        opt.value = item.id;
        opt.textContent = item.name || item.title || item.id;
        appSelect.append(opt);
      }
      if (selectedAppId) appSelect.value = selectedAppId;
      statusEl.textContent = `${allListings.length} app${allListings.length === 1 ? "" : "s"} available.`;
      renderGrid();
      if (selectedAppId) await loadBoard(selectedAppId);
    } catch {
      statusEl.textContent = "Could not load the app catalog from this host.";
    }
  }

  appSelect.addEventListener("change", () => loadBoard(appSelect.value));
  searchInput.addEventListener("input", renderGrid);
  modeSelect.addEventListener("change", () => {
    syncFilterVisibility();
    loadBoard(appSelect.value || selectedAppId);
  });
  diffSelect.addEventListener("change", () => loadBoard(appSelect.value || selectedAppId));
  aspectSelect.addEventListener("change", () => loadBoard(appSelect.value || selectedAppId));
  scaleSelect.addEventListener("change", () => loadBoard(appSelect.value || selectedAppId));
  if (typeof addEventListener === "function") {
    addEventListener("hashchange", () => {
      const next = parseLeaderboardRoute(location.search, location.hash);
      if (next.appId && next.appId !== selectedAppId) {
        appSelect.value = next.appId;
        loadBoard(next.appId);
      }
    });
  }

  init();
}
