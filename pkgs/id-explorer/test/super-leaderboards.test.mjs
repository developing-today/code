import assert from "node:assert/strict";
import test from "node:test";
import { catalogDb } from "./catalog-db.mjs";
import {
  hasSoloBoard,
  hasSuperBoard,
  maxPoints,
  superBoardRule,
  validPoints,
} from "../player/club/app-services.mjs";
import {
  POOL_EXCLUDED_IDS,
  isPoolExcluded,
  leagueResponse,
  mergeShardStandings,
} from "../src/league.mjs";
import { scoreGame } from "../src/score-verifier.mjs";
import { chart, lanternGame } from "../super/lanterns.mjs";
import { rallyGame, over as rallyOver } from "../super/rally.mjs";
import { assessScore, createRun, verifyRun } from "../super/sdk.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";

const origin = "https://id.test";
const endpoint = origin + "/try/league/api?";
const actor = i => ({ id: "u-" + i.toString(16).padStart(64, "0") });
const profile = (name, avatar = "owl") => ({ action: "profile", name, avatar });

function send(data, headers = {}) {
  const body = typeof data === "string" ? data : JSON.stringify(data);
  return {
    method: "POST",
    body,
    headers: {
      "content-type": "application/json",
      origin,
      "content-length": String(Buffer.byteLength(body)),
      ...headers,
    },
  };
}

async function read(pending, status = 200) {
  const response = await pending;
  assert.match(response.headers.get("cache-control"), /no-store/);
  assert.equal(response.headers.has("access-control-allow-origin"), false);
  const result = await response.json();
  assert.equal(response.status, status, JSON.stringify(result));
  if (status !== 200) assert.ok(result.error || result.disabled);
  return result;
}

function local(t, env = null) {
  const db = catalogDb();
  t.after(db.close);
  const ask = (viewer, data, params, status = 200, options = {}) => {
    const request = new Request(
      endpoint + params,
      data === undefined ? options : send(data, options.headers),
    );
    return read(
      leagueResponse(request, db, viewer, () => options.admit !== false, Object.hasOwn(options, "env") ? options.env : env),
      status,
    );
  };
  return { db, ask };
}

function makeMockD1(rows) {
  return {
    GRAPH: {
      prepare(sql) {
        const run = async (args) => ({
          results: sql.includes("sqlite_master")
            ? [{ ok: 1 }]
            : rows.filter(r => r.app_id === args[0]),
        });
        return { bind: (...args) => ({ all: () => run(args) }), all: () => run([]) };
      },
    },
  };
}

function playFlawlessLanterns(gameDef, { mode = "drift", seed = 0, online = true, id = "lantern-flawless" } = {}) {
  let now = 1000;
  const run = createRun(gameDef, {
    id,
    seed,
    settings: { hz: 60, mode },
    online: () => online,
    clock: () => (now += 16),
  });
  const notes = chart(mode, seed);
  let noteIdx = 0;
  while (!gameDef.finished(run.state)) {
    const nextTick = run.state.tick + 1;
    const note = notes[noteIdx];
    if (note && note.at === nextTick) {
      run.input({ lane: note.lane, at: nextTick, count: 1 });
      noteIdx++;
    }
    run.tick();
  }
  run.end();
  return run;
}

function playRallyToEnd(gameDef, { seed = 7, online = true, id = "rally-run-01", assist = false } = {}) {
  let now = 1000;
  const run = createRun(gameDef, {
    id,
    seed,
    settings: {},
    online: () => online,
    clock: () => (now += 16),
  });
  let steps = 0;
  while (!rallyOver(run.state) && steps < 2000) {
    const target = Math.max(0, Math.min(480, Math.round(run.state.x)));
    if (steps === 0 || target !== run.frame.input?.target) {
      run.input({ target });
    }
    if (assist && steps === 5) {
      run.pause();
      run.nextTick();
      run.resume();
    } else {
      run.tick();
    }
    steps++;
  }
  run.end();
  return run;
}

