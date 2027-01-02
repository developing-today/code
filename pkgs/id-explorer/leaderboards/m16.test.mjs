import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import {
  Catalog,
  computePlayDelta,
  playHoursFromMs,
  playMinutesFromMs,
} from "../src/catalog.mjs";
import {
  aspectScaleBoardId,
  buildGlobalProjection,
  difficultyBoardId,
  normalizeGlobalScore,
  parseBoardDimensions,
} from "../src/board-specs.mjs";
import { projectGlobalBoardEntries } from "../src/league.mjs";
import { startPlayerPresence } from "../community/presence.mjs";
import {
  buildReciprocalLinks,
  parseReplayLibraryParams,
} from "../player/replays/params.mjs";
import {
  buildLeaderboardLinks,
  filterLeaderboardApps,
  formatUsageSummary,
  groupBoardsByDimension,
  parseLeaderboardRoute,
  renderHistory,
} from "./leaderboards.mjs";
import { catalogDb } from "../test/catalog-db.mjs";

const personalId = "u-" + "1".repeat(64);
const alice = { id: personalId, admin: false };
const guest = { id: "u-" + "0".repeat(64), admin: false, guest: true };
const seeds = [{ id: "pacifism", name: "Pacifism", namespace: "id", shards: 1 }];

test("M16 Task 1: catalog exposes playMs/playMinutes, invalidates cache at 1m boundary, tracks guest_play_ms, and clamps throttled deltas", (t) => {
  // Oracle: playMinutesFromMs floors to whole minutes; computePlayDelta returns 0
  // past TTL without grace and clamps to TTL within grace when allowGrace=true.
  assert.equal(playMinutesFromMs(0), 0);
  assert.equal(playMinutesFromMs(59_999), 0);
  assert.equal(playMinutesFromMs(60_000), 1);
  assert.equal(playMinutesFromMs(179_999), 2);
  assert.equal(playHoursFromMs(60_000), 0);
  assert.equal(playHoursFromMs(180_000), 0.1);

  assert.equal(computePlayDelta(1000, 121_000, { ttl: 90_000, graceTtl: 300_000, allowGrace: false }), 0);
  assert.equal(computePlayDelta(1000, 121_000, { ttl: 90_000, graceTtl: 300_000, allowGrace: true }), 90_000);
  assert.equal(computePlayDelta(1000, 400_000, { ttl: 90_000, graceTtl: 300_000, allowGrace: true }), 0);

  const db = catalogDb();
  t.after(db.close);
  const catalog = new Catalog(db.sql, seeds);
  const t0 = 1_700_000_000_000;

  // Signed-in opening ping + 30s + 30s -> crosses 1 minute boundary (60_000 ms).
  db.transactionSync(() =>
    catalog.write(alice, { op: "ping", id: "pacifism", shard: 1, owner: alice.id, lease: { session: "sess-m16", started: t0, revision: 1 } }, t0),
  );
  db.transactionSync(() =>
    catalog.write(alice, { op: "ping", id: "pacifism", shard: 1, owner: alice.id, lease: { session: "sess-m16", started: t0, revision: 2 } }, t0 + 30_000),
  );
  const mid = JSON.parse(catalog.responseBody(guest, 1024, t0 + 30_000)).listings[0];
  assert.equal(mid.playMs, 0);
  assert.equal(mid.playMinutes, 0);
  assert.equal(mid.playHours, 0);
  assert.equal(catalog.getUserUsage(alice.id).usageMs, 30_000);

  db.transactionSync(() =>
    catalog.write(alice, { op: "ping", id: "pacifism", shard: 1, owner: alice.id, lease: { session: "sess-m16", started: t0, revision: 3 } }, t0 + 60_000),
  );
  const oneMin = JSON.parse(catalog.responseBody(guest, 1024, t0 + 60_000)).listings[0];
  assert.equal(oneMin.playMs, 60_000);
  assert.equal(oneMin.playMinutes, 1);
  assert.equal(oneMin.playHours, 0);

  // Throttled background interval (120s gap) retains capped 90s delta instead of 0.
  db.transactionSync(() =>
    catalog.write(alice, { op: "ping", id: "pacifism", shard: 1, owner: alice.id, throttled: true, lease: { session: "sess-m16", started: t0, revision: 4 } }, t0 + 180_000),
  );
  const afterGrace = JSON.parse(catalog.responseBody(guest, 1024, t0 + 180_000)).listings[0];
  assert.equal(afterGrace.playMs, 120_000);
  assert.equal(afterGrace.playMinutes, 2);
  assert.equal(catalog.getUserUsage(alice.id).usageMs, 150_000);

  // Guest session duration accumulates into guest_play_ms (clamped at 90s TTL).
  const g1 = db.transactionSync(() => catalog.open("pacifism", { guestPlayMs: 500_000 }));
  assert.equal(g1.guestPlayMs, 90_000);
  const g2 = db.transactionSync(() => catalog.recordGuestPlay("pacifism", 30_000));
  assert.equal(g2.guestPlayMs, 30_000);
  const withGuest = JSON.parse(catalog.responseBody(guest, 1024, t0 + 180_000)).listings[0];
  assert.equal(withGuest.playMs, 240_000);
  assert.equal(withGuest.playMinutes, 4);
  assert.equal(withGuest.playHours, 0.1);
  const rawUsage = db.sql.exec("SELECT play_ms, guest_play_ms FROM app_usage WHERE id = 'pacifism'").toArray()[0];
  assert.equal(rawUsage.play_ms + rawUsage.guest_play_ms, 270_000);
});

