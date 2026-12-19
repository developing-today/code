import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import { requireLiveOrMiniflareTarget } from "./clients.mjs";
import {
  SUPER_E2E_ROOT,
  createSeededRng,
  loadPlaywright,
  resolveBrowserExecutable,
  resolveConfig,
} from "./env.mjs";
import {
  EDGE_CASE_INVENTORY,
  FEATURE_INVENTORY,
  KNOWN_ORACLES,
  ORACLE_VALIDATORS,
  OracleAssertionError,
  auditTestSourceForBans,
  assertOracle,
  matchesActiveFilter,
} from "./oracles.mjs";

const execFileAsync = promisify(execFile);
const RUNNER_PATH = resolve(SUPER_E2E_ROOT, "run.mjs");

test("inventory completeness • 20 ORA-* validators, 93 features, and 18 EC-* entries exist", () => {
  assert.equal(KNOWN_ORACLES.length, 20);
  assert.equal(Object.keys(ORACLE_VALIDATORS).length, 20);
  assert.equal(FEATURE_INVENTORY.length, 93);
  assert.equal(EDGE_CASE_INVENTORY.length, 18);
  for (const ora of KNOWN_ORACLES) {
    assert.equal(typeof ORACLE_VALIDATORS[ora], "function", `Missing validator for ${ora}`);
  }
});

