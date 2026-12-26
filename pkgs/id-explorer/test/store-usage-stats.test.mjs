import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const storeDir = resolve(here, "../store");
const storeSrc = readFileSync(resolve(storeDir, "store.mjs"), "utf8");
const storeCss = readFileSync(resolve(storeDir, "store.css"), "utf8");

const startMarker = "// BEGIN_STATS_HELPERS";
const endMarker = "// END_STATS_HELPERS";
const start = storeSrc.indexOf(startMarker);
const end = storeSrc.indexOf(endMarker, start);
assert.ok(start >= 0 && end > start, "missing stats helper markers in store/store.mjs");
const helperCode =
  storeSrc.slice(start, end) +
  "\nexport { STATS_FOOTNOTE, formatStatCount, formatPlayHours, statRows, cardStatsSummary };";
const stats = await import("data:text/javascript;base64," + Buffer.from(helperCode).toString("base64"));

test("oracle: statRows exposes all required usage metrics with clean formatting and safe defaults", () => {
  // Oracle: detail stats strip must expose users, opens, playHours, replays,
  // active, peak, shardPeak, and downloads with graceful 0/absent handling.
  const full = stats.statRows({
    users: 1234,
    opens: 5678,
    playHours: 12.4,
    replays: 42,
    active: 7,
    peak: 19,
    shardPeak: 11,
    downloads: 305,
  });
  assert.deepEqual(full, [
    ["Unique users", "1,234"],
    ["Total opens", "5,678"],
    ["Hours played", "12.4h"],
    ["Public replays", "42"],
    ["Active now", "7"],
    ["Peak active", "19"],
    ["Peak in one shard", "11"],
    ["Downloads", "305"],
  ]);

  const empty = stats.statRows({});
  assert.deepEqual(empty, [
    ["Unique users", "0"],
    ["Total opens", "0"],
    ["Hours played", "0h"],
    ["Public replays", "0"],
    ["Active now", "0"],
    ["Peak active", "0"],
    ["Peak in one shard", "0"],
    ["Downloads", "0"],
  ]);

  assert.equal(stats.formatPlayHours(0), "0h");
  assert.equal(stats.formatPlayHours(-3), "0h");
  assert.equal(stats.formatPlayHours(Number.NaN), "0h");
  assert.equal(stats.formatPlayHours(0.5), "0.5h");
  assert.equal(stats.formatPlayHours(2), "2h");
  assert.equal(stats.formatPlayHours(12.44), "12.4h");
  assert.equal(stats.formatStatCount(-5), "0");
  assert.equal(stats.formatStatCount(undefined), "0");
});

test("oracle: cardStatsSummary formats compact non-zero card summaries and omits clutter when all stats are zero", () => {
  // Oracle: cards show at most 3 compact non-zero metrics, and empty string when stats are 0/absent.
  assert.equal(stats.cardStatsSummary(null), "");
  assert.equal(stats.cardStatsSummary({}), "");
  assert.equal(stats.cardStatsSummary({ opens: 0, users: 0, playHours: 0, active: 0, replays: 0 }), "");
  assert.equal(stats.cardStatsSummary({ opens: 1 }), "1 open");
  assert.equal(
    stats.cardStatsSummary({ active: 2, opens: 48, playHours: 12.4, replays: 9 }),
    "2 live · 48 opens · 12.4h played",
  );
  assert.equal(
    stats.cardStatsSummary({ opens: 15, playHours: 3.2, replays: 1 }),
    "15 opens · 3.2h played · 1 replay",
  );
  assert.equal(
    stats.cardStatsSummary({ users: 4, playHours: 0.5, replays: 2 }),
    "4 users · 0.5h played · 2 replays",
  );
});

test("oracle: detail stats strip renders visibly outside collapsed <details>, sends guest open on launch, and refreshes live", () => {
  // Oracle: structural contract check against store/store.mjs and store/store.css.
  // 1. Visible stats strip appended to `body` (outside `<details class="specs">` / `info`).
  assert.match(storeSrc, /const usageStrip = el\("section", null, "usage-stats"\);/);
  assert.match(storeSrc, /usageStrip\.append\(facts\(statRows\(x\), "stats"\), el\("small", STATS_FOOTNOTE, "stats-note"\)\);/);
  assert.match(storeSrc, /body\.append\(usageStrip\);/);
  assert.doesNotMatch(storeSrc, /info\.append\([^)]*statRows\(x\)/, "stats must not remain inside collapsed specs details");

  // 2. Footnote documents all counting rules accurately.
  assert.match(stats.STATS_FOOTNOTE, /signed-in/i);
  assert.match(stats.STATS_FOOTNOTE, /guests/i);
  assert.match(stats.STATS_FOOTNOTE, /server-timed/i);
  assert.match(stats.STATS_FOOTNOTE, /90-second/i);
  assert.match(stats.STATS_FOOTNOTE, /replays/i);

  // 3. Guest launches in store send op:"open" (with keepalive enabled in api()).
  assert.match(storeSrc, /keepalive:command\.op === "leave" \|\| command\.op === "open"/);
  assert.match(storeSrc, /else api\(\{op:"open",id:x\.id\}\)\.catch\(\(\)=>\{\}\);/);

  // 4. Live refresh copies opens, playHours, replays alongside existing stat keys.
  assert.match(
    storeSrc,
    /\["active","users","opens","playHours","replays","peak","shardPeak","downloads","activeByShard"\]/,
  );

  // 5. CSS defines visible strip and card-stats classes.
  assert.match(storeCss, /\.usage-stats\s*\{/);
  assert.match(storeCss, /\.stats-note\s*\{/);
  assert.match(storeCss, /\.card-stats\s*\{/);
});
