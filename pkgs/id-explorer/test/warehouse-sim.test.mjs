// Headless Node tests for the Interactive Warehouse Placement Map Simulator
// (pkgs/id-explorer/warehouse-sim/{index.html,style.css,app.mjs}).
// Every test names its oracle per doc/agents/testing-doctrine.md.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  VM_FAMILIES,
  SCALE_PRESETS,
  DEFAULT_SIM_CONFIG,
  generateNextCabinetDescriptor,
  toEngineOptions,
  createSimController,
  worldToScreen,
  screenToWorld,
  renderWarehouseMap,
  mountWarehouseSim,
} from "../warehouse-sim/app.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function createMockCanvasCtx() {
  const ops = [];
  const state = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    globalAlpha: 1,
    font: "",
  };
  const ctx = new Proxy(state, {
    get(target, prop) {
      if (prop in target) return target[prop];
      if (prop === "ops") return ops;
      return (...args) => {
        for (const a of args) {
          if (typeof a === "number") {
            assert.ok(Number.isFinite(a), `Canvas op ${String(prop)} received non-finite coordinate: ${a}`);
          }
        }
        ops.push([String(prop), ...args]);
      };
    },
    set(target, prop, value) {
      target[prop] = value;
      return true;
    },
  });
  return ctx;
}

test("Oracle: headless Node import safety & required exports", () => {
  assert.equal(typeof document, "undefined");
  assert.equal(VM_FAMILIES.length, 25);
  assert.equal(typeof DEFAULT_SIM_CONFIG.seed, "string");
  assert.equal(typeof generateNextCabinetDescriptor, "function");
  assert.equal(typeof toEngineOptions, "function");
  assert.equal(typeof createSimController, "function");
  assert.equal(typeof worldToScreen, "function");
  assert.equal(typeof screenToWorld, "function");
  assert.equal(typeof renderWarehouseMap, "function");
  assert.equal(typeof mountWarehouseSim, "function");
});

test("Oracle: cabinet descriptor generator determinism, ratios, activeVmFamilies & VM-host invariant", () => {
  const a1 = generateNextCabinetDescriptor(7, DEFAULT_SIM_CONFIG);
  const a2 = generateNextCabinetDescriptor(7, DEFAULT_SIM_CONFIG);
  const b1 = generateNextCabinetDescriptor(7, { ...DEFAULT_SIM_CONFIG, seed: "other-seed" });
  assert.deepEqual(a1, a2);
  assert.notEqual(a1.seed, b1.seed);

  // Verify ratios & VM-host invariant across 400 generated cabinets
  const activeVms = ["chip8", "nes", "pico8"];
  const cfg = {
    ...DEFAULT_SIM_CONFIG,
    activeVmFamilies: activeVms,
    ratios: {
      repoRoc: 40,
      repoCustomWasm: 10,
      repoCartridge: 20,
      webRoc: 15,
      webCustomWasm: 5,
      webCartridge: 10,
      vmHostProb: 0.25,
    },
  };

  let repoCount = 0;
  let webCount = 0;
  let vmHostCount = 0;
  let cartCount = 0;

  for (let i = 0; i < 400; i++) {
    const d = generateNextCabinetDescriptor(i, cfg);
    if (d.origin === "repo") repoCount++;
    else webCount++;

    if (d.isVmHost) {
      vmHostCount++;
      assert.ok(
        d.kind === "roc" || d.kind === "custom-wasm",
        `VM host cabinet must have kind roc or custom-wasm, got ${d.kind}`,
      );
      assert.equal(d.vmFamily, null, "VM host cabinet must have vmFamily === null");
    }
    if (d.kind === "cartridge") {
      cartCount++;
      assert.equal(d.isVmHost, false);
      assert.ok(activeVms.includes(d.vmFamily), `Cartridge vmFamily "${d.vmFamily}" not in activeVmFamilies`);
    }
  }

  assert.ok(repoCount > 220 && repoCount < 340, `Expected ~70% repo, got ${repoCount}/400`);
  assert.ok(webCount > 60 && webCount < 180, `Expected ~30% web, got ${webCount}/400`);
  assert.ok(cartCount > 70 && cartCount < 170, `Expected ~30% cartridges, got ${cartCount}/400`);
  assert.ok(vmHostCount > 25, `Expected ~25% of non-cartridges to be VM hosts, got ${vmHostCount}`);

  // Zeroing web ratios yields 100% repo cabinets
  const repoOnlyCfg = {
    ...DEFAULT_SIM_CONFIG,
    ratios: { repoRoc: 50, repoCustomWasm: 20, repoCartridge: 30, webRoc: 0, webCustomWasm: 0, webCartridge: 0, vmHostProb: 0.1 },
  };
  for (let i = 0; i < 50; i++) {
    assert.equal(generateNextCabinetDescriptor(i, repoOnlyCfg).origin, "repo");
  }
});