test("ORA-* mutant rejection • every single one of the 20 oracles passes valid truth and rejects bad mutants", () => {
  const digestA = "a".repeat(64);
  const digestB = "b".repeat(64);
  const matrix = [
    [
      "ORA-GIT-CI",
      { preflightExit: 0, moduleReachExit: 0, prodLinesExit: 0, leakedSecrets: [], docProofs: [{ id: "1", checked: true, proof: "abc1234" }] },
      { preflightExit: 0, leakedSecrets: ["sk_live_secret"] },
    ],
    [
      "ORA-PORT-CAP",
      { crossPortShortcutAllowed: false, ed25519Valid: true, cborCanonical: true, accepted: true, tokenValid: false, tokenAuthStatus: 401 },
      { crossPortShortcutAllowed: true },
    ],
    [
      "ORA-BAO-STREAM",
      {
        contentId: `content/raw-blake3-256.${digestA}`,
        expectedDigest: digestA,
        actualDigest: digestA,
        baoVerified: true,
        rangeRequested: true,
        status: 206,
        acceptRanges: "bytes",
        contentRange: "bytes 0-4095/65536",
        peakRssBytes: 12 * 1024 * 1024,
      },
      {
        rangeRequested: true,
        status: 200,
        acceptRanges: "none",
        contentRange: "invalid",
      },
    ],
    [
      "ORA-GRAPH-QUERY",
      { actualRows: [{ n: 1 }], refEvalRows: [{ n: 1 }], epochChanged: true, cursorRejected: true, cursorError: "CursorMismatch" },
      { actualRows: [{ n: 1 }], refEvalRows: [{ n: 2 }] },
    ],
    [
      "ORA-SCALE-LAT",
      { localComputeUs: 420, wanRttMs: 12, p50Us: 400, p99Us: 4200, requireSub1ms: true, viewportEntityCount: 25 },
      { localComputeUs: 125_000, p99Us: 125_000 },
    ],
    [
      "ORA-MULTI-HOST",
      { cliOutput: { x: 1, r: ["ok"] }, webOutput: { x: 1, r: ["ok"] }, cliExitCode: 0, webExitCode: 0, mcuStrip: true, bufferBytes: 9600 },
      { cliOutput: { x: 1 }, webOutput: { x: 2 } },
    ],
    [
      "ORA-WS-BINARY",
      { seqs: [1, 2, 3], strictIncrement: true, slowConsumer: true, closedCode: 4009, siblingAlive: true },
      { seqs: [1, 3, 2] },
    ],
    [
      "ORA-RUN-REPLAY",
      {
        header: { runId: "r1", appId: "midway", seed: 42, settings: {}, buildSha256: digestA, offline: false },
        frames: [{ seq: 1, kind: "start" }, { seq: 2, kind: "tick", mode: "next_tick", dtMs: 16 }],
        liveStateHash: digestA,
        replayStateHash: digestA,
      },
      {
        corruptedStep: 5,
        haltedAtStep: 9,
        haltedMessage: "completed ok",
      },
    ],
    [
      "ORA-RANK-TRUST",
      { appId: "super-backroom-pool", writeResponse: { disabled: true, reason: "pool_has_no_score" }, rows: [], scoreboardDomCount: 0 },
      { appId: "super-backroom-pool", rows: [{ score: 10, trust: "audited", nextTickAssisted: false }], scoreboardDomCount: 1 },
    ],
    [
      "ORA-WORLD-AUTH",
      { roomOccupants: 0, gateClosed: true, clientStates: [{ rev: 2, x: 10 }, { rev: 2, x: 10 }] },
      { roomOccupants: 1, gateClosed: true },
    ],
    [
      "ORA-ACCESS-ACL",
      { npcs: [], lockedRoomEntered: false, blockOverridesAllow: true, admitted: false, privateDrafts: ["secret-draft"], exportedLogs: "{\"chat\":[]}" },
      { npcs: [{ id: "bot-1" }] },
    ],
    [
      "ORA-AVATAR-CHAT",
      { p2A: "fox:tophat:01", p2B: "fox:tophat:01", sanitizedText: "Hello room", scaleClasses: { small: 0.8, standard: 1.0, large: 1.25 } },
      { sanitizedText: "Hi \u202e<script>alert(1)</script>" },
    ],
    [
      "ORA-FLOORPLAN-TOPO",
      {
        movedNorth: true,
        screenYBefore: 2950,
        screenYAfter: 2500,
        arrivalText: "Welcome to Reception",
        backroom: {
          arcadeDoor: { x: -72, y: 1310 },
          pool: { x: 538, y: 1310 },
          chess: { x: 550, y: 1540 },
          chessChairs: 2,
          fridge: { x: 422, y: 1796 },
          sink: { x: 552, y: 1796 },
          crtDesk: { x: 730, y: 870 },
          swCornerEmpty: true,
        },
        ovalPad: { x: 0, y: 0, width: 80, height: 48 },
        mapPillar: { x: 114, y: 73 },
        irisLabels: ["0. 0.", "4. 3."],
        soccerGateCount: 3,
      },
      {
        irisLabels: ["4 3"],
      },
    ],
    [
      "ORA-PHYSICS-COLL",
      { onTable: false, lockedRoomEntered: false, airCeilingImpulses: 0, ballZ: 45, wallHeight: 28, wallRaised: true, ballCrossed: true, heldKeysAfterBlur: [] },
      { onTable: true, airCeilingImpulses: 1 },
    ],
    [
      "ORA-BACKROOM-PROPS",
      {
        poolScoreboardDom: 0,
        poolLeaderboardRows: 0,
        poolBalls: Array.from({ length: 16 }, (_, i) => ({ id: i, x: i * 10, y: 0 })),
        fridgeItems: [],
        fridgePlugged: true,
        crtPluggedIn: false,
        crtPoweredOn: false,
        keysDepressed: 3,
      },
      { crtPluggedIn: false, crtPoweredOn: true },
    ],
    [
      "ORA-WAREHOUSE-TUBE",
      { uninitSingleAction: true, singleActionInertOnUninit: true, bannerSequence: ["INITIALIZED", "WELCOME", "REGISTERED"], irisLabel: "250. 200.", repeatGreatDistance: true, responseText: "alrighty", greatDistanceWarnCount: 1 },
      { banner: "initialized" },
    ],
    [
      "ORA-ATMOS-AUDIO",
      { skylightCount: 3, reducedMotion: true, lightning: true, flashLuminanceDelta: 0, gainDirect: 0.8, gainAttenuated: 0.25, muted: true, gainMuted: 0 },
      { skylightCount: 4 },
    ],
    [
      "ORA-OFFLINE-SYNC",
      { disconnectedPeers: true, peersFrozen: true, peersGreyscale: true, offlineTubeAttempt: true, tubeBanner: "Maintenance Mode", teleported: false, offlinePlayBadge: "Midway *", gateClosedWhileOffline: true, reconcileStatus: "conflict", resetPromptText: "Go back online" },
      { offlineTubeAttempt: true, tubeBanner: "Arriving", teleported: true },
    ],
    [
      "ORA-A11Y-MOBILE",
      { scrollWidth: 390, innerWidth: 390, controlsVisible: true, focusRestored: true, blurReleasedKeys: true, landmarksCount: 4 },
      { scrollWidth: 640, innerWidth: 390 },
    ],
    [
      "ORA-LIVE-DEPLOY",
      { versionStatus: 200, versionJson: { version: digestB.slice(0, 12) }, pageStatus: 200, assetErrors: [], wsRoundtripOk: true },
      { versionStatus: 502 },
    ],
  ];

  assert.equal(matrix.length, 20);
  for (const [oraId, validObs, mutantObs] of matrix) {
    assert.doesNotThrow(() => assertOracle(oraId, validObs), `Valid ${oraId} failed`);
    assert.throws(
      () => assertOracle(oraId, mutantObs),
      (err) => err instanceof OracleAssertionError && err.oracleId === oraId,
      `Mutant for ${oraId} was NOT rejected`,
    );
  }
});