test("M16 Task 1: presence visibilitychange/pagehide flush uses sendBeacon fallback and removes listeners on stop", async () => {
  const docListeners = new Map();
  const winListeners = new Map();
  const beacons = [];
  const fetches = [];
  let clock = 10_000;

  const doc = {
    visibilityState: "visible",
    referrer: "",
    body: { hasAttribute: (name) => name === "data-launchpad" },
    addEventListener: (ev, cb) => docListeners.set(ev, cb),
    removeEventListener: (ev) => docListeners.delete(ev),
  };
  const win = {
    location: {
      href: "https://id.test/try/player/?app=pacifism",
      origin: "https://id.test",
      protocol: "https:",
      pathname: "/try/player/",
    },
    navigator: {
      userAgent: "Mozilla/5.0",
      sendBeacon: (url, body) => {
        beacons.push({ url, body });
        return true;
      },
    },
    document: doc,
    addEventListener: (ev, cb) => winListeners.set(ev, cb),
    removeEventListener: (ev) => winListeners.delete(ev),
  };
  win.parent = win;

  const handle = startPlayerPresence({
    appId: "pacifism",
    env: { window: win, document: doc, navigator: win.navigator },
    fetchImpl: async (url, init) => {
      fetches.push({ url, body: init?.body ? JSON.parse(init.body) : null });
      if (url === "/try/player/profile") return { ok: true, json: async () => ({ id: personalId }) };
      return { ok: true, json: async () => ({ id: "pacifism", applied: true }) };
    },
    setIntervalImpl: () => 1,
    clearIntervalImpl: () => {},
    now: () => clock,
    uuid: () => "sess-m16",
  });

  await handle.ready;
  assert.ok(docListeners.has("visibilitychange"));
  assert.ok(winListeners.has("pagehide"));

  // Hide tab -> sendBeacon ping flush.
  doc.visibilityState = "hidden";
  clock += 45_000;
  docListeners.get("visibilitychange")();
  assert.equal(beacons.length, 1);
  const hiddenPayload = JSON.parse(await beacons[0].body.text());
  assert.equal(hiddenPayload.op, "ping");
  assert.equal(hiddenPayload.lease.revision, 2);

  // Page hide -> sendBeacon leave + listener cleanup.
  winListeners.get("pagehide")();
  assert.equal(beacons.length, 2);
  const leavePayload = JSON.parse(await beacons[1].body.text());
  assert.equal(leavePayload.op, "leave");
  assert.equal(leavePayload.lease.revision, 3);
  assert.equal(docListeners.size, 0);
  assert.equal(winListeners.size, 0);
});