test("oracle: app-services registers lanterns and rally without altering WASM solo boards or scoreGame()", () => {
  assert.equal(hasSuperBoard("lanterns"), true);
  assert.equal(hasSuperBoard("rally"), true);
  assert.equal(hasSoloBoard("lanterns"), false);
  assert.equal(hasSoloBoard("rally"), false);
  // Critical safety invariant: JS-reducer games must NOT enter scoreGame(),
  // otherwise src/runs.mjs bypasses JS_REDUCERS and hides public runs without proof_json.
  assert.equal(scoreGame("lanterns"), false);
  assert.equal(scoreGame("rally"), false);
  assert.equal(scoreGame("bricks"), true);
  assert.equal(scoreGame("pacifism"), true);

  assert.equal(maxPoints("lanterns"), 5575);
  assert.equal(maxPoints("rally"), 9999);
  assert.deepEqual(superBoardRule("lanterns"), { max: 5575, step: 5, metric: "points", order: "desc" });
  assert.deepEqual(superBoardRule("rally"), { max: 9999, step: 1, metric: "points", order: "desc" });

  for (const bad of ["pool", "super-backroom-pool", "backroom-pool", "__proto__", "constructor", "toString", "unknown", ""]) {
    assert.equal(hasSuperBoard(bad), false, bad);
    assert.equal(superBoardRule(bad), null, bad);
  }
  for (const poolId of POOL_EXCLUDED_IDS) {
    assert.equal(hasSuperBoard(poolId), false, poolId);
    assert.equal(hasSoloBoard(poolId), false, poolId);
  }

  // Exact derivation oracle: flawless Lanterns songs achieve maxPoints("lanterns") === 5575
  // and every intermediate tick score satisfies validPoints("lanterns", score).
  for (const mode of ["drift", "rush"]) {
    for (const seed of [0, 1]) {
      const run = playFlawlessLanterns(lanternGame, { mode, seed, id: `flawless-${mode}-${seed}` });
      const exported = run.export();
      for (const frame of exported.frames) {
        assert.equal(validPoints("lanterns", frame.state.score), true, `invalid intermediate score ${frame.state.score}`);
      }
      assert.equal(run.state.score, maxPoints("lanterns"), `${mode} seed=${seed}`);
    }
  }
});

test("oracle (PBT): validPoints enforces exact game-mechanic bounds, increments, and rejects malformed values", () => {
  const malformed = [
    NaN,
    Infinity,
    -Infinity,
    -1,
    -5,
    -0.5,
    0.5,
    1.1,
    "0",
    "100",
    null,
    undefined,
    true,
    false,
    {},
    [],
    10n,
  ];
  for (const id of ["lanterns", "rally", "bricks", "yacht", "trio-drop"]) {
    for (const bad of malformed) {
      assert.equal(validPoints(id, bad), false, `${id} should reject ${String(bad)}`);
    }
  }

  // Exhaustive Lanterns oracle: exact integer multiples of 5 in [0, 5575].
  for (let s = -10; s <= 5590; s++) {
    const expected = s >= 0 && s <= 5575 && s % 5 === 0;
    assert.equal(validPoints("lanterns", s), expected, `lanterns score=${s}`);
  }

  // Rally boundary + PRNG PBT against independent oracle: integers in [0, 9999].
  for (const [s, ok] of [[0, true], [1, true], [4, true], [5, true], [9998, true], [9999, true], [-1, false], [10000, false], [1e9, false], [4.5, false]]) {
    assert.equal(validPoints("rally", s), ok, `rally score=${s}`);
  }
  let rng = 0x51a7c0de;
  for (let i = 0; i < 300; i++) {
    rng = (Math.imul(rng, 1664525) + 1013904223) >>> 0;
    const raw = (rng % 12000) - 1000;
    assert.equal(validPoints("rally", raw), raw >= 0 && raw <= 9999, `rally pbt ${raw}`);
    assert.equal(validPoints("lanterns", raw), raw >= 0 && raw <= 5575 && raw % 5 === 0, `lanterns pbt ${raw}`);
    assert.equal(validPoints("bricks", raw), raw >= 0 && raw <= 400 && raw % 10 === 0, `bricks pbt ${raw}`);
  }

  // Existing solo bounds non-regression.
  assert.equal(validPoints("yacht", 375), true);
  assert.equal(validPoints("yacht", 376), false);
  assert.equal(validPoints("trio-drop", 999999), true);
  assert.equal(validPoints("trio-drop", 1000000), false);
});

