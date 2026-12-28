import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { Catalog } from "../src/catalog.mjs";
import { publicReplayCounts, runsPublicSchemaSql } from "../src/runs.mjs";
import { storeResponse } from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const TTL = 90_000;
const START_WINDOW = 5 * 60_000;
const actor = (n) => ({ id: "u-" + n.toString(16).padStart(64, "0"), admin: false });
const admin = { ...actor(0), admin: true };
const guest = { ...actor(99), guest: true };
const alice = actor(1);
const bob = actor(2);

const seeds = [
  { id: "alpha", name: "Alpha", namespace: "id", shards: 3, featured: true },
  { id: "beta", name: "Beta", namespace: "id", shards: 1 },
];

function createD1Sqlite(t) {
  const raw = new DatabaseSync(":memory:");
  t.after(() => raw.close());
  const prepare = (sql) => {
    let bound = [];
    const api = {
      bind(...args) {
        bound = args;
        return api;
      },
      async all() {
        return { results: raw.prepare(sql).all(...bound) };
      },
      async first() {
        return raw.prepare(sql).get(...bound) ?? null;
      },
      async run() {
        raw.prepare(sql).run(...bound);
        return { success: true };
      },
      _sql: sql,
    };
    return api;
  };
  return {
    raw,
    prepare,
    async batch(stmts) {
      for (const s of stmts) raw.exec(s._sql);
      return [];
    },
  };
}