test("M16 Task 2: replays query parsing, leaderboards route parsing, reciprocal links, and usage summary", () => {
  const sha = "a".repeat(64);
  assert.deepEqual(parseReplayLibraryParams(`?app=pacifism&overlay=1&id=${sha}`), {
    appId: "pacifism",
    initialId: sha,
    overlay: true,
  });
  assert.deepEqual(parseReplayLibraryParams("?app=../../evil&overlay=0&id=bad"), {
    appId: null,
    initialId: null,
    overlay: false,
  });
  assert.deepEqual(buildReciprocalLinks("pacifism"), {
    storeUrl: "/try/store/#app=pacifism",
    leaderboardsUrl: "/try/leaderboards/#app=pacifism",
    superUrl: "/try/super/",
    allReplaysUrl: "/try/player/replays/",
  });

  assert.deepEqual(parseLeaderboardRoute("?mode=difficulty&difficulty=hard", "#app=pacifism"), {
    appId: "pacifism",
    mode: "difficulty",
    difficulty: "hard",
    aspect: "3x2",
    scale: "standard",
    boardId: "diff:hard",
  });
  assert.deepEqual(parseLeaderboardRoute("?app=pacifism&mode=aspect&aspect=16:9&scale=large"), {
    appId: "pacifism",
    mode: "aspect",
    difficulty: "normal",
    aspect: "16x9",
    scale: "large",
    boardId: "aspect:16x9:scale:large",
  });
  assert.equal(buildLeaderboardLinks("pacifism").replaysUrl, "/try/player/replays/?app=pacifism&overlay=1");
  assert.equal(buildLeaderboardLinks("pacifism").appUrl, "/try/store/#app=pacifism");

  const grouped = groupBoardsByDimension(["main", "diff:easy", "diff:hard", "aspect:16x9:scale:large", "track:1"]);
  assert.deepEqual(grouped.global, ["main"]);
  assert.equal(grouped.difficulty.length, 2);
  assert.equal(grouped.aspectScale.length, 1);
  assert.deepEqual(grouped.other, ["track:1"]);

  const filtered = filterLeaderboardApps(
    [
      { id: "pacifism", name: "Pacifism", primaryGenre: "arcade" },
      { id: "chess", name: "Chess", primaryGenre: "board" },
      { id: "hidden-game", name: "Hidden", hidden: true },
    ],
    "pac",
  );
  assert.equal(filtered.length, 1);
  assert.equal(filtered[0].id, "pacifism");

  assert.equal(formatUsageSummary({ playMs: 120_000, playMinutes: 2, playHours: 0, replays: 1, opens: 3 }), "2m played · 1 replay · 3 opens");
  assert.equal(formatUsageSummary({ playMs: 15_000, playMinutes: 0, playHours: 0 }), "<1m played");
  assert.equal(formatUsageSummary({ playMs: 7_200_000, playMinutes: 120, playHours: 2 }), "2h played");
});

