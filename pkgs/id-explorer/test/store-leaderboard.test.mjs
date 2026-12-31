import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  createFakeDom,
  loadBundledStoreModule,
  seedDomFromHtmlBody,
} from "./r5-e2e/harness.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const EXPLORER_DIR = resolve(__dirname, "..");

function readExplorer(relPath) {
  return readFileSync(resolve(EXPLORER_DIR, relPath), "utf8");
}

async function waitFor(predicate, { tries = 40, delayMs = 15 } = {}) {
  for (let i = 0; i < tries; i++) {
    if (predicate()) return true;
    await new Promise((r) => setTimeout(r, delayMs));
  }
  return Boolean(predicate());
}

async function bootStorePage({ appId, listing, onLeagueRequest, cacheTag }) {
  const dom = createFakeDom({
    href: `https://id.test/try/store/?id=${encodeURIComponent(appId)}`,
    fetchImpl: async (url, init = {}) => {
      const urlStr = String(url);
      if (urlStr.includes("/try/store/api") || urlStr.includes("./api")) {
        return new Response(
          JSON.stringify({
            actor: { id: "u-" + "1".repeat(64), guest: false, name: "Tester" },
            aliases: {},
            following: [],
            library: [],
            namespaces: [],
            listings: [listing],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (urlStr.includes("/try/league/api")) {
        return onLeagueRequest(urlStr, init);
      }
      return new Response("{}", { status: 200, headers: { "content-type": "application/json" } });
    },
  });
  seedDomFromHtmlBody(dom.document, readExplorer("store/index.html"));
  const mod = await loadBundledStoreModule(cacheTag);
  return { dom, mod };
}

test("Oracle (Finding #10): formatLeaderboardDetails renders splitsMs alongside W-L-D, KDA, Elo, laps, bestLapMs, level, and completionPct", async () => {
  let leagueLoaded = false;
  const { dom, mod } = await bootStorePage({
    appId: "maze-race",
    listing: {
      id: "maze-race",
      namespace: "id",
      name: "maze-race",
      title: "Maze Race",
      category: "game",
      kind: "app",
      version: "1.0.0",
    },
    onLeagueRequest: () => {
      leagueLoaded = true;
      return new Response(JSON.stringify({ rows: [], selfReportedRows: [], defaultIncludeSelfReported: false }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    },
    cacheTag: "store-lb-format-details",
  });

  try {
    assert.ok(await waitFor(() => leagueLoaded), "Expected store boot to complete before assertions");
    await new Promise((r) => setTimeout(r, 25));
    assert.equal(typeof mod.formatLeaderboardDetails, "function");

    const fullDetails = mod.formatLeaderboardDetails(
      {
        matchStats: { wins: 4, losses: 1, draws: 2, kills: 10, deaths: 2, assists: 6, elo: 1425.4 },
        metrics: {
          laps: 3,
          bestLapMs: 41250,
          splitsMs: [13500, 14100, 13650],
          level: 7,
          completionPct: 92.5,
        },
      },
      { boardId: "main", metric: "score" },
    );

    assert.match(fullDetails, /4W-1L-2D/);
    assert.match(fullDetails, /10\/2\/6 · KDA 8\.00/);
    assert.match(fullDetails, /Elo 1425/);
    assert.match(fullDetails, /Laps 3/);
    assert.match(fullDetails, /Best 41\.250s/);
    assert.match(fullDetails, /Splits 13\.500s \/ 14\.100s \/ 13\.650s/);
    assert.match(fullDetails, /Lv 7/);
    assert.match(fullDetails, /92\.5%/);

    // Secondary Elo is suppressed when board primary metric is already elo;
    // non-finite / non-positive split entries are filtered out cleanly.
    const eloBoardDetails = mod.formatLeaderboardDetails(
      {
        matchStats: { elo: 1510, splitsMs: undefined },
        metrics: { splitsMs: [61250, 0, -50, Number.NaN, "bad", 12300] },
      },
      { boardId: "match:elo", metric: "elo" },
    );
    assert.ok(!eloBoardDetails.includes("Elo 1510"), "Should omit redundant secondary Elo on an elo board");
    assert.equal(eloBoardDetails, "Splits 1:01.250 / 12.300s");

    // Empty or all-invalid splitsMs produces no Splits token.
    const emptySplits = mod.formatLeaderboardDetails({ metrics: { splitsMs: [0, -10, Number.NaN] } }, { metric: "score" });
    assert.equal(emptySplits, "");
  } finally {
    dom.restore();
  }
});

test("Oracle (Finding #11): renderLeaderboardSection auto-unhides segregated selfReportedRows when defaultIncludeSelfReported=true and honors manual opt-out with includeSelfReported=0", async () => {
  const seenUrls = [];
  const scope = "nes/sha256-ffffffffffffffffffffffffffffffff";
  const selfRow = {
    playerId: "u-" + "7".repeat(64),
    displayName: "HomebrewRunner",
    score: 41250,
    trust: "self_reported",
    verificationTier: "self_reported",
    metrics: {
      laps: 3,
      bestLapMs: 13200,
      splitsMs: [13200, 14050, 14000],
    },
  };

  const { dom } = await bootStorePage({
    appId: scope,
    listing: {
      id: scope,
      namespace: "id",
      name: "unconfigured-rom",
      title: "Unconfigured Homebrew ROM",
      category: "game",
      kind: "cartridge",
      systemId: "nes",
      version: "1.0.0",
    },
    onLeagueRequest: (urlStr) => {
      seenUrls.push(urlStr);
      const u = new URL(urlStr, "https://id.test");
      const incParam = u.searchParams.get("includeSelfReported");
      const includeSelf = incParam === "0" ? false : true;
      return new Response(
        JSON.stringify({
          format: "id.leaderboard/v1",
          scope,
          boardId: "main",
          boardSpec: { boardId: "main", label: "Time Trial", category: "time_trial", metric: "timeMs", direction: "asc" },
          boards: [{ boardId: "main", label: "Time Trial", category: "time_trial", metric: "timeMs", direction: "asc" }],
          defaultIncludeSelfReported: true,
          selfReportedAvailable: true,
          rows: [],
          selfReportedRows: includeSelf ? [selfRow] : [],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    },
    cacheTag: "store-lb-auto-unhide",
  });

  try {
    assert.ok(await waitFor(() => seenUrls.length >= 1), "Expected initial GET /try/league/api");
    await new Promise((r) => setTimeout(r, 25));

    const firstUrl = new URL(seenUrls[0], "https://id.test");
    assert.equal(firstUrl.searchParams.get("trust"), "verified_tier");
    assert.equal(firstUrl.searchParams.get("includeSelfReported"), null);

    const detail = dom.document.getElementById("detail");
    const toggle = detail.querySelector(".lb-self-reported-toggle");
    assert.ok(toggle, "Self-reported toggle checkbox must exist");
    assert.equal(toggle.checked, true, "defaultIncludeSelfReported=true must auto-check the toggle");

    assert.ok(
      detail.textContent.includes("Self-reported fallback (no RAM-watch / native scorer)"),
      "Expected informative fallback badge when defaultIncludeSelfReported=true",
    );

    const selfSection = detail.querySelector(".lb-self-reported-section");
    assert.ok(selfSection, "Segregated self-reported section must render on auto-unhide");
    assert.ok(selfSection.textContent.includes("HomebrewRunner"), "Self-reported row must appear in segregated bucket");
    assert.ok(selfSection.textContent.includes("Splits 13.200s / 14.050s / 14.000s"), "Self-reported row must render splitsMs");
    assert.ok(selfSection.textContent.includes("Self-reported"), "Self-reported row must carry Self-reported tier badge");

    // Verified table must NOT exist because rows[] is empty (never mixed with self-reported).
    const allTables = detail.querySelectorAll(".lb-table");
    assert.equal(allTables.length, 1, "Only the segregated self-reported table should render when verified rows[] is empty");
    assert.ok(selfSection.querySelector(".lb-table"), "The single table must live inside .lb-self-reported-section");

    // Manual opt-out: unchecking toggle must send includeSelfReported=0 and keep fallback hidden.
    toggle.checked = false;
    toggle.onchange?.({ target: toggle });
    assert.ok(await waitFor(() => seenUrls.length >= 2), "Expected reload on manual opt-out");
    await new Promise((r) => setTimeout(r, 25));

    const optOutUrl = new URL(seenUrls[1], "https://id.test");
    assert.equal(optOutUrl.searchParams.get("includeSelfReported"), "0", "Manual opt-out must send includeSelfReported=0");
    assert.equal(toggle.checked, false, "Toggle must remain unchecked after manual opt-out");
    assert.equal(detail.querySelector(".lb-self-reported-section"), null, "Segregated self-reported section must hide on opt-out");
    assert.ok(!detail.textContent.includes("HomebrewRunner"), "Self-reported row must not render after manual opt-out");
    assert.ok(!detail.textContent.includes("Self-reported fallback (no RAM-watch / native scorer)"), "Fallback badge must hide on opt-out");

    // Manual re-enable: checking toggle again sends includeSelfReported=1.
    toggle.checked = true;
    toggle.onchange?.({ target: toggle });
    assert.ok(await waitFor(() => seenUrls.length >= 3), "Expected reload on manual opt-in");
    await new Promise((r) => setTimeout(r, 25));

    const optInUrl = new URL(seenUrls[2], "https://id.test");
    assert.equal(optInUrl.searchParams.get("includeSelfReported"), "1");
    assert.ok(detail.querySelector(".lb-self-reported-section")?.textContent.includes("HomebrewRunner"));
  } finally {
    dom.restore();
  }
});

test("Oracle (Finding #11 negative): renderLeaderboardSection keeps self-reported hidden when defaultIncludeSelfReported=false", async () => {
  const seenUrls = [];
  const { dom } = await bootStorePage({
    appId: "asteroids",
    listing: {
      id: "asteroids",
      namespace: "id",
      name: "asteroids",
      title: "Asteroids",
      category: "game",
      kind: "app",
      version: "1.0.0",
    },
    onLeagueRequest: (urlStr) => {
      seenUrls.push(urlStr);
      const u = new URL(urlStr, "https://id.test");
      const incSelf = u.searchParams.get("includeSelfReported") === "1";
      return new Response(
        JSON.stringify({
          format: "id.leaderboard/v1",
          scope: "asteroids",
          boardId: "main",
          defaultIncludeSelfReported: false,
          selfReportedAvailable: true,
          rows: [],
          selfReportedRows: incSelf
            ? [{ displayName: "ManualOptInUser", score: 9001, trust: "self_reported", verificationTier: "self_reported" }]
            : [],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    },
    cacheTag: "store-lb-default-hidden",
  });

  try {
    assert.ok(await waitFor(() => seenUrls.length >= 1));
    await new Promise((r) => setTimeout(r, 25));

    const detail = dom.document.getElementById("detail");
    const toggle = detail.querySelector(".lb-self-reported-toggle");
    assert.equal(toggle.checked, false, "Toggle must remain unchecked when defaultIncludeSelfReported=false");
    assert.equal(detail.querySelector(".lb-self-reported-section"), null);
    assert.ok(!detail.textContent.includes("Self-reported fallback (no RAM-watch / native scorer)"));
    assert.ok(!detail.textContent.includes("ManualOptInUser"));

    // Explicit opt-in still works for any app.
    toggle.checked = true;
    toggle.onchange?.({ target: toggle });
    assert.ok(await waitFor(() => seenUrls.length >= 2));
    await new Promise((r) => setTimeout(r, 25));
    assert.equal(new URL(seenUrls[1], "https://id.test").searchParams.get("includeSelfReported"), "1");
    assert.ok(detail.textContent.includes("ManualOptInUser"));
    assert.ok(
      !detail.textContent.includes("Self-reported fallback (no RAM-watch / native scorer)"),
      "Fallback badge must not appear on normal apps where defaultIncludeSelfReported=false",
    );
  } finally {
    dom.restore();
  }
});

test("Oracle (Finding #10): lb-submit-form wires laps, bestLapMs, splitsMs, level into submit_self_reported and opponentElo, opponentId into record_match", async () => {
  const postedPayloads = [];
  const boards = [
    { boardId: "speedrun", label: "Speedrun", category: "time_trial", metric: "timeMs", direction: "asc" },
    { boardId: "match:elo", label: "Ranked Elo", category: "match_competitive", metric: "elo", direction: "desc" },
  ];

  const { dom } = await bootStorePage({
    appId: "maze-race",
    listing: {
      id: "maze-race",
      namespace: "id",
      name: "maze-race",
      title: "Maze Race",
      category: "game",
      kind: "app",
      version: "1.0.0",
      leaderboardSupport: { boards },
    },
    onLeagueRequest: (urlStr, init) => {
      if ((init?.method || "GET").toUpperCase() === "POST") {
        postedPayloads.push(JSON.parse(String(init.body)));
        return new Response(JSON.stringify({ ok: true }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      const u = new URL(urlStr, "https://id.test");
      const boardId = u.searchParams.get("boardId") || "speedrun";
      const spec = boards.find((b) => b.boardId === boardId) || boards[0];
      return new Response(
        JSON.stringify({
          format: "id.leaderboard/v1",
          scope: "maze-race",
          boardId: spec.boardId,
          boardSpec: spec,
          boards,
          defaultIncludeSelfReported: false,
          rows: [],
          selfReportedRows: [],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    },
    cacheTag: "store-lb-submit-form",
  });

  try {
    const detail = dom.document.getElementById("detail");
    assert.ok(await waitFor(() => Boolean(detail.querySelector(".lb-submit-form"))));
    await new Promise((r) => setTimeout(r, 25));

    const form = detail.querySelector(".lb-submit-form");
    const status = detail.querySelector(".lb-submit-status");
    const getField = (name) => form.querySelector(`[name="${name}"]`);

    // All 6 newly required inputs + existing inputs must be rendered.
    for (const fieldName of [
      "score",
      "outcome",
      "kills",
      "deaths",
      "assists",
      "laps",
      "bestLapMs",
      "splitsMs",
      "opponentElo",
      "opponentId",
      "level",
    ]) {
      assert.ok(getField(fieldName), `lb-submit-form must render input[name="${fieldName}"]`);
    }

    // 1. Invalid splitsMs must fail validation client-side without issuing a POST.
    getField("score").value = "41250";
    getField("splitsMs").value = "13500, -10, nope";
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postedPayloads.length, 0, "Invalid splitsMs must not submit POST");
    assert.match(status.textContent, /split times/i);

    // 2. Valid racing + level submission sends submit_self_reported with metrics.
    getField("score").value = "41250";
    getField("kills").value = "5";
    getField("deaths").value = "1";
    getField("assists").value = "2";
    getField("laps").value = "3";
    getField("bestLapMs").value = "13200";
    getField("splitsMs").value = "13200, 14100, 13950";
    getField("level").value = "4";
    await form.onsubmit({ preventDefault() {} });

    assert.equal(postedPayloads.length, 1);
    assert.deepEqual(postedPayloads[0], {
      op: "submit_self_reported",
      boardId: "speedrun",
      score: 41250,
      metric: "timeMs",
      sortDirection: "asc",
      metrics: {
        kills: 5,
        deaths: 1,
        assists: 2,
        laps: 3,
        bestLapMs: 13200,
        splitsMs: [13200, 14100, 13950],
        level: 4,
      },
    });

    // 3. Switch to match:elo board and verify record_match carries opponentElo & opponentId.
    const boardSelect = detail.querySelector(".lb-board-select");
    boardSelect.value = "match:elo";
    boardSelect.onchange?.({ target: boardSelect });
    await new Promise((r) => setTimeout(r, 25));

    // Invalid out-of-range opponentElo must fail client-side validation.
    getField("outcome").value = "win";
    getField("opponentElo").value = "50";
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postedPayloads.length, 1, "Out-of-range opponentElo must not submit POST");
    assert.match(status.textContent, /opponent Elo/i);

    // Valid competitive match submission sends record_match with opponentElo & opponentId.
    const rivalId = "u-" + "2".repeat(64);
    getField("outcome").value = "win";
    getField("kills").value = "7";
    getField("deaths").value = "2";
    getField("assists").value = "4";
    getField("opponentElo").value = "1250";
    getField("opponentId").value = rivalId;
    await form.onsubmit({ preventDefault() {} });

    assert.equal(postedPayloads.length, 2);
    assert.deepEqual(postedPayloads[1], {
      op: "record_match",
      boardId: "match:elo",
      outcome: "win",
      kills: 7,
      deaths: 2,
      assists: 4,
      opponentElo: 1250,
      opponentId: rivalId,
    });
  } finally {
    dom.restore();
  }
});

test("Oracle (R8-M5-R4 regression): formatLeaderboardDetails ignores negative/zero/out-of-range bestLapMs, completionPct, and splitsMs", async () => {
  let leagueLoaded = false;
  const { dom, mod } = await bootStorePage({
    appId: "maze-race",
    listing: {
      id: "maze-race",
      namespace: "id",
      name: "maze-race",
      title: "Maze Race",
      category: "game",
      kind: "app",
      version: "1.0.0",
    },
    onLeagueRequest: () => {
      leagueLoaded = true;
      return new Response(JSON.stringify({ rows: [], selfReportedRows: [], defaultIncludeSelfReported: false }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    },
    cacheTag: "store-lb-format-regression",
  });

  try {
    assert.ok(await waitFor(() => leagueLoaded), "Expected store boot to complete before assertions");
    await new Promise((r) => setTimeout(r, 25));

    // Negative / zero / sub-ms / over-max bestLapMs and out-of-range completionPct must be ignored.
    assert.equal(
      mod.formatLeaderboardDetails(
        { metrics: { bestLapMs: -50, completionPct: -10, splitsMs: [1e308, 0.0001, 0, -5, Number.POSITIVE_INFINITY, null] } },
        { metric: "score" },
      ),
      "",
      "Negative bestLapMs (-50), negative completionPct (-10), and invalid splitsMs (1e308/0.0001/0/-5/Infinity/null) must be completely ignored",
    );
    assert.equal(
      mod.formatLeaderboardDetails({ metrics: { bestLapMs: 0, completionPct: 150 } }, { metric: "score" }),
      "",
      "Zero bestLapMs (0) must never render 'Best 0.000s' and completionPct=150 must be ignored",
    );
    assert.equal(
      mod.formatLeaderboardDetails({ metrics: { bestLapMs: 0.0001, completionPct: 100.1 } }, { metric: "score" }),
      "",
      "Sub-1ms bestLapMs (0.0001) and completionPct > 100 must be ignored",
    );
    assert.equal(
      mod.formatLeaderboardDetails({ metrics: { bestLapMs: 1e308, completionPct: Number.NaN } }, { metric: "score" }),
      "",
      "Overflow bestLapMs (1e308) and NaN completionPct must be ignored",
    );

    // Valid boundary values render cleanly.
    const minBoundary = mod.formatLeaderboardDetails(
      { metrics: { bestLapMs: 1, completionPct: 0, splitsMs: [1e308, 0.0001, 1, 86_400_000, 86_400_001] } },
      { metric: "score" },
    );
    assert.equal(minBoundary, "Best 0.001s · Splits 0.001s / 1440:00.000 · 0%");

    const maxBoundary = mod.formatLeaderboardDetails(
      { metrics: { bestLapMs: 86_400_000, completionPct: 100 } },
      { metric: "score" },
    );
    assert.equal(maxBoundary, "Best 1440:00.000 · 100%");

    // splitsMs formatting is capped at 64 entries.
    const seventySplits = Array.from({ length: 70 }, (_, idx) => 1000 + idx);
    const capped = mod.formatLeaderboardDetails({ metrics: { splitsMs: seventySplits } }, { metric: "score" });
    assert.ok(capped.startsWith("Splits "));
    assert.equal(capped.slice("Splits ".length).split(" / ").length, 64, "splitsMs formatting must cap at 64 splits");
  } finally {
    dom.restore();
  }
});

test("Oracle (R8-M5-R4 regression): lb-submit-form rejects 1e308/0.0001/overflow/over-64 splitsMs and out-of-range opponentElo", async () => {
  const postedPayloads = [];
  const boards = [
    { boardId: "speedrun", label: "Speedrun", category: "time_trial", metric: "timeMs", direction: "asc" },
    { boardId: "match:elo", label: "Ranked Elo", category: "match_competitive", metric: "elo", direction: "desc" },
  ];

  const { dom } = await bootStorePage({
    appId: "maze-race",
    listing: {
      id: "maze-race",
      namespace: "id",
      name: "maze-race",
      title: "Maze Race",
      category: "game",
      kind: "app",
      version: "1.0.0",
      leaderboardSupport: { boards },
    },
    onLeagueRequest: (urlStr, init) => {
      if ((init?.method || "GET").toUpperCase() === "POST") {
        postedPayloads.push(JSON.parse(String(init.body)));
        return new Response(JSON.stringify({ ok: true }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      const u = new URL(urlStr, "https://id.test");
      const boardId = u.searchParams.get("boardId") || "speedrun";
      const spec = boards.find((b) => b.boardId === boardId) || boards[0];
      return new Response(
        JSON.stringify({
          format: "id.leaderboard/v1",
          scope: "maze-race",
          boardId: spec.boardId,
          boardSpec: spec,
          boards,
          defaultIncludeSelfReported: false,
          rows: [],
          selfReportedRows: [],
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    },
    cacheTag: "store-lb-submit-regression",
  });

  try {
    const detail = dom.document.getElementById("detail");
    assert.ok(await waitFor(() => Boolean(detail.querySelector(".lb-submit-form"))));
    await new Promise((r) => setTimeout(r, 25));

    const form = detail.querySelector(".lb-submit-form");
    const status = detail.querySelector(".lb-submit-status");
    const getField = (name) => form.querySelector(`[name="${name}"]`);

    getField("score").value = "41250";

    for (const badSplits of [
      "1e308",
      "0.0001",
      "13500, 1e308",
      "13500, 0.0001",
      "0",
      "Infinity",
      "null",
      "86400001",
      Array.from({ length: 65 }, (_, i) => String(1000 + i)).join(", "),
    ]) {
      getField("splitsMs").value = badSplits;
      await form.onsubmit({ preventDefault() {} });
      assert.equal(postedPayloads.length, 0, `Invalid splitsMs (${badSplits.slice(0, 32)}) must not POST`);
      assert.match(status.textContent, /split times/i);
    }

    // Boundary valid splitsMs: 64 entries spanning [1, 86400000].
    const valid64 = Array.from({ length: 64 }, (_, i) => (i === 0 ? 1 : i === 63 ? 86_400_000 : 1000 + i));
    getField("splitsMs").value = valid64.join(", ");
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postedPayloads.length, 1, "64 valid splits in [1, 86400000] must POST");
    assert.deepEqual(postedPayloads[0].metrics.splitsMs, valid64);

    // Switch to match:elo and verify out-of-range opponentElo values are rejected.
    const boardSelect = detail.querySelector(".lb-board-select");
    boardSelect.value = "match:elo";
    boardSelect.onchange?.({ target: boardSelect });
    await new Promise((r) => setTimeout(r, 25));

    getField("outcome").value = "win";
    for (const badElo of ["99", "4001", "1e308", "-100", "Infinity"]) {
      getField("opponentElo").value = badElo;
      await form.onsubmit({ preventDefault() {} });
      assert.equal(postedPayloads.length, 1, `Out-of-range opponentElo (${badElo}) must not POST`);
      assert.match(status.textContent, /opponent Elo/i);
    }

    // Boundary valid opponentElo values (100 and 4000) succeed.
    getField("opponentElo").value = "100";
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postedPayloads.length, 2);
    assert.equal(postedPayloads[1].opponentElo, 100);

    getField("opponentElo").value = "4000";
    await form.onsubmit({ preventDefault() {} });
    assert.equal(postedPayloads.length, 3);
    assert.equal(postedPayloads[2].opponentElo, 4000);
  } finally {
    dom.restore();
  }
});

