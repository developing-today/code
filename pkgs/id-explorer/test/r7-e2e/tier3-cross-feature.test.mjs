// Round 7 Opaque-Box E2E — Tier 3 Cross-Feature End-to-End Integration Journey
// Every test names its oracle per doc/agents/testing-doctrine.md.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";

import { catalogDb } from "../catalog-db.mjs";
import { storeActor, storeCatalog, storeResponse } from "../../src/store.mjs";
import { SuperWorld } from "../../super/world.mjs";
import { WAREHOUSE_H, WAREHOUSE_W } from "../../super/tube.mjs";
import { showWebNoticeToast } from "../../platforms/first-load-notice.mjs";
import { maybeShowFirstLoadNotice } from "../../system/system.mjs";

const ORIGIN = "https://id.test";
const OWNER = "owner@example.org";
const MEMBER = "indie-author@example.org";
const GUEST = { id: "u-" + "0".repeat(64), admin: false, guest: true };
const ASSETS = { fetch: () => new Response(null, { status: 404 }) };

function sha256Hex(buf) {
  return createHash("sha256").update(buf).digest("hex");
}

function makeMemoryStorage() {
  const map = new Map();
  return {
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => map.set(String(k), String(v)),
    removeItem: (k) => map.delete(String(k)),
  };
}

function makeMockDom() {
  const createEl = (tag) => {
    const attrs = new Map();
    const children = [];
    const node = {
      tagName: tag.toUpperCase(),
      className: "",
      style: {},
      parentNode: null,
      ownerDocument: null,
      _text: "",
      setAttribute(k, v) {
        attrs.set(String(k), String(v));
      },
      getAttribute(k) {
        return attrs.get(String(k)) ?? null;
      },
      appendChild(child) {
        child.parentNode = node;
        children.push(child);
        return child;
      },
      removeChild(child) {
        const idx = children.indexOf(child);
        if (idx >= 0) {
          children.splice(idx, 1);
          child.parentNode = null;
        }
        return child;
      },
      remove() {
        if (node.parentNode) node.parentNode.removeChild(node);
      },
      addEventListener() {},
      removeEventListener() {},
      get children() {
        return children;
      },
      get textContent() {
        return this._text + children.map((c) => c.textContent).join("");
      },
      set textContent(v) {
        this._text = String(v);
        children.length = 0;
      },
    };
    return node;
  };
  const doc = {
    createElement(tag) {
      const el = createEl(tag);
      el.ownerDocument = doc;
      return el;
    },
    createTextNode(text) {
      return { textContent: String(text), parentNode: null };
    },
  };
  const win = {
    addEventListener() {},
    removeEventListener() {},
    requestAnimationFrame: () => 1,
    cancelAnimationFrame() {},
    navigator: { getGamepads: () => [] },
  };
  doc.defaultView = win;
  return { doc, win, container: doc.createElement("div") };
}

function findAll(root, pred, acc = []) {
  if (!root) return acc;
  if (pred(root)) acc.push(root);
  for (const child of root.children || []) {
    findAll(child, pred, acc);
  }
  return acc;
}

function callStore(db, actor, cmdOrQuery) {
  if (typeof cmdOrQuery === "string") {
    return storeResponse(new Request(ORIGIN + "/try/store/api" + cmdOrQuery), db, actor, ASSETS);
  }
  return storeResponse(
    new Request(ORIGIN + "/try/store/api", {
      method: "POST",
      headers: { origin: ORIGIN, "content-type": "application/json" },
      body: JSON.stringify(cmdOrQuery),
    }),
    db,
    actor,
    ASSETS,
  );
}

