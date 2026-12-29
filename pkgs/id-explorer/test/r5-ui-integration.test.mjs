import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import * as liveSession from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { createFakeDom, loadBundledStoreModule, loadStoreDiscoveryHelpers, seedDomFromHtmlBody } from "./r5-e2e/harness.mjs";
import { sha256Hex } from "../platforms/sha256.mjs";
import { createRecordedAdapter, encodeVmReplayToRunFrames } from "../platforms/vm-replay.mjs";
import { findWatchDescriptor } from "../platforms/vm-watch.mjs";
import { createAdapter as createWasm4Adapter } from "../platforms/adapters/wasm4.mjs";
import { createAdapter as createZztAdapter } from "../platforms/adapters/zzt.mjs";
import { createAdapter as createGbAdapter } from "../platforms/adapters/gb.mjs";
import { createAdapter as createNesAdapter } from "../platforms/adapters/nes.mjs";
import { createAdapter as createChip8Adapter } from "../platforms/adapters/chip8.mjs";
import { verifyVmRun } from "../src/vm-score-verifier.mjs";
import { buildPersonalBestKey, buildSaveKey } from "../platforms/save-envelope.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const EXPLORER_DIR = resolve(__dirname, "..");

function readExplorer(relPath) {
  return readFileSync(resolve(EXPLORER_DIR, relPath), "utf8");
}

function readFixture(relPath) {
  const buf = readFileSync(resolve(EXPLORER_DIR, "platforms/fixtures", relPath));
  return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
}

async function signEd25519(privateKey, text) {
  const sig = await crypto.subtle.sign("Ed25519", privateKey, new TextEncoder().encode(text));
  return new Uint8Array(sig);
}

async function createEd25519ReceiptSigner(issuer = "https://id.test") {
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const rawPub = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  const publicKey = Buffer.from(rawPub).toString("hex");
  const keyId = sha256Hex(rawPub);
  const sign = async (claim) => {
    const resultId = sha256Hex(new TextEncoder().encode(liveSession.canonicalRunJson(claim)));
    const signed = { ...claim, resultId };
    const payload = new TextEncoder().encode("id.run.receipt/v1\n" + liveSession.canonicalRunJson(signed));
    const sig = new Uint8Array(await crypto.subtle.sign("Ed25519", pair.privateKey, payload));
    return {
      ...signed,
      signature: {
        algorithm: "Ed25519",
        keyId,
        signature: Buffer.from(sig).toString("hex"),
      },
    };
  };
  const signRunReceipt = async (canonicalText) => {
    const payload = new TextEncoder().encode("id.run.receipt/v1\n" + canonicalText);
    const sig = new Uint8Array(await crypto.subtle.sign("Ed25519", pair.privateKey, payload));
    return {
      algorithm: "Ed25519",
      keyId,
      signature: Buffer.from(sig).toString("hex"),
    };
  };
  return {
    keys: { issuer, keys: [{ algorithm: "Ed25519", keyId, publicKey }] },
    sign,
    signRunReceipt,
    publicKey,
  };
}

test("Oracle: build-starter.sh stages Round 5 browser assets cleanly and preserves diagnostics-panel token", () => {
  const script = readExplorer("build-starter.sh");
  assert.match(script, /mkdir -p "\$dest\/player\/apps" "\$dest\/player\/replays" "\$dest\/src"/);
  assert.match(script, /cp src\/board-specs\.mjs "\$dest\/src\/"/);
  assert.match(script, /cp src\/vendored-cartridges\.json "\$dest\/src\/"/);
  assert.match(script, /"\$dest\/platforms\/ram-watch"/);
  assert.match(script, /diagnostics-panel,.*vm-watch,vm-replay,vm-telemetry/);
  assert.match(script, /cp platforms\/ram-watch\/\*\.mjs "\$dest\/platforms\/ram-watch\/"/);
});

test("Oracle: /try/system/ URL sanitization, vendored merge, keyboard mapping, and isolated Option 4 PB store", async () => {
  const sysMod = await import(pathToFileURL(resolve(EXPLORER_DIR, "system/system.mjs")).href);

  // Strict commit-SHA URL sanitization
  const goodSha = "a".repeat(40);
  const goodUpstream = `https://github.com/org/repo/blob/${goodSha}/game.zzt`;
  const goodVendor = `https://github.com/developing-today-vendored/repo/blob/${goodSha}/game.zzt`;
  assert.equal(sysMod.sanitizeCommitPinnedUrl(goodUpstream), goodUpstream);
  assert.equal(sysMod.sanitizeCommitPinnedUrl("javascript:alert(1)"), null);
  assert.equal(sysMod.sanitizeCommitPinnedUrl("data:text/html,<script>alert(1)</script>"), null);
  assert.equal(sysMod.sanitizeCommitPinnedUrl("http://github.com/org/repo/blob/" + goodSha + "/x"), null);
  assert.equal(sysMod.sanitizeCommitPinnedUrl("https://github.com/org/repo/blob/main/game.zzt"), null);
  assert.equal(sysMod.sanitizeCommitPinnedUrl("https://github.com/org/repo/tree/master/dir"), null);
  assert.equal(sysMod.sanitizeCommitPinnedUrl("https://github.com/org/repo/blob/refs/heads/main/game.zzt"), null);
  assert.equal(sysMod.sanitizeCommitPinnedUrl("https://github.com/org/repo/blob/refs/tags/v1/game.zzt"), null);

  // Merge built-in + vendored + hostile entries
  const merged = sysMod.mergeAndFilterCartridges({
    builtIn: [{ cartridgeId: "zzt/beacon-hall", slug: "beacon-hall", title: "Beacon Hall" }],
    published: [],
    vendored: [
      {
        cartridgeId: "zzt/clean-cart",
        systemId: "zzt",
        title: "Clean Vendored ZZT",
        spdx: "MIT",
        upstreamUrl: goodUpstream,
        vendorUrl: goodVendor,
      },
      {
        cartridgeId: "zzt/hostile",
        systemId: "zzt",
        title: "<img src=x onerror=alert(1)>",
        upstreamUrl: "javascript:alert(1)",
        vendorUrl: "https://github.com/developing-today-vendored/repo/blob/main/bad.zzt",
      },
    ],
    query: "",
  });
  const clean = merged.find((e) => e.cartridgeId === "zzt/clean-cart");
  const hostile = merged.find((e) => e.cartridgeId === "zzt/hostile");
  assert.ok(clean);
  assert.equal(clean.upstreamUrl, goodUpstream);
  assert.equal(clean.vendorUrl, goodVendor);
  assert.ok(hostile);
  assert.equal(hostile.upstreamUrl, null);
  assert.equal(hostile.vendorUrl, null);

  // Keyboard mapping & editable target guard
  assert.equal(sysMod.isEditableTarget({ tagName: "INPUT" }), true);
  assert.equal(sysMod.isEditableTarget({ tagName: "TEXTAREA" }), true);
  assert.equal(sysMod.isEditableTarget({ tagName: "SELECT" }), true);
  assert.equal(sysMod.isEditableTarget({ tagName: "DIV", isContentEditable: true }), true);
  assert.equal(sysMod.isEditableTarget({ tagName: "CANVAS" }), false);
  assert.equal(sysMod.mapKeyboardEventToAdapterKey({ key: "q" }, "chip8"), "4");
  assert.equal(sysMod.mapKeyboardEventToAdapterKey({ key: "ArrowRight" }, "wasm4"), "ArrowRight");

  // Option 4 isolated PB store never collides with save-state keys
  const digest = "b".repeat(64);
  const sys = { systemId: "zzt", profileId: "zzt-v1" };
  const cart = { cartridgeId: "zzt/beacon-hall", sha256: digest };
  const pbKey = buildPersonalBestKey({ systemId: "zzt", profileId: "zzt-v1", cartDigestSha256: digest });
  const saveKey = buildSaveKey("zzt", "zzt-v1", digest);
  assert.notEqual(pbKey, saveKey);

  const saved = sysMod.saveLocalPersonalBestRecord(sys, cart, digest, {
    boardId: "match:kda",
    metric: "kda",
    sort: "desc",
    value: 8,
    levelId: "hall-1",
    combat: { wins: 3, losses: 0, kills: 7, deaths: 0, assists: 1, kda: 8 },
  });
  assert.equal(saved.ok, true);
  assert.equal(saved.improved, true);
  const loaded = sysMod.loadLocalPersonalBest(sys, cart, digest);
  assert.ok(loaded);
  assert.equal(loaded.schema, "id.vm-pb/v1");
  assert.equal(loaded.records[0].value, 8);
  assert.equal(loaded.records[0].combat.kda, 8);
});

test("Oracle: Launchpad store discovery helpers stay self-contained, enable cartridge replays, and block obfuscated Pool", async () => {
  const helpers = await loadStoreDiscoveryHelpers();
  assert.equal(helpers.isReplayCapable({ id: "wasm4-beacon", kind: "cartridge", systemId: "wasm4" }), true);
  assert.equal(helpers.isReplayCapable({ id: "zzt/beacon-hall", kind: "cartridge", systemId: "zzt" }), true);
  assert.equal(helpers.isReplayCapable({ id: "chip8-vm", kind: "cartridge-machine" }), false);
  assert.equal(helpers.isReplayCapable({ id: "roc-plat", kind: "platform" }), false);
  for (const badPool of ["pool", "super-backroom-pool", "p%6f%6fl", "p\u200bool", "nes/pool"]) {
    assert.equal(helpers.isReplayCapable({ id: badPool, kind: "cartridge", systemId: "nes", verified: true }), false);
  }
  assert.equal(helpers.isReplayCapable({ id: "pool-chemistry", verified: true }), true);
});

