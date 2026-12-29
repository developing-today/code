import assert from "node:assert/strict";
import { after, before, describe, test } from "node:test";

import {
  closeSharedBrowser,
  createActors,
  createDirectCatalog,
  createStoreHarness,
  inspectVisibleStatsStrip,
  launchSharedBrowser,
  makeLeave,
  makePing,
  openPage,
  seedPublicRuns,
  startLaunchpadServer,
  waitForStoreReady,
} from "./harness.mjs";

describe("Tier 2 — M2 Boundaries, Corner Cases & Robustness (Features #5–#10)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  // ---------------------------------------------------------------------------
  // Feature #5 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F05][T2] detail page stats strip handles zero-usage app cleanly (0 / 0.0 with no NaN/undefined)", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=chess",
    });
    await waitForStoreReady(page);

    const strip = await inspectVisibleStatsStrip(page);
    assertNoPageErrors();
    assert.equal(strip.found, true, "Zero-usage app must still render visible stats strip");
    assert.match(strip.text, /\bopens?\b/i);
    assert.match(strip.text, /\breplays?\b/i);
    assert.doesNotMatch(strip.text, /\bNaN\b|\bundefined\b|\bnull\b/);
  });

  test("[F05][T2] detail page stats strip renders multi-user/multi-open/multi-replay counts without layout collapse", async (t) => {
    const server = await startLaunchpadServer(t);
    const { alice, bob, carol } = server.actors;
    const t0 = Date.now() - 60_000;
    for (let i = 0; i < 12; i++) {
      const actor = [alice, bob, carol][i % 3];
      await server.postOp(makePing("chess", actor, `multi-sess-${i}`, t0 + i * 100, 1), actor);
      await server.postOp(makeLeave("chess", actor, `multi-sess-${i}`, t0 + i * 100, 2), actor);
    }
    seedPublicRuns(
      server.d1,
      Array.from({ length: 15 }, (_, i) => ({
        app_id: "chess",
        owner: alice.id,
        status: "ended",
        score: 100 + i,
      })),
    );
    await server.getCatalog();
    await server.flushWaitUntil();

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=chess",
    });
    await waitForStoreReady(page);

    const info = await inspectVisibleStatsStrip(page);
    assertNoPageErrors();
    assert.equal(info.found, true, "Visible stats strip must be present");
    assert.ok(info.height > 0 && info.height < 600, `Unexpected stats strip height: ${info.height}`);
    assert.ok(info.text.includes("12"), `Expected 12 opens in stats strip, got: ${info.text}`);
    assert.doesNotMatch(info.text, /\bNaN\b|\bundefined\b/);
  });

  test("[F05][T2] guest session viewing #detail sees the visible stats strip cleanly with zero page errors", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.guest });
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=chess" },
    );
    await waitForStoreReady(page);

    const strip = await inspectVisibleStatsStrip(page);
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(strip.found, true, "Guest session must see visible stats strip outside collapsed <details>");
    assert.match(strip.text, /\bopens?\b/i);
    assert.match(strip.text, /\b(users?|players?)\b/i);
    assert.match(strip.text, /\breplays?\b/i);
  });

  test("[F05][T2] detail page stats strip safely escapes published listing with special characters in title/description", async (t) => {
    const server = await startLaunchpadServer(t);
    const pub = await server.postOp(
      {
        op: "publish",
        listing: {
          kind: "app",
          namespace: server.actors.alice.id,
          name: "Safe <Stats> & Co",
          description: "Desc with <b>tags</b> & quotes",
          platforms: ["Web"],
          version: "1.0.0",
          topology: "local",
          primaryGenre: "puzzle",
        },
        filename: "app.html",
        base64: Buffer.from("<!doctype html><title>safe</title>").toString("base64"),
      },
      server.actors.alice,
    );
    assert.equal(pub.status, 200);
    const newId = pub.body.id;

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: `/try/store/?id=${encodeURIComponent(newId)}`,
    });
    await waitForStoreReady(page);

    const hasInjectedBold = await page.evaluate(() =>
      Array.from(document.querySelectorAll("#detail b")).some(
        (b) => (b.textContent || "").trim() === "tags",
      ),
    );
    const strip = await inspectVisibleStatsStrip(page);

    assertNoPageErrors();
    assert.equal(hasInjectedBold, false, "HTML in description must not be injected");
    assert.equal(strip.found, true, "Published listing must also display visible stats strip");
  });

  test("[F05][T2] switching rapidly between detail pages updates visible stats strip accurately per app", async (t) => {
    const server = await startLaunchpadServer(t);
    const { alice } = server.actors;
    const t0 = Date.now() - 30_000;
    for (let i = 0; i < 7; i++) {
      await server.postOp(makePing("chess", alice, `switch-sess-${i}`, t0 + i * 100, 1), alice);
      await server.postOp(makeLeave("chess", alice, `switch-sess-${i}`, t0 + i * 100, 2), alice);
    }

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=chess",
    });
    await waitForStoreReady(page);

    const chessStrip = await inspectVisibleStatsStrip(page);
    assert.equal(chessStrip.found, true);
    assert.ok(chessStrip.text.includes("7"), `Expected chess visible stats strip to include 7 opens: ${chessStrip.text}`);

    await page.goto(`${server.baseUrl}/try/store/?id=sokoban`, { waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);
    const sokoStrip = await inspectVisibleStatsStrip(page);
    assertNoPageErrors();
    assert.equal(sokoStrip.found, true);
    assert.equal(/\b7\b/.test(sokoStrip.text), false, "chess opens=7 must not bleed onto sokoban");
  });

  // ---------------------------------------------------------------------------
  // Feature #6 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F06][T2] publishing a listing with forged opens: 99999 strips opens and initializes to 0", async (t) => {
    const h = createStoreHarness(t);
    const pub = await h.publishApp({ opens: 99999 }, h.actors.alice);
    assert.equal(pub.status, 200);
    const { body } = await h.getCatalog(h.actors.alice);
    const item = body.listings.find((x) => x.id === pub.body.id);
    assert.ok(item);
    assert.equal(item.opens, 0, `Forged opens must be stripped to 0, got ${item.opens}`);
  });

  test("[F06][T2] stale/out-of-order lease ping from superseded session does NOT inflate opens", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;

    dc.write(actors.alice, makePing("chess", actors.alice, "sess-new", t0 + 5000, 1), t0 + 5000);
    // Older session arrives late — must be rejected/ignored for opens!
    const stale = dc.write(
      actors.alice,
      makePing("chess", actors.alice, "sess-old", t0, 1),
      t0 + 6000,
    );
    assert.equal(stale.applied, false);

    const chess = dc.read(actors.alice, t0 + 7000).listings.find((x) => x.id === "chess");
    assert.equal(chess.opens, 1, `Stale lease must not inflate opens beyond 1, got ${chess.opens}`);
  });

  test("[F06][T2] ping/open for nonexistent app ID returns 404 or 400 and does not create phantom listing", async (t) => {
    const h = createStoreHarness(t);
    const beforeCount = (await h.getCatalog()).body.listings.length;
    const res = await h.postOp(
      makePing("does-not-exist-app-xyz", h.actors.alice, "s1", Date.now(), 1),
      h.actors.alice,
    );
    assert.ok(res.status === 404 || res.status === 400, `Expected 404/400, got ${res.status}`);
    const afterListings = (await h.getCatalog()).body.listings;
    assert.equal(afterListings.length, beforeCount);
    assert.equal(afterListings.some((x) => x.id === "does-not-exist-app-xyz"), false);
  });

  test("[F06][T2] cross-origin POST /try/store/api ping is rejected with HTTP 403", async (t) => {
    const h = createStoreHarness(t);
    const res = await h.postOp(
      makePing("chess", h.actors.alice, "s1", Date.now(), 1),
      h.actors.alice,
      { origin: "https://evil.example" },
    );
    assert.equal(res.status, 403);
    const chess = (await h.getCatalog()).body.listings.find((x) => x.id === "chess");
    assert.equal(chess.opens, 0, "Rejected cross-origin ping must not increment opens");
  });

  test("[F06][T2] repeated guest launches in Chromium increment opens monotonically without 403 or affecting other apps", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.guest });
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=sokoban",
    });
    await waitForStoreReady(page);

    for (let i = 0; i < 2; i++) {
      await page.click("#launch");
      await page.waitForSelector("#player[open]");
      await page.waitForTimeout(350);
      await page.click("#stop");
      await page.waitForTimeout(200);
    }

    const { body } = await server.getCatalog(actors.guest);
    const sokoban = body.listings.find((x) => x.id === "sokoban");
    const tripCost = body.listings.find((x) => x.id === "trip-cost");
    assertNoPageErrors();
    assert.equal(sokoban.opens, 2, `Two guest launches of sokoban should yield opens === 2, got ${sokoban.opens}`);
    assert.equal(tripCost.opens, 0, "Guest launch of sokoban must not modify trip-cost.opens");
  });

  // ---------------------------------------------------------------------------
  // Feature #7 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F07][T2] abandoned-tab 10-hour gap between pings caps accrued play_ms (never fabricates 10.0h)", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const tenHours = 10 * 3_600_000;

    dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, 1), t0);
    dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, 2), t0 + tenHours);
    dc.write(actors.alice, makeLeave("chess", actors.alice, "s1", t0, 3), t0 + tenHours + 1000);

    const chess = dc.read(actors.alice, t0 + tenHours + 2000).listings.find((x) => x.id === "chess");
    assert.equal(typeof chess.playHours, "number");
    assert.ok(
      chess.playHours <= 0.1,
      `10-hour abandoned-tab gap must be capped (<= 90s TTL -> <=0.1h), got ${chess.playHours}`,
    );
  });

  test("[F07][T2] clock reversal (renewal timestamp < previous seen) adds 0 and never decreases playHours", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const step = 30_000;
    let rev = 1;

    // Accumulate 12 minutes = 0.2h first.
    dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, rev++), t0);
    for (let i = 1; i <= 24; i++) {
      dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, rev++), t0 + i * step);
    }
    const peakTime = t0 + 24 * step;
    const before = dc.read(actors.alice, peakTime).listings.find((x) => x.id === "chess").playHours;
    assert.equal(before, 0.2);

    // Now send renewal with backwards clock (5 minutes earlier) and leave.
    dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, rev++), peakTime - 300_000);
    dc.write(actors.alice, makeLeave("chess", actors.alice, "s1", t0, rev++), peakTime - 290_000);

    const after = dc.read(actors.alice, peakTime + 1000).listings.find((x) => x.id === "chess").playHours;
    assert.equal(after, before, `Clock reversal must never subtract playHours (before=${before}, after=${after})`);
  });

  test("[F07][T2] publishing a listing with forged playHours: 123.4 strips playHours and initializes to 0", async (t) => {
    const h = createStoreHarness(t);
    const pub = await h.publishApp({ playHours: 123.4 }, h.actors.alice);
    assert.equal(pub.status, 200);
    const item = (await h.getCatalog()).body.listings.find((x) => x.id === pub.body.id);
    assert.equal(item.playHours, 0, `Forged playHours must be stripped to 0, got ${item.playHours}`);
  });

  test("[F07][T2] stale/rejected lease renewal from superseded session does NOT add playHours", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const step = 30_000;

    dc.write(actors.alice, makePing("chess", actors.alice, "old", t0, 1), t0);
    dc.write(actors.alice, makePing("chess", actors.alice, "new", t0 + 1000, 1), t0 + 1000);

    // Send 24 stale renewals for "old" session spanning 12 minutes — all must be ignored!
    for (let i = 1; i <= 24; i++) {
      const r = dc.write(
        actors.alice,
        makePing("chess", actors.alice, "old", t0, i + 1),
        t0 + i * step,
      );
      assert.equal(r.applied, false);
    }
    const chess = dc.read(actors.alice, t0 + 25 * step).listings.find((x) => x.id === "chess");
    assert.equal(chess.playHours, 0, `Stale lease renewals must not accrue playHours, got ${chess.playHours}`);
  });

  test("[F07][T2] short sub-minute session (30s) produces valid 0 playHours (never NaN or negative)", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;

    dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, 1), t0);
    dc.write(actors.alice, makeLeave("chess", actors.alice, "s1", t0, 2), t0 + 30_000);

    const chess = dc.read(actors.alice, t0 + 31_000).listings.find((x) => x.id === "chess");
    assert.equal(typeof chess.playHours, "number");
    assert.ok(Number.isFinite(chess.playHours) && chess.playHours >= 0);
    assert.equal(chess.playHours, 0);
  });

  // ---------------------------------------------------------------------------
  // Feature #8 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F08][T2] publishing a listing with forged replays: 42 strips replays and initializes to 0", async (t) => {
    const h = createStoreHarness(t);
    const pub = await h.publishApp({ replays: 42 }, h.actors.alice);
    assert.equal(pub.status, 200);
    const item = (await h.getCatalog()).body.listings.find((x) => x.id === pub.body.id);
    assert.equal(item.replays, 0, `Forged replays must be stripped to 0, got ${item.replays}`);
  });

  test("[F08][T2] throwing/unavailable D1 GRAPH binding degrades gracefully to replays === 0 without breaking GET /try/store/api", async (t) => {
    const brokenD1 = {
      prepare() {
        throw new Error("D1 simulated outage");
      },
      async batch() {
        throw new Error("D1 simulated outage");
      },
    };
    const h = createStoreHarness(t, { d1: brokenD1 });
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200, "GET /try/store/api must stay 200 even if D1 GRAPH throws");
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.replays, 0, "Unavailable D1 must degrade gracefully to replays === 0");
  });

  test("[F08][T2] empty runs_public table returns replays === 0 for every listing", async (t) => {
    const h = createStoreHarness(t);
    await h.getCatalog();
    await h.flushWaitUntil();
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    for (const item of body.listings) {
      assert.equal(item.replays, 0);
    }
  });

  test("[F08][T2] runs_public rows for unknown/deleted app IDs are ignored safely without crashing GET /try/store/api", async (t) => {
    const h = createStoreHarness(t);
    seedPublicRuns(h.d1, [
      { app_id: "deleted-phantom-app-1", status: "ended" },
      { app_id: "deleted-phantom-app-2", status: "ended" },
      { app_id: "chess", status: "ended" },
    ]);
    await h.getCatalog();
    await h.flushWaitUntil();
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    assert.equal(body.listings.find((x) => x.id === "chess").replays, 1);
    assert.equal(body.listings.some((x) => x.id === "deleted-phantom-app-1"), false);
  });

  test("[F08][T2] non-ended runs in runs_public never cause negative counts or break ended-run counting", async (t) => {
    const h = createStoreHarness(t);
    seedPublicRuns(h.d1, [
      { app_id: "chess", status: "ended" },
      { app_id: "chess", status: "ended" },
      { app_id: "chess", status: "active", ended_at: null },
    ]);
    await h.getCatalog();
    await h.flushWaitUntil();
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    const chess = body.listings.find((x) => x.id === "chess");
    assert.ok(
      Number.isInteger(chess.replays) && chess.replays >= 2 && chess.replays <= 3,
      `Expected ended replay count 2 (or <=3 if counting all rows), got ${chess.replays}`,
    );
  });

  // ---------------------------------------------------------------------------
  // Feature #9 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F09][T2] guest app launch does NOT pollute signed-in unique users count", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.guest });
    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=sokoban",
    });
    await waitForStoreReady(page);

    await page.click("#launch");
    await page.waitForSelector("#player[open]");
    await page.waitForTimeout(450);

    const { body } = await server.getCatalog(actors.guest);
    const sokoban = body.listings.find((x) => x.id === "sokoban");
    assertNoPageErrors();
    assert.equal(sokoban.opens, 1, "Guest launch must increment opens to 1");
    assert.equal(sokoban.users, 0, "Guest launch must NOT pollute signed-in unique users");
  });

  test("[F09][T2] publishing a listing with forged users: 500 strips users and initializes to 0", async (t) => {
    const h = createStoreHarness(t);
    const pub = await h.publishApp({ users: 500, opens: 500 }, h.actors.alice);
    assert.equal(pub.status, 200);
    const item = (await h.getCatalog()).body.listings.find((x) => x.id === pub.body.id);
    assert.equal(item.users, 0);
    assert.equal(item.opens, 0);
  });

  test("[F09][T2] single-user rapid ping/leave/re-ping churn never inflates users above 1 while tracking opens", async (t) => {
    const h = createStoreHarness(t);
    const t0 = Date.now();
    for (let i = 1; i <= 5; i++) {
      await h.postOp(makePing("chess", h.actors.alice, `churn-${i}`, t0 + i * 100, 1), h.actors.alice);
      await h.postOp(makeLeave("chess", h.actors.alice, `churn-${i}`, t0 + i * 100, 2), h.actors.alice);
    }
    const chess = (await h.getCatalog()).body.listings.find((x) => x.id === "chess");
    assert.equal(chess.users, 1);
    assert.equal(chess.opens, 5);
    assert.equal(chess.active, 0);
  });

  test("[F09][T2] lease expiry past TTL drops active to 0 while preserving lifetime users and opens", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, 1), t0);

    const activeSnap = dc.read(actors.alice, t0 + 10_000).listings.find((x) => x.id === "chess");
    assert.equal(activeSnap.active, 1);
    assert.equal(activeSnap.users, 1);
    assert.equal(activeSnap.opens, 1);

    // Advance past 90s TTL without leave.
    const expiredSnap = dc.read(actors.alice, t0 + 120_000).listings.find((x) => x.id === "chess");
    assert.equal(expiredSnap.active, 0);
    assert.equal(expiredSnap.users, 1);
    assert.equal(expiredSnap.opens, 1);
  });

  test("[F09][T2] multi-shard visits by the same user count as 1 unique user", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t, [
      {
        id: "sharded-world",
        namespace: "id",
        name: "Sharded World",
        title: "Sharded World",
        description: "Multi-shard world",
        version: "1.0.0",
        platforms: ["Web"],
        topology: "sharded",
        shards: 4,
        primaryGenre: "sandbox",
        genres: ["sandbox"],
      },
    ]);
    const t0 = 1_700_000_000_000;
    dc.write(actors.alice, makePing("sharded-world", actors.alice, "s1", t0, 1, 1), t0);
    dc.write(actors.alice, makeLeave("sharded-world", actors.alice, "s1", t0, 2, 1), t0 + 5000);
    dc.write(actors.alice, makePing("sharded-world", actors.alice, "s2", t0 + 6000, 1, 2), t0 + 6000);

    const item = dc.read(actors.alice, t0 + 7000).listings.find((x) => x.id === "sharded-world");
    assert.equal(item.users, 1);
    assert.equal(item.opens, 2);
  });

  // ---------------------------------------------------------------------------
  // Feature #10 Boundaries (5 tests)
  // ---------------------------------------------------------------------------
  test("[F10][T2] standalone /try/player/?app=sokoban as guest increments opens once without polluting unique users", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.guest });
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/player/?app=sokoban" },
    );
    await page
      .waitForFunction(() => document.body.dataset.state === "ready", undefined, { timeout: 5000 })
      .catch(() => {});
    await page.waitForTimeout(400);

    const sokoban = (await server.getCatalog(actors.guest)).body.listings.find((x) => x.id === "sokoban");
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(sokoban.opens, 1, "Standalone guest player must increment opens to 1");
    assert.equal(sokoban.users, 0, "Standalone guest player must not pollute signed-in users");
  });

  test("[F10][T2] standalone /try/player/ with unknown ?app=nonexistent-xyz does not send bogus presence or crash", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/player/?app=nonexistent-xyz-999" },
    );
    await page.waitForTimeout(600);

    const bogusPosts = server.requests.filter(
      (r) => r.method === "POST" && r.body?.id === "nonexistent-xyz-999",
    );
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(bogusPosts.length, 0, "Unknown ?app= must not emit bogus presence ping");
  });

  test("[F10][T2] standalone /try/player/?app=sokoban handles 503 /try/store/api gracefully without crashing player boot", async (t) => {
    const server = await startLaunchpadServer(t, {
      apiOverride: async () => Response.json({ error: "Store unavailable" }, { status: 503 }),
    });
    const { page, consoleErrors, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/player/?app=sokoban" },
    );
    await page
      .waitForFunction(() => document.body.dataset.state === "ready", undefined, { timeout: 5000 })
      .catch(() => {});
    await page.waitForTimeout(300);

    const bootState = await page.evaluate(() => ({
      state: document.body.dataset.state,
      title: (document.querySelector("#title")?.textContent || "").trim(),
    }));
    const moduleErrors = consoleErrors.filter((m) => /Failed to load module script/i.test(m));

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.deepEqual(moduleErrors, [], `Player must load with zero module errors: ${moduleErrors.join(" | ")}`);
    assert.equal(bootState.state, "ready", `Player must reach state='ready' despite 503 store API (got '${bootState.state}')`);
    assert.notEqual(bootState.title, "Launchpad player", "#title must reflect loaded app, not static HTML fallback");
    assert.match(bootState.title, /sokoban/i, `Expected #title to match Sokoban, got "${bootState.title}"`);
  });

  test("[F10][T2] closing /try/store/ player modal (#stop) sends leave and drops active to 0 while keeping opens === 1", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=sokoban" },
    );
    await waitForStoreReady(page);

    await page.click("#launch");
    await page.waitForSelector("#player[open]");
    await page.waitForTimeout(600);
    const during = (await server.getCatalog()).body.listings.find((x) => x.id === "sokoban");
    assert.equal(during.active, 1);
    assert.equal(during.opens, 1);

    await page.click("#stop");
    await page.waitForTimeout(400);
    const afterStop = (await server.getCatalog()).body.listings.find((x) => x.id === "sokoban");
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(afterStop.active, 0);
    assert.equal(afterStop.opens, 1);
  });

  test("[F10][T2] standalone /try/player/?app=trip-cost sends presence for utility apps as well as games", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/player/?app=trip-cost" },
    );
    await page
      .waitForFunction(() => document.body.dataset.state === "ready", undefined, { timeout: 5000 })
      .catch(() => {});
    await page.waitForTimeout(400);

    const playerState = await page.evaluate(() => document.body.dataset.state);
    const trip = (await server.getCatalog()).body.listings.find((x) => x.id === "trip-cost");
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(playerState, "ready", "Standalone /try/player/?app=trip-cost must boot to state='ready'");
    assert.equal(trip.opens, 1, "Standalone utility player must send presence and increment opens to 1");
    assert.equal(trip.active, 1);
  });
});