test("Oracle: 1-placement-per-tick stepping, immutability, reset, rerollAll & config updates", () => {
  const ctrl = createSimController({ seed: "ctrl-test-1" });
  assert.equal(ctrl.getSnapshot().tick, 0);
  assert.equal(ctrl.getSnapshot().placements.length, 0);

  ctrl.step(1);
  const s1 = ctrl.getSnapshot();
  assert.equal(s1.tick, 1);
  assert.equal(s1.placements.length, 1);
  const firstPos = { ...s1.placements[0].worldPos };
  const firstSlot = { ...s1.placements[0].slot };

  ctrl.step(10);
  const s11 = ctrl.getSnapshot();
  assert.equal(s11.tick, 11);
  assert.equal(s11.placements.length, 11);
  // First cabinet did not move
  assert.deepEqual(s11.placements[0].worldPos, firstPos);
  assert.deepEqual(s11.placements[0].slot, firstSlot);

  ctrl.step(50);
  assert.equal(ctrl.getSnapshot().tick, 61);
  assert.equal(ctrl.getSnapshot().placements.length, 61);

  // Config update updates overlay split threshold & engine options
  ctrl.setConfig({ splitThreshold: 2.0, forces: { vmPushOut: 3.0 } });
  const engOpts = toEngineOptions(ctrl.getSnapshot().config);
  assert.equal(engOpts.splitThreshold, 2.0);
  assert.equal(engOpts.vmPushOut, 3.0);

  // Reroll preserves count while re-placing deterministically
  ctrl.rerollAll("ctrl-reroll-seed");
  const r1 = ctrl.getSnapshot().placements;
  assert.equal(r1.length, 61);
  ctrl.rerollAll("ctrl-reroll-seed");
  assert.deepEqual(ctrl.getSnapshot().placements, r1);

  // Reset clears placements & tick to 0
  ctrl.reset("ctrl-reset-seed");
  assert.equal(ctrl.getSnapshot().tick, 0);
  assert.equal(ctrl.getSnapshot().placements.length, 0);
  assert.equal(ctrl.getSnapshot().config.seed, "ctrl-reset-seed");
});

test("Oracle: multi-cycle warehouse shuffle (nudge & reroll) preserves IDs and populates shuffle trails", () => {
  const ctrl = createSimController({ seed: "shuffle-sim" });
  ctrl.step(40);
  const idsBefore = ctrl.getSnapshot().placements.map((p) => p.id).sort();
  const histBefore = ctrl.getSnapshot().history.length;

  const afterNudge = ctrl.runShuffle({ mode: "nudge", cycles: 2, seed: "sim-nudge-1" });
  assert.deepEqual(afterNudge.placements.map((p) => p.id).sort(), idsBefore);
  assert.equal(afterNudge.history.length, histBefore + 80);
  assert.ok(Array.isArray(afterNudge.lastShuffleTrails));
  assert.ok(afterNudge.lastShuffleTrails.length > 0, "Nudge shuffle should move at least one cabinet");

  const histMid = afterNudge.history.length;
  const afterReroll = ctrl.runShuffle({ mode: "reroll", cycles: 2, seed: "sim-reroll-1" });
  assert.deepEqual(afterReroll.placements.map((p) => p.id).sort(), idsBefore);
  assert.equal(afterReroll.history.length, histMid + 80);
  assert.ok(afterReroll.lastShuffleTrails.length > 0, "Reroll shuffle should move cabinets");
});

