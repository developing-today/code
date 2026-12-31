import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { build } from "esbuild";
import { catalogDb } from "./catalog-db.mjs";
import { leagueResponse, scopeHasVerifiedScorer } from "../src/league.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";

const origin = "https://id.test";
const endpoint = origin + "/try/league/api?";
const board = "game=euchre-table&difficulty=2";
const friends = board + "&following=1";
const actor = i => ({ id: "u-" + i.toString(16).padStart(64, "0") });
const profile = (name, avatar = "owl") => ({ action: "profile", name, avatar });
const points = score => ({ action: "score", score });
const follow = (id, follow = true) => ({ action: "follow", id, follow });

function send(data, headers = {}) {
  const body = typeof data === "string" ? data : JSON.stringify(data);
  return { method: "POST", body, headers: {
    "content-type": "application/json", origin, "content-length": String(Buffer.byteLength(body)), ...headers,
  } };
}

async function read(pending, status = 200) {
  const response = await pending;
  assert.match(response.headers.get("cache-control"), /no-store/);
  assert.equal(response.headers.has("access-control-allow-origin"), false);
  const result = await response.json();
  assert.equal(response.status, status, JSON.stringify(result));
  if (status !== 200) assert.ok(result.error);
  return result;
}

function local(t) {
  const db = catalogDb();
  t.after(db.close);
  return (viewer, data, params = board, status = 200, options = {}) => {
    const request = new Request(endpoint + params, data === undefined ? options : send(data, options.headers));
    return read(leagueResponse(request, db, viewer, () => options.admit !== false), status);
  };
}

test("oracle: Midway advertises all valid games and levels, malformed requests cannot change state", async t => {
  const ask = local(t), player = actor(1);
  for (const [id, game] of midway) {
    for (const level of [1, 2, 3]) {
      const available = level === 2 || game.keys.some(([key]) => key === "v");
      await ask(null, undefined, "game=" + id + "&difficulty=" + level, available ? 200 : 400);
    }
  }
  for (const query of ["", "game=no&difficulty=2", "game=euchre-table&difficulty=02",
      board + "&following=yes", board + "&game=pig-picnic", board + "&offline"]) {
    await ask(player, profile("No"), query, 400);
  }
  await ask(player, undefined, board, 405, { method: "PUT" });
  await ask(null, undefined, friends, 401);
  await ask({ guest: true, ...player }, profile("No"), board, 401);
  await ask(player, profile("No"), board, 429, { admit: false });
  for (const [headers, status] of [
    [{ origin: "https://elsewhere.test" }, 403], [{ "content-type": "text/plain" }, 415],
    [{ "content-length": "1025" }, 413], [{ "content-length": "1" }, 400],
  ]) await ask(player, profile("No"), board, status, { headers });
  for (const data of ["{", null, [], { action: "other" }, profile(" "), profile("x".repeat(25)),
    profile("a\u202eb"), profile("\ud800"), profile("\u200b"), profile("No", "unknown"),
    { ...profile("No"), id: actor(3).id }, follow(player.id), follow("id"), follow(actor(2).id, 1),
    points(-1), points(0.5), points(1e9 + 1), points("3"), { ...points(4), snapshot: "private" }]) {
    await ask(player, data, board, 400);
  }
  await ask(player, follow(actor(2).id), board, 404);
  await ask(player, points(1), board, 409);
  assert.deepEqual(await ask(player), {
    viewer: player.id, profile: null, following: [], rows: [], best: null, selfReported: true,
  });
});