test("M16 Task 3: global comparability projection across v1/easy and v42/hard plus per-difficulty and aspect/scale boards", (t) => {
  assert.equal(difficultyBoardId("Hard"), "diff:hard");
  assert.equal(aspectScaleBoardId("16:9", "large"), "aspect:16x9:scale:large");
  assert.deepEqual(parseBoardDimensions("diff:easy"), { difficulty: "easy", aspect: null, scale: null });
  assert.deepEqual(parseBoardDimensions("aspect:9x16:scale:compact"), { difficulty: null, aspect: "9x16", scale: "compact" });
  assert.equal(normalizeGlobalScore(1000, { scoreMultiplier: 2.5 }), 2500);
  assert.equal(normalizeGlobalScore(1000, null), 1000);

  const projected = buildGlobalProjection(
    [
      { playerId: "p-easy", boardId: "diff:easy", cohort: "v1", score: 1200, updatedAt: 10 },
      { playerId: "p-hard", boardId: "diff:hard", cohort: "v42", score: 900, updatedAt: 20 },
      { playerId: "p-excl", boardId: "practice", cohort: "v42", score: 99999, updatedAt: 30 },
    ],
    {
      "diff:easy": { globalComparable: true, scoreMultiplier: 1, scoringMode: "faster_on_hard" },
      "diff:hard": { globalComparable: true, scoreMultiplier: 2, scoringMode: "multiplier" },
      practice: { globalComparable: false },
    },
  );
  assert.equal(projected.length, 2);
  assert.equal(projected[0].playerId, "p-hard");
  assert.equal(projected[0].globalScore, 1800);
  assert.equal(projected[0].rawScore, 900);
  assert.equal(projected[0].rank, 1);
  assert.equal(projected[1].playerId, "p-easy");
  assert.equal(projected[1].globalScore, 1200);
  assert.equal(projected[1].rank, 2);

  // Verify projectGlobalBoardEntries end-to-end against SQLite league_board_entries.
  const raw = new DatabaseSync(":memory:");
  t.after(() => raw.close());
  raw.exec(`CREATE TABLE league_board_entries (
    id TEXT, scope TEXT, board_id TEXT, cohort TEXT, score REAL, metric TEXT,
    sort_direction TEXT, metrics_json TEXT, trust TEXT, verification_tier TEXT,
    next_tick_assisted INTEGER, adjusted INTEGER, offline INTEGER, run_id TEXT, updated_at INTEGER
  )`);
  const insert = raw.prepare(`INSERT INTO league_board_entries VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`);
  insert.run("u-a", "pacifism", "diff:easy", "v1", 1000, "score", "desc", "{}", "verified", "verified_roc", 0, 0, 0, "r1", 100);
  insert.run("u-b", "pacifism", "diff:hard", "v42", 800, "score", "desc", "{}", "verified", "verified_roc", 0, 0, 0, "r2", 200);
  insert.run("u-c", "pacifism", "aspect:16x9:scale:standard", "v42", 5000, "score", "desc", "{}", "self_reported", "self_reported", 0, 0, 0, "r3", 300);

  const query = (sql, ...args) => raw.prepare(sql).all(...args);
  const globalRows = projectGlobalBoardEntries(query, "pacifism", {
    specsByBoardId: {
      "diff:easy": { globalComparable: true, scoreMultiplier: 1 },
      "diff:hard": { globalComparable: true, scoreMultiplier: 2 },
    },
  });
  assert.equal(globalRows.length, 2, "self_reported row excluded by default");
  assert.equal(globalRows[0].playerId, "u-b");
  assert.equal(globalRows[0].globalScore, 1600);
  assert.equal(globalRows[1].playerId, "u-a");
  assert.equal(globalRows[1].globalScore, 1000);
});

