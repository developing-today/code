import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { BASE_COLLIDERS, SOCCER_NETS } from "./engine/topology.mjs";
import {
  createCabinetMediaPreview,
  resolveCabinetImageChain,
  resolveCabinetMediaTiers,
} from "./cabinet.mjs";
import {
  LAYOUT_PREFS_KEY,
  bindSidebarToggle,
  defaultLayoutPrefs,
  loadLayoutPrefs,
  normalizeLayoutPrefs,
  saveLayoutPrefs,
  setAppCustomButtons,
} from "../src/ui-layout-prefs.mjs";
import {
  compareCellValues,
  filterRowEntries,
  parseDefaultSort,
  parseTableCaps,
  sortRowEntries,
} from "../tables/table-enhance.mjs";
import { TERMINAL_SCOPE_LABELS } from "../player/isolation/escalation.mjs";
import { profiles } from "../platforms/profiles.mjs";
import { platforms } from "../platforms/listings.mjs";

function memoryStorage() {
  const map = new Map();
  return {
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => map.set(k, String(v)),
    removeItem: (k) => map.delete(k),
  };
}

test("M18 oracle: resolveCabinetMediaTiers orders progressive tiers and preserves resolveCabinetImageChain", () => {
  const origin = "https://developing.today";
  const game = {
    id: "pacifism",
    genres: ["shooter"],
    thumb32: "/try/store/cabinet-icons/pacifism-32.svg",
    mid64: "/try/store/cabinet-icons/pacifism-64.svg",
    hi128: "/try/store/cabinet-icons/pacifism-128.svg",
    demoGif: "/try/store/screenshots/pacifism-demo.gif",
    demoMp4: "/try/store/screenshots/pacifism-demo.mp4",
    demoFrames: [
      "/try/store/screenshots/pacifism-f1.png",
      "https://evil.example/x.png",
    ],
  };
  const tiers = resolveCabinetMediaTiers(game, origin);
  assert.equal(tiers.thumb32, "/try/store/cabinet-icons/pacifism-32.svg");
  assert.equal(tiers.mid64, "/try/store/cabinet-icons/pacifism-64.svg");
  assert.equal(tiers.hi128, "/try/store/cabinet-icons/pacifism-128.svg");
  assert.equal(tiers.demoGif, "/try/store/screenshots/pacifism-demo.gif");
  assert.equal(tiers.demoMp4, "/try/store/screenshots/pacifism-demo.mp4");
  assert.deepEqual(tiers.demoFrames, ["/try/store/screenshots/pacifism-f1.png"]);
  assert.equal(tiers.progressiveChain[0], tiers.thumb32);
  assert.ok(tiers.progressiveChain.includes(tiers.genreFallback));
  assert.ok(tiers.progressiveChain.includes(tiers.defaultFallback));

  const legacyChain = resolveCabinetImageChain(game, origin);
  assert.ok(Array.isArray(legacyChain));
  assert.ok(legacyChain.every((u) => typeof u === "string"));

  // desiredPx selects pre-rendered {32, 64, 128} tiers and falls back to /try/media/resize for > 128.
  const sizedGame = {
    id: "vault",
    screenshot: "/try/store/screenshots/vault.png",
    mediaTiers: {
      thumb32: "/try/store/cabinet-icons/vault-32.png",
      mid64: "/try/store/cabinet-icons/vault-64.png",
      hi128: "/try/store/cabinet-icons/vault-128.png",
    },
  };
  assert.equal(resolveCabinetMediaTiers(sizedGame, 28).desiredUrl, "/try/store/cabinet-icons/vault-32.png");
  assert.equal(resolveCabinetMediaTiers(sizedGame, 60).desiredUrl, "/try/store/cabinet-icons/vault-64.png");
  assert.equal(resolveCabinetMediaTiers(sizedGame, 96).desiredUrl, "/try/store/cabinet-icons/vault-128.png");
  assert.equal(
    resolveCabinetMediaTiers(sizedGame, 200).desiredUrl,
    "/try/media/resize?src=%2Ftry%2Fstore%2Fscreenshots%2Fvault.png&w=256",
  );

  // createCabinetMediaPreview renders <video autoplay loop muted playsinline poster=...> with GIF/screenshot fallback.
  const makeNode = (tag) => ({
    tagName: tag.toUpperCase(),
    className: "",
    attrs: {},
    children: [],
    setAttribute(k, v) { this.attrs[k] = String(v); },
    append(...nodes) { this.children.push(...nodes); },
    replaceChildren(...nodes) { this.children = [...nodes]; },
    remove() { this.removed = true; },
  });
  const fakeDoc = { createElement: makeNode };
  const preview = createCabinetMediaPreview(
    {
      id: "pacifism",
      screenshot: "/try/store/screenshots/pacifism.png",
      demoGif: "/try/store/demos/pacifism.gif",
      demoMp4: "/try/store/demos/pacifism.mp4",
    },
    { doc: fakeDoc, origin },
  );
  assert.ok(preview);
  const video = preview.children[0];
  assert.equal(video.tagName, "VIDEO");
  assert.equal(video.autoplay, true);
  assert.equal(video.loop, true);
  assert.equal(video.muted, true);
  assert.equal(video.playsInline, true);
  assert.equal(video.poster, "/try/store/screenshots/pacifism.png");
  assert.equal(video.children[0].tagName, "SOURCE");
  assert.equal(video.children[0].src, "/try/store/demos/pacifism.mp4");
  assert.equal(video.children[0].type, "video/mp4");
  // Video error falls back cleanly to demoGif -> screenshot.
  video.onerror();
  const fallbackImg = preview.children[0];
  assert.equal(fallbackImg.tagName, "IMG");
  assert.equal(fallbackImg.src, "/try/store/demos/pacifism.gif");
  fallbackImg.onerror();
  assert.equal(fallbackImg.src, "/try/store/screenshots/pacifism.png");
});

