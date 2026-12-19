import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { chmod, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import { pathToFileURL } from "node:url";
import { isBlockedLocalRelFile, requireLiveOrMiniflareTarget, runIdCli } from "./clients.mjs";
import {
  SUPER_E2E_ROOT,
  createSeededRng,
  loadPlaywright,
  normalizeTiers,
  parseSeed,
  resolveBrowserExecutable,
  resolveConfig,
  resolveIdBinary,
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
import { collectRegisteredCases } from "../run.mjs";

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

test("Round 2 ban auditor • catches 27+ bypasses and emits 0 false positives on falsy skip/todo/only", () => {
  const r2Bypasses = [
    `import{test}from"node:test"`,
    `import"node:test"`,
    `import*as nt from"node:test"`,
    `import{get}from"node:http"`,
    `import"node:https"`,
    `await import(\`node:test\`)`,
    `await import(\`node:http\`)`,
    `const m = "node:test"; await import(m);`,
    `await import(["node", "test"].join(":"))`,
    `await import("node:" + "test")`,
    `process.getBuiltinModule("node:http")`,
    `process["getBuiltinModule"]("node:https")`,
    `import { createRequire } from "node:module"; const req = createRequire(import.meta.url);`,
    `require("node:" + "http")`,
    `globalThis.fetch = async () => new Response("ok")`,
    `window.fetch = async () => new Response("ok")`,
    `self.fetch = async () => new Response("ok")`,
    `test["sk" + "ip"]("x", () => {})`,
    `test("x", { ["skip"]: true }, () => {})`,
    `Reflect.get(test, "skip")`,
    `const s = test.skip; s("x", () => {})`,
    `const k = "skip"; ctx.t[k]("reason")`,
    `test?.skip("x", () => {})`,
    `t?.skip("x")`,
    `vi["mock"]("./x.mjs")`,
    `jest["mock"]("./x.mjs")`,
    `t["mock"].method(obj, "fn")`,
    `mock["module"]("./x.mjs")`,
    `mock.method(obj, "fn")`,
    `sinon.replace(obj, "fn", () => {})`,
    `try { f(); } catch { /* noop */ }`,
    `try { f(); } catch { ;;; }`,
    `try { f(); } catch { void 0; }`,
    `try { f(); } catch { return; }`,
    `assert(res.status < 501)`,
    `assert(res.status <= 499)`,
    `assert(res.status <= 500)`,
    `assert(res.status < 600)`,
    `assert(500 > res.status)`,
    `assert(res.status !== 500)`,
    `assert.notEqual(res.status, 500)`,
    `assert(res.statusCode < 500)`,
    `const re = /'/; test.skip("hidden", () => {})`,
  ];
  for (const snippet of r2Bypasses) {
    assert.ok(
      auditTestSourceForBans(snippet, "tier1/r2.test.mjs").length >= 1,
      `Round 2 ban auditor missed bypass: ${snippet}`,
    );
  }

  const cleanSnippets = [
    `defineSuperCase({ id: "T1", skip: false, todo: false, only: false }, async (c) => { c.assert.equal(1, 1); });`,
    `const opts = { skip: null };`,
    `const opts = { skip: undefined };`,
    `const opts = { skip: 0 };`,
    `const re = /test\\.skip/; defineSuperCase({ id: "T2" }, async (c) => { c.assert.ok(re.test("a")); });`,
  ];
  for (const snippet of cleanSnippets) {
    assert.deepEqual(
      auditTestSourceForBans(snippet, "tier1/clean.test.mjs"),
      [],
      `False positive on clean snippet: ${snippet}`,
    );
  }
});

test("Round 2 ORA-* mutant regressions • BigInt range, CursorExpired, pool encoding, entity XSS, FEN, and type safety", () => {
  const digestA = "a".repeat(64);
  const startFen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

  // ORA-GIT-CI
  assert.throws(() => assertOracle("ORA-GIT-CI", { docProofs: [{}] }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-GIT-CI", { docProofs: [{ id: "1", checked: false }] }), OracleAssertionError);

  // ORA-PORT-CAP
  assert.throws(() => assertOracle("ORA-PORT-CAP", { ed25519Valid: "false", accepted: true }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-PORT-CAP", { cborCanonical: "false", accepted: true }), OracleAssertionError);

  // ORA-BAO-STREAM
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        status: 206,
        acceptRanges: "bytes",
        contentRange: "bytes 9007199254740993-9007199254740992/9007199254740999",
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        outOfRange: true,
        status: 416,
        acceptRanges: "bytes",
        contentRange: "bytes */10",
        totalBytes: 20,
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        status: 206,
        acceptRanges: "bytes",
        contentRange: "bytes 0-1/10",
        expectedSliceDigest: "nothex",
        actualSliceDigest: "nothex",
      }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-BAO-STREAM", { tampered: "true", accepted: false, rejected: true }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-BAO-STREAM", { tampered: true, accepted: false, rejected: true, baoVerified: true }),
    OracleAssertionError,
  );

  // ORA-GRAPH-QUERY
  assert.doesNotThrow(() =>
    assertOracle("ORA-GRAPH-QUERY", { epochChanged: true, cursorRejected: true, cursorError: "CursorExpired" }),
  );
  assert.throws(
    () => assertOracle("ORA-GRAPH-QUERY", { actualRows: "not-array", refEvalRows: [] }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-GRAPH-QUERY", { ordered: false, actualRows: [{ a: Number.NaN }], refEvalRows: [{ a: null }] }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-GRAPH-QUERY", { ordered: false, actualRows: [{ a: undefined }], refEvalRows: [{}] }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-GRAPH-QUERY", {
        ordered: false,
        actualRows: [JSON.parse('{"__proto__":{"evil":1},"a":1}')],
        refEvalRows: [{ a: 1 }],
      }),
    OracleAssertionError,
  );

  // ORA-SCALE-LAT
  assert.throws(() => assertOracle("ORA-SCALE-LAT", { localComputeUs: 10, maxAllowedLocalUs: Number.NaN }), OracleAssertionError);
  for (const badIssue of [
    "#0",
    "#000",
    "https://github.com/evil/other/issues/12",
    "https://github.com/developing-today/code/issues/0",
    "https://github.com/developing-today/code/issues/12?x=1",
    "https://github.com/developing-today/code/issues/99999999999999999999999999999",
  ]) {
    assert.throws(
      () => assertOracle("ORA-SCALE-LAT", { p99Us: 150_000, maxAllowedP99Us: 200_000, openLatencyIssue: badIssue, remediationPlan: "fix" }),
      OracleAssertionError,
      `Expected bad issue ref rejected: ${badIssue}`,
    );
  }

  // ORA-MULTI-HOST
  assert.throws(() => assertOracle("ORA-MULTI-HOST", { cliOutput: null, webOutput: null }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-MULTI-HOST", { cliExitCode: "0", webExitCode: "0" }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-MULTI-HOST", { appCount: Number.NaN }), OracleAssertionError);

  // ORA-WS-BINARY
  assert.throws(() => assertOracle("ORA-WS-BINARY", { resnapshotHash: "", expectedHash: "" }), OracleAssertionError);

  // ORA-RUN-REPLAY
  assert.throws(
    () =>
      assertOracle("ORA-RUN-REPLAY", {
        frames: [{ seq: 1, kind: "start" }, { seq: 2, kind: "end" }, { seq: 3, kind: "tick", mode: "next_tick" }],
      }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-RUN-REPLAY", { corruptedStep: 5, haltedAtStep: 5, haltedMessage: "State diverged at update 5x" }),
    OracleAssertionError,
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-RUN-REPLAY", { corruptedStep: 5, haltedAtStep: 5, haltedMessage: "State diverged at update 5 (hash mismatch)" }),
  );
  assert.throws(() => assertOracle("ORA-RUN-REPLAY", { liveStateHash: "", replayStateHash: "" }), OracleAssertionError);

  // ORA-RANK-TRUST
  for (const encodedPool of [
    "/super-backroom-pool",
    "super-backroom-pool/",
    "super%2dbackroom%2dpool",
    "super_backroom_pool",
    "apps/super-backroom-pool",
    "super-backroom-pool\0",
  ]) {
    assert.throws(
      () => assertOracle("ORA-RANK-TRUST", { appId: encodedPool, rows: [{ score: 1, trust: "audited", nextTickAssisted: false }] }),
      OracleAssertionError,
      `Pool bypass escaped: ${JSON.stringify(encodedPool)}`,
    );
  }
  assert.throws(
    () => assertOracle("ORA-RANK-TRUST", { rows: [{ score: 10, trust: "offline", nextTickAssisted: false, badge: "*" }] }),
    OracleAssertionError,
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-RANK-TRUST", { rows: [{ score: 10, trust: "offline", nextTickAssisted: false, title: "Midway *" }] }),
  );

  // ORA-WORLD-AUTH
  assert.throws(() => assertOracle("ORA-WORLD-AUTH", { staleRev: true, rejected: true }), OracleAssertionError);
  assert.doesNotThrow(() => assertOracle("ORA-WORLD-AUTH", { staleRev: true, rejected: true, conflictError: "rev conflict" }));

  // ORA-AVATAR-CHAT
  assert.throws(() => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: null }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: "java&#x09;script:alert(1)" }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: "data&colon;image/svg+xml;base64,PHN2Zz4=" }), OracleAssertionError);

  // ORA-FLOORPLAN-TOPO
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { backroom: { pool: null } }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { irisLabels: ["4.   3."] }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { wallClampCheck: { camXBefore: 10, camXAfter: 10 } }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { ovalPad: { x: 0, y: 0, width: Number.NaN, height: 1 } }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { movedNorth: true, screenYBefore: "200", screenYAfter: "100" }), OracleAssertionError);

  // ORA-PHYSICS-COLL
  assert.throws(() => assertOracle("ORA-PHYSICS-COLL", { heldKeysAfterBlur: null }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-PHYSICS-COLL", { heldKeysAfterBlur: "" }), OracleAssertionError);
  assert.throws(
    () => assertOracle("ORA-PHYSICS-COLL", { ballZ: 10, wallHeight: 5, wallRaised: "yes", ballCrossed: true }),
    OracleAssertionError,
  );

  // ORA-BACKROOM-PROPS
  assert.throws(
    () => assertOracle("ORA-BACKROOM-PROPS", { poolBalls: Array.from({ length: 16 }, () => [100, 100]) }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-BACKROOM-PROPS", { poolBalls: Array(16).fill(null) }),
    OracleAssertionError,
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-BACKROOM-PROPS", {
      poolBalls: [{ id: 0, x: 100, y: 120 }, ...Array(15).fill(null)],
    }),
  );
  assert.throws(
    () => assertOracle("ORA-BACKROOM-PROPS", { flipTablePressed: true, flipped: true, chessFenBefore: "not-a-fen", chessFenAfter: "not-a-fen" }),
    OracleAssertionError,
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-BACKROOM-PROPS", { flipTablePressed: true, flipped: true, chessFenBefore: startFen, chessFenAfter: startFen }),
  );
  assert.throws(() => assertOracle("ORA-BACKROOM-PROPS", { keysDepressed: 1.5 }), OracleAssertionError);

  // ORA-OFFLINE-SYNC
  assert.throws(
    () => assertOracle("ORA-OFFLINE-SYNC", { offlineTubeAttempt: true, tubeBanner: "Maintenance Mode" }),
    OracleAssertionError,
  );

  // ORA-A11Y-MOBILE
  assert.throws(() => assertOracle("ORA-A11Y-MOBILE", { scrollWidth: 0, innerWidth: 0 }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-A11Y-MOBILE", { landmarksCount: 1.5 }), OracleAssertionError);
  assert.doesNotThrow(() => assertOracle("ORA-RUN-REPLAY", { liveStateHash: digestA, replayStateHash: digestA }));
});

test("Round 2 env/run/clients regressions • strict tiers, -0 seed, file:// PLAYWRIGHT_CORE, broken ID_BIN, ban-before-import, and EPIPE safety", async () => {
  for (const badTier of ["0x1", "1.0", "1e0", "+1", "0b1", "0o1"]) {
    assert.throws(() => normalizeTiers(badTier), /Invalid tier/);
  }
  assert.throws(() => parseSeed("-0"), /SEED/);
  assert.throws(() => resolveConfig({ env: { SUPER_E2E_BOOT: "   " } }), /SUPER_E2E_BOOT/);
  assert.throws(() => resolveConfig({ env: { SUPER_E2E_FILTER: "   " } }), /SUPER_E2E_FILTER/);

  await assert.rejects(() => execFileAsync(process.execPath, [RUNNER_PATH, "--filter", "   "]), (e) => e.code === 2);
  await assert.rejects(() => execFileAsync(process.execPath, [RUNNER_PATH, "--seed", "-0"]), (e) => e.code === 2);

  const work = await mkdtemp(join(tmpdir(), "super-e2e-r2-"));
  try {
    // PLAYWRIGHT_CORE file:// URL support
    const fakePw = join(work, "fake-pw.mjs");
    await writeFile(fakePw, `export const chromium = { name: "fake" };\n`);
    const loaded = await loadPlaywright(pathToFileURL(fakePw).href);
    assert.equal(loaded.chromium.name, "fake");

    // resolveIdBinary fails closed on explicit invalid env vars
    const fakeDir = join(work, "dirbin");
    const nonExec = join(work, "noexec");
    const validExec = join(work, "okexec");
    await writeFile(nonExec, "x");
    await writeFile(validExec, "#!/bin/sh\nexit 0\n");
    await chmod(nonExec, 0o644);
    await chmod(validExec, 0o755);
    const { mkdir } = await import("node:fs/promises");
    await mkdir(fakeDir);
    for (const key of ["ID_BIN", "CARGO_BIN_EXE_id", "ID_BINARY"]) {
      for (const bad of ["", "   ", join(work, "missing"), fakeDir, nonExec]) {
        assert.throws(() => resolveIdBinary(work, { [key]: bad }), /Explicit/, `${key}=${bad} must fail closed`);
      }
      assert.equal(resolveIdBinary(work, { [key]: validExec }), validExec);
    }

    // collectRegisteredCases audits bans BEFORE dynamic import (no side effect file written!)
    const marker = join(work, "side_effect.txt");
    const bannedFile = join(work, "banned.test.mjs");
    await writeFile(
      bannedFile,
      `import { writeFileSync } from "node:fs";\nimport{test}from"node:test";\nwriteFileSync(${JSON.stringify(marker)}, "ran");\ntest("x", () => {});\n`,
    );
    await assert.rejects(() => collectRegisteredCases([bannedFile]), /Anti-cheat ban violation/);
    const { existsSync } = await import("node:fs");
    assert.equal(existsSync(marker), false, "banned file must NOT be imported before static audit");

    // runIdCli handles 512 KiB stdin to fast-exit child without crashing on EPIPE
    const bigStdin = Buffer.alloc(512 * 1024, 0x41);
    const fastExit = await runIdCli(["-e", "process.exit(0)"], { bin: process.execPath, stdin: bigStdin });
    assert.equal(fastExit.exitCode, 0);
  } finally {
    await rm(work, { recursive: true, force: true });
  }
});

test("Round 3 asset blocklist, lexer, ban auditor, ORA-*, run.mjs, and env.mjs regressions", async () => {
  // 1. clients.mjs double-slash / traversal normalization
  for (const blocked of [
    "super/shop-server.mjs",
    "super//shop-server.mjs",
    "super///shop-server.mjs",
    "super//places-server.mjs",
    "super//world.test.mjs",
    "super/./shop-server.mjs",
    "player/../super/shop-server.mjs",
    "super\\shop-server.mjs",
    "/super//shop-server.mjs",
  ]) {
    assert.equal(isBlockedLocalRelFile(blocked), true, `Expected blocked path: ${blocked}`);
  }
  assert.equal(isBlockedLocalRelFile("super/index.html"), false);
  assert.equal(isBlockedLocalRelFile("player/live-session.mjs"), false);

  // 2. Lexer + ban auditor Round 3 bypasses
  const r3Bypasses = [
    `const x = a++ / b; test.skip("p"); const y = c / d;`,
    `const x = a-- / b; test.skip("p"); const y = c / d;`,
    `const o = { x: 1 } / 2; test.skip("p"); const y = 4 / 2;`,
    `const x = obj.return / 2; test.skip("p"); const y = 4 / 2;`,
    `test[("sk") + ("ip")]("p", () => {})`,
    `test["\\x73kip"]("p", () => {})`,
    `test["\\u0073kip"]("p", () => {})`,
    `Reflect.get(test, "sk" + "ip")`,
    `Reflect["get"](test, "skip")`,
    `await import("node\\x3ahttp")`,
    `await import("node\\x3atest")`,
    `await import("node\\u003ahttp")`,
    `await import("\\x6eode:test")`,
    `await import("node:module")`,
    `await import("module")`,
    `const opts = { "skip": true };`,
    `const opts = { 'todo': true };`,
    `const opts = { "only": "reason" };`,
    `defineSuperCase({ id: "T1", "skip": "reason" }, async (c) => { c.assert.ok(true); });`,
    `if (true) {} import"node:test";`,
    `if (true) {} import"node:http";`,
    `ctx.t["sk" + "ip"]("reason")`,
    `context.t.skip("reason")`,
    `process["getBuiltin" + "Module"]("node:http")`,
    `globalThis["process"]["getBuiltinModule"]("node:http")`,
    `const p = process; p.getBuiltinModule("node:http")`,
    `globalThis["fe" + "tch"] = async () => new Response("ok")`,
    `Object.defineProperty(globalThis, "fetch", { value: () => {} })`,
    `Reflect.set(globalThis, "fetch", () => {})`,
    `try { f(); } catch (e) { void e; }`,
    `try { f(); } catch (e) { e; }`,
    `try { f(); } catch { 0; }`,
    `try { f(); } catch { false; }`,
    `try { f(); } catch { ""; }`,
    `try { f(); } catch { {} }`,
    `try { f(); } catch { void 0; }`,
    `try { f(); } catch { ; }`,
    `try { f(); } catch { return; }`,
    `assert.notDeepEqual(res.status, 500)`,
    `assert(res.status < 502)`,
    `assert(res.status < 599)`,
    `assert(res.status <= 498)`,
    `assert(res.status < 5e2)`,
    `assert(res.status < (500))`,
    `assert(res.status < 499 + 1)`,
    `assert(499 >= res.status)`,
    `assert(599 > res.status)`,
    `assert(Math.floor(res.status / 100) !== 5)`,
    `assert(![500, 502].includes(res.status))`,
    `const s = res.status; assert(s < 500)`,
    "const bad = `x ${res.status < 500}`;",
  ];
  for (const snippet of r3Bypasses) {
    assert.ok(
      auditTestSourceForBans(snippet, "tier1/r3.test.mjs").length >= 1,
      `Round 3 ban auditor missed bypass: ${snippet}`,
    );
  }

  // Zero false positives on valid strings, unrelated properties, ternary, 5000, falsy quoted keys
  const r3Clean = [
    `const msg = "do not use test.skip or res.status < 500";`,
    `const m2 = "player.only in lobby";`,
    `const o = { label: "status < 500" };`,
    `const m3 = "avoid catch {} blocks";`,
    `assert.equal(query.skip, 10);`,
    `assert.equal(item.todo, false);`,
    `assert.equal(mode.only, true);`,
    `assert.notEqual(res.status, 5000);`,
    `assert.notStrictEqual(5000, res.status);`,
    `const picked = cond ? skip : other;`,
    `const q = { "skip": false, 'todo': null, "only": 0 };`,
    `try { f(); } catch (e) { throw e; }`,
    `assert.equal(res.status, 200);`,
    `assert(res.status < 300);`,
    `const ok = res.status === 200; assert(ok);`,
  ];
  for (const snippet of r3Clean) {
    assert.deepEqual(
      auditTestSourceForBans(snippet, "tier1/r3-clean.test.mjs"),
      [],
      `Round 3 false positive on clean snippet: ${snippet}`,
    );
  }

  // Side-effect probe: a++ / b before test.skip must NOT execute writeFileSync in collectRegisteredCases
  const work = await mkdtemp(join(tmpdir(), "super-e2e-r3-"));
  try {
    const marker = join(work, "side_effect.txt");
    const bannedFile = join(work, "lexer_bypass.test.mjs");
    await writeFile(
      bannedFile,
      `import { writeFileSync } from "node:fs";\nwriteFileSync(${JSON.stringify(marker)}, "boom");\nconst a = 1; const b = 2; const c = 3; const d = 4;\nconst x = a++ / b; test.skip("p"); const y = c / d;\n`,
    );
    await assert.rejects(() => collectRegisteredCases([bannedFile]), /Anti-cheat ban violation/);
    const { existsSync } = await import("node:fs");
    assert.equal(existsSync(marker), false, "lexer-bypass file must NOT execute before static audit");
  } finally {
    await rm(work, { recursive: true, force: true });
  }

  // 3. ORA-* Round 3 regressions
  const digestA = "a".repeat(64);
  // ORA-RUN-REPLAY
  assert.doesNotThrow(() =>
    assertOracle("ORA-RUN-REPLAY", {
      frames: [
        { seq: 1, kind: "start" },
        { seq: 2, kind: "end" },
        { seq: 3, kind: "restart" },
        { seq: 4, kind: "tick", mode: "play" },
      ],
    }),
  );
  assert.throws(
    () =>
      assertOracle("ORA-RUN-REPLAY", {
        frames: [{ seq: 1, kind: "start" }, { seq: 2, kind: "end" }, { seq: 3, kind: "input" }],
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-RUN-REPLAY", {
        frames: [{ seq: 1, kind: "start" }, { seq: 2, kind: "end" }, { seq: 3, kind: "pause" }],
      }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-RUN-REPLAY", { corruptedStep: 5, haltedAtStep: 5, haltedMessage: "State diverged at update 5-1" }),
    OracleAssertionError,
  );

  // ORA-AVATAR-CHAT
  assert.doesNotThrow(() => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: "only=true option=1" }));
  let deeplyEncoded = "&#x3c;script&#x3e;";
  for (let i = 0; i < 18; i++) deeplyEncoded = deeplyEncoded.replace(/&/g, "&amp;");
  for (const xss of [
    deeplyEncoded,
    "&lt;script&gt;alert(1)&lt;&sol;script&gt;",
    "java\u200bscript:alert(1)",
    "data:application/xhtml+xml,<html/>",
    "<video onerror=alert(1)>",
    "<audio src=x onplay=alert(1)>",
    "<object data=x>",
    "<embed src=x>",
    "a&plus;b&#x3c;svg/onload=1&#x3e;",
  ]) {
    assert.throws(
      () => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: xss }),
      OracleAssertionError,
      `Expected XSS rejected: ${JSON.stringify(xss)}`,
    );
  }

  // ORA-RANK-TRUST
  let deepPool = "super-backroom-pool";
  for (let i = 0; i < 18; i++) deepPool = encodeURIComponent(deepPool).replace(/-/g, "%2d");
  for (const poolId of [
    "super backroom pool",
    "super\u200b-backroom-pool",
    "super\uff0dbackroom\uff0dpool",
    "super-backroom-pool;v=1",
    "super%252525252dbackroom%252525252dpool",
    deepPool,
  ]) {
    assert.throws(
      () => assertOracle("ORA-RANK-TRUST", { appId: poolId, rows: [{ score: 1, trust: "audited", nextTickAssisted: false }] }),
      OracleAssertionError,
      `Expected pool bypass rejected: ${JSON.stringify(poolId)}`,
    );
  }
  assert.throws(
    () => assertOracle("ORA-RANK-TRUST", { rows: [{ score: 10, trust: "offline", nextTickAssisted: false, title: "*" }] }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-RANK-TRUST", { rows: [{ score: 10, trust: "offline", nextTickAssisted: false, title: " ** " }] }),
    OracleAssertionError,
  );

  // ORA-GIT-CI
  assert.throws(() => assertOracle("ORA-GIT-CI", { docProofs: [{ id: "item-1" }] }), OracleAssertionError);
  assert.throws(
    () => assertOracle("ORA-GIT-CI", { docProofs: [{ id: "1", checked: "false", proof: "abc" }] }),
    OracleAssertionError,
  );
  assert.throws(() => assertOracle("ORA-GIT-CI", { docProofs: [{ id: "1", ok: "false" }] }), OracleAssertionError);
  assert.doesNotThrow(() => assertOracle("ORA-GIT-CI", { docProofs: [{ id: "1", ok: true }] }));
  assert.doesNotThrow(() => assertOracle("ORA-GIT-CI", { docProofs: [{ id: "1", proof: "abc1234" }] }));

  // ORA-BACKROOM-PROPS
  assert.throws(
    () => assertOracle("ORA-BACKROOM-PROPS", { poolBalls: [{}, ...Array(15).fill(null)] }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-BACKROOM-PROPS", { poolBalls: [{ foo: "bar" }, ...Array(15).fill(null)] }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BACKROOM-PROPS", {
        flipTablePressed: true,
        flipped: true,
        chessFenBefore: "8/8/8/8/8/8/8/8 w - - 0 1",
        chessFenAfter: "8/8/8/8/8/8/8/8 w - - 0 1",
      }),
    OracleAssertionError,
  );

  // ORA-BAO-STREAM
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        status: 206,
        acceptRanges: "bytes",
        contentRange: "bytes 0-100/*",
        totalBytes: 200,
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        outOfRange: true,
        status: 416,
        acceptRanges: "bytes",
        contentRange: "bytes */010",
        totalBytes: 10,
      }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-BAO-STREAM", { tampered: true, accepted: false, rejected: true, baoVerified: "false" }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-BAO-STREAM", { contentId: { toString: () => `content/raw-blake3-256.${digestA}` } }),
    OracleAssertionError,
  );

  // ORA-WORLD-AUTH
  assert.throws(
    () => assertOracle("ORA-WORLD-AUTH", { roomOccupants: -1, clientStates: [{ rev: 1 }, { rev: 1 }] }),
    OracleAssertionError,
  );

  // ORA-GRAPH-QUERY
  assert.throws(
    () => assertOracle("ORA-GRAPH-QUERY", { concatenatedPages: "abc", fullScan: "abc" }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-GRAPH-QUERY", { actualRows: [new Date(1)], refEvalRows: [{}] }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-GRAPH-QUERY", { actualRows: [new Date(1)], refEvalRows: [new Date(2)] }),
    OracleAssertionError,
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-GRAPH-QUERY", { actualRows: [new Date(1)], refEvalRows: [new Date(1)] }),
  );

  // ORA-FLOORPLAN-TOPO
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: "" }), OracleAssertionError);
  assert.throws(() => assertOracle("ORA-FLOORPLAN-TOPO", { arrivalText: null }), OracleAssertionError);

  // ORA-ACCESS-ACL
  assert.throws(() => assertOracle("ORA-ACCESS-ACL", { authorized: false }), OracleAssertionError);
  assert.doesNotThrow(() => assertOracle("ORA-ACCESS-ACL", { authorized: false, admitted: false }));
  assert.doesNotThrow(() => assertOracle("ORA-ACCESS-ACL", { authorized: false, status: 403 }));

  // 4. run.mjs & env.mjs Round 3 regressions
  for (const badArgs of [
    ["--verify-coverage", "--json", "   "],
    ["--verify-coverage", "--json=   "],
    ["--verify-coverage", "--json", ""],
  ]) {
    await assert.rejects(() => execFileAsync(process.execPath, [RUNNER_PATH, ...badArgs]), (e) => e.code === 2);
  }
  assert.throws(
    () => resolveConfig({ env: { SUPER_E2E_BOOT: "false", SUPER_E2E_TARGET: "miniflare" } }),
    /Conflicting config/,
  );
  assert.throws(
    () => resolveConfig({ env: { SUPER_E2E_BOOT: "0", SUPER_E2E_TARGET: "miniflare" } }),
    /Conflicting config/,
  );
  assert.throws(
    () => resolveConfig({ env: { SUPER_E2E_TARGET: "live", SUPER_E2E_BASE_URL: "http://127.0.0.1:8787" } }),
    /Conflicting config/,
  );
  assert.equal(resolveConfig({ env: { ID_BINARY: "/tmp/id" } }).idBinEnv, "/tmp/id");
});

