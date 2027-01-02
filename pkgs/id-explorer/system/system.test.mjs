import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const explorerDir = path.resolve(here, "..");
const fixturesDir = path.join(explorerDir, "platforms/fixtures");

function createFakeDom({ href = "https://id.test/try/system/wasm4/", fetchImpl }) {
  const saved = {
    window: globalThis.window,
    document: globalThis.document,
    location: globalThis.location,
    history: globalThis.history,
    localStorage: globalThis.localStorage,
    fetch: globalThis.fetch,
    navigator: globalThis.navigator,
    HTMLElement: globalThis.HTMLElement,
    ImageData: globalThis.ImageData,
  };

  const listeners = new Map();
  const byId = new Map();

  class FakeElement {
    constructor(tagName) {
      this.tagName = String(tagName || "div").toUpperCase();
      this.children = [];
      this.parentNode = null;
      this.attributes = new Map();
      this.dataset = {};
      this.className = "";
      this.style = {};
      this._textContent = "";
      this._id = "";
      this.value = "";
      this.checked = false;
      this.hidden = false;
      this.disabled = false;
      this.open = false;
      this.selected = false;
      this.type = "";
      this.listeners = new Map();
      this.width = 160;
      this.height = 160;
    }

    get id() {
      return this._id;
    }

    set id(v) {
      if (this._id && byId.get(this._id) === this) byId.delete(this._id);
      this._id = String(v || "");
      if (this._id) byId.set(this._id, this);
    }

    get textContent() {
      if (this.children.length === 0) return this._textContent;
      return this._textContent + this.children.map((c) => c.textContent).join("");
    }

    set textContent(v) {
      this.children = [];
      this._textContent = String(v ?? "");
    }

    setAttribute(name, value) {
      const k = String(name);
      const val = String(value ?? "");
      this.attributes.set(k, val);
      if (k === "id") this.id = val;
      if (k === "class") this.className = val;
      if (k === "type") this.type = val;
      if (k === "value") this.value = val;
      if (k === "checked") this.checked = true;
      if (k === "hidden") this.hidden = true;
      if (k.startsWith("data-")) {
        const camel = k.slice(5).replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
        this.dataset[camel] = val;
      }
    }

    getAttribute(name) {
      return this.attributes.has(name) ? this.attributes.get(name) : null;
    }

    removeAttribute(name) {
      this.attributes.delete(name);
      if (name === "hidden") this.hidden = false;
    }

    appendChild(child) {
      if (!child) return child;
      child.parentNode = this;
      this.children.push(child);
      if (child.id) byId.set(child.id, child);
      return child;
    }

    append(...nodes) {
      for (const n of nodes) {
        if (typeof n === "string") {
          this._textContent += n;
        } else if (n) {
          this.appendChild(n);
        }
      }
    }

    removeChild(child) {
      const idx = this.children.indexOf(child);
      if (idx >= 0) {
        this.children.splice(idx, 1);
        child.parentNode = null;
      }
      return child;
    }

    remove() {
      this.parentNode?.removeChild?.(this);
    }

    replaceChildren(...nodes) {
      this.children = [];
      this._textContent = "";
      for (const n of nodes) {
        if (n) this.appendChild(n);
      }
    }

    addEventListener(type, fn) {
      if (!this.listeners.has(type)) this.listeners.set(type, []);
      this.listeners.get(type).push(fn);
    }

    removeEventListener(type, fn) {
      const arr = this.listeners.get(type);
      if (!arr) return;
      const idx = arr.indexOf(fn);
      if (idx >= 0) arr.splice(idx, 1);
    }

    dispatchEvent(ev) {
      const event = {
        type: ev?.type || "",
        target: ev?.target || this,
        preventDefault() {},
        stopPropagation() {},
        ...ev,
      };
      for (const fn of this.listeners.get(event.type) || []) {
        fn(event);
      }
      return true;
    }

    querySelectorAll(sel) {
      const out = [];
      const visit = (node) => {
        for (const ch of node.children) {
          if (matchesSelector(ch, sel)) out.push(ch);
          visit(ch);
        }
      };
      visit(this);
      return out;
    }

    querySelector(sel) {
      return this.querySelectorAll(sel)[0] || null;
    }

    getContext() {
      return {
        createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4), width: w, height: h }),
        putImageData() {},
        fillRect() {},
        clearRect() {},
        imageSmoothingEnabled: false,
      };
    }

    scrollIntoView() {}
  }

  function matchesSelector(el, sel) {
    if (!el || !sel) return false;
    const trimmed = sel.trim();
    const attrMatch = /^([a-z0-9*_-]*)\[([a-z0-9_-]+)=["']([^"']+)["']\]$/i.exec(trimmed);
    if (attrMatch) {
      const [, tag, attr, val] = attrMatch;
      if (tag && tag !== "*" && el.tagName.toLowerCase() !== tag.toLowerCase()) return false;
      return el.getAttribute(attr) === val;
    }
    const bareAttrMatch = /^([a-z0-9*_-]*)\[([a-z0-9_-]+)\]$/i.exec(trimmed);
    if (bareAttrMatch) {
      const [, tag, attr] = bareAttrMatch;
      if (tag && tag !== "*" && el.tagName.toLowerCase() !== tag.toLowerCase()) return false;
      return el.attributes.has(attr);
    }
    if (trimmed.startsWith("#")) return el.id === trimmed.slice(1);
    if (trimmed.startsWith(".")) return el.className.split(/\s+/).includes(trimmed.slice(1));
    return el.tagName.toLowerCase() === trimmed.toLowerCase();
  }

  const body = new FakeElement("body");
  const doc = {
    body,
    hidden: false,
    title: "",
    activeElement: null,
    createElement: (tag) => new FakeElement(tag),
    createTextNode: (text) => {
      const node = new FakeElement("#text");
      node._textContent = String(text ?? "");
      return node;
    },
    createDocumentFragment: () => new FakeElement("#fragment"),
    getElementById: (id) => byId.get(String(id)) || null,
    querySelector: (sel) => body.querySelector(sel),
    querySelectorAll: (sel) => body.querySelectorAll(sel),
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    removeEventListener() {},
  };

  const url = new URL(href);
  const locationObj = {
    href: url.href,
    pathname: url.pathname,
    search: url.search,
    origin: url.origin,
  };
  const historyObj = {
    pushState(_s, _t, nextUrl) {
      const u = new URL(String(nextUrl), locationObj.origin);
      locationObj.href = u.href;
      locationObj.pathname = u.pathname;
      locationObj.search = u.search;
    },
    replaceState(_s, _t, nextUrl) {
      const u = new URL(String(nextUrl), locationObj.origin);
      locationObj.href = u.href;
      locationObj.pathname = u.pathname;
      locationObj.search = u.search;
    },
  };
  const memStorage = new Map();
  const storageObj = {
    getItem: (k) => (memStorage.has(String(k)) ? memStorage.get(String(k)) : null),
    setItem: (k, v) => memStorage.set(String(k), String(v)),
    removeItem: (k) => memStorage.delete(String(k)),
  };
  const winObj = {
    location: locationObj,
    history: historyObj,
    document: doc,
    localStorage: storageObj,
    addEventListener(type, fn) {
      if (!listeners.has(`win:${type}`)) listeners.set(`win:${type}`, []);
      listeners.get(`win:${type}`).push(fn);
    },
    removeEventListener() {},
    dispatchEvent(ev) {
      for (const fn of listeners.get(`win:${ev?.type}`) || []) fn(ev);
    },
  };

  // Seed elements from real system/index.html by extracting tags with id="..." or data-system-switcher
  const html = fs.readFileSync(path.join(here, "index.html"), "utf8");
  const tagRe = /<(input|select|button|div|section|details|form|canvas|pre|ul|dl|p|span|h1|nav|a)\b([^>]*)>/gi;
  let m;
  while ((m = tagRe.exec(html)) !== null) {
    const [, tag, attrs] = m;
    const idMatch = /\bid=["']([^"']+)["']/i.exec(attrs);
    const hasSwitcherAttr = /\bdata-system-switcher\b/i.test(attrs);
    if (!idMatch && !hasSwitcherAttr) continue;
    const el = new FakeElement(tag);
    if (idMatch) el.id = idMatch[1];
    if (hasSwitcherAttr) el.setAttribute("data-system-switcher", "");
    const typeMatch = /\btype=["']([^"']+)["']/i.exec(attrs);
    if (typeMatch) el.type = typeMatch[1];
    if (/\bchecked\b/i.test(attrs)) el.checked = true;
    if (/\bhidden\b/i.test(attrs)) el.hidden = true;
    body.appendChild(el);
  }

  globalThis.window = winObj;
  globalThis.document = doc;
  globalThis.location = locationObj;
  globalThis.history = historyObj;
  globalThis.localStorage = storageObj;
  globalThis.fetch = fetchImpl;
  globalThis.HTMLElement = FakeElement;
  globalThis.ImageData = class FakeImageData {
    constructor(data, width, height) {
      this.data = data;
      this.width = width;
      this.height = height;
    }
  };

  return {
    document: doc,
    window: winObj,
    restore() {
      doc.getElementById("btn-pause")?.dispatchEvent({ type: "click" });
      globalThis.window = saved.window;
      globalThis.document = saved.document;
      globalThis.location = saved.location;
      globalThis.history = saved.history;
      globalThis.localStorage = saved.localStorage;
      globalThis.fetch = saved.fetch;
      globalThis.HTMLElement = saved.HTMLElement;
      globalThis.ImageData = saved.ImageData;
    },
  };
}