test("M18 oracle: ui-layout-prefs persists id.ui-layout.v1 and preserves per-app custom buttons", () => {
  const storage = memoryStorage();
  assert.equal(LAYOUT_PREFS_KEY, "id.ui-layout.v1");
  assert.deepEqual(loadLayoutPrefs(storage), defaultLayoutPrefs());

  setAppCustomButtons("pacifism", { fire: "Space" }, storage);
  const updated = saveLayoutPrefs(
    {
      sidebarCollapsed: true,
      controlDock: "top",
      controlScale: 99,
      leftHanded: true,
      compactMode: true,
      pinnedShortcuts: ["super", "super", "vault"],
    },
    storage,
  );
  assert.equal(updated.sidebarCollapsed, true);
  assert.equal(updated.controlDock, "top");
  assert.equal(updated.controlScale, 1.5);
  assert.equal(updated.leftHanded, true);
  assert.equal(updated.compactMode, true);
  assert.deepEqual(updated.pinnedShortcuts, ["super", "vault"]);
  assert.deepEqual(updated.appCustomButtons.pacifism, { fire: "Space" });

  assert.equal(normalizeLayoutPrefs({ controlDock: "diagonal" }).controlDock, "bottom");

  // bindSidebarToggle toggles hidden + aria-expanded + persists under key
  const listeners = new Map();
  const makeBtn = () => ({
    hidden: false,
    attrs: {},
    setAttribute(k, v) { this.attrs[k] = v; },
    addEventListener(type, fn) { listeners.set(`${type}:${this.id}`, fn); },
    removeEventListener(type) { listeners.delete(`${type}:${this.id}`); },
    focus() {},
  });
  const closeBtn = { ...makeBtn(), id: "close" };
  const reopenBtn = { ...makeBtn(), id: "reopen" };
  const sidebar = { hidden: false, dataset: {} };
  const ctrl = bindSidebarToggle({
    sidebar,
    closeButton: closeBtn,
    reopenButton: reopenBtn,
    storage,
    key: "store",
  });
  assert.equal(ctrl.isCollapsed(), false);
  ctrl.setCollapsed(true);
  assert.equal(sidebar.hidden, true);
  assert.equal(reopenBtn.hidden, false);
  assert.equal(ctrl.isCollapsed(), true);
  ctrl.destroy();
});