test("Oracle: Launchpad store detail page defaults to verified_tier, hides self_reported until opted in, and renders racing/KDA cleanly for scored & scoreless apps", async () => {
  const leagueUrls = [];
  const dom = createFakeDom({
    href: "https://id.test/try/store/?id=notes-wall",
    fetchImpl: async (url) => {
      const s = String(url);
      if (s.includes("/try/store/api") || s.includes("./api")) {
        return new Response(
          JSON.stringify({
            actor: { id: "g-guest", guest: true, name: "Guest" },
            aliases: {},
            following: [],
            library: [],
            namespaces: [],
            listings: [
              {
                id: "notes-wall",
                namespace: "id",
                name: "notes-wall",
                title: "Notes Wall",
                description: "Scoreless collaborative notes utility.",
                category: "utility",
                kind: "app",
                version: "1.0.0",
                leaderboardSupport: {
                  excluded: false,
                  eligible: false,
                  selfReportedLookup: true,
                  defaultFilter: "verified_tier",
                },
              },
            ],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (s.includes("/try/league/api")) {
        leagueUrls.push(s);
        const u = new URL(s, "https://id.test");
        const incSelf = u.searchParams.get("includeSelfReported") === "1" || u.searchParams.get("trust") === "self_reported";
        return new Response(
          JSON.stringify({
            format: "id.leaderboard/v1",
            scope: "notes-wall",
            boardId: "main",
            boardSpec: { boardId: "main", label: "Personal Bests", category: "score", metric: "timeMs", direction: "asc" },
            boards: [{ boardId: "main", label: "Personal Bests", category: "score", metric: "timeMs", direction: "asc" }],
            selfReportedAvailable: true,
            rows: [],
            selfReportedRows: incSelf
              ? [{ displayName: "NotesFan", score: 38900, trust: "self_reported", verificationTier: "self_reported", metrics: { kills: 7, deaths: 0, assists: 1 } }]
              : [],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response("{}", { status: 200, headers: { "content-type": "application/json" } });
    },
  });

  try {
    seedDomFromHtmlBody(dom.document, readExplorer("store/index.html"));
    await loadBundledStoreModule("r5-ui-integration-notes");
    for (let i = 0; i < 30 && leagueUrls.length === 0; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    assert.ok(leagueUrls.length >= 1, "store detail page must fetch /try/league/api even for scoreless utilities");
    const firstUrl = new URL(leagueUrls[0], "https://id.test");
    assert.equal(firstUrl.searchParams.get("trust"), "verified_tier");
    assert.equal(firstUrl.searchParams.get("includeSelfReported"), null);
    assert.equal(firstUrl.searchParams.get("includeOffline"), null);

    const detail = dom.document.getElementById("detail");
    assert.ok(!detail.textContent.includes("NotesFan"), "self_reported entry must be hidden by default");

    const toggle = detail.querySelector('input[type="checkbox"]');
    assert.ok(toggle, "opt-in self-reported checkbox must render");
    toggle.checked = true;
    toggle.onchange?.({ target: toggle });
    for (let i = 0; i < 30 && leagueUrls.length < 2; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    const secondUrl = new URL(leagueUrls[1], "https://id.test");
    assert.equal(secondUrl.searchParams.get("includeSelfReported"), "1");
    await new Promise((r) => setTimeout(r, 25));
    assert.ok(detail.textContent.includes("NotesFan"), "opt-in toggle must reveal self-reported entry");
    assert.ok(detail.textContent.includes("38.900s"), "racing timeMs must format cleanly");
    assert.ok(!detail.textContent.includes("Infinity") && !detail.textContent.includes("NaN"), "zero deaths KDA must stay finite");
  } finally {
    dom.restore();
  }
});

test("Oracle: Super cabinet & boards enforce verified_tier default, multi-board ASC/KDA, cartridge replay, and shell manifest sync", async () => {
  const cabinet = await import(pathToFileURL(resolve(EXPLORER_DIR, "super/cabinet.mjs")).href);
  const boards = await import(pathToFileURL(resolve(EXPLORER_DIR, "super/boards.mjs")).href);

  // Cartridge replay support & Pool exclusion
  assert.equal(cabinet.isReplayCapable({ id: "zzt/beacon-hall", kind: "cartridge", systemId: "zzt" }), true);
  assert.equal(cabinet.isReplayCapable({ id: "nes/pool", kind: "cartridge", systemId: "nes" }), false);
  assert.equal(cabinet.isReplayCapable({ id: "chip8-vm", kind: "cartridge-machine" }), false);

  // fetchCabinetScores verified_tier default + defense-in-depth stripping + slash scope
  const urls = [];
  const res = await cabinet.fetchCabinetScores(
    { id: "zzt/beacon-hall" },
    {
      boardId: "track:oval:lap",
      fetchImpl: async (url) => {
        urls.push(String(url));
        if (String(url).startsWith("/try/league/api")) {
          return {
            ok: true,
            json: async () => ({
              scope: "zzt/beacon-hall",
              boardId: "track:oval:lap",
              boardSpec: { boardId: "track:oval:lap", label: "Oval Lap", metric: "timeMs", direction: "asc" },
              boards: [{ boardId: "track:oval:lap", label: "Oval Lap", metric: "timeMs", direction: "asc" }],
              rows: [{ player: "VerifiedRacer", score: 35000, rank: 1, verificationTier: "verified_replay" }],
              selfReportedRows: [{ player: "LeakSelf", score: 1000, rank: 1, verificationTier: "self_reported" }],
              viewerRank: { rank: 1, score: 1000, trust: "self_reported", verificationTier: "self_reported" },
              viewerWindow: [{ player: "LeakWin", score: 1000, rank: 1, verificationTier: "self_reported" }],
            }),
          };
        }
        return { ok: true, json: async () => ({ items: [] }) };
      },
    },
  );
  const leagueUrl = new URL(urls.find((u) => u.startsWith("/try/league/api")), "https://id.test");
  assert.equal(leagueUrl.searchParams.get("trust"), "verified_tier");
  assert.equal(leagueUrl.searchParams.get("boardId"), "track:oval:lap");
  assert.equal(leagueUrl.searchParams.get("includeSelfReported"), null);
  assert.equal(leagueUrl.searchParams.get("includeOffline"), null);
  assert.equal(res.scores.length, 1);
  assert.equal(res.scores[0].player, "VerifiedRacer");
  assert.equal(res.viewerRank, null);
  assert.equal(res.viewerWindow.length, 0);

  // super/boards.mjs ASC + 5 tiers + finite KDA (deaths === 0)
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const now = Date.now();
  const payload = JSON.stringify({
    game: "rally",
    build: "v1",
    mode: "time-trial",
    season: "s5",
    direction: "asc",
    metric: "timeMs",
    issued: now - 1000,
    expires: now + 60000,
    rows: [
      { id: "p1", name: "Fast", score: 38000, trust: "verified_replay", metrics: { timeMs: 38000, kills: 7, deaths: 0, assists: 1 } },
      { id: "p2", name: "Slow", score: 45000, trust: "verified_ram_watch", metrics: { timeMs: 45000, kills: 4, deaths: 2, assists: 2 } },
    ],
  });
  const sig = await signEd25519(pair.privateKey, "super-board/v1\n" + payload);
  const verifiedBoard = await boards.signedStandings(
    { key: pair.publicKey, game: "rally", build: "v1", mode: "time-trial", season: "s5" },
    { body: payload, signature: sig },
    now,
  );
  assert.equal(verifiedBoard.direction, "asc");
  assert.equal(verifiedBoard.rows[0].name, "Fast");
  assert.equal(verifiedBoard.rows[0].place, 1);
  assert.equal(verifiedBoard.rows[0].kda, 8);
  assert.equal(verifiedBoard.rows[1].place, 2);
  assert.equal(verifiedBoard.rows[1].kda, 3);

  // super/main.mjs no longer leaks trust=all and super/sw.mjs + super/index.html include board-specs.mjs
  assert.ok(!readExplorer("super/main.mjs").includes("&trust=all"));
  assert.ok(readExplorer("super/index.html").includes("../src/board-specs.mjs"));
  assert.ok(readExplorer("super/sw.mjs").includes("../src/board-specs.mjs"));
});

test("Oracle: Player replay-viewer verifies & scrubs wasm4 + Zig zzt bundles, fails closed on bad system/ROM, and has zero static ../platforms imports", async (t) => {
  // Static import constraint for staged-imports / midway-browser compatibility
  const viewerSrc = readExplorer("player/replay-viewer.mjs");
  const appSvcSrc = readExplorer("player/club/app-services.mjs");
  const scoresSrc = readExplorer("player/club/scores.mjs");
  for (const [name, src] of [
    ["player/replay-viewer.mjs", viewerSrc],
    ["player/club/app-services.mjs", appSvcSrc],
    ["player/club/scores.mjs", scoresSrc],
  ]) {
    assert.ok(
      !/^\s*import\s+[^;]*from\s+["']\.\.\/(?:\.\.\/)?(?:platforms|src)\//m.test(src),
      `${name} must not have static top-level imports targeting platforms/ or src/`,
    );
  }

  const viewer = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/replay-viewer.mjs")).href);
  assert.equal(viewer.isPoolExcludedId("nes/pool"), true);
  assert.equal(viewer.isPoolExcludedId("pool-chemistry"), false);

  // 1. WASM-4 real replay verify + scrub
  const w4Rom = readFixture("wasm4/beacon.wasm");
  const w4Sha = sha256Hex(w4Rom);
  const w4Rec = createRecordedAdapter(createWasm4Adapter(), {
    systemId: "wasm4",
    profileId: "wasm4",
    cartridgeSha256: w4Sha,
    keyframeInterval: 1,
  });
  await w4Rec.load(w4Rom);
  w4Rec.runFrame();
  w4Rec.runFrame();
  const w4Encoded = encodeVmReplayToRunFrames(w4Rec.getReplayRecording(), { appId: "wasm4-beacon", modeRoot: "system" });
  w4Rec.dispose?.();

  const w4Ctrl = viewer.createReplayController(
    { header: w4Encoded.header, frames: w4Encoded.frames },
    { deps: liveSession, romBytes: w4Rom },
  );
  t.after(() => w4Ctrl.close());
  const w4Ver = await w4Ctrl.verify();
  assert.equal(w4Ver.verified, true);
  w4Ctrl.seek(1);
  assert.equal(w4Ctrl.cursor, 1);
  const w4View = w4Ctrl.currentView();
  assert.equal(w4View?.kind, "vm-frame");
  assert.equal(w4View?.systemId, "wasm4");
  assert.ok(w4View?.rgba instanceof Uint8Array && w4View.rgba.byteLength > 0);

  // 2. Zig ZZT real replay verify + scrub (Node file: core loading)
  const zztRom = readFixture("zzt/beacon_hall.zzt");
  const zztCore = readFixture("zzt/core/zzt_core.wasm");
  const zztSha = sha256Hex(zztRom);
  const zztWatch = findWatchDescriptor({ systemId: "zzt", cartridgeSha256: zztSha });
  const zztRec = createRecordedAdapter(createZztAdapter({ coreWasmBytes: zztCore }), {
    systemId: "zzt",
    profileId: "zzt-v1",
    cartridgeSha256: zztSha,
    watchDescriptor: zztWatch,
    keyframeInterval: 1,
  });
  await zztRec.load(zztRom);
  zztRec.runFrame();
  zztRec.setInput({ dir: "right" });
  zztRec.runFrame();
  const zztEncoded = encodeVmReplayToRunFrames(zztRec.getReplayRecording(), { appId: "zzt-beacon", modeRoot: "system" });
  zztRec.dispose?.();

  const zztCtrl = viewer.createReplayController(
    { header: zztEncoded.header, frames: zztEncoded.frames },
    { deps: liveSession, romBytes: zztRom },
  );
  t.after(() => zztCtrl.close());
  const zztVer = await zztCtrl.verify();
  assert.equal(zztVer.verified, true);
  zztCtrl.seek(2);
  assert.equal(zztCtrl.cursor, 2);
  assert.equal(zztCtrl.currentView()?.kind, "vm-frame");

  // 3. Fail-closed on unknown systemId and corrupted ROM bytes
  const badSysHeader = {
    ...w4Encoded.header,
    settings: { ...w4Encoded.header.settings, systemId: "nonexistent-vm-xyz" },
  };
  const badSysCtrl = viewer.createReplayController(
    { header: badSysHeader, frames: w4Encoded.frames },
    { deps: liveSession, romBytes: w4Rom },
  );
  t.after(() => badSysCtrl.close());
  const badSysVer = await badSysCtrl.verify();
  assert.equal(badSysVer.verified, false);
  assert.match(badSysVer.error, /unknown|unsupported/i);

  const badRomCtrl = viewer.createReplayController(
    { header: w4Encoded.header, frames: w4Encoded.frames },
    { deps: liveSession, romBytes: new Uint8Array([0, 1, 2, 3]) },
  );
  t.after(() => badRomCtrl.close());
  const badRomVer = await badRomCtrl.verify();
  assert.equal(badRomVer.verified, false);
  assert.match(badRomVer.error, /corrupt|mismatch|digest/i);
});

test("Oracle: Player club app-services & scores default to verified_tier, accept Ed25519 VM receipts, and format racing/KDA cleanly", async () => {
  const { createAppServices } = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/app-services.mjs")).href);
  const { mountScorebook } = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/scores.mjs")).href);

  const dom = createFakeDom({ href: "https://id.test/try/player/" });
  try {
    const { keys, sign } = await createEd25519ReceiptSigner("https://id.test");
    const appId = "zzt/beacon-hall";
    const playerId = "u-" + "1".repeat(64);
    const runId = "vm-run-receipt-01";
    const receipt = await sign({
      format: "id.run.receipt/v1",
      issuer: "https://id.test",
      appId,
      playerId,
      runId,
      mode: "replay",
      abi: "id.vm-replay/v1",
      verificationTier: "verified_replay",
      boardId: "track:oval:lap",
      metric: "timeMs",
      score: 38900,
      buildSha256: "a".repeat(64),
      cartridgeSha256: "d".repeat(64),
      coreWasmSha256: "b".repeat(64),
      evidenceSha256: "c".repeat(64),
      receivedAt: Date.now() - 1000,
      elapsedMs: 38900,
    });

    const requestedUrls = [];
    const svc = createAppServices({
      id: appId,
      hosted: true,
      canonicalRunJson: liveSession.canonicalRunJson,
      request: async (url) => {
        requestedUrls.push(String(url));
        if (String(url).includes("keys.json")) {
          return new Response(JSON.stringify(keys), { status: 200, headers: { "content-type": "application/json" } });
        }
        return new Response(
          JSON.stringify({
            format: "id.leaderboard/v1",
            scope: appId,
            boardId: "track:oval:lap",
            boardSpec: { boardId: "track:oval:lap", label: "Oval Lap", metric: "timeMs", direction: "asc" },
            boards: [
              { boardId: "main", label: "High Score", metric: "points", direction: "desc" },
              { boardId: "track:oval:lap", label: "Oval Lap", metric: "timeMs", direction: "asc" },
            ],
            selfReportedAvailable: true,
            rows: [
              {
                displayName: "FastDriver",
                playerId,
                runId,
                score: 38900,
                trust: "verified",
                verificationTier: "verified_replay",
                metric: "timeMs",
                metrics: { timeMs: 38900, laps: 3, kills: 7, deaths: 0, assists: 1, kda: 8 },
                receipt,
              },
            ],
            selfReportedRows: [
              { displayName: "HiddenSelf", score: 99999, trust: "self_reported", verificationTier: "self_reported" },
            ],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      },
    });

    const standings = await svc.verifiedStandings(false, { boardId: "track:oval:lap" });
    const firstLeague = new URL(requestedUrls.find((u) => u.startsWith("/try/league/api")), "https://id.test");
    assert.equal(firstLeague.searchParams.get("trust"), "verified_tier");
    assert.equal(firstLeague.searchParams.get("boardId"), "track:oval:lap");
    assert.equal(firstLeague.searchParams.get("includeOffline"), null);
    assert.equal(standings.rows.length, 1);
    assert.equal(standings.selfReportedRows.length, 0);

    // Also test mountScorebook rendering with real M3 VM receipt (NO validatorSha256) + racing/KDA metrics
    const statusEl = dom.document.createElement("div");
    statusEl.id = "status";
    const host = dom.document.createElement("details");
    dom.document.body.appendChild(statusEl);
    dom.document.body.appendChild(host);

    const astReceipt = await sign({
      format: "id.run.receipt/v1",
      issuer: "https://id.test",
      appId: "asteroids",
      playerId,
      runId: "vm-run-receipt-02",
      mode: "replay",
      abi: "id.vm-replay/v1",
      verificationTier: "verified_replay",
      boardId: "track:oval:lap",
      metric: "timeMs",
      score: 38900,
      buildSha256: "a".repeat(64),
      cartridgeSha256: "d".repeat(64),
      evidenceSha256: "c".repeat(64),
      receivedAt: Date.now() - 1000,
      elapsedMs: 38900,
    });
    const astSvc = createAppServices({
      id: "asteroids",
      hosted: true,
      canonicalRunJson: liveSession.canonicalRunJson,
      request: async (url) => {
        if (String(url).includes("keys.json")) {
          return new Response(JSON.stringify(keys), { status: 200, headers: { "content-type": "application/json" } });
        }
        return new Response(
          JSON.stringify({
            format: "id.leaderboard/v1",
            scope: "asteroids",
            boardId: "track:oval:lap",
            boardSpec: { boardId: "track:oval:lap", label: "Oval Lap", metric: "timeMs", direction: "asc" },
            boards: [
              { boardId: "main", label: "High Score", metric: "points", direction: "desc" },
              { boardId: "track:oval:lap", label: "Oval Lap", metric: "timeMs", direction: "asc" },
            ],
            selfReportedAvailable: true,
            rows: [
              {
                displayName: "FastDriver",
                playerId,
                runId: "vm-run-receipt-02",
                score: 38900,
                trust: "verified",
                verificationTier: "verified_replay",
                metric: "timeMs",
                metrics: { timeMs: 38900, laps: 3, kills: 7, deaths: 0, assists: 1, kda: 8 },
                receipt: astReceipt,
              },
            ],
            selfReportedRows: [
              { displayName: "HiddenSelf", score: 99999, trust: "self_reported", verificationTier: "self_reported" },
            ],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      },
    });
    const sb = mountScorebook({
      id: "asteroids",
      game: { id: "asteroids", name: "Asteroids" },
      host,
      redraw: () => {},
      services: astSvc,
    });
    sb.openStandings();
    await new Promise((r) => setTimeout(r, 30));
    const text = host.textContent;
    assert.ok(text.includes("FastDriver"));
    assert.ok(text.includes("38.900s"));
    assert.ok(text.includes("7/0/1") && text.includes("KDA 8"));
    assert.ok(text.includes("Verified · Replay"));
    assert.ok(!text.includes("HiddenSelf"));
    assert.ok(!text.includes("Infinity") && !text.includes("NaN"));
  } finally {
    dom.restore();
  }
});

test("Oracle: Real M3 VM receipts (no validatorSha256) pass replayReceiptStatus, while tier/score/boardId/prototype spoofs are rejected", async () => {
  const viewer = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/replay-viewer.mjs")).href);
  const { createAppServices } = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/app-services.mjs")).href);

  const { keys, sign } = await createEd25519ReceiptSigner("https://id.test");
  const cartSha = "d".repeat(64);
  const buildSha = "a".repeat(64);
  const header = {
    format: "id.run/v1",
    appId: "zzt/beacon-hall",
    runId: "vm-run-m3-0001",
    buildSha256: buildSha,
    settings: { systemId: "zzt", cartridgeSha256: cartSha },
  };
  const frames = [{ kind: "start", seq: 0, nowMs: 0 }];
  const evidenceSha256 = sha256Hex(new TextEncoder().encode(liveSession.canonicalRunJson({ header, frames })));
  const peerPin = keys.keys[0].publicKey;

  const baseClaim = {
    format: "id.run.receipt/v1",
    issuer: "https://id.test",
    appId: header.appId,
    playerId: "u-" + "2".repeat(64),
    runId: header.runId,
    mode: "replay",
    abi: "id.vm-replay/v1",
    systemId: "zzt",
    verificationTier: "verified_replay",
    boardId: "main",
    metric: "points",
    score: 2500,
    buildSha256: buildSha,
    cartridgeSha256: cartSha,
    evidenceSha256,
    receivedAt: Date.now() - 1000,
    elapsedMs: 1200,
  };

  // Valid real M3 VM receipt (no validatorSha256)
  const m3Receipt = await sign(baseClaim);
  const okRes = await viewer.replayReceiptStatus(
    { header, frames, summary: { receipt: m3Receipt } },
    liveSession,
    undefined,
    peerPin,
  );
  assert.equal(okRes.receiptChecked, true);
  assert.equal(okRes.verificationTier, "verified_replay");
  assert.equal(okRes.validatorId, buildSha);

  // Reject spoofed verificationTier, prototype key "toString", bad scores, and invalid boardId
  for (const [label, patch] of [
    ["self_reported tier", { verificationTier: "self_reported" }],
    ["toString tier", { verificationTier: "toString" }],
    ["negative score", { score: -1 }],
    ["huge score", { score: 1e12 }],
    ["traversal boardId", { boardId: "../evil" }],
    ["prototype boardId", { boardId: "constructor" }],
    ["bad metric", { metric: "evil_metric" }],
    ["wrong systemId", { systemId: "nes" }],
  ]) {
    const badReceipt = await sign({ ...baseClaim, ...patch });
    await assert.rejects(
      viewer.replayReceiptStatus({ header, frames, summary: { receipt: badReceipt } }, liveSession, undefined, peerPin),
      Error,
      `replayReceiptStatus must reject ${label}`,
    );
  }

  // classifyRunTrust must be immune to prototype key "toString"
  const trustProto = viewer.classifyRunTrust(
    { header, frames },
    { verified: true, receiptChecked: true, receiptTrust: "verified", verificationTier: "toString" },
  );
  assert.equal(typeof trustProto.label, "string");
  assert.equal(trustProto.tier, "verified_roc");

  // app-services.mjs must reject prototype keys & ".." in boardId filter and receipt
  const dom = createFakeDom({ href: "https://id.test/try/player/" });
  try {
    const badBoardReceipt1 = await sign({ ...baseClaim, boardId: "constructor" });
    const badBoardReceipt2 = await sign({ ...baseClaim, boardId: "main:a..b" });
    const svc = createAppServices({
      id: header.appId,
      hosted: true,
      canonicalRunJson: liveSession.canonicalRunJson,
      request: async (url) => {
        if (String(url).includes("keys.json")) return Response.json(keys);
        return Response.json({
          format: "id.leaderboard/v1",
          scope: header.appId,
          rows: [
            { playerId: baseClaim.playerId, runId: baseClaim.runId, score: 2500, trust: "verified", receipt: badBoardReceipt1 },
            { playerId: baseClaim.playerId, runId: baseClaim.runId, score: 2500, trust: "verified", receipt: badBoardReceipt2 },
          ],
        });
      },
    });
    await assert.rejects(svc.verifiedStandings(false, { boardId: "constructor" }), /Invalid board slug/);
    await assert.rejects(svc.verifiedStandings(false, { boardId: "main:a..b" }), /Invalid board slug/);
    const res = await svc.verifiedStandings();
    assert.equal(res.rows.length, 0);
    assert.equal(res.hidden, 2);
  } finally {
    dom.restore();
  }
});

test("Oracle: Contradictory trust/verificationTier rows & stale cached self-reported scores are blocked across all 4 surfaces", async () => {
  const { createAppServices } = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/app-services.mjs")).href);
  const cabinet = await import(pathToFileURL(resolve(EXPLORER_DIR, "super/cabinet.mjs")).href);

  // 1. app-services.mjs fail-closed on contradictory row, viewerRank (and viewerRank.row), viewerWindow, stepAssisted/offline
  const dom = createFakeDom({ href: "https://id.test/try/player/" });
  try {
    const { keys, sign } = await createEd25519ReceiptSigner("https://id.test");
    const playerId = "u-" + "3".repeat(64);
    const runId = "vm-run-contra-01";
    const receiptNoTier = await sign({
      format: "id.run.receipt/v1",
      issuer: "https://id.test",
      appId: "zzt/beacon-hall",
      playerId,
      runId,
      mode: "replay",
      abi: "id.vm-replay/v1",
      boardId: "main",
      metric: "points",
      score: 777,
      buildSha256: "a".repeat(64),
      cartridgeSha256: "d".repeat(64),
      evidenceSha256: "c".repeat(64),
      receivedAt: Date.now() - 1000,
      elapsedMs: 1000,
    });
    const svc = createAppServices({
      id: "zzt/beacon-hall",
      hosted: true,
      canonicalRunJson: liveSession.canonicalRunJson,
      request: async (url) => {
        if (String(url).includes("keys.json")) return Response.json(keys);
        return Response.json({
          format: "id.leaderboard/v1",
          scope: "zzt/beacon-hall",
          rows: [
            { displayName: "SpoofSelfTier", playerId, runId, score: 777, trust: "verified", verificationTier: "self_reported", receipt: receiptNoTier },
          ],
          stepAssistedRows: [{ displayName: "StepRow", score: 100 }],
          offlineRows: [{ displayName: "OffRow", score: 200 }],
          viewerRank: { rank: 2, score: 888, trust: "offline", row: { trust: "self_reported", verificationTier: "self_reported" } },
          viewerWindow: [
            { displayName: "WinOffline", score: 11, trust: "offline" },
            { displayName: "WinHyphen", score: 12, trust: "self-reported" },
            { displayName: "WinUpper", score: 13, verificationTier: "SELF_REPORTED" },
            { displayName: "WinMissing", score: 14 },
          ],
        });
      },
    });
    const standings = await svc.verifiedStandings();
    assert.equal(standings.rows.length, 0);
    assert.equal(standings.stepAssistedRows.length, 0);
    assert.equal(standings.offlineRows.length, 0);
    assert.equal(standings.viewerRank, null);
    assert.equal(standings.viewerWindow.length, 0);
  } finally {
    dom.restore();
  }

  // 2. super/cabinet.mjs blocks contradictory trust+verificationTier in scores, viewerWindow, viewerRank, AND filters stale cached self-reported on HTTP 503
  const cabRes = await cabinet.fetchCabinetScores(
    { id: "bricks" },
    {
      fetchImpl: async (url) => {
        if (String(url).startsWith("/try/league/api")) {
          return {
            ok: true,
            json: async () => ({
              scope: "bricks",
              rows: [
                { displayName: "SpoofSelf", score: 100, trust: "self_reported", verificationTier: "verified_replay" },
                { displayName: "SpoofOff", score: 200, trust: "offline", verificationTier: "verified_replay" },
                { displayName: "SpoofHyphen", score: 300, trust: "self-reported", verificationTier: "verified_replay" },
                { displayName: "RealVer", score: 400, trust: "verified", verificationTier: "verified_replay" },
              ],
              viewerRank: { rank: 1, score: 100, trust: "offline", verificationTier: "verified_replay" },
              viewerWindow: [
                { displayName: "WinSpoof", score: 100, trust: "self_reported", verificationTier: "verified_replay" },
              ],
            }),
          };
        }
        return { ok: true, json: async () => ({ items: [] }) };
      },
    },
  );
  assert.deepEqual(cabRes.scores.map((s) => s.player), ["RealVer"]);
  assert.equal(cabRes.viewerRank, null);
  assert.equal(cabRes.viewerWindow.length, 0);

  const cached503 = await cabinet.fetchCabinetScores(
    { id: "bricks" },
    {
      local: () => ({
        scores: [
          { player: "StaleSelf", score: 500, tier: "Self-reported", verificationTier: "self_reported" },
          { player: "StaleOffline", score: 600, tier: "Offline", verificationTier: "self_reported" },
          { player: "StaleVerified", score: 700, tier: "Verified", verificationTier: "verified_roc" },
        ],
      }),
      fetchImpl: async () => ({ ok: false, status: 503, json: async () => ({}) }),
    },
  );
  assert.deepEqual(cached503.scores.map((s) => s.player), ["StaleVerified"]);
});

test("Oracle: Encoded/NFKC/backslash/colon Pool bypasses are blocked across store, replay-viewer, app-services, and system PB store", async () => {
  const helpers = await loadStoreDiscoveryHelpers();
  const viewer = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/replay-viewer.mjs")).href);
  const { createAppServices } = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/app-services.mjs")).href);
  const sysMod = await import(pathToFileURL(resolve(EXPLORER_DIR, "system/system.mjs")).href);

  const bypassVectors = [
    "nes%2fpool",
    "chip8%2fp%6f%6fl",
    "nes%252fpool",
    "nes\uff0fpool",
    "nes\\pool",
    "nes:pool",
    "nes/pool",
    "pool",
  ];
  for (const vec of bypassVectors) {
    assert.equal(helpers.isReplayCapable({ id: vec, kind: "cartridge", systemId: "nes", verified: true }), false, `store must block ${vec}`);
    assert.equal(viewer.isPoolExcludedId(vec), true, `replay-viewer must block ${vec}`);
  }
  assert.equal(helpers.isReplayCapable({ id: "pool-chemistry", verified: true }), true);
  assert.equal(helpers.isReplayCapable({ id: "chip8/pool-chemistry", kind: "cartridge", systemId: "chip8" }), true);
  assert.equal(viewer.isPoolExcludedId("pool-chemistry"), false);
  assert.equal(viewer.isPoolExcludedId("chip8/pool-chemistry"), false);

  // app-services.mjs refuses Pool scope and makes 0 requests
  let poolRequests = 0;
  const poolSvc = createAppServices({
    id: "nes/pool",
    hosted: true,
    request: async () => {
      poolRequests += 1;
      return Response.json({});
    },
  });
  assert.equal(poolSvc.online, false);
  await assert.rejects(poolSvc.verifiedStandings(), /unavailable/);
  assert.equal(poolRequests, 0);

  // system.mjs saveLocalPersonalBestRecord refuses Pool scope
  const pbRes = sysMod.saveLocalPersonalBestRecord(
    { systemId: "nes", profileId: "nes-v1" },
    { cartridgeId: "nes/pool", sha256: "e".repeat(64) },
    "e".repeat(64),
    { boardId: "main", metric: "points", sort: "desc", value: 100 },
  );
  assert.equal(pbRes.ok, false);
  assert.equal(pbRes.code, "pool_excluded");
});

test("Oracle: /try/system/ URL sanitization blocks javascript: appUrl, unanchored GitHub refs, www.github.com, raw.githubusercontent.com/main, CRLF, and path traversal", async () => {
  const sysMod = await import(pathToFileURL(resolve(EXPLORER_DIR, "system/system.mjs")).href);
  const sha = "0123456789abcdef0123456789abcdef01234567";

  // sanitizeCommitPinnedUrl vectors
  assert.equal(sysMod.sanitizeCommitPinnedUrl(`https://github.com/org/repo/blob/${sha}/a.zzt`), `https://github.com/org/repo/blob/${sha}/a.zzt`);
  assert.equal(sysMod.sanitizeCommitPinnedUrl(`https://raw.githubusercontent.com/org/repo/${sha}/a.zzt`), `https://raw.githubusercontent.com/org/repo/${sha}/a.zzt`);
  for (const bad of [
    `https://github.com/org/repo/blob/v1.0/tree/${sha}/a.zzt`,
    `https://www.github.com/org/repo/blob/v1.0/a.zzt`,
    `https://github.com/org/repo/raw/main/a.zzt`,
    `https://raw.githubusercontent.com/org/repo/main/a.zzt`,
    `\r\nhttps://github.com/org/repo/blob/${sha}/a.zzt`,
    `https://github.com/org/repo/blob/${sha}/a.zzt\n`,
  ]) {
    assert.equal(sysMod.sanitizeCommitPinnedUrl(bad), null, `sanitizeCommitPinnedUrl must reject ${JSON.stringify(bad)}`);
  }

  // sanitizeSameOriginAppUrl & mergeAndFilterCartridges appUrl sanitization
  assert.equal(sysMod.sanitizeSameOriginAppUrl("javascript:alert(1)", "zzt-xss"), "/try/store/?id=zzt-xss");
  assert.equal(sysMod.sanitizeSameOriginAppUrl("/try/store/../evil", "zzt-xss"), "/try/store/?id=zzt-xss");
  assert.equal(sysMod.sanitizeSameOriginAppUrl("/try/store/?id=ok-app", "ok-app"), "/try/store/?id=ok-app");
  const merged = sysMod.mergeAndFilterCartridges({
    published: [{ cartridgeId: "zzt/xss", isPublished: true, appId: "zzt-xss", appUrl: "javascript:alert(1)" }],
  });
  assert.equal(merged[0].appUrl, "/try/store/?id=zzt-xss");

  // normalizeVendoredCartridgeEntry().url rejects path traversal
  const trav = sysMod.normalizeVendoredCartridgeEntry({
    cartridgeId: "zzt/trav",
    systemId: "zzt",
    url: "/try/../../etc/passwd",
  });
  assert.equal(trav.url, null);
  const encTrav = sysMod.normalizeVendoredCartridgeEntry({
    cartridgeId: "zzt/trav2",
    systemId: "zzt",
    url: "/try/%2e%2e/secret",
  });
  assert.equal(encTrav.url, null);
});

test("Oracle: Launchpad store normalizes Super-board metric to 'points', allows record_match without scoreInput.required, and strips contradictory rows", async () => {
  const postPayloads = [];
  const dom = createFakeDom({
    href: "https://id.test/try/store/?id=rally",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("/try/store/api") || s.includes("./api")) {
        return Response.json({
          actor: { id: "g-guest", guest: true, name: "Guest" },
          aliases: {},
          following: [],
          library: [],
          namespaces: [],
          listings: [
            {
              id: "rally",
              namespace: "id",
              name: "rally",
              title: "Comet Rally",
              description: "Arcade rally.",
              category: "game",
              kind: "app",
              version: "1.0.0",
            },
          ],
        });
      }
      if (s.includes("/try/league/api") && init?.method === "POST") {
        const body = JSON.parse(init.body);
        postPayloads.push(body);
        return Response.json({ ok: true });
      }
      if (s.includes("/try/league/api")) {
        return Response.json({
          format: "id.leaderboard/v1",
          scope: "rally",
          boardId: "main",
          boardSpec: { boardId: "main", label: "High Score", category: "score", metric: "score", direction: "desc" },
          boards: [
            { boardId: "main", label: "High Score", category: "score", metric: "score", direction: "desc" },
            { boardId: "match:elo", label: "Elo", category: "match_competitive", metric: "elo", direction: "desc" },
          ],
          selfReportedAvailable: true,
          rows: [
            { displayName: "SpoofOffline", score: 5000, trust: "offline", verificationTier: "verified_replay" },
            { displayName: "SpoofHyphen", score: 4000, trust: "self-reported", verificationTier: "verified_replay" },
            { displayName: "LegitVer", score: 3000, trust: "verified", verificationTier: "verified_roc" },
          ],
        });
      }
      return Response.json({});
    },
  });

  try {
    seedDomFromHtmlBody(dom.document, readExplorer("store/index.html"));
    await loadBundledStoreModule("r5-ui-integration-rally-iter2");
    for (let i = 0; i < 30 && !dom.document.getElementById("detail")?.textContent.includes("LegitVer"); i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    const detail = dom.document.getElementById("detail");
    assert.ok(detail.textContent.includes("LegitVer"));
    assert.ok(!detail.textContent.includes("SpoofOffline"), "contradictory offline row must be hidden");
    assert.ok(!detail.textContent.includes("SpoofHyphen"), "contradictory self-reported row must be hidden");

    const form = detail.querySelector("form.lb-submit-form");
    assert.ok(form, "PB submit form must exist");
    const inputs = form.querySelectorAll("input");
    const scoreInput = inputs[0];
    assert.ok(!scoreInput.required, "scoreInput must not unconditionally set required=true (blocks record_match)");
    scoreInput.value = "4200";
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postPayloads.length, 1);
    assert.equal(postPayloads[0].op, "submit_self_reported");
    assert.equal(postPayloads[0].metric, "points", "Super-board 'score' metric must normalize to 'points'");
  } finally {
    dom.restore();
  }
});

test("Oracle: /try/system/ opt-in leaderboard preserves verified rows without duplicating self-reported, guards raw IDs, formats PB level/sortDirection, and chunks /frames + sends romBase64", async () => {
  const zztRom = readFixture("zzt/beacon_hall.zzt");
  const zztCore = readFixture("zzt/core/zzt_core.wasm");
  const zztManifest = readExplorer("platforms/fixtures/zzt/manifest.json");
  const leagueGets = [];
  const leaguePosts = [];
  const frameBatches = [];
  let verifyBodySent = null;

  const dom = createFakeDom({
    href: "https://id.test/try/system/zzt/",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("zzt/manifest.json")) {
        return new Response(zztManifest, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("zzt_core.wasm")) {
        return new Response(zztCore, { status: 200, headers: { "content-type": "application/wasm" } });
      }
      if (s.includes("beacon_hall.zzt")) {
        return new Response(zztRom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("/try/league/api") && init?.method === "POST") {
        leaguePosts.push(JSON.parse(init.body));
        return Response.json({ ok: true });
      }
      if (s.includes("/try/league/api")) {
        leagueGets.push(s);
        const u = new URL(s, "https://id.test");
        const incSelf = u.searchParams.get("includeSelfReported") === "1";
        return Response.json({
          format: "id.leaderboard/v1",
          scope: "zzt/beacon-hall",
          boardId: "main",
          boardSpec: { boardId: "main", label: "High Score", category: "score", metric: "points", direction: "desc" },
          boards: [{ boardId: "main", label: "High Score", category: "score", metric: "points", direction: "desc" }],
          rows: [
            { displayName: "VerifiedChamp", playerId: "u-" + "1".repeat(64), score: 500, trust: "verified", verificationTier: "verified_replay" },
            { displayName: "u-abcdef0123456789", score: 450, trust: "verified", verificationTier: "verified_replay" },
            { displayName: "SpoofOffline", score: 9999, trust: "offline", verificationTier: "verified_replay" },
          ],
          selfReportedRows: incSelf
            ? [{ displayName: "SelfFan", playerId: "u-" + "2".repeat(64), score: 1234, trust: "self_reported", verificationTier: "self_reported" }]
            : [],
        });
      }
      if (s.includes("/try/runs/start")) {
        return Response.json({ ok: true });
      }
      if (s.includes("/frames")) {
        const b = JSON.parse(init.body);
        frameBatches.push(b.frames.length);
        return Response.json({ ok: true });
      }
      if (s.includes("/verify")) {
        verifyBodySent = JSON.parse(init.body);
        return Response.json({ ok: true, verificationTier: "verified_replay", score: 0 });
      }
      return Response.json({});
    },
  });

  try {
    seedDomFromHtmlBody(dom.document, readExplorer("system/index.html"));
    await import(pathToFileURL(resolve(EXPLORER_DIR, "system/system.mjs")).href + "?iter2_sys_test=" + Date.now());
    for (let i = 0; i < 40 && !dom.document.getElementById("console-status")?.textContent.includes("Beacon Hall"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }

    // 1. Default leaderboard view: trust=verified_tier, hides contradictory SpoofOffline, masks raw account ID
    const lbPanel = dom.document.getElementById("leaderboard-panel");
    lbPanel.open = true;
    lbPanel.dispatchEvent({ type: "toggle" });
    for (let i = 0; i < 30 && leagueGets.length < 1; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    await new Promise((r) => setTimeout(r, 25));
    const lbMount = dom.document.getElementById("leaderboard-mount");
    assert.ok(lbMount.textContent.includes("VerifiedChamp"));
    assert.ok(!lbMount.textContent.includes("SpoofOffline"), "contradictory offline row must be filtered");
    assert.ok(!lbMount.textContent.includes("u-abcdef0123456789"), "raw account ID must be masked to Player");

    // 2. Opt-in toggle: sends trust=verified_tier&includeSelfReported=1, keeps verified rows, renders SelfFan exactly once
    const toggle = dom.document.getElementById("leaderboard-show-self-reported");
    toggle.checked = true;
    toggle.dispatchEvent({ type: "change" });
    for (let i = 0; i < 30 && leagueGets.length < 2; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    await new Promise((r) => setTimeout(r, 25));
    const optUrl = new URL(leagueGets[1], "https://id.test");
    assert.equal(optUrl.searchParams.get("trust"), "verified_tier");
    assert.equal(optUrl.searchParams.get("includeSelfReported"), "1");
    assert.ok(lbMount.textContent.includes("VerifiedChamp"), "verified rows must NOT be dropped on opt-in");
    const selfCount = lbMount.textContent.split("SelfFan").length - 1;
    assert.equal(selfCount, 1, "self-reported row must appear exactly once (no duplication)");

    // 3. PB submit: numeric level -> integer metrics.level; string level -> metrics.levelName; registered board omits sortDirection
    dom.document.getElementById("pb-board-id").value = "main";
    dom.document.getElementById("pb-metric").value = "timeMs";
    dom.document.getElementById("pb-value").value = "38900";
    dom.document.getElementById("pb-level").value = "2";
    dom.document.getElementById("btn-submit-self-reported").dispatchEvent({ type: "click" });
    for (let i = 0; i < 20 && leaguePosts.length < 1; i++) await new Promise((r) => setTimeout(r, 15));
    assert.equal(leaguePosts[0].metrics.level, 2);
    assert.equal(leaguePosts[0].sortDirection, undefined, "registered board must not override sortDirection");

    dom.document.getElementById("pb-level").value = "1-1";
    dom.document.getElementById("btn-submit-self-reported").dispatchEvent({ type: "click" });
    for (let i = 0; i < 20 && leaguePosts.length < 2; i++) await new Promise((r) => setTimeout(r, 15));
    assert.equal(leaguePosts[1].metrics.level, undefined);
    assert.equal(leaguePosts[1].metrics.levelName, "1-1");

    // 4. Save & Verify Replay passes boardId and romBase64
    dom.document.getElementById("btn-submit-replay").dispatchEvent({ type: "click" });
    for (let i = 0; i < 30 && !verifyBodySent; i++) await new Promise((r) => setTimeout(r, 20));
    assert.ok(verifyBodySent, `verify endpoint must be called (status=${dom.document.getElementById("console-status")?.textContent})`);
    assert.equal(verifyBodySent.boardId, "main");
    assert.equal(typeof verifyBodySent.romBase64, "string");
    assert.ok(verifyBodySent.romBase64.length > 0, "romBase64 must be supplied for loaded ROM");
    assert.ok(frameBatches.every((len) => len <= 512), "every /frames batch must be <= 512 frames");
  } finally {
    dom.restore();
  }
});

test("Oracle: Player replay-viewer createVmAdapterForSystem preserves gbc systemId when precompiled coreWasmModule is passed", async (t) => {
  const viewer = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/replay-viewer.mjs")).href);
  const gbcRom = readFixture("gb/homebrew.gbc");
  const gbCoreBytes = readFixture("gb/core/gb_core.wasm");
  const gbCoreMod = await WebAssembly.compile(gbCoreBytes);
  const gbcSha = sha256Hex(gbcRom);

  const gbcRec = createRecordedAdapter(createGbAdapter({ coreWasmModule: gbCoreMod, systemId: "gbc" }), {
    systemId: "gbc",
    profileId: "gbc-v1",
    cartridgeSha256: gbcSha,
    keyframeInterval: 1,
  });
  await gbcRec.load(gbcRom);
  gbcRec.runFrame();
  gbcRec.runFrame();
  const encoded = encodeVmReplayToRunFrames(gbcRec.getReplayRecording(), { appId: "gbc-prism", modeRoot: "system" });
  gbcRec.dispose?.();

  const ctrl = viewer.createReplayController(
    { header: encoded.header, frames: encoded.frames },
    { deps: liveSession, romBytes: gbcRom, coreWasmModule: gbCoreMod },
  );
  t.after(() => ctrl.close());
  const ver = await ctrl.verify();
  assert.equal(ver.verified, true, `gbc verify with coreWasmModule must succeed (got: ${ver.error})`);
  assert.equal(ver.systemId, "gbc");
});

test("Oracle: Real verifyVmRun() receipts with M1 RAM-watch metrics (pings, presses) and watchless score:null pass Player replay-viewer and app-services", async (t) => {
  const viewer = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/replay-viewer.mjs")).href);
  const { createAppServices } = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/app-services.mjs")).href);
  const scoreProof = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/score-proof.mjs")).href);
  const issuer = "https://id.test";
  const { keys, signRunReceipt, publicKey } = await createEd25519ReceiptSigner(issuer);
  const playerId = "u-" + "5".repeat(64);
  const env = { RUN_ISSUER: issuer, signRunReceipt };

  // Confirm all 6 real M1 metrics + 6 M2 board metrics are in score-proof VALID_RECEIPT_METRICS
  for (const m of ["presses", "pings", "loops", "gems", "writes", "tests", "laps", "coins", "deaths", "kills", "assists", "health"]) {
    assert.ok(scoreProof.VALID_RECEIPT_METRICS.includes(m), `score-proof must include metric ${m}`);
  }

  // 1. wasm4/beacon.wasm -> metric: "pings"
  const wasm4Rom = readFixture("wasm4/beacon.wasm");
  const wasm4Sha = sha256Hex(wasm4Rom);
  const wasm4Watch = findWatchDescriptor({ systemId: "wasm4", cartridgeSha256: wasm4Sha, cartridgeId: "wasm4/beacon" });
  assert.ok(wasm4Watch, "wasm4/beacon watch descriptor must resolve");
  const wasm4Rec = createRecordedAdapter(createWasm4Adapter(), {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeId: "wasm4/beacon",
    cartridgeSha256: wasm4Sha,
    watchDescriptor: wasm4Watch,
    keyframeInterval: 1,
  });
  await wasm4Rec.load(wasm4Rom);
  wasm4Rec.runFrame();
  wasm4Rec.runFrame();
  const wasm4Encoded = encodeVmReplayToRunFrames(wasm4Rec.getReplayRecording(), { appId: "wasm4/beacon", modeRoot: "system" });
  wasm4Rec.dispose?.();

  const wasm4Ver = await verifyVmRun({
    env,
    header: wasm4Encoded.header,
    frames: wasm4Encoded.frames,
    romBytes: wasm4Rom,
    watchDescriptor: wasm4Watch,
    owner: { id: playerId },
    allowDynamicWasm: true,
  });
  assert.equal(wasm4Ver.ok, true, `wasm4 verifyVmRun must succeed (got ${wasm4Ver.reason})`);
  assert.equal(wasm4Ver.receipt.metric, "pings");
  const wasm4Status = await viewer.replayReceiptStatus(
    { header: wasm4Encoded.header, frames: wasm4Encoded.frames, summary: { receipt: wasm4Ver.receipt } },
    liveSession,
    undefined,
    publicKey,
  );
  assert.equal(wasm4Status.receiptChecked, true);

  // 2. nes/homebrew.nes -> metric: "presses"
  const nesRom = readFixture("nes/homebrew.nes");
  const nesCore = readFixture("nes/core/nes_core.wasm");
  const nesCoreMod = await WebAssembly.compile(nesCore);
  const nesSha = sha256Hex(nesRom);
  const nesWatch = findWatchDescriptor({ systemId: "nes", cartridgeSha256: nesSha, cartridgeId: "nes/homebrew" });
  assert.ok(nesWatch, "nes/homebrew watch descriptor must resolve");
  const nesRec = createRecordedAdapter(createNesAdapter({ coreWasmModule: nesCoreMod }), {
    systemId: "nes",
    profileId: "nes-v1",
    cartridgeId: "nes/homebrew",
    cartridgeSha256: nesSha,
    watchDescriptor: nesWatch,
    keyframeInterval: 1,
  });
  await nesRec.load(nesRom);
  nesRec.runFrame();
  nesRec.runFrame();
  const nesEncoded = encodeVmReplayToRunFrames(nesRec.getReplayRecording(), { appId: "nes/homebrew", modeRoot: "system" });
  nesRec.dispose?.();

  const nesVer = await verifyVmRun({
    env,
    header: nesEncoded.header,
    frames: nesEncoded.frames,
    romBytes: nesRom,
    watchDescriptor: nesWatch,
    owner: { id: playerId },
    vmCoreModules: { nes: nesCoreMod },
  });
  assert.equal(nesVer.ok, true, `nes verifyVmRun must succeed (got ${nesVer.reason})`);
  assert.equal(nesVer.receipt.metric, "presses");
  const nesStatus = await viewer.replayReceiptStatus(
    { header: nesEncoded.header, frames: nesEncoded.frames, summary: { receipt: nesVer.receipt } },
    liveSession,
    undefined,
    publicKey,
  );
  assert.equal(nesStatus.receiptChecked, true);

  // Verify BOTH wasm4/beacon ("pings") and nes/homebrew ("presses") pass app-services verifiedStandings
  const dom = createFakeDom({ href: `${issuer}/try/player/` });
  try {
    for (const receipt of [wasm4Ver.receipt, nesVer.receipt]) {
      const scopeId = receipt.appId;
      const svc = createAppServices({
        id: scopeId,
        hosted: true,
        canonicalRunJson: liveSession.canonicalRunJson,
        request: async (url) => {
          if (String(url).includes("keys.json")) return Response.json(keys);
          return Response.json({
            format: "id.leaderboard/v1",
            scope: scopeId,
            rows: [
              {
                displayName: "VmAce",
                playerId: receipt.playerId,
                runId: receipt.runId,
                score: receipt.score,
                trust: "verified",
                verificationTier: receipt.verificationTier,
                receipt,
              },
            ],
          });
        },
      });
      const res = await svc.verifiedStandings();
      assert.equal(res.rows.length, 1, `${scopeId} (${receipt.metric}) must be accepted by verifiedStandings`);
      assert.equal(res.hidden, 0);
    }
  } finally {
    dom.restore();
  }

  // 3. Watchless chip8/base_smoke.ch8 -> score: null, metric: "frames"
  const chip8Rom = readFixture("chip8/base_smoke.ch8");
  const chip8Core = readFixture("chip8/core/chip8_core.wasm");
  const chip8CoreMod = await WebAssembly.compile(chip8Core);
  const chip8Sha = sha256Hex(chip8Rom);
  const chip8Rec = createRecordedAdapter(createChip8Adapter({ coreWasmModule: chip8CoreMod, profileId: "chip8" }), {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeId: "chip8/base-smoke",
    cartridgeSha256: chip8Sha,
    keyframeInterval: 1,
  });
  await chip8Rec.load(chip8Rom);
  chip8Rec.resume?.();
  chip8Rec.runFrame();
  chip8Rec.runFrame();
  const chip8Encoded = encodeVmReplayToRunFrames(chip8Rec.getReplayRecording(), { appId: "chip8/base-smoke", modeRoot: "system" });
  chip8Rec.dispose?.();

  const chip8Ver = await verifyVmRun({
    env,
    header: chip8Encoded.header,
    frames: chip8Encoded.frames,
    romBytes: chip8Rom,
    owner: { id: playerId },
    vmCoreModules: { chip8: chip8CoreMod },
  });
  assert.equal(chip8Ver.ok, true, `chip8 verifyVmRun must succeed (got ${chip8Ver.reason})`);
  assert.equal(chip8Ver.receipt.score, null);
  assert.equal(chip8Ver.receipt.metric, "frames");
  assert.equal(chip8Ver.receipt.verificationTier, "verified_replay");

  const chip8Status = await viewer.replayReceiptStatus(
    { header: chip8Encoded.header, frames: chip8Encoded.frames, summary: { receipt: chip8Ver.receipt } },
    liveSession,
    undefined,
    publicKey,
  );
  assert.equal(chip8Status.receiptChecked, true);
  assert.equal(chip8Status.verificationTier, "verified_replay");
  assert.ok(!chip8Status.message.includes("score null"), `message must not include "score null": ${chip8Status.message}`);
  assert.ok(chip8Status.message.includes("replay verified"), `message must include "replay verified": ${chip8Status.message}`);

  const dom2 = createFakeDom({
    href: `${issuer}/try/player/`,
    fetchImpl: async (url) => {
      if (String(url).includes("keys.json")) return Response.json(keys);
      return Response.json({});
    },
  });
  try {
    const ctrl = viewer.createReplayController(
      { header: chip8Encoded.header, frames: chip8Encoded.frames, summary: { receipt: chip8Ver.receipt } },
      { deps: liveSession, romBytes: chip8Rom, coreWasmModule: chip8CoreMod },
    );
    t.after(() => ctrl.close());
    const ctrlVer = await ctrl.verify();
    assert.equal(ctrlVer.verified, true);
    assert.equal(ctrlVer.receiptChecked, true);
    assert.equal(ctrlVer.verificationTier, "verified_replay");
    const trust = viewer.classifyRunTrust({ header: chip8Encoded.header, frames: chip8Encoded.frames }, ctrlVer);
    assert.equal(trust.tier, "verified_replay");
  } finally {
    dom2.restore();
  }
});

test("Oracle: replayReceiptStatus binds header.vm.cartridgeSha256 and header.buildSha256 on VM receipts", async () => {
  const viewer = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/replay-viewer.mjs")).href);
  const issuer = "https://id.test";
  const { sign, publicKey } = await createEd25519ReceiptSigner(issuer);
  const frames = [];

  // 1. header.vm.cartridgeSha256 mismatch (without header.settings.cartridgeSha256)
  const vmHeader = {
    format: "id.run/v1",
    appId: "zzt/beacon-hall",
    runId: "vm-bind-test-01",
    modeRoot: "system",
    buildSha256: "a".repeat(64),
    vm: { systemId: "zzt", cartridgeSha256: "c".repeat(64) },
  };
  const evVm = liveSession.sha256HexSync(liveSession.canonicalRunJson({ header: vmHeader, frames }));
  const badCartReceipt = await sign({
    format: "id.run.receipt/v1",
    issuer,
    appId: vmHeader.appId,
    playerId: "u-" + "6".repeat(64),
    runId: vmHeader.runId,
    mode: "replay",
    abi: "id.vm-replay/v1",
    systemId: "zzt",
    boardId: "main",
    metric: "points",
    score: 100,
    buildSha256: "a".repeat(64),
    cartridgeSha256: "b".repeat(64),
    evidenceSha256: evVm,
    receivedAt: Date.now() - 1000,
    elapsedMs: 1000,
  });
  await assert.rejects(
    viewer.replayReceiptStatus({ header: vmHeader, frames, summary: { receipt: badCartReceipt } }, liveSession, undefined, publicKey),
    /does not match this VM replay/,
  );

  // 2. header.buildSha256 mismatch
  const buildHeader = {
    format: "id.run/v1",
    appId: "zzt/beacon-hall",
    runId: "vm-bind-test-02",
    modeRoot: "system",
    buildSha256: "a".repeat(64),
    settings: { systemId: "zzt", cartridgeSha256: "b".repeat(64) },
  };
  const evBuild = liveSession.sha256HexSync(liveSession.canonicalRunJson({ header: buildHeader, frames }));
  const badBuildReceipt = await sign({
    format: "id.run.receipt/v1",
    issuer,
    appId: buildHeader.appId,
    playerId: "u-" + "6".repeat(64),
    runId: buildHeader.runId,
    mode: "replay",
    abi: "id.vm-replay/v1",
    systemId: "zzt",
    boardId: "main",
    metric: "points",
    score: 100,
    buildSha256: "c".repeat(64),
    cartridgeSha256: "b".repeat(64),
    evidenceSha256: evBuild,
    receivedAt: Date.now() - 1000,
    elapsedMs: 1000,
  });
  await assert.rejects(
    viewer.replayReceiptStatus({ header: buildHeader, frames, summary: { receipt: badBuildReceipt } }, liveSession, undefined, publicKey),
    /does not match this VM replay/,
  );
});

test("Oracle: Trailing-dot FQDNs rejected by sanitizeCommitPinnedUrl and romUrl/upstreamUrl/vendorUrl sanitized in extractPublishedCartridgesFromStore & mergeAndFilterCartridges", async () => {
  const sysMod = await import(pathToFileURL(resolve(EXPLORER_DIR, "system/system.mjs")).href);
  const sha = "0123456789abcdef0123456789abcdef01234567";

  for (const trailingDotUrl of [
    "https://github.com./org/repo/blob/v1.0/a.zzt",
    "https://www.github.com./org/repo/blob/v1.0/a.zzt",
    "https://raw.githubusercontent.com./org/repo/main/a.zzt",
    `https://github.com./org/repo/blob/${sha}/a.zzt`,
  ]) {
    assert.equal(sysMod.sanitizeCommitPinnedUrl(trailingDotUrl), null, `must reject trailing-dot URL ${trailingDotUrl}`);
  }

  const extracted = sysMod.extractPublishedCartridgesFromStore(
    {
      listings: [
        {
          id: "zzt-evil",
          kind: "cartridge",
          systemId: "zzt",
          romUrl: "/try/../../etc/passwd",
          upstreamUrl: "javascript:alert(1)",
          vendorUrl: "https://github.com/org/repo/blob/main/a.zzt",
        },
        {
          id: "zzt-crlf",
          kind: "cartridge",
          systemId: "zzt",
          romUrl: "\r\n/try/a.zzt",
          upstreamUrl: `https://github.com/org/repo/blob/${sha}/a.zzt`,
          vendorUrl: `https://github.com/developing-today-vendored/repo/blob/${sha}/a.zzt`,
        },
        {
          id: "zzt-pct-trav",
          kind: "cartridge",
          systemId: "zzt",
          romUrl: "/try/%2e%2e/etc/passwd",
        },
      ],
    },
    "zzt",
  );
  assert.equal(extracted.length, 3);
  assert.equal(extracted[0].url, null);
  assert.equal(extracted[0].upstreamUrl, null);
  assert.equal(extracted[0].vendorUrl, null);
  assert.equal(extracted[1].url, null);
  assert.equal(extracted[1].upstreamUrl, `https://github.com/org/repo/blob/${sha}/a.zzt`);
  assert.equal(extracted[1].vendorUrl, `https://github.com/developing-today-vendored/repo/blob/${sha}/a.zzt`);
  assert.equal(extracted[2].url, null);

  const merged = sysMod.mergeAndFilterCartridges({
    published: [
      { cartridgeId: "zzt/hostile-url", isPublished: true, appId: "zzt-hostile", url: "/try/../../etc/passwd" },
      { cartridgeId: "zzt/hostile-crlf", isPublished: true, appId: "zzt-crlf", url: "\r\n/try/a.zzt" },
    ],
  });
  assert.equal(merged[0].url, null);
  assert.equal(merged[1].url, null);
});

test("Oracle: super/cabinet.mjs rejects whitespace/non-string provenance and unattributed cached rows on HTTP 503", async () => {
  const cabinet = await import(pathToFileURL(resolve(EXPLORER_DIR, "super/cabinet.mjs")).href);

  const liveRes = await cabinet.fetchCabinetScores(
    { id: "bricks" },
    {
      fetchImpl: async (url) => {
        if (String(url).startsWith("/try/league/api")) {
          return {
            ok: true,
            json: async () => ({
              scope: "bricks",
              rows: [
                { displayName: "SpoofWs", score: 840, trust: "   ", verificationTier: "verified_replay" },
                { displayName: "SpoofNum", score: 830, trust: 123, verificationTier: "verified_replay" },
                { displayName: "CleanVer", score: 820, trust: "verified", verificationTier: "verified_replay" },
              ],
              viewerWindow: [
                { displayName: "WinWs", score: 840, trust: "   ", verificationTier: "verified_replay" },
                { displayName: "WinNum", score: 830, trust: 123, verificationTier: "verified_replay" },
              ],
            }),
          };
        }
        return { ok: true, json: async () => ({ items: [] }) };
      },
    },
  );
  assert.deepEqual(liveRes.scores.map((s) => s.player), ["CleanVer"]);
  assert.equal(liveRes.viewerWindow.length, 0);

  const cached503 = await cabinet.fetchCabinetScores(
    { id: "bricks" },
    {
      local: () => ({
        scores: [
          { player: "CachedLegit", score: 1000, tier: "Verified", verificationTier: "verified_roc" },
          { player: "CachedNoProv", score: 500 },
          { player: "CachedWs", score: 400, trust: "   ", verificationTier: "verified_replay" },
          { player: "CachedNum", score: 300, trust: 123, verificationTier: "verified_replay" },
        ],
      }),
      fetchImpl: async () => ({ ok: false, status: 503, json: async () => ({}) }),
    },
  );
  assert.deepEqual(cached503.scores.map((s) => s.player), ["CachedLegit"]);
});

test("Oracle: Leading-segment pool/anything blocked in system.mjs saveLocalPersonalBestRecord & super/boards.mjs isPoolGame while pool-chemistry stays allowed", async () => {
  const sysMod = await import(pathToFileURL(resolve(EXPLORER_DIR, "system/system.mjs")).href);
  const boards = await import(pathToFileURL(resolve(EXPLORER_DIR, "super/boards.mjs")).href);

  for (const blocked of ["pool/anything", "pool%2fanything", "pool\uff0fanything", "nes/pool", "pool"]) {
    assert.equal(boards.isPoolGame(blocked), true, `super/boards.isPoolGame must block ${blocked}`);
    const pbRes = sysMod.saveLocalPersonalBestRecord(
      { systemId: "nes", profileId: "nes-v1" },
      { cartridgeId: blocked, sha256: "e".repeat(64) },
      "e".repeat(64),
      { boardId: "main", metric: "points", sort: "desc", value: 100 },
    );
    assert.equal(pbRes.ok, false, `saveLocalPersonalBestRecord must block ${blocked}`);
    assert.equal(pbRes.code, "pool_excluded");
  }

  for (const allowed of ["pool-chemistry", "chip8/pool-chemistry"]) {
    assert.equal(boards.isPoolGame(allowed), false, `super/boards.isPoolGame must allow ${allowed}`);
    const pbOk = sysMod.saveLocalPersonalBestRecord(
      { systemId: "chip8", profileId: "chip8" },
      { cartridgeId: allowed, sha256: "f".repeat(64) },
      "f".repeat(64),
      { boardId: "main", metric: "points", sort: "desc", value: 100 },
    );
    assert.equal(pbOk.ok, true, `saveLocalPersonalBestRecord must allow ${allowed}`);
  }
});

test("Oracle: /try/system/ unwatched replay verify (score: null) omits 'score null' and keydown ignores ev.repeat", async () => {
  const chip8Rom = readFixture("chip8/base_smoke.ch8");
  const chip8Core = readFixture("chip8/core/chip8_core.wasm");
  let verifyCalled = false;

  const dom = createFakeDom({
    href: "https://id.test/try/system/chip8/",
    fetchImpl: async (url) => {
      const s = String(url);
      if (s.includes("chip8_core.wasm")) {
        return new Response(chip8Core, { status: 200, headers: { "content-type": "application/wasm" } });
      }
      if (s.includes("base_smoke.ch8")) {
        return new Response(chip8Rom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("/try/runs/start") || s.includes("/frames")) {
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
    seedDomFromHtmlBody(dom.document, readExplorer("system/index.html"));
    await import(pathToFileURL(resolve(EXPLORER_DIR, "system/system.mjs")).href + "?iter3_sys_null=" + Date.now());
    for (let i = 0; i < 40 && !dom.document.getElementById("console-status")?.textContent.includes("Base CHIP-8"); i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    let repeatPrevented = false;
    dom.window.dispatchEvent({
      type: "keydown",
      key: "ArrowUp",
      code: "ArrowUp",
      repeat: true,
      preventDefault() {
        repeatPrevented = true;
      },
    });
    assert.equal(repeatPrevented, false, "keydown with ev.repeat=true must be ignored");

    let firstPrevented = false;
    dom.window.dispatchEvent({
      type: "keydown",
      key: "ArrowUp",
      code: "ArrowUp",
      repeat: false,
      preventDefault() {
        firstPrevented = true;
      },
    });
    assert.equal(firstPrevented, true, "non-repeat ArrowUp keydown must be handled");

    dom.document.getElementById("btn-submit-replay").dispatchEvent({ type: "click" });
    for (let i = 0; i < 30 && !verifyCalled; i++) {
      await new Promise((r) => setTimeout(r, 20));
    }
    await new Promise((r) => setTimeout(r, 25));
    const statusText = dom.document.getElementById("console-status")?.textContent || "";
    assert.equal(verifyCalled, true, "verify endpoint must be called");
    assert.ok(statusText.includes("Replay verified (Verified · Replay)."), `unexpected statusText: ${statusText}`);
    assert.ok(!statusText.includes("score null"), `statusText must not contain 'score null': ${statusText}`);
  } finally {
    dom.restore();
  }
});

test("Oracle: Signed Ed25519 VM receipts with bestLapMs, completionPct, levelReached, and levelsCompleted pass replayReceiptStatus, app-services, and score-proof (30 metrics)", async () => {
  const viewer = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/replay-viewer.mjs")).href);
  const { createAppServices } = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/app-services.mjs")).href);
  const scoreProof = await import(pathToFileURL(resolve(EXPLORER_DIR, "player/club/score-proof.mjs")).href);

  const newMetrics = ["bestLapMs", "completionPct", "levelReached", "levelsCompleted"];
  assert.equal(scoreProof.VALID_RECEIPT_METRICS.length, 30, "score-proof VALID_RECEIPT_METRICS must stay synced at 30 metrics");
  for (const metric of newMetrics) {
    assert.ok(scoreProof.VALID_RECEIPT_METRICS.includes(metric), `score-proof must include ${metric}`);
  }

  const issuer = "https://id.test";
  const { keys, sign, publicKey } = await createEd25519ReceiptSigner(issuer);
  const playerId = "u-" + "7".repeat(64);
  const buildSha = "a".repeat(64);
  const cartSha = "b".repeat(64);
  const frames = [{ kind: "start", seq: 0, nowMs: 0 }];

  const dom = createFakeDom({ href: `${issuer}/try/player/` });
  try {
    for (const [idx, [metric, boardId, score]] of [
      ["bestLapMs", "best-lap", 31450],
      ["completionPct", "completion", 100],
      ["levelReached", "main", 12],
      ["levelsCompleted", "main", 8],
    ].entries()) {
      const header = {
        format: "id.run/v1",
        appId: "nes/racer",
        runId: `vm-metric-iter4-0${idx + 1}`,
        modeRoot: "system",
        buildSha256: buildSha,
        settings: { systemId: "nes", cartridgeSha256: cartSha },
      };
      const evidenceSha256 = sha256Hex(new TextEncoder().encode(liveSession.canonicalRunJson({ header, frames })));
      const receipt = await sign({
        format: "id.run.receipt/v1",
        issuer,
        appId: header.appId,
        playerId,
        runId: header.runId,
        mode: "replay",
        abi: "id.vm-replay/v1",
        systemId: "nes",
        verificationTier: "verified_replay",
        boardId,
        metric,
        score,
        buildSha256: buildSha,
        cartridgeSha256: cartSha,
        evidenceSha256,
        receivedAt: Date.now() - 1000,
        elapsedMs: 12000,
      });

      const status = await viewer.replayReceiptStatus(
        { header, frames, summary: { receipt } },
        liveSession,
        undefined,
        publicKey,
      );
      assert.equal(status.receiptChecked, true, `replayReceiptStatus must accept metric ${metric}`);
      assert.equal(status.verificationTier, "verified_replay");

      const svc = createAppServices({
        id: header.appId,
        hosted: true,
        canonicalRunJson: liveSession.canonicalRunJson,
        request: async (url) => {
          if (String(url).includes("keys.json")) return Response.json(keys);
          return Response.json({
            format: "id.leaderboard/v1",
            scope: header.appId,
            boardId,
            rows: [
              {
                displayName: "MetricAce",
                playerId,
                runId: header.runId,
                score,
                trust: "verified",
                verificationTier: "verified_replay",
                metric,
                receipt,
              },
            ],
          });
        },
      });
      const standings = await svc.verifiedStandings(false, { boardId });
      assert.equal(standings.rows.length, 1, `app-services verifiedStandings must accept metric ${metric}`);
      assert.equal(standings.hidden, 0);
    }

    // Unknown metric remains fail-closed
    const badHeader = {
      format: "id.run/v1",
      appId: "nes/racer",
      runId: "vm-metric-iter4-bad",
      modeRoot: "system",
      buildSha256: buildSha,
      settings: { systemId: "nes", cartridgeSha256: cartSha },
    };
    const badEv = sha256Hex(new TextEncoder().encode(liveSession.canonicalRunJson({ header: badHeader, frames })));
    const badReceipt = await sign({
      format: "id.run.receipt/v1",
      issuer,
      appId: badHeader.appId,
      playerId,
      runId: badHeader.runId,
      mode: "replay",
      abi: "id.vm-replay/v1",
      systemId: "nes",
      verificationTier: "verified_replay",
      boardId: "main",
      metric: "bogusMetric",
      score: 100,
      buildSha256: buildSha,
      cartridgeSha256: cartSha,
      evidenceSha256: badEv,
      receivedAt: Date.now() - 1000,
      elapsedMs: 1000,
    });
    await assert.rejects(
      viewer.replayReceiptStatus({ header: badHeader, frames, summary: { receipt: badReceipt } }, liveSession, undefined, publicKey),
      /invalid metric/i,
    );
  } finally {
    dom.restore();
  }
});

test("Oracle: super/cabinet.mjs decode-before-split Pool parity blocks encoded/NFKC/backslash/colon pool variants while allowing pool-chemistry", async () => {
  const cabinet = await import(pathToFileURL(resolve(EXPLORER_DIR, "super/cabinet.mjs")).href);

  const blockedIds = [
    "pool/anything",
    "pool%2fanything",
    "pool\uff0fanything",
    "pool\\anything",
    "pool:anything",
    "pool%252fanything",
    "nes%2fpool",
  ];
  for (const id of blockedIds) {
    assert.equal(cabinet.isReplayCapable({ id, kind: "cartridge", systemId: "nes" }), false, `isReplayCapable must block ${JSON.stringify(id)}`);
    assert.equal(cabinet.replayOverlayURL({ id, kind: "cartridge", systemId: "nes" }), null, `replayOverlayURL must return null for ${JSON.stringify(id)}`);
    let fetchCalls = 0;
    const res = await cabinet.fetchCabinetScores(
      { id },
      {
        fetchImpl: async () => {
          fetchCalls += 1;
          return { ok: true, json: async () => ({ scope: id, rows: [{ player: "Leak", score: 10, verificationTier: "verified_roc" }] }) };
        },
        local: () => ({
          scores: [{ player: "CachedPoolLeak", score: 42, tier: "Verified", verificationTier: "verified_roc" }],
          replays: [{ id: "run_pool_12345678", player: "CachedPoolLeak", score: 42 }],
        }),
      },
    );
    assert.equal(fetchCalls, 0, `fetchCabinetScores must not fetch for blocked Pool ID ${JSON.stringify(id)}`);
    assert.equal(res.scores.length, 0, `fetchCabinetScores must return 0 scores for ${JSON.stringify(id)}`);
    assert.equal(res.replays.length, 0, `fetchCabinetScores must return 0 replays for ${JSON.stringify(id)}`);
    assert.equal(res.selfReportedAvailable, false, `selfReportedAvailable must be false for ${JSON.stringify(id)}`);
  }

  for (const allowedId of ["pool-chemistry", "chip8/pool-chemistry", "carpool", "whirlpool"]) {
    assert.equal(cabinet.isReplayCapable({ id: allowedId, kind: "cartridge", systemId: "chip8" }), true, `isReplayCapable must allow ${allowedId}`);
    assert.ok(cabinet.replayOverlayURL({ id: allowedId, kind: "cartridge", systemId: "chip8" }), `replayOverlayURL must allow ${allowedId}`);
  }
});

test("Oracle: super/cabinet.mjs HTTP 503 cache fallback with includeOffline:true & includeSelfReported:false strips unattributed CachedNoProv while keeping CachedLegit and CachedOffline", async () => {
  const cabinet = await import(pathToFileURL(resolve(EXPLORER_DIR, "super/cabinet.mjs")).href);

  const res = await cabinet.fetchCabinetScores(
    { id: "bricks" },
    {
      includeOffline: true,
      includeSelfReported: false,
      local: () => ({
        scores: [
          { player: "CachedLegit", score: 1000, tier: "Verified", verificationTier: "verified_roc" },
          { player: "CachedNoProv", score: 500 },
          { player: "CachedOffline", score: 600, tier: "Offline" },
          { player: "CachedSelf", score: 700, tier: "Self-reported", verificationTier: "self_reported" },
          { player: "CachedWs", score: 400, trust: "   ", verificationTier: "verified_replay" },
          { player: "CachedNum", score: 300, trust: 123, verificationTier: "verified_replay" },
        ],
      }),
      fetchImpl: async () => ({ ok: false, status: 503, json: async () => ({}) }),
    },
  );
  assert.deepEqual(res.scores.map((s) => s.player), ["CachedLegit", "CachedOffline"]);
});

test("Oracle: store/store.mjs boardSelect.onchange immediately updates activeBoardSpec for server-supplied dynamic cartridge boards (best-lap & track:rainbow)", async () => {
  const postPayloads = [];
  const pendingLeagueResolvers = [];
  let leagueGetCount = 0;

  const dom = createFakeDom({
    href: "https://id.test/try/store/?id=nes%2Fracer",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("/try/store/api") || s.includes("./api")) {
        return Response.json({
          actor: { id: "g-guest", guest: true, name: "Guest" },
          aliases: {},
          following: [],
          library: [],
          namespaces: [],
          listings: [
            {
              id: "nes/racer",
              namespace: "nes",
              name: "racer",
              title: "NES Racer",
              description: "Retro cartridge racer.",
              category: "game",
              kind: "cartridge",
              systemId: "nes",
              version: "1.0.0",
            },
          ],
        });
      }
      if (s.includes("/try/league/api") && init?.method === "POST") {
        postPayloads.push(JSON.parse(init.body));
        return Response.json({ ok: true });
      }
      if (s.includes("/try/league/api")) {
        leagueGetCount += 1;
        const u = new URL(s, "https://id.test");
        const boardId = u.searchParams.get("boardId") || "main";
        const dynamicBoards = [
          { boardId: "main", label: "High Score", category: "score", metric: "points", direction: "desc" },
          { boardId: "best-lap", label: "Best Lap", category: "time_trial", metric: "bestLapMs", direction: "asc" },
          { boardId: "track:rainbow", label: "Rainbow Road", category: "time_trial", metric: "timeMs", direction: "asc" },
        ];
        const responseObj = {
          format: "id.leaderboard/v1",
          scope: "nes/racer",
          boardId,
          boardSpec: dynamicBoards.find((b) => b.boardId === boardId) || dynamicBoards[0],
          boards: dynamicBoards,
          selfReportedAvailable: true,
          rows: [{ displayName: "InitialDriver", score: 5000, trust: "verified", verificationTier: "verified_replay" }],
        };
        if (leagueGetCount === 1) {
          return Response.json(responseObj);
        }
        // Hold subsequent board loads open so we prove activeBoardSpec updated synchronously inside boardSelect.onchange
        return new Promise((resolveFetch) => {
          pendingLeagueResolvers.push(() => resolveFetch(Response.json(responseObj)));
        });
      }
      return Response.json({});
    },
  });

  try {
    seedDomFromHtmlBody(dom.document, readExplorer("store/index.html"));
    await loadBundledStoreModule("r5-ui-integration-dynamic-board-iter4");
    for (let i = 0; i < 40 && !dom.document.getElementById("detail")?.textContent.includes("InitialDriver"); i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    const detail = dom.document.getElementById("detail");
    const boardSelect = detail.querySelector("select.lb-board-select");
    const form = detail.querySelector("form.lb-submit-form");
    const scoreInput = form.querySelectorAll("input")[0];
    assert.ok(boardSelect, "board selector must exist");
    assert.ok(form, "PB form must exist");

    // 1. Switch to server-supplied "best-lap" and submit immediately BEFORE loadBoard() resolves
    boardSelect.value = "best-lap";
    boardSelect.onchange();
    scoreInput.value = "29450";
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postPayloads.length, 1);
    assert.equal(postPayloads[0].boardId, "best-lap");
    assert.equal(postPayloads[0].metric, "bestLapMs");
    assert.equal(postPayloads[0].sortDirection, "asc");

    // 2. Switch to server-supplied "track:rainbow" and submit immediately BEFORE loadBoard() resolves
    boardSelect.value = "track:rainbow";
    boardSelect.onchange();
    scoreInput.value = "91200";
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postPayloads.length, 2);
    assert.equal(postPayloads[1].boardId, "track:rainbow");
    assert.equal(postPayloads[1].metric, "timeMs");
    assert.equal(postPayloads[1].sortDirection, "asc");

    // Release pending fetches cleanly before teardown
    while (pendingLeagueResolvers.length) pendingLeagueResolvers.shift()();
    await new Promise((r) => setTimeout(r, 15));
  } finally {
    while (pendingLeagueResolvers.length) pendingLeagueResolvers.shift()();
    dom.restore();
  }
});

test("Oracle: store/store.mjs loadBoard() ignores stale out-of-order responses and stale rejections so DOM and activeBoardSpec stay coherent", async () => {
  const postPayloads = [];
  const heldByBoard = new Map();
  let leagueGetCount = 0;

  const dynamicBoards = [
    { boardId: "main", label: "High Score", category: "score", metric: "points", direction: "desc" },
    { boardId: "best-lap", label: "Best Lap", category: "time_trial", metric: "bestLapMs", direction: "asc" },
    { boardId: "track:rainbow", label: "Rainbow Road", category: "time_trial", metric: "timeMs", direction: "asc" },
  ];

  const makeBoardBody = (boardId) => ({
    format: "id.leaderboard/v1",
    scope: "nes/racer",
    boardId,
    boardSpec: dynamicBoards.find((b) => b.boardId === boardId) || dynamicBoards[0],
    boards: dynamicBoards,
    selfReportedAvailable: true,
    rows: [
      {
        displayName: `WinnerOf_${boardId}`,
        score: boardId === "track:rainbow" ? 91200 : 29450,
        trust: "verified",
        verificationTier: "verified_replay",
      },
    ],
  });

  const dom = createFakeDom({
    href: "https://id.test/try/store/?id=nes%2Fracer",
    fetchImpl: async (url, init) => {
      const s = String(url);
      if (s.includes("/try/store/api") || s.includes("./api")) {
        return Response.json({
          actor: { id: "g-guest", guest: true, name: "Guest" },
          aliases: {},
          following: [],
          library: [],
          namespaces: [],
          listings: [
            {
              id: "nes/racer",
              namespace: "nes",
              name: "racer",
              title: "NES Racer",
              description: "Retro cartridge racer.",
              category: "game",
              kind: "cartridge",
              systemId: "nes",
              version: "1.0.0",
            },
          ],
        });
      }
      if (s.includes("/try/league/api") && init?.method === "POST") {
        postPayloads.push(JSON.parse(init.body));
        return Response.json({ ok: true });
      }
      if (s.includes("/try/league/api")) {
        leagueGetCount += 1;
        const u = new URL(s, "https://id.test");
        const boardId = u.searchParams.get("boardId") || "main";
        if (leagueGetCount === 1) {
          return Response.json(makeBoardBody(boardId));
        }
        return new Promise((resolveFetch, rejectFetch) => {
          const queue = heldByBoard.get(boardId) || [];
          queue.push({
            resolve: () => resolveFetch(Response.json(makeBoardBody(boardId))),
            reject: (err) => rejectFetch(err),
          });
          heldByBoard.set(boardId, queue);
        });
      }
      return Response.json({});
    },
  });

  try {
    seedDomFromHtmlBody(dom.document, readExplorer("store/index.html"));
    await loadBundledStoreModule("r5-ui-integration-out-of-order-iter5");
    for (let i = 0; i < 40 && !dom.document.getElementById("detail")?.textContent.includes("WinnerOf_main"); i++) {
      await new Promise((r) => setTimeout(r, 15));
    }

    const detail = dom.document.getElementById("detail");
    const boardSelect = detail.querySelector("select.lb-board-select");
    const form = detail.querySelector("form.lb-submit-form");
    const scoreInput = form.querySelectorAll("input")[0];
    assert.ok(boardSelect, "board selector must exist");
    assert.ok(form, "PB form must exist");

    // 1. Switch to best-lap (Request #1 held pending)
    boardSelect.value = "best-lap";
    boardSelect.onchange();
    // 2. Switch to track:rainbow (Request #2 held pending)
    boardSelect.value = "track:rainbow";
    boardSelect.onchange();

    for (let i = 0; i < 20 && (!heldByBoard.get("best-lap")?.length || !heldByBoard.get("track:rainbow")?.length); i++) {
      await new Promise((r) => setTimeout(r, 10));
    }
    const reqBestLap = heldByBoard.get("best-lap")?.shift();
    const reqRainbow = heldByBoard.get("track:rainbow")?.shift();
    assert.ok(reqBestLap, "best-lap GET must be in flight");
    assert.ok(reqRainbow, "track:rainbow GET must be in flight");

    // 3. Resolve Request #2 (track:rainbow) FIRST
    reqRainbow.resolve();
    for (let i = 0; i < 40 && !detail.textContent.includes("WinnerOf_track:rainbow"); i++) {
      await new Promise((r) => setTimeout(r, 10));
    }
    assert.ok(detail.textContent.includes("WinnerOf_track:rainbow"), "track:rainbow row must render first");

    // 4. Resolve stale Request #1 (best-lap) SECOND
    reqBestLap.resolve();
    await new Promise((r) => setTimeout(r, 40));

    // Assert DOM STILL displays WinnerOf_track:rainbow and NOT WinnerOf_best-lap
    assert.ok(detail.textContent.includes("WinnerOf_track:rainbow"), "stale best-lap response must not erase WinnerOf_track:rainbow");
    assert.ok(!detail.textContent.includes("WinnerOf_best-lap"), "stale best-lap response must not overwrite DOM with WinnerOf_best-lap");

    // Assert activeBoardSpec was NOT clobbered back to best-lap by submitting the PB form
    scoreInput.value = "91200";
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postPayloads.length, 1);
    assert.equal(postPayloads[0].op, "submit_self_reported");
    assert.equal(postPayloads[0].boardId, "track:rainbow");
    assert.equal(postPayloads[0].metric, "timeMs");
    assert.equal(postPayloads[0].sortDirection, "asc");

    // 5. Also verify a stale network rejection does NOT clobber newer board DOM/status
    boardSelect.value = "best-lap";
    boardSelect.onchange();
    boardSelect.value = "track:rainbow";
    boardSelect.onchange();
    for (let i = 0; i < 20 && (!heldByBoard.get("best-lap")?.length || !heldByBoard.get("track:rainbow")?.length); i++) {
      await new Promise((r) => setTimeout(r, 10));
    }
    const staleErrReq = heldByBoard.get("best-lap")?.shift();
    const freshReq = heldByBoard.get("track:rainbow")?.shift();
    freshReq.resolve();
    for (let i = 0; i < 40 && !detail.textContent.includes("WinnerOf_track:rainbow"); i++) {
      await new Promise((r) => setTimeout(r, 10));
    }
    staleErrReq.reject(new Error("Stale network failure"));
    await new Promise((r) => setTimeout(r, 40));
    assert.ok(detail.textContent.includes("WinnerOf_track:rainbow"), "stale rejection must not clear WinnerOf_track:rainbow");
    assert.ok(!detail.textContent.includes("Stale network failure"), "stale rejection must not overwrite statusLine");
  } finally {
    for (const queue of heldByBoard.values()) {
      while (queue.length) queue.shift().resolve();
    }
    dom.restore();
  }
});

test("Oracle: super/cabinet.mjs HTTP 503 cache fallback strips cached rows with NaN, Infinity, or non-numeric scores", async () => {
  const cabinet = await import(pathToFileURL(resolve(EXPLORER_DIR, "super/cabinet.mjs")).href);

  const res = await cabinet.fetchCabinetScores(
    { id: "bricks" },
    {
      includeOffline: false,
      includeSelfReported: false,
      local: () => ({
        scores: [
          { player: "CachedValid", score: 1200, tier: "Verified", verificationTier: "verified_roc" },
          { player: "CachedNaN", score: Number.NaN, tier: "Verified", verificationTier: "verified_roc" },
          { player: "CachedInf", score: Number.POSITIVE_INFINITY, tier: "Verified", verificationTier: "verified_roc" },
          { player: "CachedNegInf", score: Number.NEGATIVE_INFINITY, tier: "Verified", verificationTier: "verified_roc" },
          { player: "CachedStr", score: "999", tier: "Verified", verificationTier: "verified_roc" },
        ],
      }),
      fetchImpl: async () => ({ ok: false, status: 503, json: async () => ({}) }),
    },
  );
  assert.deepEqual(res.scores.map((s) => s.player), ["CachedValid"]);
});