test("anti-mock guard • requireLiveOrMiniflareTarget fails closed when no real target is configured", () => {
  assert.throws(
    () => requireLiveOrMiniflareTarget(resolveConfig({ env: {} })),
    /Super E2E target missing/,
  );
  assert.doesNotThrow(() =>
    requireLiveOrMiniflareTarget(resolveConfig({ env: { SUPER_E2E_BOOT: "miniflare" } })),
  );
  assert.doesNotThrow(() =>
    requireLiveOrMiniflareTarget(resolveConfig({ env: { SUPER_E2E_TARGET: "live" } })),
  );
});

test("static source ban auditor • catches skip, todo, only, mock.module, http.createServer, and status<500", () => {
  assert.equal(auditTestSourceForBans("test.skip('x', () => {})", "tier1/a.test.mjs").length, 1);
  assert.equal(auditTestSourceForBans("test.todo('x')", "tier1/a.test.mjs").length, 1);
  assert.equal(auditTestSourceForBans("t.skip('x')", "tier1/a.test.mjs").length, 1);
  assert.equal(auditTestSourceForBans("mock.module('./x')", "tier1/a.test.mjs").length, 1);
  assert.equal(auditTestSourceForBans("import http from 'node:http'", "tier1/a.test.mjs").length, 1);
  assert.equal(auditTestSourceForBans("assert(res.status < 500)", "tier1/a.test.mjs").length, 1);
  assert.equal(
    auditTestSourceForBans("defineSuperCase({ id: 'T1-A1-01-01' }, async (ctx) => { ctx.assert.equal(1, 1); });", "tier1/a.test.mjs").length,
    0,
  );
  // Regression checks for Round 1 ban-auditor bypasses and comment non-false-positive
  const bypasses = [
    `test["skip"]("x", () => {})`,
    `const { skip } = test; skip("x", () => {})`,
    `test("x", { skip: true }, () => {})`,
    `t["skip"]("reason")`,
    `await import("node:" + "http")`,
    `import http from "http"`,
    `import test from "node:test"`,
    `vi.mock("./world.mjs")`,
    `jest.mock("./world.mjs")`,
    `t.mock.method(obj, "fn")`,
    `mock.fn(() => {})`,
    `sinon.stub()`,
    `assert(res.status <= 499)`,
    `assert(res.status < 501)`,
    `assert(res.status !== 500)`,
    `try { f(); } catch {}`,
    `// TODO fix later`,
  ];
  for (const snippet of bypasses) {
    assert.ok(
      auditTestSourceForBans(snippet, "tier1/selftest.test.mjs").length >= 1,
      `Ban auditor missed bypass: ${snippet}`,
    );
  }
  assert.equal(
    auditTestSourceForBans(`// do not use test.skip("x")\ndefineSuperCase({}, async (c) => { c.assert.ok(true); });`, "tier1/a.test.mjs").length,
    0,
  );
  assert.ok(
    auditTestSourceForBans(`mock.module("./a"); mock.module("./b");`, "tier1/a.test.mjs").length >= 2,
    "Ban auditor must report every match per rule",
  );
});

