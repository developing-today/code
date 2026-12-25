import { getSharedAudio } from "./audio.mjs";
import { recents } from "./recents.mjs";
import { hasOverride } from "./target.mjs";

const NAV_ITEMS = [
  { id: "nav-store", title: "Launchpad Store", meta: "Catalog", href: "/try/store/" },
  { id: "nav-super", title: "Super · Social Hotel & Arcade", meta: "World", href: "/try/super/" },
  { id: "nav-graph", title: "Connections · Graph Explorer", meta: "Graph", href: "/try/graph/" },
  { id: "nav-pages", title: "Pages · Collaborative Docs", meta: "Docs", href: "/try/pages/" },
  { id: "nav-community", title: "Profile, Friends & Circles", meta: "Social", href: "/try/community/" },
  { id: "nav-chat", title: "Chat (IRC)", meta: "Public Room", href: "/try/player/?app=irc" },
  { id: "nav-forums", title: "Forums (phpBB)", meta: "Discussions", href: "/try/player/?app=phpbb" },
  { id: "nav-links", title: "Link Discussions", meta: "Graph Comments", href: "/try/player/?app=irc&room=links" },
  { id: "nav-midway", title: "Midway Arcade & Puzzles", meta: "Games", href: "/try/player/?app=midway" },
  { id: "nav-everyday", title: "Everyday Utilities", meta: "Tools", href: "/try/" },
  { id: "nav-reach", title: "Aurora Reach", meta: "World", href: "/try/reach/" },
  { id: "nav-sprites", title: "Sprite Studio", meta: "Art", href: "/try/sprites/" },
];

let dialog = null;
let input = null;
let list = null;
let cachedCatalog = null;
let fetchingCatalog = null;
let selectedIndex = 0;
let currentResults = [];

function normalizeSafeUrl(href) {
  try {
    const url = new URL(href, location.origin);
    if (url.origin !== location.origin || !url.pathname.startsWith("/try/")) return null;
    return url.pathname + url.search + url.hash;
  } catch {
    return null;
  }
}

async function loadCatalog() {
  if (cachedCatalog) return cachedCatalog;
  if (fetchingCatalog) return fetchingCatalog;
  fetchingCatalog = fetch("/try/store/api", { cache: "no-store", referrerPolicy: "no-referrer" })
    .then((res) => (res.ok ? res.json() : null))
    .then((data) => {
      cachedCatalog = Array.isArray(data?.listings) ? data.listings.filter((x) => !x.hidden) : [];
      return cachedCatalog;
    })
    .catch(() => [])
    .finally(() => {
      fetchingCatalog = null;
    });
  return fetchingCatalog;
}