test("oracle: generated score history equals independent per-player maxima with competition ranks", async t => {
  const ask = local(t), players = Array.from({ length: 12 }, (_, i) => actor(i + 1));
  for (const p of players) await ask(p, profile("Same name"));
  const model = new Map();
  let rng = 123;
  for (let step = 0; step < 1024; step++) {
    rng = (Math.imul(rng, 1664525) + 1013904223) >>> 0;
    const player = players[rng % players.length], score = (rng >>> 16) % 50;
    const result = await ask(player, points(score));
    model.set(player.id, Math.max(score, model.get(player.id) ?? 0));
    const ordered = [...model.entries()].sort(([a, x], [b, y]) => y - x || a.localeCompare(b));
    assert.equal(result.best, model.get(player.id));
    assert.deepEqual(result.rows.map(r => [r.id, r.score, r.rank]), ordered.map(([id, total]) =>
      [id, total, 1 + ordered.filter(([, n]) => n > total).length]));
  }
  for (const params of ["game=euchre-table&difficulty=1", "game=pig-picnic&difficulty=2"]) {
    assert.deepEqual((await ask(players[0], points(0), params)).rows.map(r => r.score), [0]);
  }
});

test("oracle: followers see renamed players across games and below the cutoff, with atomic removal", async t => {
  const ask = local(t), me = actor(500), first = actor(1);
  for (let i = 1; i <= 101; i++) {
    await ask(actor(i), profile("Player " + i));
    await ask(actor(i), points(i));
  }
  await ask(me, follow(first.id));
  assert.equal((await ask(null)).rows.length, 100);
  assert.equal((await ask(first)).best, 1);
  assert.deepEqual((await ask(me, undefined, friends)).rows.map(r => [r.id, r.rank]), [[first.id, 1]]);
  await ask(first, profile(" Tre\u0300fle ", "frog"), "game=pig-picnic&difficulty=2");
  assert.deepEqual((await ask(me)).following, [{ id: first.id, name: "Trèfle", avatar: "frog" }]);
  assert.deepEqual((await ask(null)).following, []);
  assert.deepEqual((await ask(first)).following, []);
  await ask(me, profile("Me", "fox"));
  await ask(me, points(888));
  for (let i = 2; i <= 100; i++) await ask(me, follow(actor(i).id));
  await ask(me, follow(actor(100).id));
  await ask(me, follow(actor(101).id), board, 409);
  const all = await ask(me, undefined, friends);
  assert.equal(all.following.length, 100);
  assert.deepEqual(all.rows.map(r => r.score), [888, ...Array.from({ length: 100 }, (_, i) => 100 - i)]);
  await ask(me, follow(first.id, false));
  await ask(me, follow(first.id, false));
  assert.equal((await ask(me)).following.length, 99);
  await ask(first, follow(me.id));
  const alt = "game=comet-rally&difficulty=3";
  await ask(me, points(1), alt);
  const removed = await ask(me, { action: "withdraw" });
  assert.equal(removed.profile, null);
  assert.equal(removed.best, null);
  assert.deepEqual(removed.following, []);
  assert.deepEqual((await ask(first)).following, []);
  await ask(me, profile("Again"));
  assert.deepEqual((await ask(me, undefined, alt)).rows, []);
  assert.equal((await ask(me)).best, null);
});

test("oracle: workerd binds public rankings to real Launchpad sessions and explicit public destinations", async t => {
  const require = createRequire(import.meta.url);
  const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true,
    write: false, external: ["cloudflare:*", "node:*"],
  });
  const options = { cf: {}, workers: [{
    name: "league",
    modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
    serviceBindings: { STARTER: () => new Response("<html><body></body></html>",
      { headers: { "content-type": "text/html" } }) },
  }] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const page = async params => (await mf.dispatchFetch(origin + "/try/player/?app=euchre-table" + params)).text();
  const reach = async query => (await mf.dispatchFetch(origin + "/try/reach/" + query)).text();
  assert.match(await reach(""), /data-league="1"/);
  assert.doesNotMatch(await reach("?offline=1"), /data-league/);
  assert.match(await page(""), /data-league="1"/);
  assert.doesNotMatch(await page("&peer=mine"), /data-league/);
  const post = (data, headers) => mf.dispatchFetch(endpoint + board, send(data, headers));
  await read(post(profile("Guest"), { "x-explorer-curator": actor(1).id }), 401);
  const auth = (message, headers) => mf.dispatchFetch(origin + "/try/store/auth", send(message, headers));
  const { ticket, options: challenge } = await read(auth({ op: "key" }));
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const signature = Buffer.from(await crypto.subtle.sign(
    "Ed25519", keys.privateKey, Buffer.from(challenge.challenge),
  )).toString("hex");
  const session = await auth({ op: "finish", ticket, response: { id, signature } });
  const headers = { cookie: session.headers.get("set-cookie").split(";")[0] };
  const account = await read(session);
  const joined = await read(post(profile("Player", "cat"), headers));
  assert.equal(joined.viewer, account.id);
  assert.equal((await read(post(points(3), headers))).best, 3);
  const anon = await read(mf.dispatchFetch(endpoint + board));
  assert.equal(anon.viewer, null);
  assert.deepEqual(anon.rows, [{ ...joined.profile, score: 3, rank: 1 }]);
  await read(auth({ op: "logout" }, headers));
  await read(post(points(100), headers), 401);
});

