import assert from "node:assert/strict";
import { after, before, describe, test } from "node:test";

import {
  closeSharedBrowser,
  createActors,
  createDirectCatalog,
  createStoreHarness,
  launchSharedBrowser,
  makeLeave,
  makePing,
  openPage,
  seedPublicRuns,
  startLaunchpadServer,
  waitForStoreReady,
} from "./harness.mjs";

async function seedAppActivityOnServer(server, appId) {
  const { alice, bob, carol } = server.actors;
  const t0 = Date.now() - 60_000;
  // 3 distinct users, 7 total opens, 11 public replays (distinct counts that cannot match prose).
  const sessions = [
    [alice, "seed-a-01"],
    [alice, "seed-a-02"],
    [alice, "seed-a-03"],
    [bob, "seed-b-01"],
    [bob, "seed-b-02"],
    [carol, "seed-c-01"],
    [carol, "seed-c-02"],
  ];
  for (let i = 0; i < sessions.length; i++) {
    const [actor, sid] = sessions[i];
    await server.postOp(makePing(appId, actor, sid, t0 + i * 100, 1), actor);
    await server.postOp(makeLeave(appId, actor, sid, t0 + i * 100, 2), actor);
  }
  seedPublicRuns(
    server.d1,
    Array.from({ length: 11 }, (_, i) => ({
      app_id: appId,
      owner: [alice, bob, carol][i % 3].id,
      status: "ended",
      score: 200 + i * 10,
    })),
  );
}

async function inspectVisibleStatsStrip(page) {
  return page.evaluate(() => {
    const detail = document.querySelector("#detail");
    if (!detail) return { found: false, text: "", rect: null, insideCollapsedDetails: null };
    const candidates = Array.from(detail.querySelectorAll("dl, ul, div, section, aside, p")).filter((el) => {
      if (el.closest("details:not([open])")) return false;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return false;
      const txt = (el.textContent || "").replace(/\s+/g, " ").trim();
      // Compact stats container (not the entire article prose) containing numeric stats & labels.
      if (txt.length === 0 || txt.length > 400) return false;
      const hasOpens = /\bopens?\b/i.test(txt);
      const hasUsers = /\busers?\b/i.test(txt);
      const hasHours = /\b(hours?|play\s*time|played)\b/i.test(txt);
      const hasReplays = /\breplays?\b/i.test(txt);
      const hasDigit = /\d/.test(txt);
      return hasDigit && [hasOpens, hasUsers, hasHours, hasReplays].filter(Boolean).length >= 3;
    });
    const best = candidates.sort((a, b) => (a.textContent || "").length - (b.textContent || "").length)[0];
    return {
      found: Boolean(best),
      text: best ? (best.textContent || "").replace(/\s+/g, " ").trim() : "",
      rect: best ? best.getBoundingClientRect().toJSON() : null,
      insideCollapsedDetails: best ? Boolean(best.closest("details:not([open])")) : null,
    };
  });
}