test("R8 M5 /try/system/ live DOM: defaultIncludeSelfReported auto-unhide + segregation, multi-metric row rendering, record_match Elo submit, racing submit, and zero-impact telemetry default on wasm4 (oracle: Findings #8, #10, #11)", async () => {
  const wasm4Manifest = fs.readFileSync(path.join(fixturesDir, "wasm4/manifest.json"), "utf8");
  const beaconRom = fs.readFileSync(path.join(fixturesDir, "wasm4/beacon.wasm"));

  const leagueGets = [];
  const leaguePosts = [];
  let startHeaderSent = null;
  let verifyBodySent = null;
  let romPutCalled = false;

  const dom = createFakeDom({
    href: "https://id.test/try/system/wasm4/",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("wasm4/manifest.json")) {
        return new Response(wasm4Manifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("beacon.wasm")) {
        return new Response(beaconRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("/try/league/api") && init?.method === "POST") {
        const parsed = JSON.parse(init.body);
        leaguePosts.push(parsed);
        if (parsed.op === "record_match") {
          return Response.json({ ok: true, matchStats: { elo: 1218, wins: 1, losses: 0, draws: 0 } });
        }
        return Response.json({ ok: true });
      }
      if (s.includes("/try/league/api")) {
        leagueGets.push(s);
        const u = new URL(s, "https://id.test");
        const explicitOff = u.searchParams.get("includeSelfReported") === "0";
        return Response.json({
          format: "id.leaderboard/v1",
          scope: "wasm4/beacon",
          boardId: "main",
          defaultIncludeSelfReported: true,
          selfReportedAvailable: true,
          boardSpec: { boardId: "main", label: "High Score", category: "score", metric: "points", direction: "desc" },
          boards: [
            { boardId: "main", label: "High Score", category: "score", metric: "points", direction: "desc" },
            { boardId: "match:elo", label: "Elo", category: "match_competitive", metric: "elo", direction: "desc" },
          ],
          rows: [],
          selfReportedRows: explicitOff
            ? []
            : [
                {
                  displayName: "SpeedRacer",
                  playerId: "u-" + "3".repeat(64),
                  score: 8800,
                  trust: "self_reported",
                  verificationTier: "self_reported",
                  matchStats: { wins: 4, losses: 1, draws: 2, elo: 1345, kills: 10, deaths: 2, assists: 4 },
                  metrics: { laps: 3, bestLapMs: 12340, splitsMs: [12340, 11900], level: 5, completionPct: 92.5 },
                },
              ],
        });
      }
      if (s.includes("/try/runs/start")) {
        startHeaderSent = JSON.parse(init.body)?.header ?? null;
        return Response.json({ ok: true });
      }
      if (s.includes("/frames")) {
        return Response.json({ ok: true });
      }
      if (s.includes("/rom") && init?.method === "PUT") {
        romPutCalled = true;
        return Response.json({ ok: true });
      }
      if (s.includes("/verify")) {
        verifyBodySent = JSON.parse(init.body);
        return Response.json({ ok: true, verificationTier: "verified_replay", score: 100 });
      }
      return Response.json({});
    },
  });

  try {
    const modUrl = pathToFileURL(path.join(here, "system.mjs")).href + "?m5_sys_test=" + Date.now();
    await import(modUrl);
    for (let i = 0; i < 40 && !dom.document.getElementById("console-status")?.textContent.includes("Beacon"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }

    // 1. Finding #11: wasm4 zero-impact telemetry defaults checked=true and records enableTelemetry:true in replay header
    assert.equal(
      dom.document.getElementById("toggle-vm-telemetry").checked,
      true,
      "wasm4 must default #toggle-vm-telemetry to checked=true",
    );

    // Trigger manual replay submit to inspect replay header enableTelemetry
    dom.document.getElementById("btn-submit-replay").dispatchEvent({ type: "click" });
    for (let i = 0; i < 30 && !verifyBodySent; i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    assert.ok(startHeaderSent, "Replay /try/runs/start header must be sent");
    assert.equal(
      startHeaderSent.settings?.vm?.enableTelemetry ?? startHeaderSent.settings?.enableTelemetry,
      true,
      "Replay header must record enableTelemetry: true on wasm4",
    );
    assert.equal(romPutCalled, false, "Small fixture ROM (<= 4 MiB) uses inline romBase64, not PUT /rom");
    assert.ok(typeof verifyBodySent?.romBase64 === "string" && verifyBodySent.romBase64.length > 0);

    // 2. Finding #11 + #10: Initial leaderboard load auto-unhides segregated selfReportedRows & renders ALL rich metrics
    const lbPanel = dom.document.getElementById("leaderboard-panel");
    lbPanel.open = true;
    lbPanel.dispatchEvent({ type: "toggle" });
    for (let i = 0; i < 30 && leagueGets.length < 1; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    await new Promise((r) => setTimeout(r, 25));

    const toggleSelf = dom.document.getElementById("leaderboard-show-self-reported");
    const badge = dom.document.getElementById("leaderboard-tier-badge");
    const lbMount = dom.document.getElementById("leaderboard-mount");
    assert.equal(toggleSelf.checked, true, "defaultIncludeSelfReported:true must auto-check self-reported toggle");
    assert.equal(badge.textContent, "Self-reported fallback (no RAM-watch / native scorer)");
    assert.ok(lbMount.textContent.includes("Self-reported fallback (no RAM-watch / native scorer)"));
    assert.ok(lbMount.textContent.includes("SpeedRacer"));
    assert.ok(lbMount.textContent.includes("4W-1L-2D"), "must render W-L-D");
    assert.ok(lbMount.textContent.includes("Elo 1345"), "must render secondary Elo");
    assert.ok(lbMount.textContent.includes("10/2/4"), "must render KDA");
    assert.ok(lbMount.textContent.includes("3 laps"), "must render laps");
    assert.ok(lbMount.textContent.includes("Best lap"), "must render bestLapMs");
    assert.ok(lbMount.textContent.includes("Splits"), "must render splitsMs");
    assert.ok(lbMount.textContent.includes("Lv 5"), "must render level");
    assert.ok(lbMount.textContent.includes("92.5%"), "must render completionPct");
    assert.equal(
      lbMount.querySelectorAll('tbody[data-group="verified"]').length,
      0,
      "Self-reported rows must NEVER be mixed into verified tbody",
    );
    assert.equal(
      lbMount.querySelectorAll('tbody[data-group="self_reported"]').length,
      1,
      "Self-reported rows must render in segregated self_reported tbody",
    );

    // Explicit user opt-out sends includeSelfReported=0 and hides fallback rows
    toggleSelf.checked = false;
    toggleSelf.dispatchEvent({ type: "change" });
    for (let i = 0; i < 30 && leagueGets.length < 2; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    await new Promise((r) => setTimeout(r, 25));
    const optOutUrl = new URL(leagueGets[1], "https://id.test");
    assert.equal(optOutUrl.searchParams.get("includeSelfReported"), "0");
    assert.ok(!lbMount.textContent.includes("SpeedRacer"), "explicit opt-out must hide self-reported rows");

    // 3. Finding #10: Competitive match submit dispatches op: "record_match" with Elo fields
    dom.document.getElementById("pb-board-id").value = "match:elo";
    dom.document.getElementById("pb-value").value = "";
    dom.document.getElementById("pb-outcome").value = "win";
    dom.document.getElementById("pb-opponent-elo").value = "1350";
    dom.document.getElementById("pb-opponent-id").value = "u-" + "9".repeat(64);
    dom.document.getElementById("pb-kills").value = "8";
    dom.document.getElementById("pb-deaths").value = "2";
    dom.document.getElementById("pb-assists").value = "5";
    dom.document.getElementById("btn-submit-self-reported").dispatchEvent({ type: "click" });
    for (let i = 0; i < 20 && leaguePosts.length < 1; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    assert.equal(leaguePosts[0].op, "record_match");
    assert.equal(leaguePosts[0].boardId, "match:elo");
    assert.equal(leaguePosts[0].outcome, "win");
    assert.equal(leaguePosts[0].opponentElo, 1350);
    assert.equal(leaguePosts[0].opponentId, "u-" + "9".repeat(64));
    assert.equal(leaguePosts[0].kills, 8);
    assert.equal(leaguePosts[0].deaths, 2);
    assert.equal(leaguePosts[0].assists, 5);

    // 4. Finding #10: Racing / multi-metric self-reported submit sends laps, bestLapMs, splitsMs, draws
    dom.document.getElementById("pb-board-id").value = "main";
    dom.document.getElementById("pb-metric").value = "timeMs";
    dom.document.getElementById("pb-value").value = "36340";
    dom.document.getElementById("pb-outcome").value = "";
    dom.document.getElementById("pb-draws").value = "1";
    dom.document.getElementById("pb-laps").value = "3";
    dom.document.getElementById("pb-best-lap-ms").value = "11900";
    dom.document.getElementById("pb-splits-ms").value = "12340, 11900, 12100";
    dom.document.getElementById("btn-submit-self-reported").dispatchEvent({ type: "click" });
    for (let i = 0; i < 20 && leaguePosts.length < 2; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    assert.equal(leaguePosts[1].op, "submit_self_reported");
    assert.equal(leaguePosts[1].metrics.laps, 3);
    assert.equal(leaguePosts[1].metrics.bestLapMs, 11900);
    assert.deepEqual(leaguePosts[1].metrics.splitsMs, [12340, 11900, 12100]);
    assert.equal(leaguePosts[1].metrics.draws, 1);
  } finally {
    dom.restore();
  }
});

test("R8 M5 /try/system/ live DOM: uxn keeps #toggle-vm-telemetry opt-in (false by default) and records enableTelemetry:false in replay header (oracle: Finding #11 uxn 0xF0 safety)", async () => {
  const uxnManifest = fs.readFileSync(path.join(fixturesDir, "uxn/manifest.json"), "utf8");
  const uxnCore = fs.readFileSync(path.join(fixturesDir, "uxn/core/uxn_core.wasm"));
  const uxnRom = fs.readFileSync(path.join(fixturesDir, "uxn/beacon.rom"));

  let startHeaderSent = null;
  let verifyCalled = false;

  const dom = createFakeDom({
    href: "https://id.test/try/system/uxn/",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("uxn/manifest.json")) {
        return new Response(uxnManifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("uxn_core.wasm")) {
        return new Response(uxnCore, { status: 200, headers: { "content-type": "application/wasm" } });
      }
      if (s.includes("beacon.rom")) {
        return new Response(uxnRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("/try/runs/start")) {
        startHeaderSent = JSON.parse(init.body)?.header ?? null;
        return Response.json({ ok: true });
      }
      if (s.includes("/frames")) {
        return Response.json({ ok: true });
      }
      if (s.includes("/verify")) {
        verifyCalled = true;
        return Response.json({ ok: true, verificationTier: "verified_replay", score: null });
      }
      return Response.json({});
    },
  });

  try {
    const modUrl = pathToFileURL(path.join(here, "system.mjs")).href + "?m5_uxn_test=" + Date.now();
    await import(modUrl);
    for (let i = 0; i < 40 && !dom.document.getElementById("console-status")?.textContent.includes("Beacon"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }

    assert.equal(
      dom.document.getElementById("toggle-vm-telemetry").checked,
      false,
      "uxn must keep #toggle-vm-telemetry unchecked by default so port 0xF0 stays opt-in",
    );

    dom.document.getElementById("btn-submit-replay").dispatchEvent({ type: "click" });
    for (let i = 0; i < 30 && !verifyCalled; i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    assert.ok(startHeaderSent, "uxn replay header must be sent");
    assert.equal(
      startHeaderSent.settings?.vm?.enableTelemetry ?? startHeaderSent.settings?.enableTelemetry,
      false,
      "uxn replay header must record enableTelemetry: false by default",
    );
  } finally {
    dom.restore();
  }
});

test("R8 M5 regression: live in-page wasm4 -> dos -> uxn console switch resets #toggle-vm-telemetry to false without leaking telemetry, honors cartEntry.enableTelemetry:false, and allows explicit user opt-in on uxn (oracle: Finding #11)", async () => {
  const wasm4Manifest = fs.readFileSync(path.join(fixturesDir, "wasm4/manifest.json"), "utf8");
  const beaconRom = fs.readFileSync(path.join(fixturesDir, "wasm4/beacon.wasm"));
  const dosManifest = fs.readFileSync(path.join(fixturesDir, "dos/manifest.json"), "utf8");
  const dosCore = fs.readFileSync(path.join(fixturesDir, "dos/core/dos_core.wasm"));
  const dosCom = fs.readFileSync(path.join(fixturesDir, "dos/homebrew.com"));
  const uxnManifest = fs.readFileSync(path.join(fixturesDir, "uxn/manifest.json"), "utf8");
  const uxnCore = fs.readFileSync(path.join(fixturesDir, "uxn/core/uxn_core.wasm"));
  const uxnRom = fs.readFileSync(path.join(fixturesDir, "uxn/beacon.rom"));

  const startHeaders = [];
  let verifyCount = 0;

  const dom = createFakeDom({
    href: "https://id.test/try/system/wasm4/",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("wasm4/manifest.json")) {
        return new Response(wasm4Manifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("beacon.wasm")) {
        return new Response(beaconRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("dos/manifest.json")) {
        return new Response(dosManifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("dos_core.wasm")) {
        return new Response(dosCore, { status: 200, headers: { "content-type": "application/wasm" } });
      }
      if (s.includes("homebrew.com")) {
        return new Response(dosCom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("uxn/manifest.json")) {
        return new Response(uxnManifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("uxn_core.wasm")) {
        return new Response(uxnCore, { status: 200, headers: { "content-type": "application/wasm" } });
      }
      if (s.includes("beacon.rom")) {
        return new Response(uxnRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("/try/runs/start")) {
        startHeaders.push(JSON.parse(init.body)?.header ?? null);
        return Response.json({ ok: true });
      }
      if (s.includes("/frames")) {
        return Response.json({ ok: true });
      }
      if (s.includes("/verify")) {
        verifyCount += 1;
        return Response.json({ ok: true, verificationTier: "verified_replay", score: null });
      }
      return Response.json({});
    },
  });

  const waitForStatus = async (substr) => {
    for (let i = 0; i < 60; i++) {
      const txt = dom.document.getElementById("console-status")?.textContent || "";
      if (txt.includes(substr)) return txt;
      await new Promise((r) => setTimeout(r, 20));
    }
    return dom.document.getElementById("console-status")?.textContent || "";
  };

  try {
    const modUrl = pathToFileURL(path.join(here, "system.mjs")).href + "?m5_switch_tel=" + Date.now();
    const mod = await import(modUrl);
    await waitForStatus("Beacon");

    const telEl = dom.document.getElementById("toggle-vm-telemetry");
    const sysSelect = dom.document.getElementById("system-select");

    // 1. Initial wasm4 boot: checked=true, autoSynced="1", userModified unset
    assert.equal(telEl.checked, true, "wasm4 must start with #toggle-vm-telemetry checked=true");
    assert.equal(telEl.dataset.autoSynced, "1", "programmatic sync must mark dataset.autoSynced='1'");
    assert.equal(telEl.dataset.userModified, undefined, "programmatic sync must not mark dataset.userModified");

    // Unit-level invariant checks with autoSynced checkbox & explicit cartEntry.enableTelemetry:false
    assert.equal(
      mod.resolveVmTelemetryEnabled({ systemId: "wasm4" }, { enableTelemetry: false }, { checked: true, dataset: {} }),
      false,
      "cartEntry.enableTelemetry:false on wasm4 must stay false when untouched",
    );
    assert.equal(
      mod.resolveVmTelemetryEnabled({ systemId: "uxn" }, null, telEl),
      false,
      "auto-synced checked wasm4 checkbox must never leak telemetry onto uxn",
    );
    assert.equal(
      mod.resolveVmTelemetryEnabled({ systemId: "dos" }, null, telEl),
      false,
      "auto-synced checked wasm4 checkbox must never leak telemetry onto dos",
    );

    // 2. Switch in-page from wasm4 -> dos without touching #toggle-vm-telemetry
    sysSelect.value = "dos";
    sysSelect.dispatchEvent({ type: "change" });
    await waitForStatus("DOS");
    // Wait until DOS cartridge is loaded and running
    for (let i = 0; i < 40 && !dom.document.getElementById("console-status")?.textContent.includes("VGA"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    assert.equal(telEl.checked, false, "switching wasm4 -> dos must reset #toggle-vm-telemetry.checked to false");
    const dosSubmitRes = await mod.submitCurrentReplay({ trigger: "manual" });
    assert.equal(dosSubmitRes.ok, true, "dos replay submit must succeed");
    assert.equal(
      startHeaders[startHeaders.length - 1]?.settings?.vm?.enableTelemetry ??
        startHeaders[startHeaders.length - 1]?.settings?.enableTelemetry,
      false,
      "dos replay header must record enableTelemetry: false after wasm4 -> dos switch",
    );

    // 3. Switch in-page from dos -> uxn without touching #toggle-vm-telemetry
    sysSelect.value = "uxn";
    sysSelect.dispatchEvent({ type: "change" });
    for (let i = 0; i < 60 && dom.window.location.pathname !== "/try/system/uxn/"; i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    for (let i = 0; i < 60; i++) {
      const txt = dom.document.getElementById("console-status")?.textContent || "";
      if (txt.includes("Beacon") && !txt.includes("VGA")) break;
      await new Promise((r) => setTimeout(r, 20));
    }
    assert.equal(telEl.checked, false, "switching dos -> uxn must keep #toggle-vm-telemetry.checked === false");
    const uxnSubmitRes = await mod.submitCurrentReplay({ trigger: "manual" });
    assert.equal(uxnSubmitRes.ok, true, "uxn replay submit must succeed");
    assert.equal(
      startHeaders[startHeaders.length - 1]?.settings?.vm?.enableTelemetry ??
        startHeaders[startHeaders.length - 1]?.settings?.enableTelemetry,
      false,
      "uxn replay header must record enableTelemetry: false after wasm4 -> dos -> uxn switch",
    );

    // 4. Explicit user checkbox click on uxn enables telemetry on reload
    telEl.checked = true;
    telEl.dispatchEvent({ type: "change" });
    assert.equal(telEl.dataset.userModified, "1", "explicit user change must set dataset.userModified='1'");
    assert.equal(telEl.dataset.autoSynced, undefined, "explicit user change must clear dataset.autoSynced");

    // Re-activate uxn (via wasm4 -> uxn switch) and confirm user opt-in persists as enableTelemetry: true
    sysSelect.value = "wasm4";
    sysSelect.dispatchEvent({ type: "change" });
    for (let i = 0; i < 40 && dom.window.location.pathname !== "/try/system/wasm4/"; i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    await new Promise((r) => setTimeout(r, 60));
    sysSelect.value = "uxn";
    sysSelect.dispatchEvent({ type: "change" });
    for (let i = 0; i < 60 && dom.window.location.pathname !== "/try/system/uxn/"; i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    for (let i = 0; i < 60; i++) {
      const txt = dom.document.getElementById("console-status")?.textContent || "";
      if (txt.includes("Beacon") && !txt.includes("Loading")) break;
      await new Promise((r) => setTimeout(r, 20));
    }
    assert.equal(telEl.checked, true, "explicit user opt-in must stay checked=true on uxn");
    const uxnOptInRes = await mod.submitCurrentReplay({ trigger: "manual" });
    assert.equal(uxnOptInRes.ok, true, "uxn opted-in replay submit must succeed");
    assert.equal(
      startHeaders[startHeaders.length - 1]?.settings?.vm?.enableTelemetry ??
        startHeaders[startHeaders.length - 1]?.settings?.enableTelemetry,
      true,
      "uxn replay header must record enableTelemetry: true after explicit user opt-in",
    );
    assert.equal(verifyCount, 3);
  } finally {
    dom.restore();
  }
});

test("R8 M5 regression: parseSplitsMsInput rejects overflow ('1e308'), sub-ms underflow ('0.0001'), hostile tokens, over-max values, and caps length at 64 (oracle: TIME_TRIAL_METRICS_SCHEMA)", async () => {
  const modUrl = pathToFileURL(path.join(here, "system.mjs")).href + "?m5_splits_reg=" + Date.now();
  const { parseSplitsMsInput } = await import(modUrl);

  assert.deepEqual(parseSplitsMsInput("1e308") ?? [], [], '"1e308" must not overflow to Infinity/[null]');
  assert.equal(parseSplitsMsInput("1e308"), undefined);
  assert.deepEqual(parseSplitsMsInput("0.0001") ?? [], [], '"0.0001" must not round to 0');
  assert.equal(parseSplitsMsInput("0.0001"), undefined);
  assert.equal(parseSplitsMsInput("86400001"), undefined, "values > 86,400,000 ms must be rejected");
  assert.deepEqual(parseSplitsMsInput("86400000"), [86400000], "boundary 86,400,000 ms must be accepted");
  assert.deepEqual(
    parseSplitsMsInput("-5, NaN, Infinity, abc, 1234.5"),
    [1234.5],
    "mixed hostile tokens must filter to valid positive finite splits only",
  );

  const twoHundred = Array.from({ length: 200 }, (_, i) => String(i + 1)).join(", ");
  const capped = parseSplitsMsInput(twoHundred);
  assert.equal(capped.length, 64, "splitsMs must cap output length at 64");
  assert.equal(capped[0], 1);
  assert.equal(capped[63], 64);

  const serialized = JSON.stringify({
    huge: parseSplitsMsInput("1e308") ?? [],
    tiny: parseSplitsMsInput("0.0001") ?? [],
    mixed: parseSplitsMsInput("-5, NaN, Infinity, abc, 0, 1e308, 0.0001, 1234.5") ?? [],
    capped,
  });
  assert.ok(!serialized.includes("null"), "serialized splits must never contain null");
  assert.ok(!/\[0[,\]]|,0[,\]]/.test(serialized), "serialized splits must never contain 0");
});

test("R8 M5 regression: #btn-reset clears auto-submit dedupe state and concurrent triggerFirstLoadNoticeForCurrentLoad deduplicates cleanly (oracle: Findings #8 & #13)", async () => {
  const wasm4Manifest = fs.readFileSync(path.join(fixturesDir, "wasm4/manifest.json"), "utf8");
  const beaconRom = fs.readFileSync(path.join(fixturesDir, "wasm4/beacon.wasm"));

  let startCount = 0;
  const leaguePosts = [];

  const dom = createFakeDom({
    href: "https://id.test/try/system/wasm4/",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("wasm4/manifest.json")) {
        return new Response(wasm4Manifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("beacon.wasm")) {
        return new Response(beaconRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("/try/runs/start")) {
        startCount += 1;
        return Response.json({ ok: true });
      }
      if (s.includes("/frames")) {
        return Response.json({ ok: true });
      }
      if (s.includes("/verify")) {
        return Response.json({ ok: true, verificationTier: "verified_replay", score: 10 });
      }
      if (s.includes("/try/league/api") && init?.method === "POST") {
        leaguePosts.push(JSON.parse(init.body));
        return Response.json({ ok: true });
      }
      return Response.json({});
    },
  });

  try {
    const modUrl = pathToFileURL(path.join(here, "system.mjs")).href + "?m5_reset_reg=" + Date.now();
    const mod = await import(modUrl);
    for (let i = 0; i < 40 && !dom.document.getElementById("console-status")?.textContent.includes("Beacon"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }

    // 1. Concurrent triggerFirstLoadNoticeForCurrentLoad deduplicates synchronously before await resolves
    const [n1, n2] = await Promise.all([
      mod.triggerFirstLoadNoticeForCurrentLoad({ force: true }),
      mod.triggerFirstLoadNoticeForCurrentLoad(),
    ]);
    assert.equal(n1.shown, true);
    assert.deepEqual(n2, { shown: false, reason: "duplicate_load" });

    // 2. Hostile PB form submission never sends [null] splits or out-of-bounds bestLapMs/laps
    dom.document.getElementById("pb-board-id").value = "main";
    dom.document.getElementById("pb-metric").value = "timeMs";
    dom.document.getElementById("pb-value").value = "5500";
    dom.document.getElementById("pb-splits-ms").value = "1e308, 0.0001";
    dom.document.getElementById("pb-best-lap-ms").value = "999999999";
    dom.document.getElementById("pb-laps").value = "5000";
    dom.document.getElementById("btn-submit-self-reported").dispatchEvent({ type: "click" });
    for (let i = 0; i < 20 && leaguePosts.length < 1; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    assert.equal(leaguePosts.length, 1);
    assert.equal(leaguePosts[0].metrics.splitsMs, undefined, "overflow/underflow splits must be omitted, never [null]/[0]");
    assert.equal(leaguePosts[0].metrics.bestLapMs, undefined, "bestLapMs > 86,400,000 must be omitted");
    assert.equal(leaguePosts[0].metrics.laps, undefined, "laps > 1000 must be omitted");

    // 3. Auto-submit dedupe cleared by #btn-reset on identical (frameCount, terminalFrame, boardId)
    const auto1 = await mod.submitCurrentReplay({ trigger: "vm_halt" });
    assert.equal(auto1.ok, true, "first auto-submit must succeed");
    assert.equal(startCount, 1);

    const autoDup = await mod.submitCurrentReplay({ trigger: "vm_halt" });
    assert.deepEqual(autoDup, { ok: false, code: "duplicate_auto_submit" });
    assert.equal(startCount, 1);

    dom.document.getElementById("btn-reset").dispatchEvent({ type: "click" });
    const autoAfterReset = await mod.submitCurrentReplay({ trigger: "vm_halt" });
    assert.equal(autoAfterReset.ok, true, "#btn-reset must clear auto-submit dedupe state for a fresh run");
    assert.equal(startCount, 2);
  } finally {
    dom.restore();
  }
});

test("R8 M5 regression (Defect 1): normalizeVendoredCartridgeEntry, extractPublishedCartridgesFromStore, mergeAndFilterCartridges, and live activateStandardSystem preserve boolean enableTelemetry (oracle: Finding #11)", async () => {
  const wasm4ManifestParsed = JSON.parse(
    fs.readFileSync(path.join(fixturesDir, "wasm4/manifest.json"), "utf8"),
  );
  const wasm4ManifestOptOut = JSON.stringify(
    wasm4ManifestParsed.map((e) =>
      e.cartridgeId === "wasm4/beacon" ? { ...e, enableTelemetry: false } : e,
    ),
  );
  const beaconRom = fs.readFileSync(path.join(fixturesDir, "wasm4/beacon.wasm"));

  const uxnManifestParsed = JSON.parse(
    fs.readFileSync(path.join(fixturesDir, "uxn/manifest.json"), "utf8"),
  );
  const uxnManifestOptIn = JSON.stringify(
    uxnManifestParsed.map((e) =>
      e.cartridgeId === "uxn/beacon" ? { ...e, enableTelemetry: true } : e,
    ),
  );
  const uxnCore = fs.readFileSync(path.join(fixturesDir, "uxn/core/uxn_core.wasm"));
  const uxnRom = fs.readFileSync(path.join(fixturesDir, "uxn/beacon.rom"));

  const startHeaders = [];

  const dom = createFakeDom({
    href: "https://id.test/try/system/wasm4/",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("wasm4/manifest.json")) {
        return new Response(wasm4ManifestOptOut, {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (s.includes("beacon.wasm")) {
        return new Response(beaconRom, {
          status: 200,
          headers: { "content-type": "application/octet-stream" },
        });
      }
      if (s.includes("uxn/manifest.json")) {
        return new Response(uxnManifestOptIn, {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (s.includes("uxn_core.wasm")) {
        return new Response(uxnCore, {
          status: 200,
          headers: { "content-type": "application/wasm" },
        });
      }
      if (s.includes("beacon.rom")) {
        return new Response(uxnRom, {
          status: 200,
          headers: { "content-type": "application/octet-stream" },
        });
      }
      if (s.includes("/try/runs/start")) {
        startHeaders.push(JSON.parse(init.body)?.header ?? null);
        return Response.json({ ok: true });
      }
      if (s.includes("/frames")) {
        return Response.json({ ok: true });
      }
      if (s.includes("/verify")) {
        return Response.json({ ok: true, verificationTier: "verified_replay", score: null });
      }
      return Response.json({});
    },
  });

  try {
    const modUrl = pathToFileURL(path.join(here, "system.mjs")).href + "?m5_tel_preserve=" + Date.now();
    const mod = await import(modUrl);

    // 1. Unit checks: normalizeVendoredCartridgeEntry preserves boolean enableTelemetry & omits non-booleans
    const vendW4Off = mod.normalizeVendoredCartridgeEntry(
      { cartridgeId: "wasm4/no-tel", systemId: "wasm4", slug: "no-tel", title: "No Tel", enableTelemetry: false },
      "wasm4",
    );
    const vendUxnOn = mod.normalizeVendoredCartridgeEntry(
      { cartridgeId: "uxn/yes-tel", systemId: "uxn", slug: "yes-tel", title: "Yes Tel", enableTelemetry: true },
      "uxn",
    );
    const vendUxnQuirk = mod.normalizeVendoredCartridgeEntry(
      { cartridgeId: "uxn/quirk-tel", systemId: "uxn", slug: "quirk-tel", title: "Quirk Tel", quirks: { idTelemetryV1: true } },
      "uxn",
    );
    const vendNone = mod.normalizeVendoredCartridgeEntry(
      { cartridgeId: "wasm4/default-tel", systemId: "wasm4", slug: "default-tel", title: "Default", enableTelemetry: "yes" },
      "wasm4",
    );
    assert.equal(vendW4Off.enableTelemetry, false);
    assert.equal(vendUxnOn.enableTelemetry, true);
    assert.equal(vendUxnQuirk.enableTelemetry, true);
    assert.equal("enableTelemetry" in vendNone, false);

    // 2. Unit checks: extractPublishedCartridgesFromStore preserves top-level, cartridge.*, and launch.* enableTelemetry
    const pubEntries = mod.extractPublishedCartridgesFromStore(
      [
        { id: "pub-w4-off", kind: "cartridge", systemId: "wasm4", title: "W4 Off", enableTelemetry: false },
        { id: "pub-uxn-on", kind: "cartridge", systemId: "uxn", title: "Uxn On", enableTelemetry: true },
        { id: "pub-uxn-cart", kind: "cartridge", systemId: "uxn", title: "Uxn Cart", cartridge: { enableTelemetry: true } },
        { id: "pub-w4-launch", kind: "cartridge", systemId: "wasm4", title: "W4 Launch", launch: { enableTelemetry: false } },
        { id: "pub-w4-none", kind: "cartridge", systemId: "wasm4", title: "W4 None" },
      ],
      null,
    );
    assert.equal(pubEntries.find((e) => e.appId === "pub-w4-off")?.enableTelemetry, false);
    assert.equal(pubEntries.find((e) => e.appId === "pub-uxn-on")?.enableTelemetry, true);
    assert.equal(pubEntries.find((e) => e.appId === "pub-uxn-cart")?.enableTelemetry, true);
    assert.equal(pubEntries.find((e) => e.appId === "pub-w4-launch")?.enableTelemetry, false);
    assert.equal("enableTelemetry" in pubEntries.find((e) => e.appId === "pub-w4-none"), false);

    // 3. Merge preserves enableTelemetry across built-in / vendored / published
    const merged = mod.mergeAndFilterCartridges({
      builtIn: [{ cartridgeId: "wasm4/beacon", slug: "beacon", title: "Beacon", enableTelemetry: false }],
      vendored: [{ cartridgeId: "wasm4/beacon", systemId: "wasm4", slug: "beacon", title: "Beacon" }],
      published: [{ id: "p1", cartridgeId: "wasm4/beacon", slug: "beacon", title: "Beacon" }],
    });
    assert.equal(merged[0].enableTelemetry, false);

    // 4. Live DOM: wasm4 manifest enableTelemetry:false disables telemetry without user click
    for (let i = 0; i < 60 && !dom.document.getElementById("console-status")?.textContent.includes("Beacon"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    const telEl = dom.document.getElementById("toggle-vm-telemetry");
    assert.equal(telEl.checked, false, "wasm4 manifest enableTelemetry:false must uncheck #toggle-vm-telemetry");
    assert.equal(telEl.dataset.autoSynced, "1");
    assert.equal(telEl.dataset.userModified, undefined);
    const w4Res = await mod.submitCurrentReplay({ trigger: "manual" });
    assert.equal(w4Res.ok, true);
    assert.equal(
      startHeaders[startHeaders.length - 1]?.settings?.vm?.enableTelemetry ??
        startHeaders[startHeaders.length - 1]?.settings?.enableTelemetry,
      false,
      "wasm4 replay header must honor manifest enableTelemetry: false",
    );

    // 5. Live DOM: uxn manifest enableTelemetry:true enables telemetry without user click
    const sysSelect = dom.document.getElementById("system-select");
    sysSelect.value = "uxn";
    sysSelect.dispatchEvent({ type: "change" });
    for (let i = 0; i < 60 && dom.window.location.pathname !== "/try/system/uxn/"; i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    for (let i = 0; i < 60; i++) {
      const txt = dom.document.getElementById("console-status")?.textContent || "";
      if (txt.includes("Uxn") && txt.includes("Beacon")) break;
      await new Promise((r) => setTimeout(r, 20));
    }
    assert.equal(telEl.checked, true, "uxn manifest enableTelemetry:true must check #toggle-vm-telemetry");
    assert.equal(telEl.dataset.autoSynced, "1");
    assert.equal(telEl.dataset.userModified, undefined);
    const uxnRes = await mod.submitCurrentReplay({ trigger: "manual" });
    assert.equal(uxnRes.ok, true);
    assert.equal(
      startHeaders[startHeaders.length - 1]?.settings?.vm?.enableTelemetry ??
        startHeaders[startHeaders.length - 1]?.settings?.enableTelemetry,
      true,
      "uxn replay header must honor manifest enableTelemetry: true",
    );
  } finally {
    dom.restore();
  }
});

test("R8 M5 regression (Defect 2): per-systemId vmTelemetryUserOverrides prevents wasm4 OFF->ON toggle from leaking into uxn port 0xF0 and prevents uxn ON toggle from leaking into dos while preserving uxn opt-in on return (oracle: Finding #11)", async () => {
  const wasm4Manifest = fs.readFileSync(path.join(fixturesDir, "wasm4/manifest.json"), "utf8");
  const beaconRom = fs.readFileSync(path.join(fixturesDir, "wasm4/beacon.wasm"));
  const dosManifest = fs.readFileSync(path.join(fixturesDir, "dos/manifest.json"), "utf8");
  const dosCore = fs.readFileSync(path.join(fixturesDir, "dos/core/dos_core.wasm"));
  const dosCom = fs.readFileSync(path.join(fixturesDir, "dos/homebrew.com"));
  const uxnManifest = fs.readFileSync(path.join(fixturesDir, "uxn/manifest.json"), "utf8");
  const uxnCore = fs.readFileSync(path.join(fixturesDir, "uxn/core/uxn_core.wasm"));
  const uxnRom = fs.readFileSync(path.join(fixturesDir, "uxn/beacon.rom"));

  const startHeaders = [];

  const dom = createFakeDom({
    href: "https://id.test/try/system/wasm4/",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("wasm4/manifest.json")) {
        return new Response(wasm4Manifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("beacon.wasm")) {
        return new Response(beaconRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("dos/manifest.json")) {
        return new Response(dosManifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("dos_core.wasm")) {
        return new Response(dosCore, { status: 200, headers: { "content-type": "application/wasm" } });
      }
      if (s.includes("homebrew.com")) {
        return new Response(dosCom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("uxn/manifest.json")) {
        return new Response(uxnManifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("uxn_core.wasm")) {
        return new Response(uxnCore, { status: 200, headers: { "content-type": "application/wasm" } });
      }
      if (s.includes("beacon.rom")) {
        return new Response(uxnRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("/try/runs/start")) {
        startHeaders.push(JSON.parse(init.body)?.header ?? null);
        return Response.json({ ok: true });
      }
      if (s.includes("/frames")) {
        return Response.json({ ok: true });
      }
      if (s.includes("/verify")) {
        return Response.json({ ok: true, verificationTier: "verified_replay", score: null });
      }
      return Response.json({});
    },
  });

  const switchAndWait = async (sysId, expectedStatusSubstr) => {
    const sysSelect = dom.document.getElementById("system-select");
    sysSelect.value = sysId;
    sysSelect.dispatchEvent({ type: "change" });
    for (let i = 0; i < 60 && dom.window.location.pathname !== `/try/system/${sysId}/`; i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    for (let i = 0; i < 60; i++) {
      const txt = dom.document.getElementById("console-status")?.textContent || "";
      if (txt.includes(expectedStatusSubstr) && !txt.includes("Loading")) return txt;
      await new Promise((r) => setTimeout(r, 20));
    }
    return dom.document.getElementById("console-status")?.textContent || "";
  };

  try {
    const modUrl = pathToFileURL(path.join(here, "system.mjs")).href + "?m5_tel_scope=" + Date.now();
    const mod = await import(modUrl);
    for (let i = 0; i < 60 && !dom.document.getElementById("console-status")?.textContent.includes("Beacon"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }

    const telEl = dom.document.getElementById("toggle-vm-telemetry");
    assert.equal(telEl.checked, true);

    // 1. Toggle OFF then back ON while on wasm4
    telEl.checked = false;
    telEl.dispatchEvent({ type: "change" });
    telEl.checked = true;
    telEl.dispatchEvent({ type: "change" });
    assert.equal(telEl.dataset.userModified, "1");
    assert.equal(telEl.dataset.autoSynced, undefined);

    // 2. Switch wasm4 -> uxn: MUST NOT leak wasm4 override into uxn port 0xF0
    await switchAndWait("uxn", "Uxn");
    assert.equal(telEl.checked, false, "uxn must stay unchecked after wasm4 OFF->ON toggle");
    assert.equal(telEl.dataset.autoSynced, "1");
    assert.equal(telEl.dataset.userModified, undefined);
    const uxnSafeRes = await mod.submitCurrentReplay({ trigger: "manual" });
    assert.equal(uxnSafeRes.ok, true);
    assert.equal(
      startHeaders[startHeaders.length - 1]?.settings?.vm?.enableTelemetry ??
        startHeaders[startHeaders.length - 1]?.settings?.enableTelemetry,
      false,
      "uxn replay header must keep enableTelemetry: false after wasm4 OFF->ON toggle",
    );

    // 3. Explicitly opt in on uxn, then switch uxn -> dos: dos MUST stay false
    telEl.checked = true;
    telEl.dispatchEvent({ type: "change" });
    assert.equal(telEl.dataset.userModified, "1");

    await switchAndWait("dos", "VGA");
    assert.equal(telEl.checked, false, "switching uxn (opted-in) -> dos must keep dos unchecked");
    assert.equal(telEl.dataset.autoSynced, "1");
    assert.equal(telEl.dataset.userModified, undefined);
    const dosRes = await mod.submitCurrentReplay({ trigger: "manual" });
    assert.equal(dosRes.ok, true);
    assert.equal(
      startHeaders[startHeaders.length - 1]?.settings?.vm?.enableTelemetry ??
        startHeaders[startHeaders.length - 1]?.settings?.enableTelemetry,
      false,
      "dos replay header must stay enableTelemetry: false after uxn opt-in",
    );

    // 4. Switch dos -> uxn: uxn MUST preserve user's explicit opt-in
    await switchAndWait("uxn", "Uxn");
    assert.equal(telEl.checked, true, "returning to uxn must preserve user's explicit uxn opt-in");
    assert.equal(telEl.dataset.userModified, "1");
    assert.equal(telEl.dataset.autoSynced, undefined);
    const uxnOptInRes = await mod.submitCurrentReplay({ trigger: "manual" });
    assert.equal(uxnOptInRes.ok, true);
    assert.equal(
      startHeaders[startHeaders.length - 1]?.settings?.vm?.enableTelemetry ??
        startHeaders[startHeaders.length - 1]?.settings?.enableTelemetry,
      true,
      "uxn replay header must preserve enableTelemetry: true on return from dos",
    );

    // 5. Switch uxn -> wasm4 -> uxn: both per-system overrides remain preserved independently
    await switchAndWait("wasm4", "WASM-4");
    assert.equal(telEl.checked, true, "wasm4 must preserve its own override");
    assert.equal(telEl.dataset.userModified, "1");
    await switchAndWait("uxn", "Uxn");
    assert.equal(telEl.checked, true, "uxn must still preserve its explicit opt-in across uxn -> wasm4 -> uxn");
    assert.equal(telEl.dataset.userModified, "1");
  } finally {
    dom.restore();
  }
});

test("R8 M6 regression: selectReplayRomUploadStrategy uploads non-vendored published cartridges via inline_base64/binary_put while keeping vendored server_resolved (oracle: Challenger B)", async () => {
  const modUrl = pathToFileURL(path.join(here, "system.mjs")).href + "?m6_rom_strategy=" + Date.now();
  const { selectReplayRomUploadStrategy } = await import(modUrl);

  const MIB = 1024 * 1024;
  // Published non-vendored cartridges must supply ROM bytes rather than relying on vendored server_resolved
  assert.equal(
    selectReplayRomUploadStrategy({ isVendored: false, isPublished: true, romByteLength: 4096 }),
    "inline_base64",
    "published non-vendored <= 4 MiB ROM must use inline_base64",
  );
  assert.equal(
    selectReplayRomUploadStrategy({ isVendored: false, isPublished: true, romByteLength: 4 * MIB }),
    "inline_base64",
    "published non-vendored == 4 MiB ROM must use inline_base64",
  );
  assert.equal(
    selectReplayRomUploadStrategy({ isVendored: false, isPublished: true, romByteLength: 4 * MIB + 1 }),
    "binary_put",
    "published non-vendored > 4 MiB ROM must use binary_put",
  );
  assert.equal(
    selectReplayRomUploadStrategy({ isVendored: false, isPublished: true, romByteLength: 16 * MIB }),
    "binary_put",
    "published non-vendored == 16 MiB ROM must use binary_put",
  );
  assert.equal(
    selectReplayRomUploadStrategy({ isVendored: false, isPublished: true, romByteLength: 16 * MIB + 1 }),
    "too_large",
    "published non-vendored > 16 MiB ROM must return too_large",
  );
  assert.equal(
    selectReplayRomUploadStrategy({ isVendored: false, isPublished: true, romByteLength: 0 }),
    "none",
    "published non-vendored empty ROM must return none",
  );

  // Vendored cartridges continue to use server_resolved regardless of isPublished
  assert.equal(
    selectReplayRomUploadStrategy({ isVendored: true, isPublished: false, romByteLength: 4096 }),
    "server_resolved",
  );
  assert.equal(
    selectReplayRomUploadStrategy({ isVendored: true, isPublished: true, romByteLength: 4096 }),
    "server_resolved",
  );
});