test("Oracle: camera transforms, auto-fit & cabinet hit-testing", () => {
  const cam = { x: 4200, y: -3100, zoom: 0.08 };
  const vp = { width: 1200, height: 800 };
  const screen = worldToScreen(6500, -5200, cam, vp);
  const back = screenToWorld(screen.x, screen.y, cam, vp);
  assert.ok(Math.abs(back.x - 6500) < 1e-9);
  assert.ok(Math.abs(back.y - -5200) < 1e-9);

  const ctrl = createSimController({ seed: "cam-test" });
  ctrl.step(30);
  const fitted = ctrl.fitCamera(vp.width, vp.height);
  const snap = ctrl.getSnapshot();
  for (const p of snap.placements) {
    const s = worldToScreen(p.worldPos.x, p.worldPos.y, fitted, vp);
    assert.ok(s.x >= 0 && s.x <= vp.width, `Fitted cabinet x=${s.x} out of viewport [0,${vp.width}]`);
    assert.ok(s.y >= 0 && s.y <= vp.height, `Fitted cabinet y=${s.y} out of viewport [0,${vp.height}]`);
  }

  const target = snap.placements[5];
  const hit = ctrl.hitTest(target.worldPos.x + 10, target.worldPos.y - 10, 200);
  assert.equal(hit?.id, target.id);
  ctrl.selectCabinet(target.id);
  assert.equal(ctrl.getSnapshot().selectedPlacement?.id, target.id);

  // Non-finite setCamera values must preserve previous valid camera coordinates
  const validCam = ctrl.getSnapshot().camera;
  ctrl.setCamera({ x: NaN, y: Infinity, zoom: NaN });
  const afterBadCam = ctrl.getSnapshot().camera;
  assert.ok(Number.isFinite(afterBadCam.x) && afterBadCam.x === validCam.x);
  assert.ok(Number.isFinite(afterBadCam.y) && afterBadCam.y === validCam.y);
  assert.ok(Number.isFinite(afterBadCam.zoom) && afterBadCam.zoom === validCam.zoom);
});

test("Oracle: renderWarehouseMap renders cleanly with zero NaN coords and respects layer toggles", () => {
  const vp = { width: 1000, height: 700 };
  const ctrl = createSimController({ seed: "render-test" });

  // Render at tick 0 (empty map)
  const ctx0 = createMockCanvasCtx();
  renderWarehouseMap(ctx0, ctrl.getSnapshot(), vp);
  assert.ok(ctx0.ops.length > 0);

  // Render at tick 60 with shuffle trails and selected cabinet
  ctrl.step(60);
  ctrl.runShuffle({ mode: "nudge", cycles: 1 });
  ctrl.selectCabinet(ctrl.getSnapshot().placements[0].id);
  ctrl.fitCamera(vp.width, vp.height);

  const ctxFull = createMockCanvasCtx();
  renderWarehouseMap(ctxFull, ctrl.getSnapshot(), vp);
  const fullTextOps = ctxFull.ops.filter((o) => o[0] === "fillText").length;
  const fullDashOps = ctxFull.ops.filter((o) => o[0] === "setLineDash").length;
  const fullArcOps = ctxFull.ops.filter((o) => o[0] === "arc").length;
  const fullRectOps = ctxFull.ops.filter((o) => o[0] === "fillRect").length;
  const fullClosePathOps = ctxFull.ops.filter((o) => o[0] === "closePath").length;
  assert.ok(fullTextOps > 0, "Labels layer should draw text");
  assert.ok(fullDashOps > 0, "Edge curves / split clusters should use dashed strokes");
  assert.ok(
    fullArcOps + fullRectOps + fullClosePathOps >= 60,
    "Cabinets (circles/squares/diamonds) & epicenters should draw geometry",
  );

  // Disable overlays and verify draw op reduction
  ctrl.setLayer("labels", false);
  ctrl.setLayer("edgeCurves", false);
  ctrl.setLayer("splitClusters", false);
  ctrl.setLayer("epicenters", false);
  const ctxMinimal = createMockCanvasCtx();
  renderWarehouseMap(ctxMinimal, ctrl.getSnapshot(), vp);

  assert.equal(ctxMinimal.ops.filter((o) => o[0] === "fillText").length, 0);
  assert.equal(ctxMinimal.ops.filter((o) => o[0] === "setLineDash").length, 0);
  assert.ok(ctxMinimal.ops.filter((o) => o[0] === "arc").length < fullArcOps);
});