function buildItems(query) {
  const q = query.trim().toLowerCase();
  const audio = getSharedAudio();
  const muted = audio.muted;
  const musicOn = Boolean(audio.musicEnabled);

  const actions = [
    {
      id: "audio-mute",
      title: muted ? "Unmute Sound Effects" : "Mute Sound Effects",
      meta: "Audio",
      run: () => audio.setMuted(!muted),
    },
    {
      id: "audio-music",
      title: musicOn ? "Turn Adaptive Music Off" : "Turn Adaptive Music On",
      meta: "Audio",
      run: () => audio.setMusicEnabled(!musicOn),
    },
    {
      id: "audio-test",
      title: "Play Test Chime",
      meta: "Audio",
      run: () => audio.play("success"),
    },
  ];

  let recentRows = [];
  try {
    recentRows = recents(localStorage) || [];
  } catch {}
  const recentItems = recentRows.map((entry, idx) => ({
    id: "recent-" + idx,
    title: entry.path.replace(/^\/try\/player\/\?app=/, "").replace(/^\/try\//, "") || "Recent app",
    meta: "Recent",
    href: entry.path,
  }));

  const appItems = (cachedCatalog || []).map((item) => {
    const launch = item.launch ? normalizeSafeUrl(item.launch) : null;
    const href = launch || "/try/player/?app=" + encodeURIComponent(item.id);
    const meta =
      item.kind === "platform"
        ? "Platform"
        : item.kind === "cartridge-machine"
          ? "Cartridge machine"
          : item.kind === "fixture-subset"
            ? "Fixture preview"
            : "App";
    return {
      id: "app-" + item.id,
      title: item.title || item.name || item.id,
      search: [
        item.id,
        item.name,
        item.title,
        meta,
        item.kind,
        item.runtimeKind,
        item.machineTarget,
        item.upstreamName,
        item.description,
        item.audience,
      ]
        .filter(Boolean)
        .join(" ")
        .toLowerCase(),
      meta,
      href,
    };
  });

  const combined = [...actions, ...recentItems, ...NAV_ITEMS, ...appItems];
  const seen = new Set();
  const filtered = [];
  for (const item of combined) {
    const dedupeKey = item.href || item.id;
    if (seen.has(dedupeKey)) continue;
    const hay = (item.search ? item.search + " " + item.meta : item.title + " " + item.meta).toLowerCase();
    if (q && !q.split(/\s+/).every((part) => hay.includes(part))) continue;
    seen.add(dedupeKey);
    filtered.push(item);
    if (filtered.length >= 24) break;
  }
  return filtered;
}

function executeItem(item) {
  if (!item) return;
  dialog?.close();
  if (item.run) {
    item.run();
    return;
  }
  const target = normalizeSafeUrl(item.href);
  if (target) location.assign(target);
}

function renderList() {
  if (!list || !input) return;
  currentResults = buildItems(input.value);
  if (selectedIndex >= currentResults.length) selectedIndex = Math.max(0, currentResults.length - 1);
  list.replaceChildren();
  if (!currentResults.length) {
    const empty = document.createElement("p");
    empty.className = "id-palette-empty";
    empty.textContent = "No matching commands or apps.";
    list.append(empty);
    return;
  }
  currentResults.forEach((item, index) => {
    const li = document.createElement("li");
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "id-palette-item";
    btn.setAttribute("role", "option");
    btn.setAttribute("aria-selected", String(index === selectedIndex));
    const title = document.createElement("span");
    title.className = "id-palette-title";
    title.textContent = item.title;
    const meta = document.createElement("span");
    meta.className = "id-palette-meta";
    meta.textContent = item.meta;
    btn.append(title, meta);
    btn.onclick = () => executeItem(item);
    li.append(btn);
    list.append(li);
  });
}

function ensureDialog() {
  if (dialog) return dialog;
  dialog = document.createElement("dialog");
  dialog.className = "id-palette";
  dialog.setAttribute("aria-label", "Command palette");

  const bar = document.createElement("div");
  bar.className = "id-palette-bar";
  input = document.createElement("input");
  input.type = "search";
  input.className = "id-palette-input";
  input.placeholder = "Jump to app, graph, game, or audio action…";
  input.setAttribute("aria-label", "Command palette search");
  input.setAttribute("autocomplete", "off");

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "id-palette-close";
  closeBtn.textContent = "Esc";
  closeBtn.setAttribute("aria-label", "Close command palette");
  closeBtn.onclick = () => dialog.close();
  bar.append(input, closeBtn);

  list = document.createElement("ul");
  list.className = "id-palette-list";
  list.setAttribute("role", "listbox");
  list.setAttribute("aria-label", "Command results");

  input.oninput = () => {
    selectedIndex = 0;
    renderList();
  };
  input.onkeydown = (event) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (currentResults.length) {
        selectedIndex = (selectedIndex + 1) % currentResults.length;
        renderList();
      }
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (currentResults.length) {
        selectedIndex = (selectedIndex - 1 + currentResults.length) % currentResults.length;
        renderList();
      }
    } else if (event.key === "Enter") {
      event.preventDefault();
      executeItem(currentResults[selectedIndex]);
    }
  };
  dialog.onclick = (event) => {
    if (event.target === dialog) dialog.close();
  };
  dialog.append(bar, list);
  document.body.append(dialog);
  return dialog;
}

export function openPalette() {
  if (hasOverride(new URLSearchParams(location.search))) return;
  const node = ensureDialog();
  selectedIndex = 0;
  input.value = "";
  renderList();
  if (!node.open) node.showModal();
  input.focus();
  if (!cachedCatalog) {
    loadCatalog().then(() => {
      if (node.open) renderList();
    });
  }
}

export function installPalette() {
  if (typeof document === "undefined" || !document.body) return;
  if (document.body.dataset.idPaletteInstalled) return;
  document.body.dataset.idPaletteInstalled = "1";
  document.addEventListener("keydown", (event) => {
    if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "k") {
      event.preventDefault();
      if (dialog?.open) dialog.close();
      else openPalette();
    }
  });
  document.addEventListener("click", (event) => {
    const trigger = event.target?.closest?.("[data-palette-open]");
    if (trigger) {
      event.preventDefault();
      openPalette();
    }
  });
}

installPalette();
