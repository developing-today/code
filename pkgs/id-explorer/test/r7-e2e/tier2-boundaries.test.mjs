// Round 7 Opaque-Box E2E — Tier 2 Boundary, Safety & Stress Verification
// Every test names its oracle per doc/agents/testing-doctrine.md.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";

import {
  ALL_25_SYSTEMS,
  ID_EXPLORER_ROOT,
  POSITIVE_FIXTURES,
  createSystemAdapter,
  loadFixtureBytes,
} from "../r6-e2e/harness.mjs";
import { catalogDb } from "../catalog-db.mjs";
import { storeActor, storeResponse } from "../../src/store.mjs";
import { VM_CORE_SYSTEM_MAP } from "../../src/vm-score-verifier.mjs";
import {
  showSuperFirstLoadNotice,
  showWebNoticeToast,
} from "../../platforms/first-load-notice.mjs";
import * as warehouseSim from "../../warehouse-sim/app.mjs";

const ORIGIN = "https://id.test";
const OWNER = "owner@example.org";
const MEMBER = "creator@example.org";
const GUEST = { id: "u-" + "0".repeat(64), admin: false, guest: true };
const ASSETS = { fetch: () => new Response(null, { status: 404 }) };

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

// ---------------------------------------------------------------------------
// Boundary 1: Out-of-bounds writeMemory (-1, memorySize, NaN, Infinity)
// ---------------------------------------------------------------------------

test("Boundary 1 (G5): out-of-bounds (-1, memorySize, NaN, Infinity) writeMemory returns false without throwing on all 25 VMs (oracle: PROJECT_R7 G5 safety contract)", async () => {
  const failures = [];

  for (const sysId of ALL_25_SYSTEMS) {
    try {
      const extraOpts = {};
      if (VM_CORE_SYSTEM_MAP[sysId]) {
        const coreBuf = readFileSync(resolve(ID_EXPLORER_ROOT, "src", VM_CORE_SYSTEM_MAP[sysId]));
        extraOpts.coreWasmBytes = new Uint8Array(coreBuf.buffer, coreBuf.byteOffset, coreBuf.byteLength);
      }
      const adapter = await createSystemAdapter(sysId, { extraOpts });
      const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
      await adapter.load(rom);

      if (typeof adapter.writeMemory !== "function") {
        failures.push(`${sysId}: missing writeMemory`);
        continue;
      }

      const dbgState = typeof adapter.getDebugState === "function" ? adapter.getDebugState() : null;
      const reportedMemSize =
        Number.isInteger(dbgState?.memorySize) && dbgState.memorySize > 0
          ? dbgState.memorySize
          : Number.isInteger(dbgState?.ramSize) && dbgState.ramSize > 0
            ? dbgState.ramSize
            : 0x10000000;

      const badOffsets = [-1, reportedMemSize, reportedMemSize + 4096, Number.NaN, Number.POSITIVE_INFINITY, -0x1000];
      for (const badOffset of badOffsets) {
        let res;
        try {
          res = adapter.writeMemory(badOffset, 0xaa);
        } catch (err) {
          failures.push(`${sysId}: writeMemory(${String(badOffset)}, 0xaa) threw ${err?.message || err}`);
          continue;
        }
        const rejected = res === false || res?.ok === false;
        if (!rejected) {
          failures.push(
            `${sysId}: writeMemory(${String(badOffset)}, 0xaa) should return false/{ok:false}, got ${JSON.stringify(res)}`,
          );
        }
      }
    } catch (err) {
      failures.push(`${sysId}: setup threw ${err?.message || err}`);
    }
  }

  assert.deepEqual(
    failures,
    [],
    `Out-of-bounds writeMemory boundary violations (${failures.length}):\n${failures.join("\n")}`,
  );
});

// ---------------------------------------------------------------------------
// Boundary 2: Unsafe javascript:/data:/vbscript: licenseUrl rejected cleanly
// ---------------------------------------------------------------------------

test("Boundary 2 (G2A): unsafe javascript:/data:/vbscript:/credentialed licenseUrl is rejected cleanly in first-load-notice.mjs (oracle: XSS URL sanitization)", () => {
  const unsafeUrls = [
    "javascript:alert(1)",
    "JAVASCRIPT:void(0)",
    "data:text/html,<script>alert(1)</script>",
    "vbscript:msgbox(1)",
    "https://user:pass@evil.example.org/LICENSE",
    "https://example.org/LICENSE\nInjected",
    "file:///etc/passwd",
  ];

  for (const badUrl of unsafeUrls) {
    for (const mode of ["super", "web"]) {
      const dom = makeMockDom();
      const storage = makeMemoryStorage();
      const opts = {
        container: dom.container,
        document: dom.doc,
        window: dom.win,
        storage,
        title: "Adversarial Notice",
        license: "Custom-Unknown-License",
        licenseUrl: badUrl,
        author: "Tester",
        copyright: "Copyright Tester",
        autoDismissMs: 0,
      };
      const handle = mode === "super" ? showSuperFirstLoadNotice(opts) : showWebNoticeToast(opts);
      const anchors = findAll(dom.container, (el) => el.tagName === "A");
      for (const a of anchors) {
        const href = String(a.getAttribute("href") || "");
        assert.notEqual(href, badUrl, `${mode} notice must never render unsafe licenseUrl: ${badUrl}`);
        assert.match(
          href,
          /^https?:\/\//i,
          `${mode} notice anchor href must be strictly http(s)://, got: ${href}`,
        );
        assert.equal(
          /^(?:javascript|data|vbscript|file):/i.test(href),
          false,
          `${mode} notice must never render dangerous scheme in href: ${href}`,
        );
      }
      handle.dismiss();
    }
  }
});