test("Oracle: all 4 (kind x origin) quadrants produce distinct canvas drawing primitives and styles", () => {
  const vp = { width: 800, height: 600 };
  const baseCamera = { x: 0, y: 0, zoom: 0.08 };
  const baseLayers = {
    edgeCurves: false,
    epicenters: false,
    splitClusters: false,
    blockGrid: false,
    boxesShelves: false,
    originRing: true,
    labels: false,
  };

  const renderSingle = (placement, colorMode = "quadrant") => {
    const ops = [];
    const state = { fillStyle: "", strokeStyle: "", lineWidth: 1, globalAlpha: 1, font: "" };
    const ctx = new Proxy(state, {
      get(target, prop) {
        if (prop in target) return target[prop];
        if (prop === "ops") return ops;
        return (...args) => {
          ops.push({
            op: String(prop),
            args,
            fillStyle: target.fillStyle,
            strokeStyle: target.strokeStyle,
          });
        };
      },
      set(target, prop, value) {
        target[prop] = value;
        return true;
      },
    });
    renderWarehouseMap(
      ctx,
      {
        tick: 1,
        placements: [placement],
        overlay: {},
        trails: [],
        camera: baseCamera,
        selectedId: null,
        config: { ...DEFAULT_SIM_CONFIG, colorMode, layers: baseLayers },
      },
      vp,
      { scanlines: false },
    );
    // Drop background fillRect (full canvas) so only cabinet draw ops remain
    return ops.filter((o) => !(o.op === "fillRect" && o.args[2] === vp.width && o.args[3] === vp.height));
  };

  const repoRocOps = renderSingle({
    id: "q-repo-roc",
    kind: "roc",
    origin: "repo",
    worldPos: { x: 0, y: 0 },
  });
  const webRocOps = renderSingle({
    id: "q-web-roc",
    kind: "roc",
    origin: "web",
    worldPos: { x: 0, y: 0 },
  });
  const repoCartOps = renderSingle({
    id: "q-repo-cart",
    kind: "cartridge",
    origin: "repo",
    vmFamily: "nes",
    worldPos: { x: 0, y: 0 },
  });
  const webCartOps = renderSingle({
    id: "q-web-cart",
    kind: "cartridge",
    origin: "web",
    vmFamily: "wasm4",
    worldPos: { x: 0, y: 0 },
  });

  // 1st-party Roc: single solid circle (1 arc, gold fill)
  assert.equal(repoRocOps.filter((o) => o.op === "arc").length, 1);
  assert.equal(repoRocOps.find((o) => o.op === "fill")?.fillStyle, "#fbbf24");

  // 3rd-party Roc: ringed circle (2 arcs, coral fill + outer #ffe4e6 ring)
  assert.equal(webRocOps.filter((o) => o.op === "arc").length, 2);
  assert.equal(webRocOps.find((o) => o.op === "fill")?.fillStyle, "#fb7185");
  assert.ok(webRocOps.some((o) => o.op === "stroke" && o.strokeStyle === "#ffe4e6"));

  // 1st-party Cartridge: solid square (fillRect + strokeRect, cyan fill, 0 arcs)
  assert.equal(repoCartOps.filter((o) => o.op === "arc").length, 0);
  assert.equal(repoCartOps.filter((o) => o.op === "fillRect").length, 1);
  assert.equal(repoCartOps.find((o) => o.op === "fillRect")?.fillStyle, "#22d3ee");

  // 3rd-party Cartridge: framed diamond (2 closePath polygons, violet fill + #f3e8ff frame, 0 arcs)
  assert.equal(webCartOps.filter((o) => o.op === "arc").length, 0);
  assert.equal(webCartOps.filter((o) => o.op === "closePath").length, 2);
  assert.equal(webCartOps.find((o) => o.op === "fill")?.fillStyle, "#a855f7");
  assert.ok(webCartOps.some((o) => o.op === "stroke" && o.strokeStyle === "#f3e8ff"));

  // VM-family colorMode switches fill away from quadrant palette while preserving shape
  const vmModeCartOps = renderSingle(
    { id: "q-vm-cart", kind: "cartridge", origin: "web", vmFamily: "nes", familyAccent: "#e63946", worldPos: { x: 0, y: 0 } },
    "vm-family",
  );
  assert.equal(vmModeCartOps.find((o) => o.op === "fill")?.fillStyle, "#e63946");
  assert.equal(vmModeCartOps.filter((o) => o.op === "closePath").length, 2);
});