function insertPublicRun(db, { runId, owner = alice.id, appId, status = "ended", startedAt = 1000, endedAt = 2000 }) {
  db.raw
    .prepare(
      `INSERT INTO runs_public(
        run_id, owner, app_id, app_version, build_sha256, mode_root,
        seed, settings_hash, started_at, ended_at, status, frame_count,
        total_bytes, ticks, rounds, offline, next_tick_assisted,
        settings_changed, restarted, trust, replayed, header_json, updated_at
      ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
    )
    .run(
      runId,
      owner,
      appId,
      "1.0",
      "a".repeat(64),
      "solo",
      "1",
      "default",
      startedAt,
      endedAt,
      status,
      10,
      128,
      60,
      1,
      0,
      0,
      0,
      0,
      "verified",
      1,
      "{}",
      endedAt ?? startedAt,
    );
}

test("pbt/oracle: randomized ordered/legacy leases, shard moves, stale commands, and guest opens match reference usage model", (t) => {
  // Oracle: independent reference model implementing the exact ordered/legacy
  // lease admission, opening-count, and server-clock capped play_ms rules.
  const db = catalogDb();
  t.after(db.close);
  const catalog = new Catalog(db.sql, seeds);

  // Per-(id, actor) model state mirroring visits + visit_order.
  const visits = new Map();
  const order = new Map();
  const modelUsage = new Map(seeds.map((s) => [s.id, { opens: 0, guestOpens: 0, playMs: 0, appliedPlayEvents: 0 }]));
  const sessionCounters = new Map();

  let state = 0x51a7_92f3;
  const rand = (n) => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return Math.floor((state / 4294967296) * n);
  };

  let now = 1_700_000_000_000;
  const recentSessions = [];

  for (let step = 0; step < 1200; step++) {
    now += [0, 500, 15_000, 30_000, 45_000, 89_999, 90_000, 120_000, -10_000][rand(9)];
    const app = seeds[rand(seeds.length)];
    const usage = modelUsage.get(app.id);

    // 15% guest opens
    if (rand(20) < 3) {
      db.transactionSync(() => catalog.open(app.id));
      usage.guestOpens += 1;
    } else {
      const user = actor(rand(8) + 1);
      const key = `${app.id}:${user.id}`;
      const shard = rand(app.shards) + 1;
      const useOrdered = rand(10) < 7;

      let command;
      if (useOrdered) {
        const mode = rand(5);
        if (mode === 0 || !recentSessions.some((s) => s.key === key)) {
          // New ordered launch (revision 1), occasionally with clock skew.
          const seq = (sessionCounters.get(key) ?? 0) + 1;
          sessionCounters.set(key, seq);
          const skew = [0, 0, -5000, 5000, START_WINDOW + 100][rand(5)];
          const sess = { key, id: app.id, user, shard, session: `sess-${seq}-${rand(10000)}`, started: now + skew, rev: 1 };
          recentSessions.push(sess);
          if (recentSessions.length > 40) recentSessions.shift();
          command = { op: "ping", id: app.id, shard, owner: user.id, lease: { session: sess.session, started: sess.started, revision: 1 } };
        } else {
          // Pick a recent session for this (app, user) — possibly stale or out-of-order!
          const candidates = recentSessions.filter((s) => s.key === key);
          const picked = candidates[rand(candidates.length)];
          const op = rand(4) === 0 ? "leave" : "ping";
          const revDelta = [0, 1, 1, 2, -1][rand(5)];
          const revision = Math.max(op === "leave" ? 2 : 1, picked.rev + revDelta);
          if (revision > picked.rev) picked.rev = revision;
          const cmdShard = rand(8) === 0 ? (picked.shard % app.shards) + 1 : picked.shard;
          command = {
            op,
            id: app.id,
            shard: cmdShard,
            owner: user.id,
            lease: { session: picked.session, started: picked.started, revision },
          };
        }
      } else {
        const op = rand(4) === 0 ? "leave" : "ping";
        command = { op, id: app.id, shard };
      }

      // Run system under test.
      const res = db.transactionSync(() => catalog.write(user, command, now));

      // Advance independent reference oracle.
      const v = visits.get(key) ?? { shard: null, seen: null };
      const o = order.get(key) ?? { session: null, started: null, revision: null };
      const ordered = command.lease !== undefined;
      let accepted = true;

      if (ordered) {
        const { session, started, revision } = command.lease;
        const next = command.op === "leave" ? null : revision;
        if (session === o.session) {
          if (
            started !== o.started ||
            command.shard !== v.shard ||
            v.seen === null ||
            o.revision === null ||
            revision <= o.revision
          ) {
            accepted = false;
          } else {
            order.set(key, { session, started, revision: next });
          }
        } else if (
          (command.op === "ping" && revision !== 1) ||
          Math.abs(now - started) > START_WINDOW ||
          (o.session !== null && (started < o.started || (started === o.started && session <= o.session)))
        ) {
          accepted = false;
        } else {
          order.set(key, { session, started, revision: next });
        }
        assert.equal(res.applied, accepted, `step ${step} applied mismatch`);
      } else if (o.revision !== null) {
        if (v.seen !== null && v.seen > now - TTL) {
          accepted = false;
        } else {
          order.set(key, { ...o, revision: null });
        }
      }

      if (accepted) {
        const live = v.seen !== null && v.seen > now - TTL;
        const delta = live ? Math.max(0, Math.min(now - v.seen, TTL)) : 0;
        if (command.op === "leave") {
          if (v.seen !== null && (ordered || v.shard === command.shard)) {
            visits.set(key, { shard: v.shard, seen: null });
            if (delta > 0) {
              usage.playMs += delta;
              usage.appliedPlayEvents += 1;
            }
          }
        } else {
          const isOpen = ordered ? command.lease.revision === 1 : !live;
          visits.set(key, { shard: command.shard, seen: now });
          if (isOpen) usage.opens += 1;
          if (delta > 0) {
            usage.playMs += delta;
            usage.appliedPlayEvents += 1;
          }
        }
      }
    }

    // Periodically check full projection + cached responseBody equivalence + invariants.
    if (step % 15 === 0 || step === 1199) {
      const body = catalog.responseBody(guest, 1024, now);
      const fresh = catalog.read(guest, now);
      assert.equal(body, JSON.stringify({ ...fresh, maxPackageBytes: 1024 }), `cached responseBody mismatch at step ${step}`);

      for (const s of seeds) {
        const row = fresh.listings.find((l) => l.id === s.id);
        const m = modelUsage.get(s.id);
        const rawRow = db.sql.exec("SELECT opens, guest_opens, play_ms FROM app_usage WHERE id = ?", s.id).toArray()[0];
        const actualOpens = (rawRow?.opens ?? 0) + (rawRow?.guest_opens ?? 0);
        const actualPlayMs = rawRow?.play_ms ?? 0;

        assert.equal(row.opens, m.opens + m.guestOpens, `${s.id} opens at step ${step}`);
        assert.equal(actualOpens, m.opens + m.guestOpens);
        assert.equal(actualPlayMs, m.playMs, `${s.id} play_ms at step ${step}`);
        assert.ok(actualPlayMs >= 0 && actualPlayMs <= m.appliedPlayEvents * TTL, `${s.id} play_ms bound`);
        assert.equal(row.playHours, Math.round((m.playMs / 3_600_000) * 10) / 10, `${s.id} playHours rounding`);
      }
    }
  }
});

test("oracle: ordinary play-time renewal keeps shared snapshot warm until playHours ticks, while opens invalidate immediately", (t) => {
  // Oracle: SQLite statement counter proves responseBody uses cached snapshot on
  // small renewal (<0.05h) and refreshes immediately on open or 0.1h crossing.
  const db = catalogDb();
  t.after(db.close);
  let selects = 0;
  const wrappedSql = {
    exec(sql, ...params) {
      if (/^\s*SELECT\b/i.test(sql) && /FROM app_usage/i.test(sql)) selects++;
      return db.sql.exec(sql, ...params);
    },
  };
  const catalog = new Catalog(wrappedSql, seeds);
  const t0 = 1_700_000_000_000;

  // Opening ping -> invalidates cache.
  db.transactionSync(() =>
    catalog.write(alice, { op: "ping", id: "alpha", shard: 1, owner: alice.id, lease: { session: "sess-one1", started: t0, revision: 1 } }, t0),
  );
  selects = 0;
  const first = JSON.parse(catalog.responseBody(guest, 1024, t0));
  assert.equal(selects, 1);
  assert.equal(first.listings[0].opens, 1);
  assert.equal(first.listings[0].playHours, 0);

  // Small renewal (+30s): playHours stays 0 -> cache stays warm (0 projection reads!).
  db.transactionSync(() =>
    catalog.write(alice, { op: "ping", id: "alpha", shard: 1, owner: alice.id, lease: { session: "sess-one1", started: t0, revision: 2 } }, t0 + 30_000),
  );
  selects = 0;
  const second = JSON.parse(catalog.responseBody(guest, 1024, t0 + 30_000));
  assert.equal(selects, 0, "ordinary renewal must not invalidate shared snapshot");
  assert.equal(second.listings[0].playHours, 0);

  // Guest open -> invalidates cache immediately.
  db.transactionSync(() => catalog.open("alpha"));
  selects = 0;
  const third = JSON.parse(catalog.responseBody(guest, 1024, t0 + 31_000));
  assert.equal(selects, 1, "guest open must invalidate shared snapshot");
  assert.equal(third.listings[0].opens, 2);

  // Advance renewals past 180,000 ms (0.05h -> rounds to 0.1h): must invalidate so cache matches read().
  let now = t0 + 30_000;
  for (let rev = 3; rev <= 8; rev++) {
    now += 30_000;
    db.transactionSync(() =>
      catalog.write(alice, { op: "ping", id: "alpha", shard: 1, owner: alice.id, lease: { session: "sess-one1", started: t0, revision: rev } }, now),
    );
  }
  const afterCrossing = JSON.parse(catalog.responseBody(guest, 1024, now));
  assert.equal(afterCrossing.listings[0].playHours, 0.1);
  assert.equal(afterCrossing.listings[0].opens, 2);
});

test("oracle: publish strips spoofed opens/playHours/replays and guest open validates IDs & rate limits", async (t) => {
  // Oracle: server-owned stat keys cannot be injected by publishers; guest open
  // rejects unknown/hidden/invalid IDs without polluting app_usage and honors 429 rate limits.
  const db = catalogDb();
  t.after(db.close);
  const origin = "https://id.test";
  let openCalls = 0;
  const bucketsSeen = [];
  const admitOpen = (key) => {
    bucketsSeen.push(key);
    openCalls += 1;
    return openCalls <= 2;
  };
  const call = (actorArg, cmd, extraHeaders = {}) =>
    storeResponse(
      new Request(
        origin + "/try/store/api",
        cmd
          ? {
              method: "POST",
              headers: { origin, "content-type": "application/json", ...extraHeaders },
              body: JSON.stringify(cmd),
            }
          : {},
      ),
      db,
      actorArg,
      { fetch: () => new Response(null, { status: 404 }) },
      undefined,
      { admitOpen },
    );

  // Publisher tries to spoof opens, playHours, replays, downloads, users, active, peak.
  const spoofListing = {
    kind: "app",
    namespace: alice.id,
    name: "Spoof Test",
    description: "Testing server-owned field stripping",
    platforms: ["Web"],
    version: "1.0",
    topology: "local",
    primaryGenre: "arcade",
    opens: 99999,
    playHours: 888.8,
    replays: 777,
    downloads: 666,
    users: 555,
    active: 444,
    peak: 333,
    shardPeak: 222,
  };
  const pubRes = await call(alice, { op: "publish", listing: spoofListing, filename: "app.html", base64: "YWJj" });
  assert.equal(pubRes.status, 200);
  const { id } = await pubRes.json();

  const listing = (await (await call(guest)).json()).listings.find((x) => x.id === id);
  assert.equal(listing.opens, 0);
  assert.equal(listing.playHours, 0);
  assert.equal(listing.replays, 0);
  assert.equal(listing.downloads, 0);
  assert.equal(listing.users, 0);
  assert.equal(listing.active, 0);
  assert.equal(listing.peak, 0);
  assert.equal(listing.shardPeak, 0);

  // Guest open on unknown ID -> 404 and zero rows created in app_usage for bogus ID.
  const badRes = await call(guest, { op: "open", id: "nonexistent-bogus-id" }, { "x-catalog-bucket": "bucket-a" });
  assert.equal(badRes.status, 404);
  assert.equal(db.sql.exec("SELECT count(*) AS n FROM app_usage WHERE id = 'nonexistent-bogus-id'").toArray()[0].n, 0);

  // Guest open on valid published listing -> 200, opens increments to 1, users stays 0.
  const okRes = await call(guest, { op: "open", id }, { "x-catalog-bucket": "bucket-a" });
  assert.equal(okRes.status, 200);
  assert.deepEqual(await okRes.json(), { id, opened: true });
  assert.deepEqual(bucketsSeen, ["bucket-a", "bucket-a"]);

  const afterOpen = (await (await call(guest)).json()).listings.find((x) => x.id === id);
  assert.equal(afterOpen.opens, 1);
  assert.equal(afterOpen.users, 0);
  assert.equal(afterOpen.active, 0);
  assert.equal(afterOpen.playHours, 0);

  // Third open hits admitOpen rate limit -> 429, opens stays 1.
  const limitedRes = await call(guest, { op: "open", id }, { "x-catalog-bucket": "bucket-a" });
  assert.equal(limitedRes.status, 429);
  const afterLimited = (await (await call(guest)).json()).listings.find((x) => x.id === id);
  assert.equal(afterLimited.opens, 1);

  // Hidden listing rejects guest open with 404.
  openCalls = 0;
  assert.equal((await call(admin, { op: "hide", id, hidden: true })).status, 200);
  assert.equal((await call(guest, { op: "open", id })).status, 404);
});

test("oracle: publicReplayCounts aggregates only ended non-pool runs from D1 runs_public and catalog caches/clears cleanly", async (t) => {
  // Oracle: SQLite runs_public fixture initialized from runsPublicSchemaSql;
  // counts must include only status='ended' rows for non-pool apps and survive reopen.
  const d1 = createD1Sqlite(t);
  await d1.batch(runsPublicSchemaSql.map((sql) => d1.prepare(sql)));

  // Empty table -> empty map.
  assert.deepEqual([...(await publicReplayCounts(d1))], []);
  assert.deepEqual([...(await publicReplayCounts(null))], []);

  insertPublicRun(d1, { runId: "r-alpha-1", appId: "alpha", status: "ended" });
  insertPublicRun(d1, { runId: "r-alpha-2", appId: "alpha", status: "ended" });
  insertPublicRun(d1, { runId: "r-alpha-active", appId: "alpha", status: "active", endedAt: null });
  insertPublicRun(d1, { runId: "r-beta-1", appId: "beta", status: "ended" });
  insertPublicRun(d1, { runId: "r-pool-1", appId: "pool", status: "ended" });

  const counts = await publicReplayCounts(d1);
  assert.equal(counts.get("alpha"), 2);
  assert.equal(counts.get("beta"), 1);
  assert.equal(counts.has("pool"), false);

  const db = catalogDb();
  t.after(db.close);
  const catalog = new Catalog(db.sql, seeds);
  assert.equal(catalog.replayCountsStale(1000, 300_000), true);

  // First update changes values.
  const first = db.transactionSync(() => catalog.setReplayCounts(counts, 1000));
  assert.equal(first.changed, true);
  assert.equal(catalog.replayCountsStale(2000, 300_000), false);
  assert.equal(catalog.replayCountsStale(301_000, 300_000), true);

  const view1 = catalog.read(guest, 2000);
  assert.equal(view1.listings.find((l) => l.id === "alpha").replays, 2);
  assert.equal(view1.listings.find((l) => l.id === "beta").replays, 1);

  // Identical counts -> changed === false.
  const same = db.transactionSync(() => catalog.setReplayCounts(counts, 301_000));
  assert.equal(same.changed, false);

  // Removing beta from counts zeroes it out and removes stale row.
  const reduced = new Map([["alpha", 3]]);
  const second = db.transactionSync(() => catalog.setReplayCounts(reduced, 601_000));
  assert.equal(second.changed, true);

  // Survives Catalog reopen.
  const reopened = new Catalog(db.sql, seeds);
  assert.equal(reopened.replayCountsStale(602_000, 300_000), false);
  const view2 = reopened.read(guest, 602_000);
  assert.equal(view2.listings.find((l) => l.id === "alpha").replays, 3);
  assert.equal(view2.listings.find((l) => l.id === "beta").replays, 0);
});

test("oracle: storeResponse refreshes D1 replay counts non-blockingly via waitUntil and degrades gracefully on D1 failure", async (t) => {
  // Oracle: GET must resolve before the pending D1 promise resolves, update replays
  // once waitUntil finishes, and keep serving 200 with cached counts if D1 fails later.
  const db = catalogDb();
  t.after(db.close);
  const d1 = createD1Sqlite(t);
  await d1.batch(runsPublicSchemaSql.map((sql) => d1.prepare(sql)));
  insertPublicRun(d1, { runId: "r-chess-1", appId: "chess", status: "ended" });
  insertPublicRun(d1, { runId: "r-chess-2", appId: "chess", status: "ended" });

  let releaseD1;
  const gate = new Promise((resolve) => {
    releaseD1 = resolve;
  });
  let d1Calls = 0;
  let shouldFail = false;
  const controlledD1 = {
    prepare(sql) {
      const inner = d1.prepare(sql);
      return {
        bind(...args) {
          inner.bind(...args);
          return this;
        },
        async all() {
          d1Calls += 1;
          await gate;
          if (shouldFail) throw new Error("D1 temporarily unreachable");
          return inner.all();
        },
        _sql: sql,
      };
    },
    batch: (stmts) => d1.batch(stmts),
  };

  let clock = 10_000;
  const pending = [];
  const waitUntil = (p) => pending.push(p);
  const href = "https://id.test/try/store/api";

  // First GET returns immediately while D1 query is still gated!
  const res1 = await storeResponse(new Request(href), db, guest, undefined, undefined, {
    graph: controlledD1,
    waitUntil,
    replayTtlMs: 60_000,
    now: () => clock,
  });
  assert.equal(res1.status, 200);
  const body1 = await res1.json();
  assert.equal(body1.listings.find((l) => l.id === "chess").replays, 0);
  assert.equal(pending.length, 1, "background refresh must be queued via waitUntil");

  // Concurrent GET while refresh is in-flight must NOT fire a duplicate D1 query.
  const resConcurrent = await storeResponse(new Request(href), db, guest, undefined, undefined, {
    graph: controlledD1,
    waitUntil,
    replayTtlMs: 60_000,
    now: () => clock,
  });
  assert.equal(resConcurrent.status, 200);
  assert.equal(pending.length, 1);

  // Release D1 and await background task.
  releaseD1();
  await Promise.all(pending);
  assert.equal(d1Calls, 1);

  // Next GET sees refreshed replay counts (2 for chess).
  const res2 = await storeResponse(new Request(href), db, guest, undefined, undefined, {
    graph: controlledD1,
    waitUntil,
    replayTtlMs: 60_000,
    now: () => clock + 1000,
  });
  assert.equal(res2.status, 200);
  const body2 = await res2.json();
  assert.equal(body2.listings.find((l) => l.id === "chess").replays, 2);
  assert.equal(pending.length, 1, "fresh cache must not re-query D1");

  // Advance past TTL and simulate D1 outage -> GET still 200 and preserves cached count = 2.
  clock += 120_000;
  shouldFail = true;
  const res3 = await storeResponse(new Request(href), db, guest, undefined, undefined, {
    graph: controlledD1,
    waitUntil,
    replayTtlMs: 60_000,
    now: () => clock,
  });
  assert.equal(res3.status, 200);
  await Promise.all(pending);
  const body3 = await res3.json();
  assert.equal(body3.listings.find((l) => l.id === "chess").replays, 2);
});