test("M18 oracle: table-enhance parses caps, default-sort, sorts stably, and filters", () => {
  const caps = parseTableCaps("sortable, resizable unknown filterable searchable");
  assert.deepEqual([...caps].sort(), ["filterable", "resizable", "searchable", "sortable"]);

  assert.deepEqual(parseDefaultSort("Score:desc", ["Name", "Score"]), { index: 1, dir: "desc" });
  assert.deepEqual(parseDefaultSort("0:asc", ["Name", "Score"]), { index: 0, dir: "asc" });
  assert.equal(parseDefaultSort("Missing:asc", ["Name", "Score"]), null);

  assert.ok(compareCellValues("2", "10", "asc") < 0);
  assert.ok(compareCellValues("10", "2", "desc") < 0);

  const entries = [
    { id: 1, cells: ["Alpha", "10", "web"] },
    { id: 2, cells: ["Beta", "2", "gopher"] },
    { id: 3, cells: ["Gamma", "100", "gemini"] },
  ];
  assert.deepEqual(
    sortRowEntries(entries, 1, "desc").map((e) => e.id),
    [3, 1, 2],
  );
  assert.deepEqual(
    filterRowEntries(entries, { query: "goph" }).map((e) => e.id),
    [2],
  );
  assert.deepEqual(
    filterRowEntries(entries, { columnFilters: { 2: "gem" } }).map((e) => e.id),
    [3],
  );
});

test("M18 oracle: escalation terminal scopes and platform limitations metadata are present", () => {
  assert.ok(TERMINAL_SCOPE_LABELS["terminal.sandboxed"]);
  assert.ok(TERMINAL_SCOPE_LABELS["terminal.direct"]);
  assert.ok(profiles.length >= 15);
  for (const p of profiles) {
    assert.ok(Array.isArray(p.limitations) && p.limitations.length >= 4, `profile ${p.id} missing limitations`);
    for (const l of p.limitations) {
      assert.ok(l.area && l.level && l.summary);
    }
  }
  for (const listing of platforms) {
    assert.ok(Array.isArray(listing.limitations) && listing.limitations.length >= 4, `listing ${listing.id} missing limitations`);
  }
});

test("M18 oracle: Super pin name updated in system/index.html and #cmd button present in super/index.html", () => {
  const sysHtml = readFileSync(new URL("../system/index.html", import.meta.url), "utf8");
  assert.ok(!sysHtml.includes(">Super Arcade<"));
  assert.ok(sysHtml.includes('href="/try/super/">Super</a>'));
  assert.ok(sysHtml.includes('id="system-sidebar-close"'));

  const superHtml = readFileSync(new URL("./index.html", import.meta.url), "utf8");
  assert.ok(superHtml.includes('id="cmd"'));

  const storeHtml = readFileSync(new URL("../store/index.html", import.meta.url), "utf8");
  assert.ok(storeHtml.includes('id="store-sidebar-close"'));

  const playerHtml = readFileSync(new URL("../player/index.html", import.meta.url), "utf8");
  assert.ok(playerHtml.includes('id="player-sidebar-close"'));
});

test("regression: no bumper_rail overlaps any soccer goal net mouth (including FieldC net_c_west)", () => {
  const bumpers = BASE_COLLIDERS.filter((p) => p.kind === "bumper_rail");
  assert.ok(bumpers.length > 0, "expected bumper_rail props");
  const EPS = 1e-9;
  for (const net of SOCCER_NETS) {
    for (const b of bumpers) {
      if (b.room !== net.room) continue;
      const overlapX = Math.min(b.x + b.w, net.x + net.w) - Math.max(b.x, net.x);
      const overlapY = Math.min(b.y + b.h, net.y + net.h) - Math.max(b.y, net.y);
      assert.ok(
        !(overlapX > EPS && overlapY > EPS),
        `bumper ${b.id} overlaps net ${net.id} (overlapX=${overlapX}, overlapY=${overlapY})`,
      );
    }
  }
});

test("regression: super/main.mjs syncs preferences.directTerminal with id.terminal.direct-optin.v1", () => {
  const mainSrc = readFileSync(new URL("./main.mjs", import.meta.url), "utf8");
  assert.match(mainSrc, /api\.directTerminalEnabled\s*=\s*\(\)\s*=>\s*\{[\s\S]*?id\.terminal\.direct-optin\.v1/);
  assert.match(mainSrc, /localStorage\?\.setItem\?\.\('id\.terminal\.direct-optin\.v1'/);
});