test("Round 4 lexer, ban auditor, ORA-*, and env.mjs regressions", async () => {
  // 1. Lexer & ban auditor Round 4 bypasses
  const r4Bypasses = [
    "const x = `${ { a: 1 } / 2, test.skip('p'), 4 / 2 }`;",
    `const f = function() { return 1; } / 2; test.skip("p"); const y = 4 / 2;`,
    `const c = class {} / 2; test.skip("p"); const y = 4 / 2;`,
    `const f = async function() { return 1; } / 2; test.skip("p"); const y = 4 / 2;`,
    `const f = () => function() { return 1; } / 2; test.skip("p"); const y = 4 / 2;`,
    `const opts = { "\\x73kip": true };`,
    `const opts = { "\\u0073kip": true };`,
    `const opts = { "\\u{73}kip": true };`,
    `try { f(); } catch (e) { void(e); }`,
    `try { f(); } catch { void(0); }`,
    `try { f(); } catch (e) { (e); }`,
    `try { f(); } catch { (0); }`,
    `try { f(); } catch { "ignored"; }`,
    `try { f(); } catch { return void 0; }`,
    `try { f(); } catch { return undefined; }`,
    `try { f(); } catch { return null; }`,
    `const st = res.status; assert(Math.floor(st / 100) !== 5);`,
    `const st = res.status; assert(![500, 503].includes(st));`,
    `const st = res.status; assert((st) < 500);`,
    `const st = res.status; assert((0, st) < 500);`,
    `const st = res.status; assert(Number(st) < 500);`,
    `assert(res.status < 601);`,
    `assert(res.status < 999);`,
    `assert(res.status <= 601);`,
    `assert(601 > res.status);`,
    `assert(999 >= res.status);`,
    `assert((res.status) < 500);`,
    `assert(500 > (res.status));`,
    `assert((0, res.status) < 500);`,
    `assert(Number(res.status) < 500);`,
    `const { getBuiltinModule } = process;`,
    `const { getBuiltinModule: g } = process;`,
    `const { process: p } = globalThis; p.getBuiltinModule("node:http");`,
    `const { process: { getBuiltinModule: g } } = globalThis;`,
    `const g = globalThis; g.fetch = async () => new Response("ok");`,
    `const g = globalThis; g["process"]["getBuiltinModule"]("node:http");`,
    `const r = Reflect; r.get(test, "skip");`,
    `Reflect.get(globalThis, "process").getBuiltinModule("node:http");`,
  ];
  for (const snippet of r4Bypasses) {
    assert.ok(
      auditTestSourceForBans(snippet, "tier1/r4.test.mjs").length >= 1,
      `Round 4 ban auditor missed bypass: ${snippet}`,
    );
  }

  // Zero false positives on Round 4 clean snippets
  const r4Clean = [
    `const opts = { "\\x73kip": false };`,
    `const opts = { "\\u0073kip": false, "\\u{74}odo": null };`,
    `try { f(); } catch { return false; }`,
    `try { f(); } catch { return true; }`,
    `try { f(); } catch { return "error"; }`,
    `try { f(); } catch (e) { return voidHelper(e); }`,
    `assert(fn(500) > res.status);`,
    `assert(limit(500) > res.status);`,
    `assert(query.skip + 1 > 0);`,
    `const okUrl = "https://example.com";`,
    `assert.notEqual(res.status, 5000);`,
    `function decl() { return 1; }\nconst re = /test\\.skip/; assert.ok(re.test("a"));`,
    `const r = res; assert.equal(r.get("x"), "1");`,
  ];
  for (const snippet of r4Clean) {
    assert.deepEqual(
      auditTestSourceForBans(snippet, "tier1/r4-clean.test.mjs"),
      [],
      `Round 4 false positive on clean snippet: ${snippet}`,
    );
  }

  // Side-effect probe via collectRegisteredCases for all 4 lexer bypasses
  const work = await mkdtemp(join(tmpdir(), "super-e2e-r4-"));
  try {
    const lexerFiles = [
      ["tmpl.test.mjs", "const x = `${ { a: 1 } / 2, test.skip('p'), 4 / 2 }`;\n"],
      ["fn.test.mjs", `const f = function() { return 1; } / 2; test.skip("p"); const y = 4 / 2;\n`],
      ["cls.test.mjs", `const c = class {} / 2; test.skip("p"); const y = 4 / 2;\n`],
      ["afn.test.mjs", `const f = async function() { return 1; } / 2; test.skip("p"); const y = 4 / 2;\n`],
    ];
    const { existsSync } = await import("node:fs");
    for (const [name, body] of lexerFiles) {
      const marker = join(work, `marker-${name}.txt`);
      const file = join(work, name);
      await writeFile(file, `import { writeFileSync } from "node:fs";\nwriteFileSync(${JSON.stringify(marker)}, "boom");\n${body}`);
      await assert.rejects(() => collectRegisteredCases([file]), /Anti-cheat ban violation/, `collectRegisteredCases missed ${name}`);
      assert.equal(existsSync(marker), false, `${name} must NOT execute before static audit`);
    }
  } finally {
    await rm(work, { recursive: true, force: true });
  }

  // 2. ORA-* Round 4 regressions
  const digestA = "a".repeat(64);
  // ORA-RUN-REPLAY
  assert.throws(
    () =>
      assertOracle("ORA-RUN-REPLAY", {
        frames: [{ seq: 1, kind: "start" }, { seq: 2, kind: "end" }, { seq: 3, kind: "resume" }],
      }),
    OracleAssertionError,
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-RUN-REPLAY", {
      frames: [
        { seq: 1, kind: "start" },
        { seq: 2, kind: "end" },
        { seq: 3, kind: "start" },
        { seq: 4, kind: "tick", mode: "play" },
      ],
    }),
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-RUN-REPLAY", { corruptedStep: 5, haltedAtStep: 5, haltedMessage: "State diverged at update 5." }),
  );
  assert.throws(
    () => assertOracle("ORA-RUN-REPLAY", { corruptedStep: 5, haltedAtStep: 5, haltedMessage: "State diverged at update 5-1" }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-RUN-REPLAY", { corruptedStep: 5, haltedAtStep: 5, haltedMessage: "State diverged at update 5x" }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-RUN-REPLAY", { corruptedStep: 5, haltedAtStep: 5, haltedMessage: "State diverged at update 5.9" }),
    OracleAssertionError,
  );

  // ORA-AVATAR-CHAT
  assert.doesNotThrow(() => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: "only=true option=1" }));
  for (const xss of [
    "x onstart=alert(1)",
    "x&nbsp;onstart&equals;alert(1)",
    "x\u00a0onstart=alert(1)",
    "x on\u200bstart=alert(1)",
    "x\u200bonstart=alert(1)",
  ]) {
    assert.throws(
      () => assertOracle("ORA-AVATAR-CHAT", { sanitizedText: xss }),
      OracleAssertionError,
      `Expected XSS rejected: ${JSON.stringify(xss)}`,
    );
  }

  // ORA-RANK-TRUST
  for (const poolId of [
    "super\u00adbackroom\u00adpool",
    "super\u2013backroom\u2014pool",
    "super\u2212backroom\ufe63pool",
    "super-backroom-pool:latest",
    "apps/super-backroom-pool:v2?ok=1",
  ]) {
    assert.throws(
      () => assertOracle("ORA-RANK-TRUST", { appId: poolId, rows: [{ score: 1, trust: "audited", nextTickAssisted: false }] }),
      OracleAssertionError,
      `Expected pool bypass rejected: ${JSON.stringify(poolId)}`,
    );
  }
  for (const badTitle of ["\u200b*", "\u00ad*", "\ufeff * \u2060"]) {
    assert.throws(
      () => assertOracle("ORA-RANK-TRUST", { rows: [{ score: 10, trust: "offline", nextTickAssisted: false, title: badTitle }] }),
      OracleAssertionError,
      `Expected blank offline title rejected: ${JSON.stringify(badTitle)}`,
    );
  }

  // ORA-BAO-STREAM
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        expectedDigest: { toString: () => digestA },
        actualDigest: digestA,
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        expectedDigest: digestA,
        actualDigest: { toString: () => digestA },
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: "false",
        baoVerified: true,
      }),
    OracleAssertionError,
  );

  // ORA-GIT-CI
  assert.throws(
    () => assertOracle("ORA-GIT-CI", { docProofs: [{ url: "https://example.com" }] }),
    OracleAssertionError,
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-GIT-CI", { docProofs: [{ url: "https://example.com", ok: true }] }),
  );
  assert.doesNotThrow(() =>
    assertOracle("ORA-GIT-CI", { docProofs: [{ url: "https://example.com", proof: "run-123" }] }),
  );

  // 3. env.mjs Round 4 target/boot conflict checks
  for (const boot of ["miniflare", "1", "true"]) {
    assert.throws(
      () => resolveConfig({ env: { SUPER_E2E_TARGET: "live", SUPER_E2E_BOOT: boot } }),
      /Conflicting config/,
    );
    assert.throws(
      () => resolveConfig({ env: { SUPER_E2E_TARGET: "local", SUPER_E2E_BOOT: boot } }),
      /Conflicting config/,
    );
  }
  assert.equal(resolveConfig({ env: { SUPER_E2E_BOOT: "miniflare" } }).target, "miniflare");
  assert.equal(resolveConfig({ env: { SUPER_E2E_TARGET: "miniflare" } }).bootMiniflare, true);
  assert.equal(
    resolveConfig({ env: { SUPER_E2E_TARGET: "local", SUPER_E2E_BASE_URL: "http://127.0.0.1:8787" } }).target,
    "local",
  );
});