describe("Tier 1 — M2 Usage Stats & Presence (Features #5–#10)", () => {
  let browser;

  before(async () => {
    browser = await launchSharedBrowser();
  });

  after(async () => {
    await closeSharedBrowser(browser);
  });

  // ---------------------------------------------------------------------------
  // Feature #5: Visible Stats Strip (5 tests)
  // ---------------------------------------------------------------------------
  test("[F05][T1] detail page (#detail) renders stats visibly outside collapsed <details> (height > 0)", async (t) => {
    const server = await startLaunchpadServer(t);
    await seedAppActivityOnServer(server, "chess");

    const { body } = await server.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(typeof chess.opens, "number", "chess.opens must be numeric");

    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=chess" },
    );
    await waitForStoreReady(page);

    const visibility = await inspectVisibleStatsStrip(page);

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.ok(
      visibility.found,
      "Expected visible stats strip inside #detail outside collapsed <details> displaying users/opens/playHours/replays",
    );
    assert.equal(visibility.insideCollapsedDetails, false);
    assert.ok(visibility.rect.height > 0 && visibility.rect.width > 0);
  });

  test("[F05][T1] visible stats strip displays unique users, total opens, hours of play, and saved replays", async (t) => {
    const server = await startLaunchpadServer(t);
    await seedAppActivityOnServer(server, "chess");

    const { body } = await server.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.opens, 7, "chess.opens must equal seeded 7");
    assert.equal(chess.users, 3, "chess.users must equal seeded 3");
    assert.equal(typeof chess.playHours, "number", "chess.playHours must be numeric");
    assert.equal(chess.replays, 11, "chess.replays must equal seeded 11");

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=chess",
    });
    await waitForStoreReady(page);

    const strip = await inspectVisibleStatsStrip(page);

    assertNoPageErrors();
    assert.equal(strip.found, true, "Visible stats strip must be present outside collapsed <details>");
    assert.match(strip.text, /\bopens?\b/i, "Stats strip must label total opens");
    assert.match(strip.text, /\busers?\b/i, "Stats strip must label unique users");
    assert.match(strip.text, /\b(hours?|play\s*time|played)\b/i, "Stats strip must label hours of play");
    assert.match(strip.text, /\breplays?\b/i, "Stats strip must label saved/public replays");
    assert.ok(strip.text.includes("7"), `Stats strip must render opens=7, got: ${strip.text}`);
    assert.ok(strip.text.includes("3"), `Stats strip must render users=3, got: ${strip.text}`);
    assert.ok(strip.text.includes("11"), `Stats strip must render replays=11, got: ${strip.text}`);
  });

  test("[F05][T1] visible stats strip reflects live updated stats after new opens and page reload", async (t) => {
    const server = await startLaunchpadServer(t);
    const { alice, bob, carol } = server.actors;
    const t0 = Date.now() - 30_000;
    await server.postOp(makePing("sokoban", alice, "reload-01", t0, 1), alice);
    await server.postOp(makeLeave("sokoban", alice, "reload-01", t0, 2), alice);

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=sokoban",
    });
    await waitForStoreReady(page);

    const beforeStrip = await inspectVisibleStatsStrip(page);
    assert.equal(beforeStrip.found, true, "Initial detail view must render visible stats strip");

    // Mutate stats via 2 more users/opens, then reload.
    await server.postOp(makePing("sokoban", bob, "reload-02", t0 + 1000, 1), bob);
    await server.postOp(makeLeave("sokoban", bob, "reload-02", t0 + 1000, 2), bob);
    await server.postOp(makePing("sokoban", carol, "reload-03", t0 + 2000, 1), carol);
    await server.postOp(makeLeave("sokoban", carol, "reload-03", t0 + 2000, 2), carol);

    await page.reload({ waitUntil: "domcontentloaded" });
    await waitForStoreReady(page);

    const { body } = await server.getCatalog();
    const soko = body.listings.find((x) => x.id === "sokoban");
    assert.equal(soko.opens, 3);
    assert.equal(soko.users, 3);

    const afterStrip = await inspectVisibleStatsStrip(page);
    assertNoPageErrors();
    assert.equal(afterStrip.found, true);
    assert.ok(afterStrip.text.includes("3"), `Expected updated stat value 3 in stats strip, got: ${afterStrip.text}`);
  });

  test("[F05][T1] stats remain prominently visible while <details class='specs'> stays collapsed by default", async (t) => {
    const server = await startLaunchpadServer(t);
    await seedAppActivityOnServer(server, "chess");

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=chess",
    });
    await waitForStoreReady(page);

    const specsOpen = await page.evaluate(() => {
      const specs = document.querySelector("#detail details.specs");
      return specs ? specs.open : null;
    });
    const strip = await inspectVisibleStatsStrip(page);

    assertNoPageErrors();
    assert.notEqual(specsOpen, true, "<details class='specs'> should remain collapsed by default");
    assert.equal(
      strip.found,
      true,
      "Stats strip must be rendered visibly outside collapsed <details class='specs'>",
    );
  });

  test("[F05][T1] list cards render cleanly alongside M2 stats with zero NaN or undefined strings", async (t) => {
    const server = await startLaunchpadServer(t);
    await seedAppActivityOnServer(server, "chess");

    const { body } = await server.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(typeof chess.opens, "number", "M2 stats must be present in API before validating card render");

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/",
    });
    await waitForStoreReady(page);

    const cardTexts = await page.$$eval("#cards button", (els) =>
      els.slice(0, 40).map((b) => (b.textContent || "").trim()),
    );
    assertNoPageErrors();
    assert.ok(cardTexts.length > 0);
    for (const txt of cardTexts) {
      assert.doesNotMatch(txt, /\bNaN\b|\bundefined\b/, `Broken card text: ${txt}`);
    }
  });

  // ---------------------------------------------------------------------------
  // Feature #6: Total Opens (5 tests)
  // ---------------------------------------------------------------------------
  test("[F06][T1] GET /try/store/api exposes non-negative integer opens (initially 0) on every listing", async (t) => {
    const h = createStoreHarness(t);
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    assert.ok(body.listings.length > 0);
    for (const item of body.listings) {
      assert.equal(typeof item.opens, "number", `${item.id}.opens must be a number`);
      assert.ok(Number.isInteger(item.opens) && item.opens >= 0, `${item.id}.opens must be non-negative int`);
      assert.equal(item.opens, 0, `${item.id}.opens should initialize to 0`);
    }
  });

  test("[F06][T1] signed-in opening lease ping (rev 1) increments opens by 1 immediately in GET /try/store/api", async (t) => {
    const h = createStoreHarness(t);
    const t0 = Date.now();
    const pingRes = await h.postOp(makePing("chess", h.actors.alice, "sess-1", t0, 1), h.actors.alice);
    assert.equal(pingRes.status, 200);

    const { body } = await h.getCatalog(h.actors.alice);
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.opens, 1, "Opening lease ping (rev 1) must immediately increment opens to 1");
  });

  test("[F06][T1] renewal pings (rev 2+) and leave on the same session do NOT double-count opens", async (t) => {
    const h = createStoreHarness(t);
    const t0 = Date.now();
    await h.postOp(makePing("chess", h.actors.alice, "sess-1", t0, 1), h.actors.alice);
    await h.postOp(makePing("chess", h.actors.alice, "sess-1", t0, 2), h.actors.alice);
    await h.postOp(makePing("chess", h.actors.alice, "sess-1", t0, 3), h.actors.alice);
    await h.postOp(makeLeave("chess", h.actors.alice, "sess-1", t0, 4), h.actors.alice);

    const { body } = await h.getCatalog(h.actors.alice);
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.opens, 1, "Renewals and leave must not increment opens beyond 1");
  });

  test("[F06][T1] second distinct session by same signed-in user increments opens to 2 while unique users stays 1", async (t) => {
    const h = createStoreHarness(t);
    const t0 = Date.now();
    await h.postOp(makePing("chess", h.actors.alice, "sess-1", t0, 1), h.actors.alice);
    await h.postOp(makeLeave("chess", h.actors.alice, "sess-1", t0, 2), h.actors.alice);
    await h.postOp(makePing("chess", h.actors.alice, "sess-2", t0 + 5000, 1), h.actors.alice);
    await h.postOp(makeLeave("chess", h.actors.alice, "sess-2", t0 + 5000, 2), h.actors.alice);

    const { body } = await h.getCatalog(h.actors.alice);
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.opens, 2, "Two distinct sessions must produce opens === 2");
    assert.equal(chess.users, 1, "Same signed-in user must stay users === 1");
  });

  test("[F06][T1] guest user launching an app in headless Chromium increments total opens by 1", async (t) => {
    const actors = createActors();
    const server = await startLaunchpadServer(t, { actor: actors.guest });
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=chess" },
    );
    await waitForStoreReady(page);
    server.clearRequests();

    await page.click("#launch");
    await page.waitForSelector("#player[open]");
    await page.waitForTimeout(400);

    const { body } = await server.getCatalog(actors.guest);
    const chess = body.listings.find((x) => x.id === "chess");

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(
      chess.opens,
      1,
      `Launching chess as a guest must increment chess.opens to 1 (observed POSTs: ${JSON.stringify(server.requests.filter((r) => r.method === "POST").map((r) => r.body))})`,
    );
  });

  // ---------------------------------------------------------------------------
  // Feature #7: Hours of Play (5 tests)
  // ---------------------------------------------------------------------------
  test("[F07][T1] GET /try/store/api exposes finite non-negative playHours (initially 0) on every listing", async (t) => {
    const h = createStoreHarness(t);
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    for (const item of body.listings) {
      assert.equal(typeof item.playHours, "number", `${item.id}.playHours must be a number`);
      assert.ok(Number.isFinite(item.playHours) && item.playHours >= 0);
      assert.equal(item.playHours, 0);
    }
  });

  test("[F07][T1] 12-minute presence session (24 x 30s heartbeats + leave) accumulates playHours === 0.2", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const step = 30_000; // 30s heartbeats (< 90s TTL)
    let rev = 1;
    dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, rev++), t0);
    for (let i = 1; i <= 23; i++) {
      dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, rev++), t0 + i * step);
    }
    // Leave at 24 * 30s = 720_000 ms = 12 minutes = 0.2 hours.
    dc.write(actors.alice, makeLeave("chess", actors.alice, "s1", t0, rev++), t0 + 24 * step);

    const snap = dc.read(actors.alice, t0 + 24 * step + 1000);
    const chess = snap.listings.find((x) => x.id === "chess");
    assert.equal(chess.playHours, 0.2, `Expected 12 minutes of heartbeats to yield playHours === 0.2, got ${chess.playHours}`);
  });

  test("[F07][T1] multiple users playing the same app accumulate combined playHours accurately", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const step = 30_000;

    // Alice plays 12 minutes (0.2h) and Bob plays 12 minutes (0.2h) -> combined 0.4h.
    for (const [actor, sid] of [
      [actors.alice, "sa"],
      [actors.bob, "sb"],
    ]) {
      let rev = 1;
      dc.write(actor, makePing("chess", actor, sid, t0, rev++), t0);
      for (let i = 1; i <= 23; i++) {
        dc.write(actor, makePing("chess", actor, sid, t0, rev++), t0 + i * step);
      }
      dc.write(actor, makeLeave("chess", actor, sid, t0, rev++), t0 + 24 * step);
    }

    const snap = dc.read(actors.alice, t0 + 25 * step);
    const chess = snap.listings.find((x) => x.id === "chess");
    assert.equal(chess.playHours, 0.4, `Expected combined 24m play time === 0.4h, got ${chess.playHours}`);
  });

  test("[F07][T1] playHours persists across leave and agrees between Catalog.read() and Catalog.responseBody()", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const step = 30_000;
    let rev = 1;
    dc.write(actors.alice, makePing("sokoban", actors.alice, "s1", t0, rev++), t0);
    for (let i = 1; i <= 11; i++) {
      dc.write(actors.alice, makePing("sokoban", actors.alice, "s1", t0, rev++), t0 + i * step);
    }
    // 12 * 30s = 360_000 ms = 6 min = 0.1h
    dc.write(actors.alice, makeLeave("sokoban", actors.alice, "s1", t0, rev++), t0 + 12 * step);

    const readSnap = dc.read(actors.alice, t0 + 13 * step);
    const bodySnap = dc.responseBody(actors.alice, 1048576, t0 + 13 * step);
    const sokoRead = readSnap.listings.find((x) => x.id === "sokoban");
    const sokoBody = bodySnap.listings.find((x) => x.id === "sokoban");
    assert.equal(sokoRead.playHours, 0.1);
    assert.equal(sokoBody.playHours, sokoRead.playHours);
  });

  test("[F07][T1] playHours is rounded to at most 1 decimal place across non-round durations", (t) => {
    const actors = createActors();
    const dc = createDirectCatalog(t);
    const t0 = 1_700_000_000_000;
    const step = 35_000; // 17 * 35s = 595s = 0.165277...h -> 0.2
    let rev = 1;
    dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, rev++), t0);
    for (let i = 1; i <= 16; i++) {
      dc.write(actors.alice, makePing("chess", actors.alice, "s1", t0, rev++), t0 + i * step);
    }
    dc.write(actors.alice, makeLeave("chess", actors.alice, "s1", t0, rev++), t0 + 17 * step);

    const snap = dc.read(actors.alice, t0 + 18 * step);
    const chess = snap.listings.find((x) => x.id === "chess");
    assert.equal(typeof chess.playHours, "number");
    assert.ok(chess.playHours > 0, `Expected >0 playHours after 595s, got ${chess.playHours}`);
    assert.ok(
      Math.abs(Math.round(chess.playHours * 10) - chess.playHours * 10) < 1e-9,
      `playHours must be rounded to 1 decimal place, got ${chess.playHours}`,
    );
  });

  // ---------------------------------------------------------------------------
  // Feature #8: Saved Replays Count (5 tests)
  // ---------------------------------------------------------------------------
  test("[F08][T1] GET /try/store/api exposes non-negative integer replays (defaults to 0 when D1 absent)", async (t) => {
    const h = createStoreHarness(t, { initD1: false });
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    for (const item of body.listings) {
      assert.equal(typeof item.replays, "number", `${item.id}.replays must be a number`);
      assert.ok(Number.isInteger(item.replays) && item.replays >= 0);
      assert.equal(item.replays, 0);
    }
  });

  test("[F08][T1] seeded ended public runs in D1 runs_public produce accurate per-app replays count via store API", async (t) => {
    const h = createStoreHarness(t);
    seedPublicRuns(h.d1, [
      { app_id: "chess", owner: h.actors.alice.id, status: "ended" },
      { app_id: "chess", owner: h.actors.bob.id, status: "ended" },
      { app_id: "chess", owner: h.actors.carol.id, status: "ended" },
    ]);

    await h.getCatalog();
    await h.flushWaitUntil();
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.replays, 3, `Expected chess.replays === 3 from seeded D1 runs_public, got ${chess.replays}`);
  });

  test("[F08][T1] multiple apps with distinct replay counts report independent accurate counts while unseeded apps stay 0", async (t) => {
    const h = createStoreHarness(t);
    seedPublicRuns(h.d1, [
      { app_id: "chess", status: "ended" },
      { app_id: "chess", status: "ended" },
      { app_id: "sokoban", status: "ended" },
      { app_id: "sokoban", status: "ended" },
      { app_id: "sokoban", status: "ended" },
      { app_id: "sokoban", status: "ended" },
    ]);

    await h.getCatalog();
    await h.flushWaitUntil();
    const { body } = await h.getCatalog();
    assert.equal(body.listings.find((x) => x.id === "chess").replays, 2);
    assert.equal(body.listings.find((x) => x.id === "sokoban").replays, 4);
    assert.equal(body.listings.find((x) => x.id === "trip-cost").replays, 0);
  });

  test("[F08][T1] newly inserted ended runs in D1 are picked up on fresh store harness / cache refresh", async (t) => {
    const h = createStoreHarness(t);
    seedPublicRuns(h.d1, [{ app_id: "chess", status: "ended" }]);
    await h.getCatalog();
    await h.flushWaitUntil();
    const first = (await h.getCatalog()).body.listings.find((x) => x.id === "chess");
    assert.equal(first.replays, 1);

    // Seed two more runs and verify a fresh storage cache reading the same D1 sees 3.
    seedPublicRuns(h.d1, [
      { app_id: "chess", status: "ended" },
      { app_id: "chess", status: "ended" },
    ]);
    const h2 = createStoreHarness(t, { d1: h.d1 });
    await h2.getCatalog();
    await h2.flushWaitUntil();
    const second = (await h2.getCatalog()).body.listings.find((x) => x.id === "chess");
    assert.equal(second.replays, 3);
  });

  test("[F08][T1] replays coexists with opens, playHours, users, downloads, active, and peak in GET /try/store/api", async (t) => {
    const h = createStoreHarness(t);
    seedPublicRuns(h.d1, [{ app_id: "chess", status: "ended" }]);
    await h.postOp(makePing("chess", h.actors.alice, "s1", Date.now(), 1), h.actors.alice);
    await h.getCatalog();
    await h.flushWaitUntil();

    const { body } = await h.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(typeof chess.replays, "number");
    assert.equal(typeof chess.opens, "number");
    assert.equal(typeof chess.playHours, "number");
    assert.equal(typeof chess.users, "number");
    assert.equal(typeof chess.downloads, "number");
    assert.equal(typeof chess.active, "number");
    assert.equal(typeof chess.peak, "number");
    assert.equal(chess.replays, 1);
    assert.equal(chess.opens, 1);
    assert.equal(chess.users, 1);
  });

  // ---------------------------------------------------------------------------
  // Feature #9: Unique Users (5 tests)
  // ---------------------------------------------------------------------------
  test("[F09][T1] GET /try/store/api exposes lifetime unique users starting at 0 alongside M2 stats", async (t) => {
    const h = createStoreHarness(t);
    const { status, body } = await h.getCatalog();
    assert.equal(status, 200);
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.users, 0);
    assert.equal(typeof chess.opens, "number", "M2 opens must coexist with users");
  });

  test("[F09][T1] repeat sessions by the same signed-in user keep users === 1 while opens increments", async (t) => {
    const h = createStoreHarness(t);
    const t0 = Date.now();
    await h.postOp(makePing("chess", h.actors.alice, "s1", t0, 1), h.actors.alice);
    await h.postOp(makeLeave("chess", h.actors.alice, "s1", t0, 2), h.actors.alice);
    await h.postOp(makePing("chess", h.actors.alice, "s2", t0 + 1000, 1), h.actors.alice);
    await h.postOp(makeLeave("chess", h.actors.alice, "s2", t0 + 1000, 2), h.actors.alice);
    await h.postOp(makePing("chess", h.actors.alice, "s3", t0 + 2000, 1), h.actors.alice);

    const { body } = await h.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.users, 1);
    assert.equal(chess.opens, 3);
  });

  test("[F09][T1] two distinct signed-in users produce users === 2 and opens === 2", async (t) => {
    const h = createStoreHarness(t);
    const t0 = Date.now();
    await h.postOp(makePing("chess", h.actors.alice, "sa", t0, 1), h.actors.alice);
    await h.postOp(makePing("chess", h.actors.bob, "sb", t0, 1), h.actors.bob);

    const { body } = await h.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.users, 2);
    assert.equal(chess.opens, 2);
  });

  test("[F09][T1] users persists as lifetime count after all active users leave (active drops to 0)", async (t) => {
    const h = createStoreHarness(t);
    const t0 = Date.now();
    await h.postOp(makePing("chess", h.actors.alice, "sa", t0, 1), h.actors.alice);
    await h.postOp(makePing("chess", h.actors.bob, "sb", t0, 1), h.actors.bob);
    await h.postOp(makeLeave("chess", h.actors.alice, "sa", t0, 2), h.actors.alice);
    await h.postOp(makeLeave("chess", h.actors.bob, "sb", t0, 2), h.actors.bob);

    const { body } = await h.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.active, 0);
    assert.equal(chess.users, 2);
    assert.equal(chess.opens, 2);
  });

  test("[F09][T1] unique users count is visibly displayed alongside opens, playHours, and replays on #detail", async (t) => {
    const server = await startLaunchpadServer(t);
    await seedAppActivityOnServer(server, "chess");

    const { body } = await server.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    assert.equal(chess.users, 3);
    assert.equal(chess.opens, 7);

    const { page, assertNoPageErrors } = await openPage(t, browser, server, {
      path: "/try/store/?id=chess",
    });
    await waitForStoreReady(page);

    const strip = await inspectVisibleStatsStrip(page);

    assertNoPageErrors();
    assert.equal(strip.found, true, "Visible stats strip must be present outside collapsed <details>");
    assert.match(strip.text, /\busers?\b/i, "Unique users label must be visible outside collapsed <details>");
    assert.match(strip.text, /\bopens?\b/i, "Opens label must be visible alongside users");
    assert.ok(strip.text.includes("3"), `Expected unique users count 3 visible in stats strip, got: ${strip.text}`);
    assert.ok(strip.text.includes("7"), `Expected opens count 7 visible in stats strip, got: ${strip.text}`);
  });

  // ---------------------------------------------------------------------------
  // Feature #10: Presence Coverage (5 tests)
  // ---------------------------------------------------------------------------
  test("[F10][T1] standalone top-level /try/player/?app=chess sends presence ping to /try/store/api and increments opens/users/active", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/player/?app=chess" },
    );

    await page.waitForTimeout(800);
    const { body } = await server.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(
      chess.opens,
      1,
      `Standalone /try/player/?app=chess must increment opens to 1 (POSTs: ${JSON.stringify(server.requests.filter((r) => r.method === "POST").map((r) => r.body))})`,
    );
    assert.equal(chess.users, 1);
    assert.equal(chess.active, 1);
  });

  test("[F10][T1] standalone /try/player/?app=chess sends leave on pagehide/navigation and drops active to 0", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/player/?app=chess" },
    );

    await page.waitForTimeout(800);
    const mid = (await server.getCatalog()).body.listings.find((x) => x.id === "chess");
    assert.equal(mid.active, 1, "Standalone player must first become active === 1");

    // Trigger real pagehide by navigating away to a local empty page.
    await page.goto(`${server.baseUrl}/try/store/icon.svg`, { waitUntil: "domcontentloaded" });
    await page.waitForTimeout(400);

    const afterNav = (await server.getCatalog()).body.listings.find((x) => x.id === "chess");
    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(afterNav.active, 0, "Navigating away from standalone player must send leave and drop active to 0");
    assert.equal(afterNav.opens, 1, "Leave must preserve opens === 1");
  });

  test("[F10][T1] immersive game (chess) launched inside /try/store/ modal iframe counts EXACTLY 1 open (no double count)", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=chess" },
    );
    await waitForStoreReady(page);
    server.clearRequests();

    await page.click("#launch");
    await page.waitForSelector("#player[open]");
    await page.waitForTimeout(900);

    const { body } = await server.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");
    const openPosts = server.requests.filter(
      (r) => r.method === "POST" && r.pathname === "/try/store/api" && r.body?.id === "chess",
    );

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(
      chess.opens,
      1,
      `Immersive store iframe launch must count EXACTLY 1 open (not 2!), got ${chess.opens} (POSTs: ${JSON.stringify(openPosts.map((r) => r.body))})`,
    );
    assert.equal(chess.active, 1);
  });

  test("[F10][T1] non-immersive app (trip-cost) launched inside /try/store/ modal iframe counts EXACTLY 1 open (no double count)", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/store/?id=trip-cost" },
    );
    await waitForStoreReady(page);
    server.clearRequests();

    await page.click("#launch");
    await page.waitForSelector("#player[open]");
    const isImmersive = await page.$eval("#player", (el) => el.classList.contains("immersive"));
    assert.equal(isImmersive, false, "trip-cost should open in non-immersive store modal");
    await page.waitForTimeout(900);

    const { body } = await server.getCatalog();
    const trip = body.listings.find((x) => x.id === "trip-cost");
    const openPosts = server.requests.filter(
      (r) => r.method === "POST" && r.pathname === "/try/store/api" && r.body?.id === "trip-cost",
    );

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(
      trip.opens,
      1,
      `Non-immersive store iframe launch must count EXACTLY 1 open (not 2!), got ${trip.opens} (POSTs: ${JSON.stringify(openPosts.map((r) => r.body))})`,
    );
    assert.equal(trip.active, 1);
  });

  test("[F10][T1] player embedded inside non-store /try/super/ iframe DOES send presence once (opens === 1)", async (t) => {
    const server = await startLaunchpadServer(t);
    const { page, assertNoExternalRequests, assertNoPageErrors } = await openPage(
      t,
      browser,
      server,
      { path: "/try/super/cabinet-host.html?app=chess" },
    );

    await page.waitForTimeout(900);
    const { body } = await server.getCatalog();
    const chess = body.listings.find((x) => x.id === "chess");

    assertNoExternalRequests();
    assertNoPageErrors();
    assert.equal(
      chess.opens,
      1,
      `Player inside /try/super/ iframe must send presence once (got opens=${chess.opens})`,
    );
    assert.equal(chess.active, 1);
  });
});