test("Pacifism scores partition by wall rule, pace and play mode", async t => {
  const ask=local(t), player=actor(20), other=actor(21);
  const cohort=n=>"game=pacifism&difficulty="+n;
  await ask(player, profile("Pilot"),cohort(21));
  await ask(other, profile("Other"),cohort(22));
  assert.deepEqual((await ask(player,points(18),cohort(21))).rows.map(r=>r.score),[18]);
  assert.deepEqual((await ask(other,points(9),cohort(22))).rows.map(r=>r.score),[9]);
  for (const n of [23,24,25,26,27,28]) assert.deepEqual((await ask(null,undefined,cohort(n))).rows,[]);
  assert.deepEqual((await ask(null,undefined,cohort(21))).rows.map(r=>r.score),[18]);
  assert.deepEqual((await ask(null,undefined,cohort(22))).rows.map(r=>r.score),[9]);
  assert.equal((await ask(null,undefined,cohort(22))).selfReported,true);
  for (const n of ["02","2","20","29","22.0"]) await ask(player,points(999),cohort(n),400);
  await ask(null,points(999),cohort(21),401);
  await ask(player,{...points(999),snapshot:"private"},cohort(21),400);
  await ask(player,points(999),"game=euchre-table&difficulty=21",400);
});

test("solo boards isolate titles, enforce one ruleset and preserve the best",async t=>{
  const ask=local(t), player=actor(42);
  await ask(player,profile("Pilot"));
  for (const id of ["asteroids","space-invaders","trio-drop","bricks","yacht"]) {
    const board="game="+id+"&difficulty=";
    assert.deepEqual((await ask(null,undefined,board+2)).rows,[]);
    assert.equal((await ask(player,points(80),board+2)).best,80);
    assert.equal((await ask(player,points(0),board+2)).best,80);
    for (const level of [1,3,21]) await ask(player,points(99),board+level,400);
    await ask(null,points(42),board+2,401);
    await ask(player,{...points(42),snapshot:"secret"},board+2,400);
  }
  await ask(player,points(401),"game=bricks&difficulty=2",400);
  await ask(player,points(99),"game=bricks&difficulty=2",400);
  await ask(player,points(376),"game=yacht&difficulty=2",400);
  await ask(player,points(1000000),"game=trio-drop&difficulty=2",400);
});