test("Round 1 mutant regressions • ORA-* validators catch subtle escapes and handle key order", () => {
  const digestA = "a".repeat(64);
  assert.throws(() => assertOracle("ORA-GIT-CI", { docProofs: [] }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-GIT-CI", { docProofs: [null] }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-PORT-CAP", { tokenValid: "false", tokenAuthStatus: 200 }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-BAO-STREAM", { tampered: true, accepted: true, baoVerified: false }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-BAO-STREAM", { rangeRequested: true, status: 206, acceptRanges: "bytes", contentRange: "bytes 100-5/50" }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-BAO-STREAM", { rangeRequested: true, outOfRange: true, status: 416 }), OracleAssertionError);
  assert.doesNotThrow(() =>
    assertOracle("ORA-GRAPH-QUERY", { ordered: false, actualRows: [{ a: 1, b: 2 }], refEvalRows: [{ b: 2, a: 1 }] }),
  );
  assert.throws(() => assertOracle("ORA-GRAPH-QUERY", { epochChanged: true, cursorRejected: true }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-GRAPH-QUERY", { disclosureProfile: "LowDisclosure", unauthorized: true, rows: [] }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-SCALE-LAT", { localComputeUs: 95_000, viewportEntityCount: 10 }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-SCALE-LAT", { p99Us: 150_000, openLatencyIssue: "   ", remediationPlan: true }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-SCALE-LAT", { p50Us: 5000, p99Us: 4000 }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-MULTI-HOST", { cliOutput: { x: 1 }, cliExitCode: 0, webExitCode: 0 }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-WS-BINARY", { seqs: [Number.NaN] }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-WS-BINARY", { oversized: true, closedCode: 1000 }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-WS-BINARY", { slowConsumer: true, closedCode: 4009 }), OracleAssertionError);
  assert.throws(
    () =>
      assertOracle("ORA-RUN-REPLAY", {
        frames: [{ seq: 1, kind: "start" }, { seq: 2, kind: "pause" }, { seq: 3, kind: "tick", mode: "play" }],
      }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-RUN-REPLAY", { corruptedStep: 5, haltedAtStep: 5, haltedMessage: "State diverged at update 5.9" }),
    OracleAssertionError,
  );
  for (const poolId of ["SUPER-BACKROOM-POOL", "super-backroom-pool ", "super-backroom-pool?v=1", "pool"]) {
    assert.throws(
      () => assertOracle("ORA-RANK-TRUST", { appId: poolId, rows: [{ score: 1, trust: "audited", nextTickAssisted: false }] }),
      OracleAssertionError,
    );
  }
  assert.throws(
    () => assertOracle("ORA-RANK-TRUST", { appId: "super-backroom-pool", rows: [], tampered: true, rejected: false }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-RANK-TRUST", {
        rows: [
          { score: 100, rank: 1, trust: "audited", nextTickAssisted: false },
          { score: 50, rank: 1, trust: "audited", nextTickAssisted: false },
        ],
      }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: `<img src=x onload=alert(1)>` }),
    OracleAssertionError,
  );
  assert.throws(() => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: `<svg/onload=alert(1)>` }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { irisLabels: ["4.3."] }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: "Check the back room" }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-PHYSICS-COLL", { chairMoveFallRate: 1.5 }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-BACKROOM-PROPS", { poolBalls: Array(16).fill(null) }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-WAREHOUSE-TUBE", { bannerSequence: ["INITIALIZED", "BOGUS_BANNER"] }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-WAREHOUSE-TUBE", { repeatGreatDistance: true, responseText: "alrighty" }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: "*" }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-A11Y-MOBILE", { scrollWidth: 391, innerWidth: 390 }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-LIVE-DEPLOY", { versionStatus: 200 }), OracleAssertionError);
  assert.doesNotThrow(() =>
    assertOracle("ORA-BAO-STREAM", {
      contentId: `content/raw-blake3-256.${digestA}`,
      expectedDigest: digestA,
      actualDigest: digestA,
      tampered: true,
      rejected: true,
      accepted: false,
    }),
  );
});

test("vacuous test guard & milestone pre-filtering • 0-assertion defineSuperCase fails cleanly and filtering avoids skip()", async () => {
  const work = await mkdtemp(join(tmpdir(), "super-e2e-selftest-"));
  try {
    const emptyCaseScript = join(work, "vacuous.mjs");
    const oraclesUrl = new URL("./oracles.mjs", import.meta.url).href;
    await writeFile(
      emptyCaseScript,
      `
      import { defineSuperCase } from ${JSON.stringify(oraclesUrl)};
      defineSuperCase(
        { id: "SELFTEST-VACUOUS", feature: "A1-01", tier: 1, milestone: "m1", oracle: "ORA-GIT-CI" },
        async () => { /* intentionally 0 assertions */ }
      );
      `,
    );
    const cleanEnv = { ...process.env };
    delete cleanEnv.NODE_TEST_CONTEXT;
    await assert.rejects(
      () => execFileAsync(process.execPath, [emptyCaseScript], { env: cleanEnv, timeout: 10_000 }),
      (err) => err.code !== 0 && /Vacuous test blocked/i.test(err.stdout + err.stderr),
    );

    assert.equal(
      matchesActiveFilter({ id: "A", feature: "A1-01", tier: 1, milestone: "m2", oracles: ["ORA-GIT-CI"], title: "A" }, { SUPER_E2E_MILESTONE: "m1", SUPER_E2E_TIER: "all" }),
      false,
    );
    assert.equal(
      matchesActiveFilter({ id: "A", feature: "A1-01", tier: 1, milestone: "m1", oracles: ["ORA-GIT-CI"], title: "A" }, { SUPER_E2E_MILESTONE: "m1", SUPER_E2E_TIER: "1" }),
      true,
    );
  } finally {
    await rm(work, { recursive: true, force: true });
  }
});