test("Oracle: static HTML / CSS / ESM integrity & ui-conformance compliance", () => {
  const html = fs.readFileSync(path.join(ROOT, "warehouse-sim/index.html"), "utf8");
  const css = fs.readFileSync(path.join(ROOT, "warehouse-sim/style.css"), "utf8");
  const js = fs.readFileSync(path.join(ROOT, "warehouse-sim/app.mjs"), "utf8");

  // HTML checks
  assert.match(html, /<link\s[^>]*rel="icon"/i, "index.html must include <link rel=\"icon\">");
  assert.match(html, /<link\s[^>]*href="\.\/style\.css"/i, "index.html must link ./style.css");
  assert.match(html, /<script\s[^>]*type="module"[^>]*src="\.\/app\.mjs"/i, "index.html must load ./app.mjs");
  assert.match(html, /href="\/try\/store\/"/i, "index.html must link to /try/store/");
  assert.match(html, /<h1\b[^>]*>/i, "index.html must contain <h1>");
  assert.match(html, /<main\s[^>]*id="main-content"[^>]*tabindex="-1"/i, "index.html must contain <main id=\"main-content\" tabindex=\"-1\">");

  // First element inside <body> must be .skip-link pointing to #main-content
  const bodyMatch = html.match(/<body[^>]*>\s*<([a-zA-Z0-9-]+)([^>]*)>/i);
  assert.ok(bodyMatch, "Could not locate first element inside <body>");
  assert.equal(bodyMatch[1].toLowerCase(), "a");
  assert.match(bodyMatch[2], /class="[^"]*\bskip-link\b[^"]*"/);
  assert.match(bodyMatch[2], /href="#main-content"/);

  // Every <button> must have an explicit type="button"|"submit"|"reset"
  const buttons = [...html.matchAll(/<button\b([^>]*)>/gi)];
  assert.ok(buttons.length >= 10, "Expected interactive transport & camera buttons");
  for (const m of buttons) {
    assert.match(m[1], /\btype="(?:button|submit|reset)"/i, `Button missing explicit type: ${m[0]}`);
  }

  // ESM import check
  assert.match(js, /from\s+["']\.\.\/super\/warehouse-placement\.mjs["']/);

  // CSS ui-conformance checks: :focus-visible present, no font-size < 11px, all :hover inside @media (hover: hover)
  assert.match(css, /:focus-visible\b/, "style.css must define :focus-visible");
  const fontSizes = [...css.matchAll(/font-size\s*:\s*([0-9.]+)px/gi)];
  for (const m of fontSizes) {
    assert.ok(Number(m[1]) >= 11, `font-size ${m[1]}px is below 11px minimum`);
  }

  // Strip @media (hover: hover) { ... } blocks and verify zero stray :hover selectors remain
  let stripped = css;
  const mediaRe = /@media\s*\([^)]*hover\s*:\s*hover[^)]*\)\s*\{/gi;
  let match;
  while ((match = mediaRe.exec(stripped)) !== null) {
    let depth = 1;
    let idx = match.index + match[0].length;
    while (idx < stripped.length && depth > 0) {
      if (stripped[idx] === "{") depth++;
      else if (stripped[idx] === "}") depth--;
      idx++;
    }
    stripped = stripped.slice(0, match.index) + stripped.slice(idx);
    mediaRe.lastIndex = 0;
  }
  assert.equal(/:hover\b/.test(stripped), false, "Found :hover selector outside @media (hover: hover)");
});

function mountPointerMap(t, capture) {
  const listeners = new Map();
  const canvas = {
    getContext: createMockCanvasCtx,
    getBoundingClientRect: () => ({ left: 12, top: 24, width: 900, height: 600 }),
    addEventListener: (name, fn) => listeners.set(name, fn),
    ...capture,
  };
  const sim = mountWarehouseSim({
    getElementById: (id) => id === "sim-canvas" ? canvas : null,
    addEventListener() {},
  });
  t.after(() => sim.destroy());
  sim.controller.step(1);
  const target = sim.controller.getSnapshot().placements[0];
  sim.controller.setCamera({ ...target.worldPos, zoom: 0.5 });
  // The first cabinet is at the canvas center, including its page offset.
  const send = (name, pointerId, dx = 0) =>
    listeners.get(name)({ pointerId, button: 0, clientX: 462 + dx, clientY: 324 });
  return { send, target, snapshot: sim.controller.getSnapshot };
}

test("Oracle: failed pointer capture permits a local tap, but leaving cancels an uncaptured drag", (t) => {
  const { send, snapshot, target } = mountPointerMap(t, {
    setPointerCapture() { throw new DOMException("Pointer expired", "NotFoundError"); },
  });
  const start = snapshot().camera;
  send("pointerdown", 1);
  send("pointerleave", 1);
  send("pointermove", 1, 20);
  send("pointerup", 1);
  assert.deepEqual(snapshot().camera, start);
  assert.equal(snapshot().selectedId, null);

  send("pointerdown", 2);
  send("pointermove", 2, 1);
  send("pointerup", 2);
  assert.deepEqual(snapshot().camera, start);
  assert.equal(snapshot().selectedId, target.id);
});

test("Oracle: only the owning pointer pans, and a slow drag never selects a cabinet", (t) => {
  const captured = [];
  const { send, snapshot } = mountPointerMap(t, {
    setPointerCapture: (id) => captured.push(id),
    hasPointerCapture: (id) => captured.includes(id),
  });
  const start = snapshot().camera;
  send("pointerdown", 0);
  send("pointerdown", 9);
  send("pointermove", 9, 20);
  send("pointerup", 9);
  send("pointercancel", 9);
  send("pointerleave", 0);
  assert.deepEqual(captured, [0]);
  assert.deepEqual(snapshot().camera, start);
  assert.equal(snapshot().selectedId, null);
  for (let dx = 1; dx <= 4; dx++) send("pointermove", 0, dx);
  send("pointerup", 0, 4);
  assert.equal(snapshot().camera.x, start.x - 4 / start.zoom);
  assert.equal(snapshot().selectedId, null);
});

test("Oracle: cancellation and capture loss discard the gesture and its late release", (t) => {
  const { send, snapshot, target } = mountPointerMap(t);
  const start = snapshot().camera;
  for (const end of ["pointercancel", "lostpointercapture"]) {
    send("pointerdown", 3);
    send(end, 3);
    send("pointermove", 3, 10);
    send("pointerup", 3);
    assert.deepEqual(snapshot().camera, start);
    assert.equal(snapshot().selectedId, null);
  }
  send("pointerdown", 4);
  send("pointerup", 4);
  assert.equal(snapshot().selectedId, target.id);
});

test("Oracle: G8 SCALE_PRESETS (1x/10x/100x) progressive batch execution, fast mega-scale transition, and clean cancellation on Pause/Reset", () => {
  // Verify exact 1x / 10x / 100x preset ratios & targets
  assert.deepEqual(Object.keys(SCALE_PRESETS), ["1x", "10x", "100x"]);
  assert.equal(SCALE_PRESETS["1x"].label, "1x Now");
  assert.equal(SCALE_PRESETS["10x"].targetCount, SCALE_PRESETS["1x"].targetCount * 10);
  assert.equal(SCALE_PRESETS["100x"].targetCount, SCALE_PRESETS["1x"].targetCount * 100);

  const ctrl = createSimController({ seed: "preset-test-1" });
  assert.throws(() => ctrl.startPreset("bogus-scale"), /Unknown scale preset/);

  // Seed some initial cabinets first to verify startPreset resets cleanly
  ctrl.step(5);
  assert.equal(ctrl.getSnapshot().tick, 5);

  // Start 1x preset with a bounded test targetCount to verify chunked batch progression
  const started = ctrl.startPreset("1x", { targetCount: 45, batchSize: 15 });
  assert.equal(started.tick, 0, "startPreset must reset tick to 0");
  assert.equal(started.placements.length, 0);
  assert.equal(started.presetRun?.key, "1x");
  assert.equal(started.presetRun?.running, true);
  assert.equal(started.presetRun?.completed, false);

  // Advance batch by batch (disabling time budget cap so batchSize is deterministic)
  const b1 = ctrl.advancePresetBatch(15, 0);
  assert.equal(b1.tick, 15);
  assert.equal(b1.presetRun?.running, true);

  const b2 = ctrl.advancePresetBatch(15, 0);
  assert.equal(b2.tick, 30);
  assert.equal(b2.presetRun?.running, true);

  const b3 = ctrl.advancePresetBatch(15, 0);
  assert.equal(b3.tick, 45);
  assert.equal(b3.placements.length, 45);
  assert.equal(b3.presetRun?.running, false);
  assert.equal(b3.presetRun?.completed, true);

  // Clean cancellation via Pause
  ctrl.startPreset("10x", { targetCount: 500, batchSize: 20 });
  ctrl.advancePresetBatch(20, 0);
  assert.equal(ctrl.getSnapshot().presetRun?.running, true);
  ctrl.pause();
  assert.equal(ctrl.getSnapshot().presetRun?.running, false, "pause() must cleanly cancel running preset");
  const afterPauseTick = ctrl.getSnapshot().tick;
  ctrl.advancePresetBatch(20, 0);
  assert.equal(ctrl.getSnapshot().tick, afterPauseTick, "cancelled preset must not advance further");

  // Clean cancellation via Reset
  ctrl.startPreset("100x", { targetCount: 600, batchSize: 20 });
  ctrl.advancePresetBatch(20, 0);
  ctrl.reset();
  assert.equal(ctrl.getSnapshot().tick, 0);
  assert.equal(ctrl.getSnapshot().presetRun, null, "reset() must clear presetRun");

  // Verify fast-incremental mega-scale continuation (>400 cabinets) produces unique valid slots
  ctrl.startPreset("10x", { targetCount: 450, batchSize: 150 });
  while (ctrl.getSnapshot().presetRun?.running) {
    ctrl.advancePresetBatch(150, 0);
  }
  const megaSnap = ctrl.getSnapshot();
  assert.equal(megaSnap.tick, 450);
  assert.equal(megaSnap.placements.length, 450);
  assert.equal(megaSnap.presetRun?.completed, true);
  const slotKeys = new Set(megaSnap.placements.map((p) => `${p.slot.x},${p.slot.y},${p.slot.slotIndex}`));
  assert.equal(slotKeys.size, 450, "all 450 placements across exact+fast phases must have unique slots");
});

test("Oracle: G8 warehouse-sim/index.html exposes Scale Presets (1x Now, 10x, 100x) toolbar controls", () => {
  const html = fs.readFileSync(path.join(ROOT, "warehouse-sim/index.html"), "utf8");
  assert.match(html, /aria-label="Scale Presets"/);
  assert.match(html, /id="btn-preset-1x"/);
  assert.match(html, /id="btn-preset-10x"/);
  assert.match(html, /id="btn-preset-100x"/);
  assert.match(html, /id="preset-status"/);
  assert.match(html, />[\s\n]*1x Now[\s\n]*</);
  assert.match(html, />[\s\n]*10x[\s\n]*</);
  assert.match(html, />[\s\n]*100x[\s\n]*</);
});