test("oracle: action profile allows omitted avatar and name using real profile or portrait fallback while rejecting unknown avatars", async t => {
  const db = catalogDb();
  t.after(db.close);
  const p1 = actor(91), p2 = actor(92);
  const send = async (who, data, expected = 200) => {
    const body = JSON.stringify(data);
    const req = new Request(endpoint + "game=wake-rush&difficulty=2&stage=0&lap=0&control=all&sort=recent", {
      method: "POST", body, headers: {
        origin: "https://id.test", "content-type": "application/json",
        "content-length": String(Buffer.byteLength(body)),
      },
    });
    return read(leagueResponse(req, db, who, () => true), expected);
  };
  await send(p1, { action: "profile", name: "Pilot", avatar: "unknown" }, 400);
  await send(p1, { action: "profile", name: "Pilot", avatar: null }, 400);
  const created = await send(p1, { action: "profile", name: "Pilot" });
  assert.equal(created.profile.name, "Pilot");
  assert.match(created.profile.avatar, /^p2:/);
  // Round-trip: echoing back the generated p2:/p3: portrait must succeed on legacy route.
  const echoed = await send(p1, { action: "profile", name: "New", avatar: created.profile.avatar });
  assert.equal(echoed.profile.name, "New");
  assert.equal(echoed.profile.avatar, created.profile.avatar);
  for (const bad of ["p2:bad", "p3:1100000060", "p3:000000000", "p3:00000000000", "", {}, 123, []]) {
    await send(p1, { action: "profile", name: "Pilot", avatar: bad }, 400);
  }
  const preserved = await send(p1, { action: "profile" });
  assert.deepEqual(preserved.profile, echoed.profile);
  const autoNamed = await send(p2, { action: "profile" });
  assert.equal(autoNamed.profile.id, p2.id);
  assert.ok(autoNamed.profile.name.length >= 1 && autoNamed.profile.name.length <= 24);
  assert.match(autoNamed.profile.avatar, /^p2:/);
  await send(p1, { action: "profile", name: "Renamed", avatar: "frog" });
  const keepLegacy = await send(p1, { action: "profile", name: "Renamed Again" });
  assert.deepEqual(keepLegacy.profile, { id: p1.id, name: "Renamed Again", avatar: "frog" });
  db.sql.exec("CREATE TABLE display_profiles (id TEXT PRIMARY KEY, alias TEXT, hue INTEGER)");
  db.sql.exec("INSERT INTO display_profiles VALUES (?, 'RealAlias', 120)", actor(93).id);
  const fromProfile = await send(actor(93), { action: "profile" });
  assert.equal(fromProfile.profile.name, "RealAlias");
  assert.match(fromProfile.profile.avatar, /^p2:/);
});

test("oracle (Finding #11): scopeHasVerifiedScorer distinguishes native Roc, manifest scoring:true, configured RAM-watch, utilities, and unconfigured ROMs", () => {
  assert.equal(scopeHasVerifiedScorer("asteroids"), true);
  assert.equal(scopeHasVerifiedScorer("pacifism"), true);
  assert.equal(scopeHasVerifiedScorer("abyss-ledger"), true, "manifest-only scoring:true Roc app has verified scorer");
  assert.equal(scopeHasVerifiedScorer("wasm4/counter-save"), true, "configured RAM-watch cartridge has verified scorer");
  assert.equal(scopeHasVerifiedScorer("zmachine/zork1"), true, "configured zmachine RAM-watch cartridge has verified scorer");
  assert.equal(scopeHasVerifiedScorer("zzt/beacon-hall"), true, "auto-matched ZZT pattern has verified scorer");
  assert.equal(
    scopeHasVerifiedScorer("custom-env-game", { RUN_VALIDATORS: { "custom-env-game": {} } }),
    true,
    "env.RUN_VALIDATORS entry has verified scorer",
  );
  assert.equal(scopeHasVerifiedScorer("custom-env-game"), false);
  assert.equal(scopeHasVerifiedScorer("bill-split"), false, "non-scoring utility has no verified scorer");
  assert.equal(scopeHasVerifiedScorer("nes/sha256-ffffffffffffffffffffffffffffffff"), false);
  assert.equal(scopeHasVerifiedScorer(`gba/sha256-${"e".repeat(64)}`), false);
  assert.equal(scopeHasVerifiedScorer("nes/unconfigured-homebrew-demo"), false);
});