// ---------------------------------------------------------------------------
// Boundary 3: Duplicate publish / reroll maintains zero duplicate cabinets
// ---------------------------------------------------------------------------

test("Boundary 3 (G7): duplicate publish and warehouse reroll maintain zero duplicate cabinets or slot collisions (oracle: Area 8 & 11 uniqueness invariant)", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const admin = await storeActor("issuer/admin", OWNER, OWNER);
  const member = await storeActor("issuer/member", MEMBER, OWNER, MEMBER);

  // Publish v1.0.0
  const pub1 = await callStore(db, member, {
    op: "publish",
    listing: {
      kind: "app",
      namespace: member.id,
      name: "Dup Guard App",
      description: "First release",
      platforms: ["Web"],
      version: "1.0.0",
      topology: "local",
      primaryGenre: "arcade",
    },
    filename: "dup-v1.html",
    base64: Buffer.from("<h1>v1</h1>").toString("base64"),
  });
  assert.equal(pub1.status, 200);
  const body1 = await pub1.json();

  // Publish v1.1.0 of the same listing
  const pub2 = await callStore(db, member, {
    op: "publish",
    listing: {
      kind: "app",
      namespace: member.id,
      name: "Dup Guard App",
      description: "Second release",
      platforms: ["Web"],
      version: "1.1.0",
      topology: "local",
      primaryGenre: "arcade",
    },
    filename: "dup-v2.html",
    base64: Buffer.from("<h1>v2</h1>").toString("base64"),
  });
  assert.equal(pub2.status, 200);
  const body2 = await pub2.json();
  assert.equal(body2.id, body1.id, "Republishing same app must reuse listing ID");

  // Trigger admin warehouse reroll
  const rerollRes = await callStore(db, admin, {
    op: "cabinet_reroll",
    includeSeeds: false,
    seed: "r7-boundary-reroll",
  });
  assert.equal(rerollRes.status, 200, "Admin cabinet_reroll must succeed");

  const plRes = await callStore(db, GUEST, "?placements=1");
  assert.equal(plRes.status, 200);
  const { placements } = await plRes.json();

  const seenIds = new Set();
  const seenSlots = new Set();
  for (const p of placements) {
    assert.equal(seenIds.has(p.id), false, `Duplicate cabinet ID found in Warehouse: ${p.id}`);
    seenIds.add(p.id);
    const slotKey = `${p.slot.x},${p.slot.y},${p.slot.slotIndex}`;
    assert.equal(seenSlots.has(slotKey), false, `Duplicate slot collision at ${slotKey} for ${p.id}`);
    seenSlots.add(slotKey);
  }
  assert.ok(seenIds.has(body1.id), "Published app must appear exactly once after reroll");
});

// ---------------------------------------------------------------------------
// Boundary 4: 100x warehouse-sim preset caps/batches cleanly without hanging
// ---------------------------------------------------------------------------

test("Boundary 4 (G8): 100x warehouse-sim scale preset caps/batches cleanly without hanging or NaN coordinates (oracle: PROJECT_R7 G8)", async () => {
  const ctrl = warehouseSim.createSimController({
    ...warehouseSim.DEFAULT_SIM_CONFIG,
    seed: "r7-100x-boundary",
  });

  const t0 = performance.now();
  if (typeof ctrl.startPreset === "function" && typeof ctrl.advancePresetBatch === "function") {
    ctrl.startPreset("100x");
    // Advance bounded progressive batches (simulating rAF frames) to verify fast non-hanging batching
    for (let i = 0; i < 6; i += 1) {
      ctrl.advancePresetBatch(120, 14);
    }
  } else if (typeof ctrl.applyScalePreset === "function") {
    await ctrl.applyScalePreset("100x");
  } else if (typeof ctrl.setScalePreset === "function") {
    await ctrl.setScalePreset("100x");
  } else if (typeof warehouseSim.applyScalePreset === "function") {
    await warehouseSim.applyScalePreset(ctrl, "100x");
  } else {
    assert.fail(
      "warehouse-sim/app.mjs must expose a scale preset method (startPreset / applyScalePreset / setScalePreset) supporting 100x",
    );
  }
  const elapsedMs = performance.now() - t0;

  assert.ok(elapsedMs < 10_000, `100x preset took too long (${elapsedMs.toFixed(1)}ms); must cap/batch cleanly`);
  const snap = typeof ctrl.getSnapshot === "function" ? ctrl.getSnapshot() : ctrl.getState();
  const placements = Array.isArray(snap.cabinets)
    ? snap.cabinets
    : Object.values(snap.placements ?? {});
  assert.ok(placements.length > 0, "100x preset must place cabinets");
  for (const p of placements.slice(0, 200)) {
    const wx = p.worldPos?.x ?? p.x;
    const wy = p.worldPos?.y ?? p.y;
    assert.ok(Number.isFinite(wx) && Number.isFinite(wy), `Non-finite worldPos for ${p.id}`);
  }
});