test("oracle: lanterns and rally accept valid legacy + generalized submissions, unify maxima, rank ties, and isolate cohorts", async t => {
  const { db, ask } = local(t);
  const alice = actor(1);
  const bob = actor(2);
  const carol = actor(3);
  const anon = actor(4);

  await ask(alice, profile("Alice"), "scope=lanterns");
  await ask(bob, profile("Bob"), "scope=lanterns");
  await ask(carol, profile("Carol"), "scope=lanterns");

  // Legacy path requires difficulty=2 (single standard ruleset).
  for (const level of ["1", "3", "21", "02"]) {
    await ask(alice, { action: "score", score: 100 }, `game=lanterns&difficulty=${level}`, 400);
    await ask(alice, { action: "score", score: 100 }, `game=rally&difficulty=${level}`, 400);
  }
  await ask(null, { action: "score", score: 100 }, "game=lanterns&difficulty=2", 401);
  await ask(anon, { action: "score", score: 100 }, "game=lanterns&difficulty=2", 409);
  await ask(alice, { action: "score", score: 100 }, "game=lanterns&difficulty=2", 403, {
    headers: { origin: "https://evil.test" },
  });
  await ask(alice, { action: "score", score: 100 }, "game=not-a-real-game&difficulty=2", 400);

  // Valid legacy submissions and invalid score rejection.
  for (const badScore of [-5, 1, 5573, 5576, 5580, 1e9, 10.5, "100", null]) {
    await ask(alice, { action: "score", score: badScore }, "game=lanterns&difficulty=2", 400);
    await ask(alice, { action: "score", score: badScore }, "scope=lanterns", 400);
  }
  for (const badScore of [-1, 10000, 1e9, 4.5, "10", null]) {
    await ask(alice, { action: "score", score: badScore }, "game=rally&difficulty=2", 400);
    await ask(alice, { action: "score", score: badScore }, "scope=rally", 400);
  }
  for (const badMetric of ["seconds", "deaths", "<script>x</script>"]) {
    await ask(alice, { action: "score", score: 100, metric: badMetric }, "scope=lanterns", 400);
    await ask(alice, { action: "score", score: 100, metric: badMetric }, "scope=rally", 400);
  }
  for (const forbidden of [
    { action: "score", score: 100, trust: "verified" },
    { action: "score", score: 100, trust: "audited" },
    { action: "score", score: 100, replayed: true },
    { action: "score", score: 100, verified: true },
    { action: "score", score: 100, rank: 1 },
    { action: "score", score: 100, eligible: true },
    { action: "score", score: 100, playerId: bob.id },
  ]) {
    await ask(alice, forbidden, "scope=lanterns", 400);
    await ask(alice, forbidden, "scope=rally", 400);
  }

  // Legacy Lanterns scores flow into generalized id.leaderboard/v1 as self_reported.
  assert.equal((await ask(alice, { action: "score", score: 5575 }, "game=lanterns&difficulty=2")).best, 5575);
  assert.equal((await ask(bob, { action: "score", score: 4200 }, "game=lanterns&difficulty=2")).best, 4200);
  assert.equal((await ask(carol, { action: "score", score: 4200 }, "game=lanterns&difficulty=2")).best, 4200);
  // Lower resubmission never overwrites personal best.
  assert.equal((await ask(alice, { action: "score", score: 100 }, "game=lanterns&difficulty=2")).best, 5575);

  const lGen = await ask(null, undefined, "scope=lanterns&trust=self_reported");
  assert.equal(lGen.format, "id.leaderboard/v1");
  assert.equal(lGen.sources.legacy, true);
  assert.deepEqual(
    lGen.rows.map(r => [r.playerId, r.score, r.rank, r.trust, r.metric]),
    [
      [alice.id, 5575, 1, "self_reported", "points"],
      [bob.id, 4200, 2, "self_reported", "points"],
      [carol.id, 4200, 2, "self_reported", "points"],
    ],
  );
  // Self-reported scores never leak into default verified_tier.
  assert.deepEqual((await ask(null, undefined, "scope=lanterns")).rows, []);

  // Unified maximum without duplication across legacy + generalized default cohort.
  await ask(bob, { action: "score", score: 4500, metric: "points" }, "scope=lanterns");
  await ask(carol, { action: "score", score: 1000, metric: "points" }, "scope=lanterns");
  const lMerged = await ask(null, undefined, "scope=lanterns&trust=self_reported");
  assert.deepEqual(
    lMerged.rows.map(r => [r.playerId, r.score, r.rank]),
    [
      [alice.id, 5575, 1],
      [bob.id, 4500, 2],
      [carol.id, 4200, 3],
    ],
  );

  // Cohort isolation (drift vs rush vs settingsHash).
  const settingsHash = "a".repeat(64);
  await ask(alice, { action: "score", score: 2500, cohort: "rush" }, "scope=lanterns");
  await ask(bob, { action: "score", score: 3000, cohort: settingsHash }, "scope=lanterns");
  assert.deepEqual(
    (await ask(null, undefined, "scope=lanterns&cohort=rush&trust=self_reported")).rows.map(r => [r.playerId, r.score]),
    [[alice.id, 2500]],
  );
  assert.deepEqual(
    (await ask(null, undefined, `scope=lanterns&cohort=${settingsHash}&trust=self_reported`)).rows.map(r => [r.playerId, r.score]),
    [[bob.id, 3000]],
  );

  // Rally legacy + generalized submission, boundary 0 and 9999.
  await ask(alice, { action: "score", score: 9999 }, "game=rally&difficulty=2");
  await ask(bob, { action: "score", score: 0 }, "scope=rally");
  const rGen = await ask(null, undefined, "scope=rally&trust=self_reported");
  assert.deepEqual(
    rGen.rows.map(r => [r.playerId, r.score, r.rank, r.metric]),
    [
      [alice.id, 9999, 1, "points"],
      [bob.id, 0, 2, "points"],
    ],
  );

  // Moderation removes alice BEFORE competition ranking so bob becomes rank 1.
  db.sql.exec("INSERT INTO league_moderation VALUES(?,?,?,?,?)", alice.id, "player", "lanterns", "spam", 1);
  assert.deepEqual(
    (await ask(null, undefined, "scope=lanterns&trust=self_reported")).rows.map(r => [r.playerId, r.rank]),
    [
      [bob.id, 1],
      [carol.id, 2],
    ],
  );

  // Withdraw removes bob from both legacy and generalized tables.
  await ask(bob, { action: "withdraw" }, "scope=rally");
  assert.deepEqual(
    (await ask(null, undefined, "scope=rally&trust=self_reported")).rows.map(r => r.playerId),
    [alice.id],
  );
  assert.deepEqual(
    (await ask(null, undefined, "scope=lanterns&trust=self_reported")).rows.map(r => r.playerId),
    [carol.id],
  );
});

