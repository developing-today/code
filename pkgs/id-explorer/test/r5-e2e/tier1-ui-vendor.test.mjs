// Round 5 E2E Tier 1 (Feature Coverage — Category-Partition):
// All 4 UI Surfaces (F10), 25-VM Vendor Pipeline Setup (F11), 25/25 VM Expansion (F12).
// Features: F10 (6), F11 (6), F12 (6) = 18 tests.
// Strict opaque-box: binds ONLY to public Interface Contracts in PROJECT.md.

import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";

import { defaultRegistry } from "../../platforms/system-registry.mjs";
import {
  ID_EXPLORER_ROOT,
  REPO_ROOT,
  assertRecordedAdapterContract,
  createFakeDom,
  createMockEd25519RunServices,
  createMockR2Bucket,
  createSystemAdapter,
  createTempDir,
  fileExists,
  liveSessionApi,
  loadBundledStoreModule,
  loadContractModule,
  loadFixtureBytes,
  loadStoreDiscoveryHelpers,
  readExplorerFile,
  runPython,
  runPythonInline,
  seedDomFromHtmlBody,
  sha256Hex,
  stripHtmlComments,
  stripJsComments,
} from "./harness.mjs";

const REPLAY_EXPORTS = [
  "createRecordedAdapter",
  "replayVmRecording",
  "encodeVmReplayToRunFrames",
  "decodeRunFramesToVmReplay",
];

// ===========================================================================
// Feature F10: Full UI Integration Across All 4 Surfaces (6 tests)
// ===========================================================================