test("Cross-Feature E2E: publish third-party cartridge -> auto-create cabinet preserving repo cabinets -> sync to SuperWorld -> in-world pickup/drop persists back to Catalog DO -> first-load notice shows third-party copyright + clickable license link (oracle: R7 full vertical journey)", async (t) => {
  const sqlite = await import("node:sqlite").catch(() => null);
  if (!sqlite) return t.skip("Requires built-in node:sqlite");

  const catDb = catalogDb();
  t.after(catDb.close);
  const worldDb = new sqlite.DatabaseSync(":memory:");
  t.after(() => worldDb.close());

  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);

  // Step 1: User publishes a third-party NES cartridge with commit-pinned upstreamUrl and MIT license
  const commitSha = "d".repeat(40);
  const romBytes = Buffer.from("NES\x1a" + "\x01\x01\x00\x00" + "R7E2E".repeat(16));
  const cartSha = sha256Hex(romBytes);
  const upstreamUrl = `https://github.com/starlight-homebrew/nebula-runner/tree/${commitSha}`;

  const pubRes = await callStore(catDb, member, {
    op: "publish",
    listing: {
      kind: "cartridge",
      namespace: member.id,
      name: "Nebula Runner NES",
      title: "Nebula Runner",
      description: "Third-party homebrew NES cartridge published via Launchpad.",
      platforms: ["Web"],
      version: "1.0.0",
      topology: "local",
      primaryGenre: "arcade",
      systemId: "nes",
      cartridgeSha256: cartSha,
      spdx: "MIT",
      licenseState: "declared",
      upstreamUrl,
      upstreamRevision: commitSha,
    },
    filename: "nebula-runner.nes",
    base64: romBytes.toString("base64"),
  });
  assert.equal(pubRes.status, 200, "Publishing third-party cartridge must succeed");
  const pubBody = await pubRes.json();
  const cartId = pubBody.id;
  assert.ok(cartId, "Publish response must include listing id");
  assert.equal(pubBody.placement.kind, "cartridge");
  assert.equal(pubBody.placement.vmFamily, "nes");
  assert.equal(pubBody.placement.origin, "web");

  // Step 2: Verify built-in repo cabinets were NOT hidden on cold-boot publish
  const plRes1 = await callStore(catDb, GUEST, "?placements=1");
  assert.equal(plRes1.status, 200);
  const plBody1 = await plRes1.json();
  const placedIds = new Set(plBody1.placements.map((p) => p.id));
  assert.ok(placedIds.has(cartId), "Published cartridge must be in Warehouse placements");
  assert.ok(
    plBody1.placements.length >= 380,
    `Built-in repo cabinets must be preserved after publish (got ${plBody1.placements.length})`,
  );
  assert.ok(placedIds.has("asteroids") && placedIds.has("chess"), "Built-in repo cabinets must remain visible");

  // Step 3: Wire SuperWorld DO with STORE binding pointing at Catalog DO (mirrors PublicLaunchpad.fetch)
  const storeStub = {
    async fetch(reqOrUrl, init) {
      const req = reqOrUrl instanceof Request ? reqOrUrl : new Request(reqOrUrl, init);
      const url = new URL(req.url);
      if (url.pathname === "/internal/warehouse/state" && req.method === "GET") {
        const catalog = storeCatalog(catDb);
        const placements = catDb.transactionSync(() => catalog.listPlacements().placements);
        const arcadeLayout = catalog.getArcadeLayout().slots;
        return Response.json({ ok: true, placements, arcadeLayout });
      }
      if (url.pathname === "/internal/warehouse/writeback" && req.method === "POST") {
        const body = await req.json();
        const catalog = storeCatalog(catDb);
        if (body?.kind === "arcade-layout") {
          const res = catDb.transactionSync(() =>
            catalog.applyExternalArcadeLayout(body.slots ?? null, String(body.actor || "super-world")),
          );
          return Response.json(res);
        }
        if (body?.kind === "placements") {
          const res = catDb.transactionSync(() =>
            catalog.applyExternalPlacements(body.placements ?? [], {
              history: body.history ?? [],
              replace: body.replace === true,
            }),
          );
          return Response.json(res);
        }
        return Response.json({ error: "Unknown writeback kind" }, { status: 400 });
      }
      const mappedUrl = url.pathname.startsWith("/try/store/api")
        ? req.url
        : `${ORIGIN}/try/store/api${url.search}`;
      const bodyText = req.method === "POST" ? await req.text() : undefined;
      return storeResponse(
        new Request(mappedUrl, {
          method: req.method,
          headers: { origin: ORIGIN, "content-type": "application/json" },
          ...(bodyText !== undefined ? { body: bodyText } : {}),
        }),
        catDb,
        admin,
        ASSETS,
      );
    },
  };
  const env = { STORE: { idFromName: () => "catalog-id", get: () => storeStub } };
  const sql = { exec: (query, ...args) => worldDb.prepare(query).all(...args) };
  const visitors = [];
  const pendingWaitUntil = [];
  const ctx = {
    storage: { sql, transactionSync: (fn) => fn() },
    getWebSockets: () => visitors,
    waitUntil: (p) => pendingWaitUntil.push(Promise.resolve(p)),
  };
  const world = new SuperWorld(ctx, env);

  let att = { player: { x: 0, y: 0, id: admin.id }, user: admin.id, tokens: 35, at: Date.now(), rootAdmin: true };
  const adminWs = {
    packets: [],
    readyState: 1,
    deserializeAttachment: () => structuredClone(att),
    serializeAttachment: (x) => {
      att = structuredClone(x);
    },
    send: (x) => adminWs.packets.push(JSON.parse(x)),
    close() {
      this.readyState = 3;
    },
  };
  visitors.push(adminWs);

  let reqId = 1;
  async function sendAdmin(payload) {
    const request = reqId++;
    await world.webSocketMessage(adminWs, JSON.stringify({ type: "admin", request, ...payload }));
    if (pendingWaitUntil.length > 0) {
      await Promise.all(pendingWaitUntil.splice(0));
    }
    return adminWs.packets.find((m) => m.type === "admin" && m.request === request);
  }

  // SuperWorld lazily hydrates from Catalog DO and sees the newly published cartridge cabinet
  const hydrated = await sendAdmin({ op: "cabinet-list" });
  assert.equal(hydrated.ok, true);
  assert.ok(
    hydrated.placements.some((p) => p.id === cartId),
    "SuperWorld must hydrate the newly published cartridge cabinet from Catalog DO",
  );

  // Step 4: Admin picks up and drops the cartridge cabinet at a new Warehouse position
  const dropX = 2 * WAREHOUSE_W + 333.5;
  const dropY = -1 * WAREHOUSE_H - 188.25;
  const pickRes = await sendAdmin({ op: "cabinet-pickup", cabinetId: cartId });
  assert.equal(pickRes.ok, true);
  const dropRes = await sendAdmin({ op: "cabinet-drop", cabinetId: cartId, x: dropX, y: dropY });
  assert.equal(dropRes.ok, true);

  // Verify the drop persisted back to Catalog DO
  const plRes2 = await callStore(catDb, GUEST, "?placements=1");
  const plBody2 = await plRes2.json();
  const persisted = plBody2.placements.find((p) => p.id === cartId);
  assert.ok(persisted, "Cartridge cabinet must remain in Catalog DO after in-world drop");
  assert.equal(persisted.worldPos.x, dropX, "In-world drop X must persist back to Catalog DO");
  assert.equal(persisted.worldPos.y, dropY, "In-world drop Y must persist back to Catalog DO");

  // Step 5: Launching cartridge in /try/system/ displays third-party copyright + clickable license link
  const dom = makeMockDom();
  const storage = makeMemoryStorage();
  const noticeRes = await maybeShowFirstLoadNotice({
    container: dom.container,
    storage,
    sys: { id: "nes", displayName: "NES" },
    cartEntry: {
      title: "Nebula Runner",
      spdx: "MIT",
      author: "Starlight Homebrew",
      copyright: "Copyright (c) 2025 Starlight Homebrew",
      upstreamUrl,
    },
    loadNoticeModule: async () => ({
      isFirstLoadNoticeHidden: () => false,
      showWebNoticeToast: (opts) =>
        showWebNoticeToast({ ...opts, document: dom.doc, window: dom.win, autoDismissMs: 0 }),
    }),
  });
  assert.equal(noticeRes.shown, true);

  const fullText = dom.container.textContent;
  assert.ok(fullText.includes("Starlight Homebrew"), `Notice must display third-party copyright, got: ${fullText}`);
  assert.equal(
    fullText.toLowerCase().includes("developing.today"),
    false,
    `Third-party cartridge notice must not hardcode developing.today, got: ${fullText}`,
  );

  const licenseLinks = findAll(
    dom.container,
    (el) => el.tagName === "A" && el.getAttribute?.("data-notice-link") === "license",
  );
  assert.equal(licenseLinks.length, 1, "First-load notice must render clickable <a data-notice-link='license'>");
  assert.match(licenseLinks[0].getAttribute("href") || "", /^https:\/\//);
});