test("oracle: tampered/corrupt rows in runs_public, league_entries, league_scores, and mergeShardStandings are dropped for lanterns & rally", async t => {
  const alice = actor(10);
  const bob = actor(11);
  const corruptPublic = [
    { run_id: "l_bad_over", owner: alice.id, app_id: "lanterns", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 5580, metric: "points", trust: "self_reported", replayed: 0, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
    { run_id: "l_bad_step", owner: alice.id, app_id: "lanterns", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 5573, metric: "points", trust: "self_reported", replayed: 0, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
    { run_id: "l_bad_metric", owner: alice.id, app_id: "lanterns", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 100, metric: "seconds", trust: "self_reported", replayed: 0, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
    { run_id: "l_ok", owner: bob.id, app_id: "lanterns", settings_hash: "default", started_at: 1, ended_at: 2, status: "ended", score: 5575, metric: "points", trust: "self_reported", replayed: 0, offline: 0, next_tick_assisted: 0, settings_changed: 0, restarted: 0, updated_at: 10 },
  ];
  const { db, ask } = local(t, makeMockD1(corruptPublic));
  const carol = actor(12);
  const dave = actor(13);
  await ask(alice, profile("Alice"), "scope=lanterns");
  await ask(carol, profile("Carol"), "scope=lanterns");
  await ask(dave, profile("Dave"), "scope=lanterns");
  db.sql.exec("INSERT INTO league_entries VALUES(?,?,?,?,?,?,?,?,?,?,?)", alice.id, "lanterns", "default", 5571, "points", "self_reported", 0, 0, 0, null, 20);
  db.sql.exec("INSERT INTO league_entries VALUES(?,?,?,?,?,?,?,?,?,?,?)", carol.id, "lanterns", "default", 100, "wrong", "self_reported", 0, 0, 0, null, 21);
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", alice.id, "lanterns", 2, 5580);
  db.sql.exec("INSERT INTO league_entries VALUES(?,?,?,?,?,?,?,?,?,?,?)", alice.id, "rally", "default", 10000, "points", "self_reported", 0, 0, 0, null, 22);
  db.sql.exec("INSERT INTO league_entries VALUES(?,?,?,?,?,?,?,?,?,?,?)", dave.id, "rally", "default", 4.5, "points", "self_reported", 0, 0, 0, null, 23);
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", alice.id, "rally", 2, 10001);

  const lBoard = await ask(null, undefined, "scope=lanterns&trust=all");
  assert.deepEqual(lBoard.rows.map(r => [r.playerId, r.score, r.runId]), [[bob.id, 5575, "l_ok"]]);
  const rBoard = await ask(null, undefined, "scope=rally&trust=all", 200, { env: null });
  assert.deepEqual(rBoard.rows, []);

  // mergeShardStandings drops out-of-bounds, wrong-step, fractional, negative, and wrong-metric rows (including uppercase scope tokens).
  const merged = mergeShardStandings([
    [
      { playerId: alice.id, scope: "LANTERNS", score: 5573, trust: "verified" },
      { playerId: alice.id, scope: "lanterns", score: 5580, trust: "verified" },
      { playerId: alice.id, scope: "lanterns", score: 100, metric: "ms", trust: "verified" },
      { playerId: alice.id, scope: "lanterns", score: -5, trust: "verified" },
      { playerId: bob.id, scope: "lanterns", score: 5575, metric: "points", trust: "verified" },
      { playerId: alice.id, scope: "RALLY", score: 10000, trust: "verified" },
      { playerId: alice.id, scope: "rally", score: 12.5, trust: "verified" },
      { playerId: bob.id, scope: "rally", score: 9999, trust: "verified" },
    ],
  ]);
  assert.deepEqual(
    merged.map(r => [r.scope, r.playerId, r.score]),
    [
      ["rally", bob.id, 9999],
      ["lanterns", bob.id, 5575],
    ],
  );
});

test("oracle: legacy standings() filters invalid league_scores (including top-100 crowding) and mergeShardStandings rejects conflicting board identifiers", async t => {
  const { db, ask } = local(t);
  const alice = actor(40);
  const bob = actor(41);
  const carol = actor(42);
  const dave = actor(43);

  await ask(alice, profile("Alice"), "scope=lanterns");
  await ask(bob, profile("Bob"), "scope=lanterns");
  await ask(carol, profile("Carol"), "scope=lanterns");
  await ask(dave, profile("Dave"), "scope=lanterns");
  await ask(alice, { action: "follow", id: bob.id, follow: true }, "game=lanterns&difficulty=2");
  await ask(alice, { action: "follow", id: carol.id, follow: true }, "game=lanterns&difficulty=2");

  // Exact Challenger Defect 1 reproducer rows plus valid control rows.
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", alice.id, "lanterns", 2, 5572);
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", bob.id, "lanterns", 2, 5580);
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", carol.id, "lanterns", 2, 5575);
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", alice.id, "rally", 2, 10000);
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", bob.id, "rally", 2, -5);
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", carol.id, "rally", 2, 4.5);
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", dave.id, "rally", 2, 9999);

  const lLegacyAnon = await ask(null, undefined, "game=lanterns&difficulty=2");
  assert.deepEqual(lLegacyAnon.rows.map(r => [r.id, r.score, r.rank]), [[carol.id, 5575, 1]]);
  const lLegacyAlice = await ask(alice, undefined, "game=lanterns&difficulty=2");
  assert.equal(lLegacyAlice.best, null);
  assert.deepEqual(lLegacyAlice.rows.map(r => [r.id, r.score, r.rank]), [[carol.id, 5575, 1]]);
  const lLegacyFriends = await ask(alice, undefined, "game=lanterns&difficulty=2&following=1");
  assert.deepEqual(lLegacyFriends.rows.map(r => [r.id, r.score, r.rank]), [[carol.id, 5575, 1]]);

  const rLegacyAlice = await ask(alice, undefined, "game=rally&difficulty=2");
  assert.equal(rLegacyAlice.best, null);
  assert.deepEqual(rLegacyAlice.rows.map(r => [r.id, r.score, r.rank]), [[dave.id, 9999, 1]]);

  // Generalized endpoint stays consistent with legacy standings().
  assert.deepEqual(
    (await ask(null, undefined, "scope=lanterns&trust=all")).rows.map(r => [r.playerId, r.score, r.rank]),
    [[carol.id, 5575, 1]],
  );
  assert.deepEqual(
    (await ask(null, undefined, "scope=rally&trust=all")).rows.map(r => [r.playerId, r.score, r.rank]),
    [[dave.id, 9999, 1]],
  );

  // Top-100 crowding oracle: 105 higher-scoring corrupt rows must not evict a valid row.
  for (let i = 100; i < 205; i++) {
    const p = actor(i);
    db.sql.exec("INSERT INTO league_players VALUES(?,?,?)", p.id, `Spam${i}`, "owl");
    db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", p.id, "lanterns", 2, 5580);
  }
  db.sql.exec("INSERT INTO league_scores VALUES(?,?,?,?)", dave.id, "lanterns", 2, 500);
  const lUncrowded = await ask(null, undefined, "game=lanterns&difficulty=2");
  assert.deepEqual(
    lUncrowded.rows.map(r => [r.id, r.score, r.rank]),
    [
      [carol.id, 5575, 1],
      [dave.id, 500, 2],
    ],
  );

  // Exact Challenger Defect 2 reproducer & mismatched [scope, appId, game] matrix + fail-closed metric.
  const merged = mergeShardStandings([
    [
      { playerId: alice.id, scope: "other", game: "lanterns", score: 5580, trust: "verified" },
      { playerId: alice.id, scope: "other", appId: "lanterns", score: 5580, trust: "verified" },
      { playerId: alice.id, appId: "other", game: "rally", score: 10000, trust: "verified" },
      { playerId: alice.id, scope: "rally", game: "lanterns", score: 5580, trust: "verified" },
      { playerId: alice.id, scope: "lanterns", game: "rally", score: 100, trust: "verified" },
      { playerId: alice.id, scope: "other", game: "lanterns", score: 100, trust: "verified" },
      { playerId: alice.id, scope: "lanterns", score: 5575, metric: null, trust: "verified" },
      { playerId: alice.id, scope: "lanterns", score: 5575, metric: "", trust: "verified" },
      { playerId: bob.id, scope: "LANTERNS", game: "lanterns", score: 5575, metric: "points", trust: "verified" },
      { playerId: carol.id, scope: "", game: "rally", score: 9999, trust: "verified" },
    ],
  ]);
  assert.deepEqual(
    merged.map(r => [r.scope, r.playerId, r.score, r.rank]),
    [
      ["rally", carol.id, 9999, 1],
      ["lanterns", bob.id, 5575, 2],
    ],
  );
});

test("oracle: Pool exclusion vetoes all aliases and obfuscations while allowing pool-chemistry", async t => {
  const { ask } = local(t);
  const alice = actor(20);
  await ask(alice, profile("Alice"), "scope=lanterns");

  const vetoed = [
    ...POOL_EXCLUDED_IDS,
    "SUPER_POOL",
    "%252570%25256f%25256f%25256c",
    "p\u2800ool",
    "super\u2013backroom\u2013pool",
  ];
  for (const id of vetoed) {
    assert.equal(isPoolExcluded(id), true, id);
    const enc = encodeURIComponent(id);
    const getRes = await ask(null, undefined, `scope=${enc}`, 200);
    assert.equal(getRes.disabled, true);
    assert.equal(getRes.reason, "pool_has_no_score");
    assert.deepEqual(getRes.rows, []);
    const postRes = await ask(alice, { action: "score", score: 0 }, `scope=${enc}`, 403);
    assert.equal(postRes.disabled, true);
    assert.equal(postRes.reason, "pool_has_no_score");
    const legPost = await ask(alice, { action: "score", score: 0 }, `game=${enc}&difficulty=2`, 403);
    assert.equal(legPost.disabled, true);
  }
  assert.equal(isPoolExcluded("pool-chemistry"), false);
  await ask(alice, { action: "score", score: 42 }, "scope=pool-chemistry", 200);
  assert.equal((await ask(null, undefined, "scope=pool-chemistry&trust=self_reported")).rows[0].score, 42);
});

test("oracle: super/sdk.mjs assessScore enforces authority contract for lanterns, rally, and pool", async () => {
  const forbid = () => {
    throw new Error("authorize must not be called for ineligible run");
  };

  // Raw game definitions are ranked:false -> never eligible for official scoring.
  const rawLantern = playFlawlessLanterns(lanternGame, { id: "raw-lantern" }).export();
  assert.equal((await assessScore(lanternGame, rawLantern, forbid)).eligible, false);
  assert.equal(verifyRun(lanternGame, rawLantern).candidate, false);

  const rawRally = playRallyToEnd(rallyGame, { id: "raw-rally" }).export();
  assert.equal((await assessScore(rallyGame, rawRally, forbid)).eligible, false);
  assert.equal(verifyRun(rallyGame, rawRally).candidate, false);

  // Trusted ranked copy: valid online continuous completed runs invoke authorize and validate exact score.
  const rankedLantern = { ...lanternGame, ranked: true };
  const okLantern = playFlawlessLanterns(rankedLantern, { id: "ranked-lantern" }).export();
  const assessedLantern = await assessScore(rankedLantern, okLantern, async (rec, score) => {
    return rec.head.game === "lanterns" && score === 5575;
  });
  assert.equal(assessedLantern.candidate, true);
  assert.equal(assessedLantern.eligible, true);
  assert.equal(assessedLantern.score, 5575);
  assert.equal((await assessScore(rankedLantern, okLantern, async () => false)).eligible, false);

  const rankedRally = { ...rallyGame, ranked: true };
  const okRally = playRallyToEnd(rankedRally, { id: "ranked-rally" }).export();
  const assessedRally = await assessScore(rankedRally, okRally, async (rec, score) => {
    return rec.head.game === "rally" && validPoints("rally", score);
  });
  assert.equal(assessedRally.candidate, true);
  assert.equal(assessedRally.eligible, true);

  // Tampered state score -> rejected without calling authorize.
  const tampered = structuredClone(okLantern);
  tampered.frames.at(-1).state.score = 99999;
  assert.equal((await assessScore(rankedLantern, tampered, forbid)).eligible, false);

  // Incomplete, offline, step-assisted, and restarted runs -> never eligible.
  const incomplete = structuredClone(okLantern);
  incomplete.frames.pop();
  assert.equal((await assessScore(rankedLantern, incomplete, forbid)).eligible, false);

  const offlineLantern = playFlawlessLanterns(rankedLantern, { online: false, id: "off-lantern" }).export();
  assert.equal((await assessScore(rankedLantern, offlineLantern, forbid)).eligible, false);

  const assistedRally = playRallyToEnd(rankedRally, { assist: true, id: "step-rally" }).export();
  assert.equal((await assessScore(rankedRally, assistedRally, forbid)).eligible, false);

  const adjustedRun = createRun(rankedLantern, {
    id: "adj-lantern",
    seed: 0,
    settings: { hz: 60, mode: "drift" },
    online: () => true,
  });
  adjustedRun.restart(0);
  adjustedRun.end();
  assert.equal((await assessScore(rankedLantern, adjustedRun.export(), forbid)).eligible, false);

  // Non-finite score from a rogue reducer -> rejected without calling authorize.
  const nanGame = { ...rankedLantern, score: () => NaN };
  assert.equal((await assessScore(nanGame, okLantern, forbid)).eligible, false);
  const infGame = { ...rankedLantern, score: () => Infinity };
  assert.equal((await assessScore(infGame, okLantern, forbid)).eligible, false);

  // Pool exclusion inside assessScore -> disabled and authorize never called.
  const poolLantern = { ...rankedLantern, id: "super-backroom-pool" };
  const poolOut = playFlawlessLanterns(poolLantern, { id: "pool-lantern" }).export();
  const poolChecked = await assessScore(poolLantern, poolOut, forbid);
  assert.equal(poolChecked.eligible, false);
  assert.deepEqual(poolChecked.leaderboard, { disabled: true, reason: "pool_has_no_score" });
});

test("oracle: Comet Rally non-regression across legacy difficulties 1/2/3 and generalized scope=comet-rally", async t => {
  assert.equal(midway.has("comet-rally"), true);
  assert.equal(hasSoloBoard("comet-rally"), false);
  assert.equal(hasSuperBoard("comet-rally"), false);

  const { ask } = local(t);
  const alice = actor(30);
  await ask(alice, profile("Comet"), "game=comet-rally&difficulty=2");
  for (const level of [1, 2, 3]) {
    const res = await ask(alice, { action: "score", score: level * 100 }, `game=comet-rally&difficulty=${level}`);
    assert.equal(res.best, level * 100);
    assert.deepEqual(res.rows.map(r => [r.id, r.score, r.rank]), [[alice.id, level * 100, 1]]);
  }
  const genDef = await ask(null, undefined, "scope=comet-rally&trust=self_reported");
  assert.deepEqual(genDef.rows.map(r => [r.playerId, r.score, r.cohort]), [[alice.id, 200, "2"]]);
  const genAll = await ask(null, undefined, "scope=comet-rally&cohort=all&trust=self_reported");
  assert.deepEqual(genAll.rows.map(r => [r.playerId, r.score, r.cohort]), [[alice.id, 300, "3"]]);
});