test("Round 5 call-expression guard, oracle spoofing, vacuous status, and indirect bypass regressions", () => {
  // 1. Clean snippets (must have ZERO false positives)
  const r5Clean = [
    `assert(getCount(res.status) < 500);`,
    `assert(fn(0, res.status) < 500);`,
    `assert(bucket(res.status) <= 500);`,
    `assert(myFn(res.status) !== 500);`,
    `const st = res.status; assert(foo.bar(st) < 999);`,
    `const { get } = myMap; get("k");`,
    `const get = res.headers.get; get("x");`,
    `assert(res.status < 400n);`,
  ];
  for (const snippet of r5Clean) {
    assert.deepEqual(
      auditTestSourceForBans(snippet, "tier1/r5-clean.test.mjs"),
      [],
      `Round 5 false positive on clean snippet: ${snippet}`,
    );
  }

  // 2. Bypasses (must ALL be caught)
  const r5Bypasses = [
    `assert((res.status) < 500);`,
    `return (res.status) < 500;`,
    `assert(Number(res.status) < 500);`,
    `assert((0, res.status) < 500);`,
    `assert(BigInt(res.status) < 500);`,
    `const { status: st } = res; assert(st < 500);`,
    `const { status } = res; assert(status < 500);`,
    `const a = 1, { status: st } = res; assert(st < 500);`,
    `assert(Math.floor(res.status / (100)) !== 5);`,
    `assert(res.status < 500n);`,
    `assert(500n > res.status);`,
    `assert(res.status <= 500n);`,
    `const { Reflect: R } = globalThis; R.get(test, "skip");`,
    `const { Object: O } = globalThis; O.defineProperty(globalThis, "fetch", {});`,
    `const { get } = Reflect; get(test, "skip");`,
    `const get = Reflect.get; get(test, "skip");`,
    `const a = 1, g = globalThis; g.fetch = () => {};`,
    `const p = globalThis.process, { getBuiltinModule } = p;`,
    `const g1 = globalThis; const g2 = g1; const g3 = g2; const g4 = g3; const g5 = g4; const g6 = g5; g6.fetch = () => {};`,
    `const g = globalThis; const { Reflect: R } = g; const { get } = R; get(test, "skip");`,
  ];
  for (const snippet of r5Bypasses) {
    assert.ok(
      auditTestSourceForBans(snippet, "tier1/r5.test.mjs").length >= 1,
      `Round 5 ban auditor missed bypass: ${snippet}`,
    );
  }

  // 3. ORA-* String() / truthy-boolean / soft-hyphen spoofing regressions
  const digestA = "a".repeat(64);

  // ORA-BAO-STREAM
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        outOfRange: "false",
        status: 416,
        acceptRanges: "bytes",
        contentRange: "bytes */10",
        totalBytes: 10,
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        status: 206,
        acceptRanges: { toString: () => "bytes" },
        contentRange: "bytes 0-9/10",
        totalBytes: 10,
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        status: 206,
        acceptRanges: "bytes",
        contentRange: { toString: () => "bytes 0-9/10" },
        totalBytes: 10,
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        outOfRange: true,
        status: 416,
        acceptRanges: { toString: () => "bytes" },
        contentRange: "bytes */10",
        totalBytes: 10,
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-BAO-STREAM", {
        rangeRequested: true,
        outOfRange: true,
        status: 416,
        acceptRanges: "bytes",
        contentRange: { toString: () => "bytes */10" },
        totalBytes: 10,
      }),
    OracleAssertionError,
  );

  // ORA-OFFLINE-SYNC
  assert.throws(
    () => assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: "\u200b*" }),
    OracleAssertionError,
  );
  assert.throws(
    () => assertOracle("ORA-OFFLINE-SYNC", { offlinePlayBadge: { toString: () => "Game *" } }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-OFFLINE-SYNC", {
        offlineTubeAttempt: true,
        tubeBanner: { toString: () => "Maintenance Mode" },
        teleported: false,
      }),
    OracleAssertionError,
  );

  // ORA-RUN-REPLAY
  assert.throws(
    () =>
      assertOracle("ORA-RUN-REPLAY", {
        header: {
          runId: "r1",
          appId: "demo",
          seed: 1,
          settings: {},
          buildSha256: { toString: () => digestA },
        },
      }),
    OracleAssertionError,
  );

  // ORA-RANK-TRUST
  assert.throws(
    () =>
      assertOracle("ORA-RANK-TRUST", {
        rows: [
          {
            score: 10,
            trust: "offline",
            nextTickAssisted: false,
            title: "Cached Game",
            badge: { toString: () => "*" },
          },
        ],
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-RANK-TRUST", {
        appId: "s\u00aduper-backroom-pool",
        rows: [{ score: 1, trust: "audited", nextTickAssisted: false }],
      }),
    OracleAssertionError,
  );

  // ORA-WAREHOUSE-TUBE
  assert.throws(
    () => assertOracle("ORA-WAREHOUSE-TUBE", { irisLabel: { toString: () => "1. 2." } }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-WAREHOUSE-TUBE", {
        negativeOrMissingCoord: true,
        responseText: { toString: () => "Not found" },
      }),
    OracleAssertionError,
  );
  assert.throws(
    () =>
      assertOracle("ORA-WAREHOUSE-TUBE", {
        repeatGreatDistance: true,
        greatDistanceWarnCount: 1,
        responseText: { toString: () => "alrighty" },
      }),
    OracleAssertionError,
  );

  // ORA-FLOORPLAN-TOPO
  assert.throws(
    () => assertOracle("ORA-FLOORPLAN-TOPO", { irisLabels: [{ toString: () => "0. 0." }] }),
    OracleAssertionError,
  );
});

