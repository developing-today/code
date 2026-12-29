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
  "\nexport { STATS_FOOTNOTE, formatStatCount, formatPlayHours, statRows, cardStatsSummary, syncCardStats };";
const stats = await import("data:text/javascript;base64," + Buffer.from(helperCode).toString("base64"));

function makeFakeNode(tag, text = "", className = "", attrs = {}) {
  const classes = new Set(className ? className.split(/\s+/).filter(Boolean) : []);
  const node = {
    tagName: tag.toUpperCase(),
    textContent: text ?? "",
    parentNode: null,
    children: [],
    attrs: { ...attrs },
    classList: {
      contains: (c) => classes.has(c),
      add: (c) => classes.add(c),
    },
    getAttribute(name) {
      return Object.prototype.hasOwnProperty.call(this.attrs, name) ? this.attrs[name] : null;
    },
    append(...items) {
      for (const item of items) {
        if (typeof item === "string") {
          this.textContent += item;
          continue;
        }
        item.parentNode = this;
        this.children.push(item);
      }
    },
    remove() {
      if (!this.parentNode) return;
      const idx = this.parentNode.children.indexOf(this);
      if (idx >= 0) this.parentNode.children.splice(idx, 1);
      this.parentNode = null;
    },
    querySelector(selector) {
      const match = (el) => {
        if (selector.startsWith(".")) return el.classList.contains(selector.slice(1));
        return el.tagName === selector.toUpperCase();
      };
      const walk = (parent) => {
        for (const child of parent.children) {
          if (match(child)) return child;
          const found = walk(child);
          if (found) return found;
        }
        return null;
      };
      return walk(this);
    },
  };
  return node;
}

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
  assert.equal(stats.formatPlayHours(0.04), "0h");
  assert.equal(stats.formatPlayHours(0.05), "0.1h");
  assert.equal(stats.formatPlayHours(0.5), "0.5h");
  assert.equal(stats.formatPlayHours(2), "2h");
  assert.equal(stats.formatPlayHours(12.44), "12.4h");
  assert.equal(stats.formatStatCount(-5), "0");
  assert.equal(stats.formatStatCount(undefined), "0");
});

test("oracle: cardStatsSummary normalizes values before threshold and plurality checks and omits zero/non-finite clutter", () => {
  // Oracle: cards normalize to finite rounded counters first, show at most 3 compact non-zero
  // metrics with accurate singular/plural labels, and return "" when rounded stats are 0/non-finite.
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

  // Small fractional values that round to zero must be omitted (never "0h played" or "0 opens").
  assert.equal(stats.cardStatsSummary({ playHours: 0.04 }), "");
  assert.equal(stats.cardStatsSummary({ playHours: 0.05 }), "0.1h played");
  assert.equal(stats.cardStatsSummary({ opens: 0.4 }), "");
  assert.equal(stats.cardStatsSummary({ active: 0.4 }), "");
  assert.equal(stats.cardStatsSummary({ replays: 0.4 }), "");
  assert.equal(stats.cardStatsSummary({ users: 0.4 }), "");

  // Fractional values that round to 1 must use singular nouns.
  assert.equal(stats.cardStatsSummary({ opens: 1.4 }), "1 open");
  assert.equal(stats.cardStatsSummary({ users: 1.4 }), "1 user");
  assert.equal(stats.cardStatsSummary({ replays: 1.4 }), "1 replay");

  // Non-finite inputs must be omitted cleanly.
  assert.equal(stats.cardStatsSummary({ opens: Number.POSITIVE_INFINITY }), "");
  assert.equal(stats.cardStatsSummary({ opens: Number.NEGATIVE_INFINITY }), "");
  assert.equal(stats.cardStatsSummary({ opens: Number.NaN }), "");
  assert.equal(stats.cardStatsSummary({ playHours: Number.POSITIVE_INFINITY }), "");
  assert.equal(stats.cardStatsSummary({ playHours: Number.NEGATIVE_INFINITY }), "");
  assert.equal(stats.cardStatsSummary({ playHours: Number.NaN }), "");
});

test("oracle: featured-card live refresh appends .card-stats to card label, never inside .preview-strip or aria-hidden .art", () => {
  // Oracle: transitioning a featured card from 0 -> non-zero -> updated -> 0 stats during live
  // refresh attaches .card-stats inside the visible label <span>, never inside .preview-strip/.art.
  const buildFeaturedCard = (withLabelClass) => {
    const btn = makeFakeNode("button", "", "featured-card");
    const art = makeFakeNode("div", "", "art", { "aria-hidden": "true" });
    const previewStrip = makeFakeNode("span", "", "preview-strip");
    art.append(previewStrip);
    const label = makeFakeNode("span", "", withLabelClass ? "card-label" : "");
    label.append(makeFakeNode("strong", "Chess"), makeFakeNode("small", "Games"));
    const star = makeFakeNode("span", "★", "star");
    btn.append(art, label, star);
    return { btn, art, previewStrip, label, star };
  };

  const isInsideAriaHidden = (node) => {
    let cur = node?.parentNode ?? null;
    while (cur) {
      if (cur.getAttribute?.("aria-hidden") === "true") return true;
      cur = cur.parentNode;
    }
    return false;
  };

  for (const withLabelClass of [true, false]) {
    const { btn, art, previewStrip, label } = buildFeaturedCard(withLabelClass);
    // Sanity check: naive depth-first querySelector("span") hits .preview-strip first.
    assert.equal(btn.querySelector("span"), previewStrip);

    // 0 -> non-zero transition adds .card-stats to label, not previewStrip/art.
    stats.syncCardStats(btn, { opens: 5, playHours: 1.2 }, makeFakeNode);
    const statNode = btn.querySelector(".card-stats");
    assert.ok(statNode, "expected .card-stats to be created");
    assert.equal(statNode.textContent, "5 opens · 1.2h played");
    assert.equal(statNode.parentNode, label);
    assert.equal(previewStrip.children.length, 0);
    assert.equal(art.querySelector(".card-stats"), null);
    assert.equal(isInsideAriaHidden(statNode), false);

    // Non-zero -> updated non-zero updates existing node in place.
    stats.syncCardStats(btn, { opens: 9, playHours: 2 }, makeFakeNode);
    assert.equal(label.children.filter((n) => n.classList.contains("card-stats")).length, 1);
    assert.equal(statNode.textContent, "9 opens · 2h played");

    // Non-zero -> 0 removes .card-stats cleanly.
    stats.syncCardStats(btn, { opens: 0, playHours: 0 }, makeFakeNode);
    assert.equal(btn.querySelector(".card-stats"), null);
  }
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

  // 4. Live refresh copies opens, playHours, replays and updates cards via syncCardStats + .card-label.
  assert.match(
    storeSrc,
    /\["active","users","opens","playHours","replays","peak","shardPeak","downloads","activeByShard"\]/,
  );
  assert.match(storeSrc, /const label = el\("span", null, "card-label"\);/);
  assert.match(storeSrc, /syncCardStats\(cardBtn, x\);/);
  assert.doesNotMatch(storeSrc, /cardBtn\.querySelector\("span"\)/);

  // 5. CSS defines visible strip and card-stats classes.
  assert.match(storeCss, /\.usage-stats\s*\{/);
  assert.match(storeCss, /\.stats-note\s*\{/);
  assert.match(storeCss, /\.card-stats\s*\{/);
});