test("W4 oracle: leaderboards extracts data.rows, uses /try/league/api with scope+boardId and history=1, flat tables adopt leading th row, and profiles/system labels are clean", async () => {
  const { readFileSync } = await import("node:fs");
  const { resolve, dirname } = await import("node:path");
  const { fileURLToPath } = await import("node:url");
  const { extractLeaderboardRows } = await import("./leaderboards.mjs");
  const { enhanceTable } = await import("../tables/table-enhance.mjs");
  const { allProfiles } = await import("../platforms/profiles.mjs");

  // 1. Leaderboards rows extraction & API contract
  assert.deepEqual(extractLeaderboardRows({ rows: [{ id: 1 }], entries: [{ id: 2 }] }), [{ id: 1 }]);
  assert.deepEqual(extractLeaderboardRows({ entries: [{ id: 2 }] }), [{ id: 2 }]);
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const lbSrc = readFileSync(resolve(root, "leaderboards/leaderboards.mjs"), "utf8");
  assert.match(lbSrc, /\/try\/league\/api\?\$\{qs\}/);
  assert.doesNotMatch(lbSrc, /\/try\/league\/\?/);
  assert.match(lbSrc, /new URLSearchParams\(\{\s*scope:\s*selectedAppId,\s*boardId\s*\}\)/);
  assert.match(lbSrc, /new URLSearchParams\(\{\s*scope:\s*appId,\s*history:\s*"1"\s*\}\)/);

  // 2. Flat <tr> table without <thead>/<tbody> adopts leading <th> row cleanly
  const makeEl = (tag) => {
    const el = {
      tagName: tag.toUpperCase(),
      dataset: {},
      attrs: {},
      style: {},
      children: [],
      rows: [],
      cells: [],
      textContent: "",
      classList: { add() {}, toggle() {}, contains: () => false },
      setAttribute(k, v) { this.attrs[k] = String(v); },
      getAttribute(k) { return Object.hasOwn(this.attrs, k) ? this.attrs[k] : null; },
      hasAttribute(k) { return Object.hasOwn(this.attrs, k); },
      addEventListener() {},
      removeEventListener() {},
      querySelector() { return null; },
      querySelectorAll() { return []; },
      append(...nodes) {
        for (const n of nodes) {
          this.children.push(n);
          if (n.tagName === "TR") this.rows.push(n);
          if (n.tagName === "TH" || n.tagName === "TD") this.cells.push(n);
        }
      },
      prepend(n) { this.children.unshift(n); },
      remove() {},
    };
    return el;
  };
  const fakeDoc = { createElement: makeEl, getElementById: () => ({}), head: { append() {} } };
  const table = makeEl("table");
  table.ownerDocument = fakeDoc;
  table.setAttribute("data-table-caps", "sortable");
  table.setAttribute("data-default-sort", "0:desc");
  const trHead = makeEl("tr");
  const th = makeEl("th");
  th.textContent = "Score";
  trHead.append(th);
  const tr1 = makeEl("tr");
  const td1 = makeEl("td");
  td1.textContent = "10";
  tr1.append(td1);
  const tr2 = makeEl("tr");
  const td2 = makeEl("td");
  td2.textContent = "50";
  tr2.append(td2);
  table.append(trHead, tr1, tr2);
  const handle = enhanceTable(table);
  assert.ok(handle, "flat <tr> table with leading <th> row should enhance cleanly");
  assert.equal(table.dataset.tableEnhanced, "1");

  // 3. Profiles include Bevy, Native Shell, Godot, Android Launchpad, Hardware Shell, Slint
  const profileIds = new Set(allProfiles.map((p) => p.id));
  for (const requiredId of [
    "id-bevy-presenter",
    "id-native-shell",
    "godot-presenter",
    "android-launchpad",
    "id-hw-shell",
    "roc-slint",
  ]) {
    assert.ok(profileIds.has(requiredId), `profiles.mjs should include ${requiredId}`);
  }
  for (const p of allProfiles) {
    assert.doesNotMatch(p.compatibilityScope ?? "", /ID\/Roc/i, `${p.id} compatibilityScope`);
  }

  // 4. Round 7 invariant: system/index.html has zero inline <style> tags and uses ID Apps
  const sysHtml = readFileSync(resolve(root, "system/index.html"), "utf8");
  assert.doesNotMatch(sysHtml, /<style\b/i, "system/index.html must never contain inline <style> tags");
  assert.match(sysHtml, />\s*ID Apps\s*</);

  // 5. Regression: renderHistory displays period.totalEntries from /try/league/api?history=1
  const histContainer = makeEl("div");
  histContainer.ownerDocument = fakeDoc;
  histContainer.replaceChildren = function (...nodes) { this.children = [...nodes]; };
  renderHistory(histContainer, [
    {
      period: "2027-W01",
      totalEntries: 7,
      totalPlayers: 4,
      rows: [{ rank: 1, alias: "Ada", score: 4200, rankDelta: 2 }],
    },
  ]);
  const card = histContainer.children[0];
  const head = card.children[0];
  const trendSpan = head.children[1];
  assert.equal(trendSpan.textContent, "7 runs");
});