test("oracle (Finding #11): Option 3 default-unhide exception applies only to unconfigured ROMs, stays segregated from rows[], honors explicit opt-out/trust filters, and isolates board cache", async t => {
  const ask = local(t);
  const p1 = actor(101);
  const submitSelf = (scope, score) =>
    ask(p1, { op: "submit_self_reported", boardId: "main", score }, `scope=${encodeURIComponent(scope)}`);

  // 1. Unconfigured new ROMs (NES & GBA `sha256-...` scopes)
  const nesRom = "nes/sha256-ffffffffffffffffffffffffffffffff";
  const gbaRom = "gba/sha256-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
  await submitSelf(nesRom, 4200);
  await submitSelf(gbaRom, 7777);

  // Anonymous global GET populates the 5s board cache with default auto-unhide enabled.
  const nesDefault = await ask(null, undefined, `scope=${encodeURIComponent(nesRom)}`);
  assert.equal(nesDefault.defaultIncludeSelfReported, true);
  assert.deepEqual(nesDefault.rows, [], "self-reported entries must never mix into verified rows[]");
  assert.equal(nesDefault.selfReportedRows.length, 1);
  assert.equal(nesDefault.selfReportedRows[0].score, 4200);
  assert.equal(nesDefault.selfReportedRows[0].verificationTier, "self_reported");

  // Cache isolation: explicit includeSelfReported=0 immediately after default GET must NOT hit default cache!
  const nesOptOut = await ask(null, undefined, `scope=${encodeURIComponent(nesRom)}&includeSelfReported=0`);
  assert.equal(nesOptOut.defaultIncludeSelfReported, true);
  assert.deepEqual(nesOptOut.rows, []);
  assert.deepEqual(nesOptOut.selfReportedRows, [], "explicit includeSelfReported=0 must suppress selfReportedRows");

  // Frontend initial query (`trust=verified_tier` without `includeSelfReported`) must still auto-unhide.
  const nesVerifiedTier = await ask(null, undefined, `scope=${encodeURIComponent(nesRom)}&trust=verified_tier`);
  assert.equal(nesVerifiedTier.defaultIncludeSelfReported, true);
  assert.deepEqual(nesVerifiedTier.rows, []);
  assert.equal(nesVerifiedTier.selfReportedRows.length, 1);
  assert.equal(nesVerifiedTier.selfReportedRows[0].score, 4200);

  // Explicit opt-out combined with trust=verified_tier must suppress selfReportedRows.
  const nesVerifiedTierOptOut = await ask(
    null,
    undefined,
    `scope=${encodeURIComponent(nesRom)}&trust=verified_tier&includeSelfReported=0`,
  );
  assert.equal(nesVerifiedTierOptOut.defaultIncludeSelfReported, true);
  assert.deepEqual(nesVerifiedTierOptOut.selfReportedRows, []);

  // Restrictive trust filters & verificationTier filters must suppress selfReportedRows.
  for (const extra of ["trust=audited", "trust=verified", "trust=verified_replay", "trust=step_assisted", "trust=offline", "verificationTier=verified_replay"]) {
    const res = await ask(null, undefined, `scope=${encodeURIComponent(nesRom)}&${extra}`);
    assert.equal(res.defaultIncludeSelfReported, true, `${extra} preserves scope defaultIncludeSelfReported=true`);
    assert.deepEqual(res.rows, [], `${extra} keeps rows[] empty`);
    assert.deepEqual(res.selfReportedRows, [], `${extra} must suppress auto-unhidden selfReportedRows`);
  }

  // Re-reading default GET after opt-out/restrictive reads must still return auto-unhidden selfReportedRows (no cache poisoning).
  const nesDefaultAgain = await ask(null, undefined, `scope=${encodeURIComponent(nesRom)}`);
  assert.equal(nesDefaultAgain.defaultIncludeSelfReported, true);
  assert.deepEqual(nesDefaultAgain.rows, []);
  assert.equal(nesDefaultAgain.selfReportedRows.length, 1);
  assert.equal(nesDefaultAgain.selfReportedRows[0].score, 4200);

  // GBA unconfigured ROM also defaults to auto-unhide and honors opt-out.
  const gbaDefault = await ask(null, undefined, `scope=${encodeURIComponent(gbaRom)}`);
  assert.equal(gbaDefault.defaultIncludeSelfReported, true);
  assert.deepEqual(gbaDefault.rows, []);
  assert.equal(gbaDefault.selfReportedRows.length, 1);
  assert.equal(gbaDefault.selfReportedRows[0].score, 7777);
  const gbaOptOut = await ask(null, undefined, `scope=${encodeURIComponent(gbaRom)}&includeSelfReported=0`);
  assert.deepEqual(gbaOptOut.selfReportedRows, []);

  // 2. Configured RAM-watch cartridge (`wasm4/counter-save`) stays hidden by default, inspectable with includeSelfReported=1.
  await submitSelf("wasm4/counter-save", 321);
  const watchDefault = await ask(null, undefined, `scope=${encodeURIComponent("wasm4/counter-save")}`);
  assert.equal(watchDefault.defaultIncludeSelfReported, false);
  assert.deepEqual(watchDefault.rows, []);
  assert.deepEqual(watchDefault.selfReportedRows, []);
  const watchInspect = await ask(null, undefined, `scope=${encodeURIComponent("wasm4/counter-save")}&includeSelfReported=1`);
  assert.equal(watchInspect.defaultIncludeSelfReported, false);
  assert.deepEqual(watchInspect.rows, []);
  assert.equal(watchInspect.selfReportedRows.length, 1);
  assert.equal(watchInspect.selfReportedRows[0].score, 321);

  // 3. Native verified Roc apps (`asteroids` & manifest-only `abyss-ledger`) stay hidden by default, inspectable on demand.
  for (const [scope, score] of [["asteroids", 9001], ["abyss-ledger", 555]]) {
    await submitSelf(scope, score);
    const defRes = await ask(null, undefined, `scope=${encodeURIComponent(scope)}`);
    assert.equal(defRes.defaultIncludeSelfReported, false, `${scope} must have defaultIncludeSelfReported=false`);
    assert.deepEqual(defRes.rows, []);
    assert.deepEqual(defRes.selfReportedRows, [], `${scope} must hide selfReportedRows by default`);

    const optRes = await ask(null, undefined, `scope=${encodeURIComponent(scope)}&includeSelfReported=1`);
    assert.equal(optRes.defaultIncludeSelfReported, false);
    assert.deepEqual(optRes.rows, []);
    assert.equal(optRes.selfReportedRows.length, 1);
    assert.equal(optRes.selfReportedRows[0].score, score);
  }

  // 4. Non-scoring utility (`bill-split`) stays hidden by default, inspectable with includeSelfReported=1.
  await submitSelf("bill-split", 100);
  const utilDefault = await ask(null, undefined, "scope=bill-split");
  assert.equal(utilDefault.defaultIncludeSelfReported, false);
  assert.deepEqual(utilDefault.rows, []);
  assert.deepEqual(utilDefault.selfReportedRows, []);

  const utilInspect = await ask(null, undefined, "scope=bill-split&includeSelfReported=1");
  assert.equal(utilInspect.defaultIncludeSelfReported, false);
  assert.deepEqual(utilInspect.rows, []);
  assert.equal(utilInspect.selfReportedRows.length, 1);
  assert.equal(utilInspect.selfReportedRows[0].score, 100);

  // 5. Pool-excluded scopes fail closed with strict boolean defaultIncludeSelfReported: false and empty selfReportedRows.
  for (const rawScope of ["pool", "super-backroom-pool", "nes/pool", "wasm4/super-backroom-pool", "nes/p%6f%6fl"]) {
    for (const extra of ["", "&includeSelfReported=1"]) {
      const poolRes = await ask(null, undefined, `scope=${rawScope}${extra}`);
      assert.equal(poolRes.format, "id.leaderboard/v1", `${rawScope}${extra} format`);
      assert.equal(poolRes.disabled, true, `${rawScope}${extra} disabled`);
      assert.equal(poolRes.reason, "pool_has_no_score", `${rawScope}${extra} reason`);
      assert.strictEqual(poolRes.defaultIncludeSelfReported, false, `${rawScope}${extra} defaultIncludeSelfReported`);
      assert.deepEqual(poolRes.rows, [], `${rawScope}${extra} rows`);
      assert.deepEqual(poolRes.selfReportedRows, [], `${rawScope}${extra} selfReportedRows`);
    }
  }
});