test("F10.T1.1 — Super cabinet fetchCabinetScores defaults to trust=verified_tier (fixes trust=all&includeOffline=1 leak) and hides self_reported until opt-in (oracle: PROJECT.md F10 Super cabinet fix)", async () => {
  const cabinet = await loadContractModule("super/cabinet.mjs", ["fetchCabinetScores"]);
  const seenUrls = [];

  const mockFetch = async (url) => {
    seenUrls.push(String(url));
    if (String(url).includes("/try/league/api")) {
      return new Response(
        JSON.stringify({
          format: "id.leaderboard/v1",
          scope: "asteroids",
          rows: [{ player: "VerifiedPilot", score: 4200, rank: 1, trust: "verified", verificationTier: "verified_roc" }],
          selfReportedRows: [{ player: "UnverifiedClaim", score: 999999, rank: 1, trust: "self_reported", verificationTier: "self_reported" }],
          offlineRows: [{ player: "OfflinePlayer", score: 50000, rank: 1, trust: "offline" }],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    }
    return new Response(JSON.stringify({ items: [] }), { status: 200, headers: { "content-type": "application/json" } });
  };

  const defaultResult = await cabinet.fetchCabinetScores({ id: "asteroids" }, { fetchImpl: mockFetch });
  const leagueUrl = seenUrls.find((u) => u.includes("/try/league/api"));
  assert.ok(leagueUrl, "fetchCabinetScores must query /try/league/api");
  assert.ok(
    leagueUrl.includes("trust=verified_tier"),
    `Super cabinet default request must use trust=verified_tier, got URL: ${leagueUrl}`,
  );
  assert.equal(
    leagueUrl.includes("trust=all"),
    false,
    `Super cabinet default request MUST NOT pass trust=all: ${leagueUrl}`,
  );
  assert.equal(
    leagueUrl.includes("includeOffline=1"),
    false,
    `Super cabinet default request MUST NOT pass includeOffline=1: ${leagueUrl}`,
  );
  assert.equal(
    leagueUrl.includes("includeSelfReported=1"),
    false,
    `Super cabinet default request MUST NOT pass includeSelfReported=1: ${leagueUrl}`,
  );

  const leakedSelf = defaultResult.scores.filter(
    (s) => s.tier === "Self-reported" || s.tier === "self_reported" || s.verificationTier === "self_reported",
  );
  assert.equal(leakedSelf.length, 0, `Default fetchCabinetScores MUST hide self_reported rows, got ${JSON.stringify(leakedSelf)}`);

  // Explicit opt-in reveals self-reported rows
  seenUrls.length = 0;
  const optInResult = await cabinet.fetchCabinetScores(
    { id: "asteroids" },
    { fetchImpl: mockFetch, includeSelfReported: true },
  );
  const optInUrl = seenUrls.find((u) => u.includes("/try/league/api"));
  assert.ok(
    optInUrl && (optInUrl.includes("includeSelfReported=1") || optInUrl.includes("trust=self_reported")),
    `Opt-in fetchCabinetScores must pass explicit opt-in query param, got: ${optInUrl}`,
  );
  assert.ok(
    optInResult.scores.some((s) => s.player === "UnverifiedClaim" || s.verificationTier === "self_reported" || s.tier === "Self-reported"),
    "Opt-in fetchCabinetScores must reveal self_reported entries",
  );
});

test("F10.T1.2 — isReplayCapable & replayOverlayURL enable cartridges on BOTH Super and Launchpad while excluding Pool and non-apps (oracle: PROJECT.md F10 replay capability)", async () => {
  const cabinet = await loadContractModule("super/cabinet.mjs", ["isReplayCapable", "replayOverlayURL"]);
  const store = await loadStoreDiscoveryHelpers();
  const cartridgeItem = {
    id: "wasm4-beacon",
    kind: "cartridge",
    systemId: "wasm4",
    cartridgeSha256: sha256Hex(loadFixtureBytes("wasm4/beacon.wasm")),
  };

  assert.equal(cabinet.isReplayCapable(cartridgeItem), true, "Super isReplayCapable must enable cartridges");
  assert.match(cabinet.replayOverlayURL(cartridgeItem) ?? "", /^\/try\/player\/replays\/\?app=wasm4-beacon/);

  assert.equal(store.isReplayCapable(cartridgeItem), true, "Launchpad isReplayCapable must enable cartridges");
  assert.match(store.replayOverlayURL(cartridgeItem) ?? "", /^\/try\/player\/replays\/\?app=wasm4-beacon/);

  for (const blocked of [
    { id: "pool", kind: "app", verified: true },
    { id: "super-backroom-pool", kind: "app", verified: true },
    { id: "chip8-vm", kind: "cartridge-machine" },
    { id: "roc-platform", kind: "platform" },
  ]) {
    assert.equal(cabinet.isReplayCapable(blocked), false, `Super must exclude ${blocked.id}/${blocked.kind}`);
    assert.equal(store.isReplayCapable(blocked), false, `Launchpad must exclude ${blocked.id}/${blocked.kind}`);
  }
});

test("F10.T1.3 — Player club app-services & scores.mjs default to trust=verified_tier and support boardId, ASC, KDA, and 5-tier badges (oracle: PROJECT.md F10 Player scorebook)", async () => {
  const appServicesMod = await loadContractModule("player/club/app-services.mjs", ["createAppServices"]);
  const scoresMod = await loadContractModule("player/club/scores.mjs", ["mountScorebook"]);
  const runSvc = createMockEd25519RunServices("https://id.test", createMockR2Bucket());
  const pubKey = await runSvc.runKey();
  const fastRunId = "r5_fastdriver_run_001";
  const fastResult = {
    format: "id.run.receipt/v1",
    issuer: "https://id.test",
    appId: "asteroids",
    playerId: "u-fastdriver",
    runId: fastRunId,
    mode: "replay",
    score: 38900,
    metric: "points",
    boardId: "track:oval:lap",
    verificationTier: "verified_replay",
    buildSha256: "a".repeat(64),
    validatorSha256: "b".repeat(64),
    evidenceSha256: "c".repeat(64),
    receivedAt: 1735400000000,
    elapsedMs: 38900,
  };
  const resultId = liveSessionApi.sha256HexSync(liveSessionApi.canonicalRunJson(fastResult));
  const signedPayload = { ...fastResult, resultId };
  const signature = await runSvc.signRunReceipt(liveSessionApi.canonicalRunJson(signedPayload));
  const fastReceipt = { ...signedPayload, signature };
  const fastRow = {
    playerId: "u-fastdriver",
    player: "FastDriver",
    displayName: "FastDriver",
    runId: fastRunId,
    score: 38900,
    metric: "timeMs",
    rank: 1,
    trust: "verified",
    verificationTier: "verified_replay",
    metrics: { timeMs: 38900, laps: 3, kills: 7, deaths: 0, assists: 1, kda: 8 },
    receipt: fastReceipt,
  };

  const seenUrls = [];
  const dom = createFakeDom({
    href: "https://id.test/try/player/",
    fetchImpl: async (url) => {
      const s = String(url);
      seenUrls.push(s);
      if (
        s.includes("/.well-known/id-run-keys.json") ||
        s.includes("/try/player/run-keys.json") ||
        s.includes("/try/runs/keys")
      ) {
        return new Response(JSON.stringify({ issuer: "https://id.test", keys: [pubKey] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (s.includes("/try/player/profile")) {
        return new Response(JSON.stringify({}), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      return new Response(
        JSON.stringify({
          format: "id.leaderboard/v1",
          scope: "asteroids",
          boardSpec: { boardId: "track:oval:lap", label: "Oval Lap", direction: "asc", metric: "timeMs" },
          boards: [
            { boardId: "main", label: "High Score", direction: "desc", metric: "points" },
            { boardId: "track:oval:lap", label: "Oval Lap", direction: "asc", metric: "timeMs" },
          ],
          rows: [fastRow],
          entries: [fastRow],
          selfReportedRows: [
            {
              playerId: "u-selfclaim",
              player: "SelfClaim",
              displayName: "SelfClaim",
              score: 999,
              rank: 1,
              trust: "self_reported",
              verificationTier: "self_reported",
            },
          ],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    },
  });
  try {
    // 1) app-services.mjs verifiedStandings(friends = false, filters = { boardId })
    const svc = appServicesMod.createAppServices({
      id: "asteroids",
      hosted: true,
      canonicalRunJson: liveSessionApi.canonicalRunJson,
      request: (url, init) => globalThis.fetch(url, init),
    });
    await svc.verifiedStandings(false, { boardId: "track:oval:lap" });
    const reqUrl = seenUrls.find((u) => u.includes("/try/league/api"));
    assert.ok(reqUrl, "verifiedStandings must call /try/league/api");
    assert.ok(
      reqUrl.includes("trust=verified_tier"),
      `Player app-services verifiedStandings must default to trust=verified_tier, got: ${reqUrl}`,
    );
    assert.equal(reqUrl.includes("trust=all"), false, `Player app-services must NOT default to trust=all: ${reqUrl}`);
    assert.equal(reqUrl.includes("includeOffline=1"), false, `Player app-services must NOT default to includeOffline=1: ${reqUrl}`);
    assert.ok(
      reqUrl.includes("boardId=track%3Aoval%3Alap") || reqUrl.includes("boardId=track:oval:lap"),
      `Player app-services must forward boardId slug: ${reqUrl}`,
    );

    // 2) Real runtime mountScorebook().openStandings() in createFakeDom
    seenUrls.length = 0;
    const statusEl = dom.document.createElement("div");
    statusEl.id = "status";
    const hostEl = dom.document.createElement("details");
    dom.document.body.appendChild(statusEl);
    dom.document.body.appendChild(hostEl);

    const sb = scoresMod.mountScorebook({
      id: "asteroids",
      game: { id: "asteroids", name: "Asteroids" },
      host: hostEl,
      redraw: () => {},
      services: svc,
    });
    sb.openStandings();
    await new Promise((r) => setTimeout(r, 40));

    const sbLeagueUrl = seenUrls.find((u) => u.includes("/try/league/api"));
    assert.ok(sbLeagueUrl, "mountScorebook().openStandings() must query /try/league/api");
    assert.ok(
      sbLeagueUrl.includes("trust=verified_tier"),
      `mountScorebook().openStandings() must default to trust=verified_tier, got: ${sbLeagueUrl}`,
    );
    assert.equal(sbLeagueUrl.includes("trust=all"), false, `Scorebook must NOT default to trust=all: ${sbLeagueUrl}`);
    assert.equal(sbLeagueUrl.includes("includeOffline=1"), false, `Scorebook must NOT default to includeOffline=1: ${sbLeagueUrl}`);

    const renderedText = hostEl.textContent;
    assert.equal(
      renderedText.includes("SelfClaim"),
      false,
      "Default scorebook rendering must hide self_reported rows ('SelfClaim')",
    );
    assert.equal(
      renderedText.includes("Self-reported scores"),
      false,
      "Default scorebook rendering must NOT display 'Self-reported scores' section by default",
    );
    assert.ok(
      renderedText.includes("FastDriver"),
      `Scorebook must render verified player row 'FastDriver', got: ${renderedText.slice(0, 300)}`,
    );
    assert.match(
      renderedText,
      /verified[_\s-]?replay|replay\s+verified/i,
      `Scorebook must render 5-tier verification badge/label for verified_replay, got: ${renderedText.slice(0, 300)}`,
    );
    assert.ok(
      renderedText.includes("38.9") ||
        renderedText.includes("38,900") ||
        renderedText.includes("38900") ||
        renderedText.includes("0:38"),
      `Scorebook must render ASC timeMs value (38900 / 38.9s / 0:38.9), got: ${renderedText.slice(0, 300)}`,
    );
    assert.equal(renderedText.includes("Infinity"), false, "Scorebook KDA with deaths=0 must NEVER render 'Infinity'");
    assert.equal(renderedText.includes("NaN"), false, "Scorebook KDA with deaths=0 must NEVER render 'NaN'");
    assert.match(
      renderedText,
      /(?:kda[^0-9]{0,6}8(?:\.0{1,2})?\b|\b8(?:\.0{1,2})?\s*kda\b|\b7\s*\/\s*0\s*\/\s*1\b)/i,
      `Scorebook must render finite KDA for kills=7,deaths=0,assists=1, got: ${renderedText.slice(0, 300)}`,
    );

    const selects = hostEl.querySelectorAll("select");
    const trustSelect = selects.find((s) =>
      s.options.some((o) => o.value === "verified_tier" || o.value === "all" || o.value === "verified"),
    );
    assert.ok(trustSelect, "Scorebook must render a validation/trust mode <select>");
    assert.equal(
      trustSelect.value,
      "verified_tier",
      `Validation mode <select> must default to "verified_tier", got "${trustSelect.value}"`,
    );
    const hasBoardRef =
      renderedText.includes("track:oval:lap") ||
      renderedText.includes("Oval Lap") ||
      selects.some((s) => s.options.some((o) => o.value === "track:oval:lap"));
    assert.ok(
      hasBoardRef,
      `Scorebook must reflect active boardId/label ('track:oval:lap' / 'Oval Lap'), got: ${renderedText.slice(0, 300)}`,
    );
  } finally {
    dom.restore();
  }
});

test("F10.T1.4 — player/replay-viewer.mjs opens and scrubs modeRoot='system' VM cartridge replays with 5-tier badges (oracle: PROJECT.md F10 VM replay playback)", async (t) => {
  const replay = await loadContractModule("platforms/vm-replay.mjs", REPLAY_EXPORTS);
  const viewerMod = await loadContractModule("player/replay-viewer.mjs", [
    "classifyRunTrust",
    "createReplayController",
  ]);

  // Verify 5-tier verification badge classification with authentic verification object
  const sampleBundle = { header: { format: "id.run/v1", appId: "wasm4-beacon", modeRoot: "system" }, frames: [] };
  for (const tier of ["verified_roc", "verified_replay", "verified_ram_watch", "verified_host_abi"]) {
    const classified = viewerMod.classifyRunTrust(sampleBundle, {
      verified: true,
      receiptChecked: true,
      receiptTrust: "verified",
      verificationTier: tier,
    });
    const label = typeof classified === "string" ? classified : classified?.tier ?? classified?.key ?? classified?.label;
    assert.ok(
      label && String(label).toLowerCase().includes("verif"),
      `classifyRunTrust must recognize ${tier} as verified, got ${JSON.stringify(classified)}`,
    );
  }

  // Negative spoof check: untrusted bundle metadata without host verification MUST classify as self_reported
  const spoofed = viewerMod.classifyRunTrust(
    { ...sampleBundle, summary: { verificationTier: "verified_replay" } },
    null,
  );
  assert.equal(
    spoofed?.key,
    "self_reported",
    `Unverified bundle claiming verified_replay in summary must classify as self_reported, got ${JSON.stringify(spoofed)}`,
  );

  // Record a real WASM-4 fixture replay -> encode id.run/v1 -> open in replay-viewer
  const rom = loadFixtureBytes("wasm4/beacon.wasm");
  const raw = await createSystemAdapter("wasm4");
  const wrapped = replay.createRecordedAdapter(raw, {
    systemId: "wasm4",
    profileId: raw.describe().profileId,
    cartridgeSha256: sha256Hex(rom),
    keyframeInterval: 1,
  });
  let encoded;
  try {
    assertRecordedAdapterContract(wrapped);
    assert.equal((await wrapped.load(rom)).ok, true);
    wrapped.runFrame();
    wrapped.runFrame();
    wrapped.runFrame();
    encoded = replay.encodeVmReplayToRunFrames(wrapped.getReplayRecording(), {
      appId: "wasm4-beacon",
      modeRoot: "system",
    });
  } finally {
    wrapped.dispose?.();
  }

  const dom = createFakeDom({ href: "https://id.test/try/player/replays/" });
  try {
    const ctrl = viewerMod.createReplayController(
      { header: encoded.header, frames: encoded.frames },
      { deps: liveSessionApi, romBytes: rom },
    );
    t.after(() => ctrl.close?.());
    assert.ok(ctrl, "createReplayController must construct controller for modeRoot='system' VM bundle");
    const verOut = await ctrl.verify();
    assert.equal(
      verOut?.verified,
      true,
      `VM replay controller verify() must genuinely verify modeRoot='system' bundle (verified===true), got ${JSON.stringify(verOut)}`,
    );
    ctrl.seek(2);
    assert.equal(ctrl.cursor, 2, "ctrl.seek(2) must advance cursor to 2");
    assert.ok(
      ctrl.currentView() !== null && ctrl.currentView() !== undefined,
      "ctrl.currentView() at cursor 2 must return a non-null rendered view",
    );
  } finally {
    dom.restore();
  }
});

test("F10.T1.5 — /try/system/ integrates keyboard/gamepad input, automatic recorder/scrubber, RAM-watch HUD, PB logger & vendored cartridge browser with commit-SHA URLs (oracle: PROJECT.md F10 /try/system/)", async () => {
  // 1) Direct mergeAndFilterCartridges runtime check
  const sysMod = await loadContractModule("system/system.mjs", ["mergeAndFilterCartridges"]);
  const merged = sysMod.mergeAndFilterCartridges({
    builtIn: [],
    published: [],
    vendored: [
      {
        cartridgeId: "zzt/beacon-hall",
        id: "zzt/beacon-hall",
        slug: "beacon-hall",
        title: "Beacon Hall",
        systemId: "zzt",
        upstreamUrl: "https://github.com/example/zzt/blob/0123456789abcdef0123456789abcdef01234567/beacon_hall.zzt",
        vendorUrl: "https://github.com/developing-today-vendored/zzt/blob/0123456789abcdef0123456789abcdef01234567/beacon_hall.zzt",
      },
    ],
    query: "beacon",
  });
  assert.ok(
    Array.isArray(merged) &&
      merged.some((c) => (c.slug === "beacon-hall" || c.cartridgeId === "zzt/beacon-hall" || c.id === "zzt/beacon-hall") && c.vendorUrl && c.upstreamUrl),
    "mergeAndFilterCartridges must merge and filter vendored cartridges preserving commit-SHA upstreamUrl & vendorUrl",
  );

  // 2) Real runtime boot of system/system.mjs inside createFakeDom
  const sysHtml = await readExplorerFile("system/index.html");
  const chip8Core = loadFixtureBytes("chip8/core/chip8_core.wasm");
  const chip8Rom = loadFixtureBytes("chip8/base_smoke.ch8");
  const vendoredJson = fileExists("src/vendored-cartridges.json")
    ? await readExplorerFile("src/vendored-cartridges.json")
    : JSON.stringify({ cartridges: [] });
  const fetchedUrls = [];
  const dom = createFakeDom({
    href: "https://id.test/try/system/chip8/",
    fetchImpl: async (url) => {
      const s = String(url);
      fetchedUrls.push(s);
      if (s.includes("chip8_core.wasm")) {
        return new Response(chip8Core, { status: 200, headers: { "content-type": "application/wasm" } });
      }
      if (s.includes("base_smoke.ch8") || s.endsWith(".ch8")) {
        return new Response(chip8Rom, { status: 200, headers: { "content-type": "application/octet-stream" } });
      }
      if (s.includes("vendored-cartridges.json")) {
        return new Response(vendoredJson, { status: 200, headers: { "content-type": "application/json" } });
      }
      if (s.includes("/try/store/api")) {
        return new Response(JSON.stringify({ items: [], listings: [] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (s.includes("/try/league/api")) {
        return new Response(JSON.stringify({ format: "id.leaderboard/v1", rows: [], entries: [] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      return new Response(JSON.stringify({}), { status: 200, headers: { "content-type": "application/json" } });
    },
  });
  try {
    seedDomFromHtmlBody(dom.document, sysHtml);
    const sysUrl = pathToFileURL(resolve(ID_EXPLORER_ROOT, "system/system.mjs")).href + "?r5_t15=1";
    await import(sysUrl);
    for (let i = 0; i < 40 && dom.document.body.dataset.state !== "ready"; i++) {
      await new Promise((r) => setTimeout(r, 15));
    }
    assert.equal(
      dom.document.body.dataset.state,
      "ready",
      `system/system.mjs must boot to ready state in Fake DOM (got state=${dom.document.body.dataset.state})`,
    );
    assert.ok(
      dom.window.hasListener("keydown") || dom.document.hasListener("keydown"),
      "system/system.mjs boot() must attach a live keydown listener for emulator keyboard input",
    );
    assert.ok(
      fetchedUrls.some((u) => u.includes("vendored-cartridges.json")),
      `system/system.mjs boot() must fetch vendored-cartridges.json (saw: [${fetchedUrls.join(", ")}])`,
    );
    // Cleanly pause/eject so no background loop persists
    dom.document.getElementById("btn-pause")?.click();
    dom.document.getElementById("btn-eject")?.click();
  } finally {
    dom.restore();
  }

  // 3) Comment-stripped structural import & HTML control verification (defeats 1-line comment mutants)
  const activeJs = stripJsComments(await readExplorerFile("system/system.mjs"));
  const activeHtml = stripHtmlComments(sysHtml);
  assert.match(
    activeJs,
    /import\s+[\s\S]*?from\s+["'][^"']*platforms\/vm-replay\.mjs["']/,
    "system/system.mjs must import platforms/vm-replay.mjs in active non-comment code",
  );
  assert.match(
    activeJs,
    /import\s+[\s\S]*?from\s+["'][^"']*platforms\/vm-watch\.mjs["']/,
    "system/system.mjs must import platforms/vm-watch.mjs in active non-comment code",
  );
  assert.match(
    activeJs,
    /import\s+[\s\S]*?from\s+["'][^"']*platforms\/save-envelope\.mjs["']/,
    "system/system.mjs must import platforms/save-envelope.mjs in active non-comment code",
  );
  assert.match(
    activeHtml,
    /<(?:button|input|section|div|aside|details)\b[^>]*(?:replay|scrubber|checkpoint|leaderboard|personal-best|pb)[^>]*>/i,
    "system/index.html must declare active (non-comment) replay/scrubber/PB/leaderboard UI elements",
  );
});

test("F10.T1.6 — Launchpad store/store.mjs renders embedded multi-board leaderboard panel with verified default and opt-in 'Show self-reported' toggle for ANY non-Pool app/cartridge (oracle: PROJECT.md F10 Launchpad detail page)", async () => {
  const storeHtml = await readExplorerFile("store/index.html");
  const mockItems = [
    {
      id: "asteroids",
      name: "Asteroids",
      title: "Asteroids",
      namespace: "id",
      kind: "app",
      category: "games",
      verified: true,
      summary: "Arcade space shooter",
      platforms: ["web"],
      modes: ["solo"],
      tags: ["arcade"],
      leaderboardSupport: { eligible: true, excluded: false, selfReportedAvailable: true },
    },
    {
      id: "notes-wall",
      name: "Notes Wall",
      title: "Notes Wall",
      namespace: "id",
      kind: "app",
      category: "utilities",
      programKind: "local-service",
      summary: "Scoreless collaborative notes utility",
      platforms: ["web"],
      modes: ["solo"],
      tags: ["utility"],
      leaderboardSupport: { eligible: false, excluded: false, selfReportedAvailable: true, selfReportedLookup: true },
    },
  ];

  async function runStoreDetailCheck({ appId, expectedTitle, expectVerifiedRow, cacheTag }) {
    const seenLeagueUrls = [];
    const dom = createFakeDom({
      href: `https://id.test/try/store/?id=${appId}`,
      fetchImpl: async (url) => {
        const s = String(url);
        if (s.includes("/try/league/api")) {
          seenLeagueUrls.push(s);
          const includeSelf =
            s.includes("includeSelfReported=1") || s.includes("trust=self_reported") || s.includes("trust=all");
          const isNotes = s.includes("notes-wall") || appId === "notes-wall";
          const verifiedRows = isNotes
            ? []
            : [
                {
                  playerId: "u-verified",
                  player: "VerifiedPilot",
                  displayName: "VerifiedPilot",
                  score: 4200,
                  rank: 1,
                  verificationTier: "verified_roc",
                },
              ];
          const selfRows = includeSelf
            ? [
                {
                  playerId: "u-self",
                  player: "SelfClaimant",
                  displayName: "SelfClaimant",
                  score: isNotes ? 12 : 999999,
                  rank: 1,
                  verificationTier: "self_reported",
                },
              ]
            : [];
          return new Response(
            JSON.stringify({
              format: "id.leaderboard/v1",
              scope: isNotes ? "notes-wall" : "asteroids",
              boardSpec: { boardId: "main", label: "High Score", direction: "desc", metric: "points" },
              boards: [
                { boardId: "main", label: "High Score", direction: "desc", metric: "points" },
                { boardId: "level:1", label: "Level 1", direction: "desc", metric: "points" },
              ],
              rows: verifiedRows,
              entries: [...verifiedRows, ...selfRows],
              selfReportedRows: selfRows,
              selfReportedAvailable: true,
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        if (
          s === "./api" ||
          s.startsWith("./api?") ||
          s.includes("/try/store/api") ||
          s.includes("/try/catalog")
        ) {
          return new Response(
            JSON.stringify({
              schema: "id.catalog-page/v1",
              actor: { id: "u-test", guest: false, admin: false, groups: [] },
              listings: mockItems,
              items: mockItems,
              aliases: {},
              bookmarks: [],
              collections: [],
              library: [],
              following: [],
              namespaces: [],
              groups: [],
              total: mockItems.length,
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        return new Response(JSON.stringify({ items: [], listings: [] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      },
    });
    try {
      seedDomFromHtmlBody(dom.document, storeHtml);
      await loadBundledStoreModule(cacheTag);
      const detailEl = dom.document.getElementById("detail");
      for (
        let i = 0;
        i < 40 &&
        !(
          detailEl?.textContent.includes(expectedTitle) &&
          seenLeagueUrls.length >= 1 &&
          (!expectVerifiedRow || detailEl.textContent.includes("VerifiedPilot"))
        );
        i++
      ) {
        await new Promise((r) => setTimeout(r, 15));
      }
      assert.ok(
        detailEl && detailEl.textContent.includes(expectedTitle),
        `store/store.mjs start() must boot cleanly and render "${expectedTitle}" in #detail (notice=${JSON.stringify(dom.document.getElementById("notice")?.textContent)}, detail=${JSON.stringify(detailEl?.textContent?.slice(0, 200))})`,
      );
      assert.ok(
        seenLeagueUrls.length >= 1,
        `Launchpad detail view for "${appId}" must fetch /try/league/api at runtime`,
      );
      const firstUrl = seenLeagueUrls[0];
      assert.ok(
        firstUrl.includes("trust=verified_tier"),
        `Launchpad default leaderboard fetch for "${appId}" must request trust=verified_tier, got: ${firstUrl}`,
      );
      assert.equal(firstUrl.includes("trust=all"), false, `Launchpad must NOT default to trust=all: ${firstUrl}`);
      assert.equal(
        firstUrl.includes("includeSelfReported=1"),
        false,
        `Launchpad must NOT default to includeSelfReported=1: ${firstUrl}`,
      );
      if (expectVerifiedRow) {
        assert.ok(
          detailEl.textContent.includes("VerifiedPilot"),
          `Default Launchpad detail DOM for "${appId}" must render verified row 'VerifiedPilot'`,
        );
      }
      assert.equal(
        detailEl.textContent.includes("SelfClaimant"),
        false,
        `Default Launchpad detail DOM for "${appId}" must hide self_reported rows ('SelfClaimant')`,
      );

      // Find and toggle opt-in self-reported control
      const toggle =
        detailEl.querySelector('input[type="checkbox"]') ??
        detailEl.querySelectorAll("button").find((b) => /self-reported|unverified/i.test(b.textContent));
      assert.ok(toggle, `Launchpad detail DOM for "${appId}" must render an opt-in 'Show self-reported' toggle control`);
      if (toggle.tagName === "INPUT") {
        toggle.checked = true;
        toggle.dispatchEvent({ type: "change" });
      } else {
        toggle.click();
      }
      for (
        let i = 0;
        i < 40 && !(seenLeagueUrls.length >= 2 && detailEl.textContent.includes("SelfClaimant"));
        i++
      ) {
        await new Promise((r) => setTimeout(r, 15));
      }
      const secondUrl = seenLeagueUrls
        .slice(1)
        .find((u) => u.includes("includeSelfReported=1") || u.includes("trust=self_reported"));
      assert.ok(
        secondUrl,
        `Toggling opt-in for "${appId}" must request includeSelfReported=1 or trust=self_reported (saw: [${seenLeagueUrls.join(", ")}])`,
      );
      assert.ok(
        detailEl.textContent.includes("SelfClaimant"),
        `Toggling opt-in for "${appId}" must render self_reported entries in #detail`,
      );
    } finally {
      dom.restore();
    }
  }

  // 1) Scored arcade game (?id=asteroids)
  await runStoreDetailCheck({
    appId: "asteroids",
    expectedTitle: "Asteroids",
    expectVerifiedRow: true,
    cacheTag: "f10-t1-6-asteroids",
  });

  // 2) Scoreless non-Pool utility app (?id=notes-wall) — explicit opt-in lookup works for ANY app
  await runStoreDetailCheck({
    appId: "notes-wall",
    expectedTitle: "Notes Wall",
    expectVerifiedRow: false,
    cacheTag: "f10-t1-6-notes-wall",
  });
});

// ===========================================================================
// Feature F11: 25-VM Vendor Pipeline Setup Improvements (6 tests)
// ===========================================================================

test("F11.T1.1 — vendor_sync.py expanded GENERIC_FILENAMES & GENERIC_PARENT_DIRS derive clean parent/repo slugs via public discover_cartridges (oracle: PROJECT.md F11 slug hygiene)", () => {
  const res = runPythonInline(`
import importlib.util, json
spec = importlib.util.spec_from_file_location("vendor_sync", "pkgs/id/scripts/vendor_sync.py")
vs = importlib.util.module_from_spec(spec)
spec.loader.exec_module(vs)

sha = "a" * 40
cases = [
    ("tests/fixtures/bunny-hop/pxt.json", "repo-mk", "makecode-arcade", "bunny-hop"),
    ("space-shooter/games/main.ts", "repo-mk", "makecode-arcade", "space-shooter"),
    ("dungeon-quest/story.ulx", "repo-glulx", "glulx", "dungeon-quest"),
    ("star-pilot/game.tic", "repo-tic", "tic80", "star-pilot"),
    ("retro-racer/main.p8", "repo-p8", "pico8", "retro-racer"),
    ("gr0/build/cart.wasm", "repo-w4", "wasm4", "gr0"),
    ("pxt.json", "space-quest", "makecode-arcade", "space-quest"),
]
bad_bare = {"pxt", "main", "game", "games", "story", "cart", "build", "tests", "fixtures"}
out = []
for path, repo, sys_id, expected_slug in cases:
    src = {
        "id": f"test-{expected_slug}",
        "kind": "cartridge",
        "systemId": sys_id,
        "upstreamOwner": "example",
        "upstreamRepo": repo,
        "vendorRepo": repo,
        "declaredSpdx": "MIT",
        "discovery": {"mode": "glob", "includePatterns": [path]},
    }
    entries = vs.discover_cartridges(src, [path], sha, sha, "developing-today-vendored", lambda _p: b"x", max_workers=1)
    assert len(entries) == 1, f"Expected 1 discovered entry for {path!r}, got {len(entries)}"
    slug = entries[0]["cartridgeId"].split("/", 1)[1]
    out.append({"path": path, "slug": slug, "expected": expected_slug})
    assert slug not in bad_bare, f"Bare generic slug {slug!r} derived from {path!r}"
    assert slug == expected_slug, f"Expected slug {expected_slug!r}, got {slug!r} for {path!r}"
print(json.dumps(out))
`);
  assert.equal(res.status, 0, `Python slug test failed:\nstdout: ${res.stdout}\nstderr: ${res.stderr}`);
});

test("F11.T1.2 — vendor_sync.py project-dir container stripping & pxt.json/.mkcd title extraction via public discover_cartridges (oracle: PROJECT.md F11 project-dir & metadata)", () => {
  const res = runPythonInline(`
import importlib.util, json
spec = importlib.util.spec_from_file_location("vendor_sync", "pkgs/id/scripts/vendor_sync.py")
vs = importlib.util.module_from_spec(spec)
spec.loader.exec_module(vs)

sha = "b" * 40
# 1) project-dir strips snes-examples container prefix
s1 = {
    "id": "pvsneslib-test",
    "kind": "cartridge",
    "systemId": "snes",
    "upstreamOwner": "example",
    "upstreamRepo": "pvsneslib",
    "vendorRepo": "pvsneslib",
    "declaredSpdx": "MIT",
    "discovery": {"mode": "project-dir", "includePatterns": ["**/Makefile"]},
}
e1 = vs.discover_cartridges(s1, ["snes-examples/graphics/mode7/Makefile"], sha, sha, "developing-today-vendored", lambda _p: b"all:\\n", max_workers=1)
assert len(e1) == 1
assert e1[0]["cartridgeId"] == "snes/graphics-mode7", f"Expected snes/graphics-mode7, got {e1[0]['cartridgeId']!r}"

# 2) project-dir strips tests/fixtures AND extracts pxt.json title (plus Untitled fallback to description)
s2 = {
    "id": "pxt-test",
    "kind": "cartridge",
    "systemId": "makecode-arcade",
    "upstreamOwner": "example",
    "upstreamRepo": "pxt-arcade",
    "vendorRepo": "pxt-arcade",
    "declaredSpdx": "MIT",
    "discovery": {"mode": "project-dir", "includePatterns": ["**/pxt.json"]},
}
pxt_bytes = json.dumps({"name": "Bunny Hop Arcade", "description": "Jump!"}).encode("utf-8")
e2 = vs.discover_cartridges(s2, ["tests/fixtures/bunny-hop/pxt.json"], sha, sha, "developing-today-vendored", lambda _p: pxt_bytes, max_workers=1)
assert len(e2) == 1
assert e2[0]["cartridgeId"] == "makecode-arcade/bunny-hop", f"Got {e2[0]['cartridgeId']!r}"
assert e2[0]["title"] == "Bunny Hop Arcade", f"Expected pxt.json title, got {e2[0]['title']!r}"

untitled_bytes = json.dumps({"name": "Untitled", "description": "Sky Jumper"}).encode("utf-8")
e2b = vs.discover_cartridges(s2, ["tests/fixtures/sky-jumper/pxt.json"], sha, sha, "developing-today-vendored", lambda _p: untitled_bytes, max_workers=1)
assert len(e2b) == 1 and e2b[0]["title"] == "Sky Jumper", f"Expected description fallback for Untitled pxt.json, got {e2b[0]['title']!r}"

# 3) .mkcd bundle title extraction via discover_cartridges
s3 = {
    "id": "mkcd-test",
    "kind": "cartridge",
    "systemId": "makecode-arcade",
    "upstreamOwner": "example",
    "upstreamRepo": "mkcd-repo",
    "vendorRepo": "mkcd-repo",
    "declaredSpdx": "MIT",
    "discovery": {"mode": "glob", "includePatterns": ["*.mkcd"]},
}
mkcd_bytes = json.dumps({"schema": "id.arcade-bundle/v1", "title": "Sprite Dash"}).encode("utf-8")
e3 = vs.discover_cartridges(s3, ["dash.mkcd"], sha, sha, "developing-today-vendored", lambda _p: mkcd_bytes, max_workers=1)
assert len(e3) == 1 and e3[0]["title"] == "Sprite Dash", f"Expected .mkcd title extraction, got {e3[0]['title']!r}"
print("OK")
`);
  assert.equal(res.status, 0, `Python project-dir/title test failed:\nstdout: ${res.stdout}\nstderr: ${res.stderr}`);
});

test("F11.T1.3 — vendor_sync.py CLI --sync --dry-run truncated:true guard fails closed with exit 2 and TREE_TRUNCATED (oracle: PROJECT.md F11 truncation guard)", (t) => {
  const tmp = createTempDir(t, "id-e2e-r5-ghshim-t13-");
  const binDir = join(tmp, "bin");
  mkdirSync(binDir, { recursive: true });
  const ghShimPath = join(binDir, "gh");
  writeFileSync(
    ghShimPath,
    `#!/usr/bin/env python3
import json, os, sys
endpoint = sys.argv[2] if len(sys.argv) > 2 else ""
truncated = os.environ.get("GH_SHIM_TRUNCATED", "1") == "1"
if "git/trees" in endpoint:
    if truncated:
        print(json.dumps({"truncated": True, "tree": [{"path": "demo.ch8", "type": "blob", "sha": "a" * 40}]}))
    else:
        print(json.dumps({"truncated": False, "tree": []}))
elif "/commits/" in endpoint:
    print(json.dumps({"sha": "b" * 40}))
else:
    print(json.dumps({"default_branch": "main", "license": {"spdx_id": "MIT"}}))
`,
    "utf8",
  );
  chmodSync(ghShimPath, 0o755);

  const sourcesFile = join(tmp, "sources.json");
  const lockFile = join(tmp, "lock.json");
  writeFileSync(
    sourcesFile,
    JSON.stringify({
      schema: "id.vendor-sources/v1",
      vendorOrg: "developing-today-vendored",
      sources: [
        {
          id: "truncated-test",
          kind: "cartridge",
          systemId: "chip8",
          upstreamOwner: "example",
          upstreamRepo: "huge-repo",
          defaultBranch: "main",
          vendorRepo: "truncated-test",
          declaredSpdx: "MIT",
          copyleftFamily: "none",
          licenseFile: "LICENSE",
          licenseEvidence: "MIT LICENSE at root",
          discovery: { mode: "glob", includePatterns: ["*.ch8"] },
        },
      ],
    }),
    "utf8",
  );

  const shimEnvBase = { ...process.env, PATH: `${binDir}:${process.env.PATH ?? ""}` };

  // Positive control: non-truncated tree exits 0 (proves shim & config are 100% valid)
  const ctrlRes = runPython(
    "pkgs/id/scripts/vendor_sync.py",
    ["--sync", "--dry-run", "--sources-file", sourcesFile, "--lock-file", lockFile],
    { env: { ...shimEnvBase, GH_SHIM_TRUNCATED: "0" } },
  );
  assert.equal(
    ctrlRes.status,
    0,
    `Non-truncated positive control must exit 0, got ${ctrlRes.status}\nstdout: ${ctrlRes.stdout}\nstderr: ${ctrlRes.stderr}`,
  );

  // Truncated tree MUST fail closed with exit 2 and TREE_TRUNCATED
  const truncRes = runPython(
    "pkgs/id/scripts/vendor_sync.py",
    ["--sync", "--dry-run", "--sources-file", sourcesFile, "--lock-file", lockFile],
    { env: { ...shimEnvBase, GH_SHIM_TRUNCATED: "1" } },
  );
  assert.equal(
    truncRes.status,
    2,
    `Truncated GitHub tree MUST fail closed with exit 2, got ${truncRes.status}\nstdout: ${truncRes.stdout}\nstderr: ${truncRes.stderr}`,
  );
  assert.match(truncRes.stderr, /TREE_TRUNCATED/i, `Expected TREE_TRUNCATED in stderr, got: ${truncRes.stderr}`);
  assert.doesNotMatch(truncRes.stderr, /Traceback|TypeError/, `Must fail cleanly without Traceback/TypeError: ${truncRes.stderr}`);
  assert.equal(existsSync(lockFile), false, "Dry-run failed sync must not write lockFile");
});

test("F11.T1.4 — .github/workflows/vendor-sync.yml sets timeout-minutes >= 45 and preserves Fleet OIDC & vendor_sync steps (oracle: PROJECT.md F11 workflow config)", async () => {
  const wf = readFileSync(resolve(REPO_ROOT, ".github/workflows/vendor-sync.yml"), "utf8");
  const activeWf = wf
    .split(/\r?\n/)
    .map((line) => line.replace(/#.*$/, ""))
    .join("\n");
  const match = activeWf.match(/^\s*timeout-minutes:\s*(\d+)\s*$/m);
  assert.ok(match, "vendor-sync.yml must declare active (non-comment) timeout-minutes");
  const mins = Number(match[1]);
  assert.ok(mins >= 45, `vendor-sync.yml timeout-minutes must be >= 45 (was 20), got ${mins}`);
  assert.ok(activeWf.includes("github-cli.hosts-yml"), "vendor-sync.yml must preserve active Fleet OIDC github-cli.hosts-yml");
  assert.ok(
    activeWf.includes("vendor_sync.py") && activeWf.includes("check_licenses.py"),
    "vendor-sync.yml must run active vendor_sync.py & check_licenses.py steps",
  );
});

test("F11.T1.5 — cartridge-compiler.mjs compiles PXT TypeScript (main.ts) into executable id.arcade-bundle/v1 .mkcd (oracle: PROJECT.md F11 PXT-TS compiler)", async () => {
  const compiler = await loadContractModule("platforms/cartridge-compiler.mjs", [
    "compileCartridgeSource",
    "validateCartridgeArtifact",
    "getCartridgeCompilerInfo",
  ]);
  const info = compiler.getCartridgeCompilerInfo("makecode-arcade");
  assert.ok(
    info?.acceptedSourceExtensions?.includes(".ts"),
    `makecode-arcade compiler must accept .ts source extension, got ${JSON.stringify(info?.acceptedSourceExtensions)}`,
  );

  const pxtTs = `
// Score Runner
scene.setBackgroundColor(1)
let player = sprites.create(img\`
  . 2 2 .
  2 2 2 2
  2 2 2 2
  . 2 2 .
\`, SpriteKind.Player)
controller.moveSprite(player, 100, 100)
game.onUpdate(function () {
  info.changeScoreBy(1)
})
`;
  const compiled = await compiler.compileCartridgeSource({
    systemId: "makecode-arcade",
    files: [{ path: "main.ts", content: pxtTs }],
    spdx: "MIT",
  });
  assert.equal(compiled.ok, true, `PXT-TS compile failed: ${JSON.stringify(compiled)}`);
  assert.equal(compiled.extension, ".mkcd");

  const validated = compiler.validateCartridgeArtifact("makecode-arcade", compiled.artifactBytes);
  assert.equal(validated.ok, true, `Compiled .mkcd failed validation: ${JSON.stringify(validated)}`);

  // Execute the compiled .mkcd inside the real makecode-arcade Zig WASM adapter!
  const adapter = await createSystemAdapter("makecode-arcade");
  try {
    const loaded = await adapter.load(compiled.artifactBytes);
    assert.equal(loaded.ok, true, `Compiled .mkcd failed to load in makecode-arcade adapter: ${JSON.stringify(loaded)}`);
    adapter.runFrame();
    adapter.runFrame();
    const dbg = adapter.getDebugState();
    assert.ok(
      typeof dbg.registers?.score === "number" && dbg.registers.score >= 1,
      `Compiled PXT-TS game executing info.changeScoreBy(1) must increment score >= 1, got ${JSON.stringify(dbg.registers)}`,
    );
  } finally {
    adapter.dispose?.();
  }
});

test("F11.T1.6 — catalog.py exports deterministic vendored cartridge index from vendor_lock.json (oracle: PROJECT.md F11 catalog bridge)", () => {
  const checkRes = runPython("pkgs/id-explorer/catalog.py", ["--check"]);
  assert.equal(checkRes.status, 0, `catalog.py --check failed:\nstdout: ${checkRes.stdout}\nstderr: ${checkRes.stderr}`);

  const candidatePaths = [
    "src/vendored-cartridges.json",
    "platforms/vendored-cartridges.json",
    "system/vendored-cartridges.json",
  ];
  const foundRel = candidatePaths.find((p) => fileExists(p));
  assert.ok(
    foundRel,
    `catalog.py must emit a static vendored cartridge index (checked: ${candidatePaths.join(", ")})`,
  );

  const rawIndex = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id-explorer", foundRel), "utf8"));
  const items = Array.isArray(rawIndex) ? rawIndex : rawIndex.cartridges ?? rawIndex.items ?? [];
  const lock = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_lock.json"), "utf8"));
  const lockCount = Object.values(lock.sources).reduce((acc, s) => acc + (s.cartridges?.length ?? 0), 0);

  const duplicateCount = items.reduce(
    (acc, item) => acc + (Array.isArray(item.duplicateSources) ? item.duplicateSources.length : 0),
    0,
  );
  assert.equal(
    items.length + duplicateCount,
    lockCount,
    `Vendored cartridge index unique (${items.length}) + duplicateSources (${duplicateCount}) must match vendor_lock.json total (${lockCount})`,
  );
  const sample = items[0];
  assert.ok(sample.cartridgeId && sample.systemId && sample.title && sample.spdx, "Index entries must carry cartridgeId, systemId, title, spdx");
  assert.match(sample.sha256, /^[0-9a-f]{64}$/, "Index entry sha256 must be 64-hex");
  assert.match(sample.upstreamUrl, /\/[0-9a-f]{40}\//, "Index entry upstreamUrl must pin 40-hex commit SHA");
  assert.match(sample.vendorUrl, /\/[0-9a-f]{40}\//, "Index entry vendorUrl must pin 40-hex commit SHA");
});

// ===========================================================================
// Feature F12: Broad 25/25 VM Commercial-Safe Cartridge Ecosystem Expansion (6 tests)
// ===========================================================================

test("F12.T1.1 — vendor_sync.py --check --json & check_licenses.py --check both pass live repo state (oracle: CLI verification contracts)", () => {
  const lic = runPython("pkgs/id/scripts/check_licenses.py", ["--check"]);
  assert.equal(lic.status, 0, `check_licenses.py --check failed:\n${lic.stdout}\n${lic.stderr}`);

  const vs = runPython("pkgs/id/scripts/vendor_sync.py", ["--check", "--json"]);
  assert.equal(vs.status, 0, `vendor_sync.py --check --json failed:\n${vs.stdout}\n${vs.stderr}`);
  const parsed = JSON.parse(vs.stdout);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.mode, "check");
  assert.equal(parsed.vendorOrg, "developing-today-vendored");

  const lock = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_lock.json"), "utf8"));
  assert.equal(parsed.sourcesChecked, Object.keys(lock.sources).length);
});

test("F12.T1.2 — 25/25 VM 100% coverage in vendor_lock.json including makecode-arcade (oracle: PROJECT.md F12 25/25 coverage)", () => {
  const lock = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_lock.json"), "utf8"));
  const perVm = new Map();
  for (const src of Object.values(lock.sources)) {
    for (const c of src.cartridges ?? []) {
      const sysId = c.systemId ?? c.cartridgeId?.split("/")[0] ?? src.systemId;
      perVm.set(sysId, (perVm.get(sysId) ?? 0) + 1);
    }
  }

  const allSystems = defaultRegistry.list().map((s) => s.systemId);
  assert.equal(allSystems.length, 25);
  const missing = allSystems.filter((sysId) => (perVm.get(sysId) ?? 0) < 1);
  assert.deepEqual(
    missing,
    [],
    `All 25 VMs must have >=1 locked cartridge (missing: [${missing.join(", ")}])`,
  );
  assert.ok((perVm.get("makecode-arcade") ?? 0) >= 1, "makecode-arcade must have >=1 locked cartridge");
});

test("F12.T1.3 — Broad ecosystem expansion over R4 baseline (45 sources / 759 cartridges) & sparse VMs boosted (oracle: PROJECT.md F12 expansion targets)", () => {
  const sourcesDoc = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_sources.json"), "utf8"));
  const lockDoc = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_lock.json"), "utf8"));

  const sourceCount = sourcesDoc.sources.length;
  const perVm = new Map();
  let totalCarts = 0;
  for (const src of Object.values(lockDoc.sources)) {
    for (const c of src.cartridges ?? []) {
      totalCarts += 1;
      const sysId = c.systemId ?? c.cartridgeId?.split("/")[0] ?? src.systemId;
      perVm.set(sysId, (perVm.get(sysId) ?? 0) + 1);
    }
  }

  assert.ok(sourceCount >= 100, `Expected broad expansion to >=100 sources (R4 baseline was 45), got ${sourceCount}`);
  assert.ok(totalCarts >= 1000, `Expected broad expansion to >=1000 locked cartridges (R4 baseline was 759), got ${totalCarts}`);

  // Formerly ultra-sparse VMs must all improve strictly above R4 baselines
  assert.ok((perVm.get("makecode-arcade") ?? 0) >= 1, "makecode-arcade must expand from 0");
  assert.ok((perVm.get("dos") ?? 0) > 2, `dos must expand above R4 baseline (2), got ${perVm.get("dos")}`);
  assert.ok((perVm.get("glulx") ?? 0) > 2, `glulx must expand above R4 baseline (2), got ${perVm.get("glulx")}`);
  assert.ok((perVm.get("zmachine") ?? 0) > 3, `zmachine must expand above R4 baseline (3), got ${perVm.get("zmachine")}`);
  assert.ok((perVm.get("nes") ?? 0) > 6, `nes must expand above R4 baseline (6), got ${perVm.get("nes")}`);
});

test("F12.T1.4 — Zero-loss monotonicity preserves all R4 baseline sources with non-decreasing cartridge counts (oracle: ORIGINAL_REQUEST fail on lost cartridges)", () => {
  const lockDoc = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_lock.json"), "utf8"));
  // Exact real R4 baseline source IDs & minimum cartridge floors (verified against R4 HEAD)
  const r4BaselineFloor = {
    "chip8-archive": 76,
    "wasm4-official-carts": 145,
    "gb-rgbds-roms": 100,
    "snes-opensnes": 66,
    "gba-butano": 40,
    "gbc-worldwide-tests": 38,
    "uxn-ios-roms": 32,
    sgdk: 29,
    psn00bsdk: 26,
    libdragon: 23,
    "zmachine-zork1": 1,
    "zmachine-zork2": 1,
    "zmachine-zork3": 1,
    "dos-floppybird": 1,
    "glulx-quixe": 1,
  };
  assert.ok(Object.keys(lockDoc.sources).length >= 45, "Lockfile must retain >=45 baseline sources");
  for (const [id, minCarts] of Object.entries(r4BaselineFloor)) {
    assert.ok(lockDoc.sources[id], `R4 baseline source "${id}" is missing from vendor_lock.json`);
    assert.ok(
      (lockDoc.sources[id].cartridges?.length ?? 0) >= minCarts,
      `R4 baseline source "${id}" lost cartridges below floor ${minCarts} (got ${lockDoc.sources[id].cartridges?.length ?? 0})`,
    );
  }
  // Verify vendor_sources.json and vendor_lock.json have exact 1:1 source parity
  const sourcesDoc = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_sources.json"), "utf8"));
  for (const src of sourcesDoc.sources) {
    assert.ok(lockDoc.sources[src.id], `Source "${src.id}" in vendor_sources.json is missing from vendor_lock.json`);
  }
});

test("F12.T1.5 — Zero global duplicate cartridgeIds and 100% 40-hex commit-SHA pinning across vendor_lock.json (oracle: ORIGINAL_REQUEST commit-SHA pinning)", () => {
  const lockDoc = JSON.parse(readFileSync(resolve(REPO_ROOT, "pkgs/id/scripts/vendor_lock.json"), "utf8"));
  const seenIds = new Map();
  const duplicates = [];

  for (const [srcId, src] of Object.entries(lockDoc.sources)) {
    assert.match(
      String(src.upstreamRevision ?? ""),
      /^[0-9a-f]{40}$/,
      `Source ${srcId} upstreamRevision must be 40-hex, got ${JSON.stringify(src.upstreamRevision)}`,
    );
    assert.match(
      String(src.vendorRevision ?? ""),
      /^[0-9a-f]{40}$/,
      `Source ${srcId} vendorRevision must be 40-hex, got ${JSON.stringify(src.vendorRevision)}`,
    );
    for (const c of src.cartridges ?? []) {
      assert.match(c.cartridgeId, /^[a-z0-9-]+\/[a-z0-9-]+$/, `Malformed cartridgeId: ${c.cartridgeId}`);
      if (seenIds.has(c.cartridgeId)) {
        duplicates.push(`${c.cartridgeId} (${seenIds.get(c.cartridgeId)} & ${srcId})`);
      } else {
        seenIds.set(c.cartridgeId, srcId);
      }
      assert.match(c.sha256, /^[0-9a-f]{64}$/, `Malformed sha256 on ${c.cartridgeId}`);
      assert.match(c.upstreamUrl, /\/[0-9a-f]{40}\//, `upstreamUrl must pin 40-hex SHA on ${c.cartridgeId}: ${c.upstreamUrl}`);
      assert.equal(/\/(blob|tree)\/(main|master|refs\/heads|refs\/tags)\//.test(c.upstreamUrl), false, `Branch/tag ref forbidden in upstreamUrl: ${c.upstreamUrl}`);
      if (src.mirrored === true) {
        assert.ok(c.vendorUrl, `Mirrored source ${srcId} entry ${c.cartridgeId} MUST include vendorUrl`);
      }
      if (c.vendorUrl) {
        assert.match(c.vendorUrl, /\/[0-9a-f]{40}\//, `vendorUrl must pin 40-hex SHA on ${c.cartridgeId}: ${c.vendorUrl}`);
        assert.equal(/\/(blob|tree)\/(main|master|refs\/heads|refs\/tags)\//.test(c.vendorUrl), false, `Branch/tag ref forbidden in vendorUrl: ${c.vendorUrl}`);
      }
    }
  }
  assert.deepEqual(duplicates, [], `Found duplicate cartridgeIds globally: ${duplicates.join(", ")}`);
});

test("F12.T1.6 — 100% commercial-safe SPDX hygiene across all vendor_sources.json and vendor_lock.json entries (oracle: check_licenses.py ALLOWED_SPDX & FORBIDDEN_FAMILY_PATTERNS)", () => {
  const res = runPythonInline(`
import importlib.util, json
spec = importlib.util.spec_from_file_location("check_licenses", "pkgs/id/scripts/check_licenses.py")
cl = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cl)

sources = json.load(open("pkgs/id/scripts/vendor_sources.json", "r", encoding="utf-8"))["sources"]
lock = json.load(open("pkgs/id/scripts/vendor_lock.json", "r", encoding="utf-8"))["sources"]

for s in sources:
    cl.parse_spdx_expression(s["declaredSpdx"])

for sid, s in lock.items():
    cl.parse_spdx_expression(s["declaredSpdx"])
    assert s.get("licenseState") in ("declared", "detected"), f"Unshippable licenseState on {sid}: {s.get('licenseState')}"
    for c in s.get("cartridges", []):
        cl.parse_spdx_expression(c["spdx"])
print(f"OK:{len(sources)}:{len(lock)}")
`);
  assert.equal(res.status, 0, `SPDX hygiene audit failed:\nstdout: ${res.stdout}\nstderr: ${res.stderr}`);
});