test("env.mjs • seeded PRNG is deterministic and Playwright 4-tier loader launches real Chromium", async () => {
  const r1 = createSeededRng(12345);
  const r2 = createSeededRng(12345);
  assert.deepEqual([r1(), r1(), r1()], [r2(), r2(), r2()]);

  const pw = await loadPlaywright();
  assert.ok(pw.chromium, `Loaded Playwright (${pw.__source}) missing chromium`);
  const executablePath = resolveBrowserExecutable("chromium");
  const browser = await pw.chromium.launch({
    headless: true,
    ...(executablePath ? { executablePath } : {}),
    args: ["--no-proxy-server"],
  });
  try {
    const page = await browser.newPage();
    await page.setContent("<!doctype html><h1>Super E2E Selftest</h1>");
    const heading = await page.locator("h1").innerText();
    assert.equal(heading, "Super E2E Selftest");
  } finally {
    await browser.close();
  }
});

test("run.mjs CLI contract • enforces #3352 strict flags, discovery, and fail-closed checks", async () => {
  await assert.rejects(
    () => execFileAsync(process.execPath, [RUNNER_PATH, "--bogus-unknown-flag"], { timeout: 10_000 }),
    (err) => err.code === 2 && /Unknown option/.test(err.stderr),
  );

  await assert.rejects(
    () => execFileAsync(process.execPath, [RUNNER_PATH, "positional-arg"], { timeout: 10_000 }),
    (err) => err.code === 2 && /Unexpected positional argument/.test(err.stderr),
  );

  const cov = await execFileAsync(process.execPath, [RUNNER_PATH, "--verify-coverage", "--json"], { timeout: 10_000 });
  const parsed = JSON.parse(cov.stdout);
  assert.equal(parsed.mode, "verify-coverage");
  assert.ok(["harness_ready_awaiting_wave2", "partial", "complete"].includes(parsed.coverage.status));

  if (!parsed.coverage.floorsMet) {
    await assert.rejects(
      () => execFileAsync(process.execPath, [RUNNER_PATH, "--verify-coverage", "--require-complete"], { timeout: 10_000 }),
      (err) => err.code === 1 && /Coverage floors NOT met/.test(err.stderr),
    );
  }
  if (parsed.coverage.total === 0) {
    await assert.rejects(
      () => execFileAsync(process.execPath, [RUNNER_PATH, "--milestone", "m1"], { timeout: 10_000 }),
      (err) => err.code === 2 && /Super E2E target missing/.test(err.stderr),
    );
    await assert.rejects(
      () => execFileAsync(process.execPath, [RUNNER_PATH, "--milestone", "m1", "--target", "miniflare"], { timeout: 10_000 }),
      (err) => err.code === 2 && /0 test cases matched/.test(err.stderr),
    );
  }

  // Undeclared known oracle inside defineSuperCase MUST fail closed
  const work = await mkdtemp(join(tmpdir(), "super-e2e-undeclared-"));
  try {
    const script = join(work, "undeclared.mjs");
    const oraclesUrl = new URL("./oracles.mjs", import.meta.url).href;
    await writeFile(
      script,
      `
      import { defineSuperCase } from ${JSON.stringify(oraclesUrl)};
      defineSuperCase(
        { id: "SELFTEST-UNDECLARED", feature: "A1-01", tier: 1, milestone: "m1", oracle: "ORA-GIT-CI" },
        async (ctx) => {
          ctx.assertOracle("ORA-LIVE-DEPLOY", { versionStatus: 200, versionJson: { version: "abc" } });
        }
      );
      `,
    );
    const cleanEnv = { ...process.env };
    delete cleanEnv.NODE_TEST_CONTEXT;
    await assert.rejects(
      () => execFileAsync(process.execPath, [script], { env: cleanEnv, timeout: 10_000 }),
      (err) => err.code !== 0 && /Undeclared or unknown oracle/.test(err.stdout + err.stderr),
    );
  } finally {
    await rm(work, { recursive: true, force: true });
  }
});
