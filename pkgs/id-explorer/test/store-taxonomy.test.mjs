import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  discoverManifest,
  storeActor,
  storeResponse,
} from "../src/store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const here = fileURLToPath(new URL(".", import.meta.url));
const pkgDir = resolve(here, "..");
const storeDir = resolve(pkgDir, "store");
const storeSrc = readFileSync(resolve(storeDir, "store.mjs"), "utf8");
const indexHtml = readFileSync(resolve(storeDir, "index.html"), "utf8");
const storeCss = readFileSync(resolve(storeDir, "store.css"), "utf8");
const packaged = JSON.parse(readFileSync(resolve(pkgDir, "src/packaged.json"), "utf8"));

const startMarker = "// BEGIN_TAXONOMY_FILTER_HELPERS";
const endMarker = "// END_TAXONOMY_FILTER_HELPERS";
const start = storeSrc.indexOf(startMarker);
const end = storeSrc.indexOf(endMarker, start);
assert.ok(start >= 0 && end > start, "missing taxonomy filter helper markers in store/store.mjs");
const helperCode =
  storeSrc.slice(start, end) +
  "\nexport { collectMechanicCounts, collectTagCounts, collectTopicCounts, isValidTaxonomySlug, matchesMechanicFilter, matchesTagFilter, matchesTopicFilter, parseMechanicParam, parseTagParam, parseTopicParam, taxonomyDisplayLabel };";
const tax = await import("data:text/javascript;base64," + Buffer.from(helperCode).toString("base64"));

const HOST_NOISE = new Set([
  "cli", "wasm", "world", "html", "gopher", "gemini", "telnet", "ssh",
  "terminal-text", "semantic-ui", "canvas-screen",
  "roc-stdio", "roc-web-wasm", "roc-world",
]);

test("oracle: packaged.json and /try/store/api separate host noise into hosts and expose clean tags & utility topics", async t => {
  const utilityAndToolTopics = new Set();
  for (const row of packaged) {
    assert.ok(Array.isArray(row.topics), `${row.id}.topics must be an array`);
    assert.ok(Array.isArray(row.hosts) && row.hosts.length > 0, `${row.id}.hosts must be a non-empty array`);
    assert.ok(Array.isArray(row.tags) && row.tags.length > 0, `${row.id}.tags must be a non-empty array`);
    for (const tag of row.tags) {
      assert.equal(HOST_NOISE.has(tag), false, `${row.id}.tags must not contain host noise "${tag}"`);
    }
    if (row.category === "utility" || row.category === "tool") {
      assert.ok(row.topics.length >= 1, `${row.id} (${row.category}) must have at least one topic`);
      for (const topic of row.topics) utilityAndToolTopics.add(topic);
    }
  }
  assert.ok(utilityAndToolTopics.size >= 12, `Expected >=12 utility/tool topics, got ${utilityAndToolTopics.size}`);
  for (const expectedTopic of ["finance", "home-diy", "cooking", "health", "travel", "garden", "electronics", "dev", "text", "time", "media", "science", "education", "productivity", "reference"]) {
    assert.ok(utilityAndToolTopics.has(expectedTopic), `Expected topic "${expectedTopic}" among utility/tool entries`);
  }

  // Manifest-first app.toml tags/topics flow into packaged.json and /try/store/api.
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/subject", "owner@example.org", "owner@example.org");
  const res = await storeResponse(new Request("https://id.test/try/store/api"), db, actor);
  assert.equal(res.status, 200);
  const { listings } = await res.json();
  const byId = new Map(listings.map(x => [x.id, x]));

  const tripCost = byId.get("trip-cost");
  assert.ok(tripCost);
  assert.deepEqual(tripCost.topics, ["travel", "finance"]);
  assert.ok(tripCost.tags.includes("road-trip") && tripCost.tags.includes("fuel"));
  assert.ok(tripCost.hosts.includes("cli") && tripCost.hosts.includes("wasm") && tripCost.hosts.includes("world"));
  assert.equal(tripCost.tags.some(tag => HOST_NOISE.has(tag)), false);

  const echoSpire = byId.get("echo-spire");
  assert.ok(echoSpire);
  assert.deepEqual(echoSpire.topics, ["arcade"]);
  assert.ok(echoSpire.tags.includes("speedrun") && echoSpire.tags.includes("ghost-race"));
  assert.ok(echoSpire.mechanics.length >= 5);

  const coffee = byId.get("coffee-brew-ratio");
  assert.ok(coffee);
  assert.deepEqual(coffee.topics, ["cooking"]);
  assert.ok(coffee.tags.includes("espresso") && coffee.tags.includes("pour-over"));

  // Every listing on /try/store/api has clean array tags, topics, hosts without host noise in tags.
  for (const item of listings) {
    assert.ok(Array.isArray(item.tags), `${item.id}.tags must be array`);
    assert.ok(Array.isArray(item.topics), `${item.id}.topics must be array`);
    assert.ok(Array.isArray(item.hosts), `${item.id}.hosts must be array`);
    for (const tag of item.tags) {
      assert.equal(HOST_NOISE.has(tag), false, `API listing ${item.id}.tags leaked host noise "${tag}"`);
    }
  }
});

test("oracle: discoverManifest() validates optional app.topics and app.tags and rejects host noise or bad slugs", () => {
  const base = {
    app: { id: "tax-test-app", name: "Tax Test", version: "0.1.0", description: "Test" },
    program: { kind: "roc-world" },
    platforms: { supported: ["roc-world"] },
  };
  const valid = discoverManifest({
    ...base,
    app: { ...base.app, topics: ["finance", "travel"], tags: ["road-trip", "budget"] },
  });
  assert.equal(valid.id, "tax-test-app");

  for (const badApp of [
    { topics: [] },
    { topics: "finance" },
    { topics: ["FINANCE"] },
    { topics: ["finance", "finance"] },
    { topics: ["__proto__"] },
    { topics: ["t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9"] },
    { tags: [] },
    { tags: "budget" },
    { tags: ["BUDGET"] },
    { tags: ["cli"] },
    { tags: ["wasm"] },
    { tags: ["world"] },
    { tags: ["semantic-ui"] },
    { tags: ["budget", "budget"] },
    { tags: ["__proto__"] },
  ]) {
    assert.throws(
      () => discoverManifest({ ...base, app: { ...base.app, ...badApp } }),
      err => err.status === 400,
      JSON.stringify(badApp),
    );
  }
});

test("oracle: topic/tag/mechanic filter helpers count, match, format, and reject hostile deep-link params", () => {
  const items = [
    { id: "a", topics: ["finance", "travel"], tags: ["fuel", "budget"], mechanics: ["exact-math", "presets", "export", "history"] },
    { id: "b", topics: ["finance"], tags: ["loans", "budget"], mechanics: ["exact-math", "ab-compare"] },
    { id: "c", hidden: true, topics: ["secret"], tags: ["secret-tag"], mechanics: ["secret-mech"] },
    { id: "d", topics: ["__proto__", "../bad", "cooking"], tags: ["UPPER", "coffee"], mechanics: ["timer"] },
  ];

  assert.deepEqual(tax.collectTopicCounts(items), [
    { slug: "cooking", count: 1 },
    { slug: "finance", count: 2 },
    { slug: "travel", count: 1 },
  ]);
  assert.deepEqual(tax.collectTagCounts(items), [
    { slug: "budget", count: 2 },
    { slug: "coffee", count: 1 },
    { slug: "fuel", count: 1 },
    { slug: "loans", count: 1 },
  ]);
  assert.deepEqual(tax.collectMechanicCounts(items), [
    { slug: "ab-compare", count: 1 },
    { slug: "exact-math", count: 2 },
    { slug: "export", count: 1 },
    { slug: "history", count: 1 },
    { slug: "presets", count: 1 },
    { slug: "timer", count: 1 },
  ]);

  assert.equal(tax.matchesTopicFilter(items[0], ""), true);
  assert.equal(tax.matchesTopicFilter(items[0], "finance"), true);
  assert.equal(tax.matchesTopicFilter(items[0], "cooking"), false);
  assert.equal(tax.matchesTopicFilter(items[0], "__proto__"), false);

  assert.equal(tax.matchesTagFilter(items[0], ""), true);
  assert.equal(tax.matchesTagFilter(items[0], "fuel"), true);
  assert.equal(tax.matchesTagFilter(items[0], "loans"), false);
  assert.equal(tax.matchesTagFilter(items[0], "../evil"), false);

  assert.equal(tax.matchesMechanicFilter(items[0], ""), true);
  assert.equal(tax.matchesMechanicFilter(items[0], "history"), true);
  assert.equal(tax.matchesMechanicFilter(items[0], "timer"), false);
  assert.equal(tax.matchesMechanicFilter(items[0], "constructor"), false);

  // Deep-link parsing validates ?topic=, ?tag=, ?mechanic= safely.
  assert.equal(tax.parseTopicParam("?topic=Home-DIY"), "home-diy");
  assert.equal(tax.parseTagParam("?id=trip-cost&tag=%20road-trip%20"), "road-trip");
  assert.equal(tax.parseMechanicParam("?mechanic=multi-replay-overlay"), "multi-replay-overlay");
  assert.equal(tax.parseTopicParam("?topic=" + "a".repeat(32)), "a".repeat(32));

  for (const bad of [
    "",
    "?topic=",
    "?topic=../etc",
    "?topic=__proto__",
    "?topic=constructor",
    "?topic=toString",
    "?topic=bad%3Cscript%3E",
    "?topic=a--b",
    "?topic=-lead",
    "?topic=trail-",
    "?topic=" + "a".repeat(33),
  ]) {
    assert.equal(tax.parseTopicParam(bad), "", `topic=${bad}`);
    assert.equal(tax.parseTagParam(bad.replace("topic=", "tag=")), "", `tag=${bad}`);
    assert.equal(tax.parseMechanicParam(bad.replace("topic=", "mechanic=")), "", `mechanic=${bad}`);
  }

  assert.equal(tax.taxonomyDisplayLabel("home-diy"), "Home & DIY");
  assert.equal(tax.taxonomyDisplayLabel("dev"), "Developer");
  assert.equal(tax.taxonomyDisplayLabel("ipv4"), "IPv4");
  assert.equal(tax.taxonomyDisplayLabel("road-trip"), "Road trip");
  assert.equal(tax.taxonomyDisplayLabel("__proto__"), "");
});

test("oracle (PBT): collectTopicCounts and collectTagCounts are invariant to duplication and shuffling", () => {
  const pool = ["finance", "home-diy", "cooking", "dev", "travel", "garden", "media"];
  let seed = 0x517cc1b7;
  const rand = n => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return (seed >>> 8) % n;
  };
  for (let trial = 0; trial < 150; trial++) {
    const len = rand(12);
    const items = [];
    for (let i = 0; i < len; i++) {
      const topics = [];
      const tags = [];
      const n = rand(5);
      for (let j = 0; j < n; j++) {
        topics.push(pool[rand(pool.length)]);
        tags.push(pool[rand(pool.length)]);
      }
      items.push({ id: `x-${i}`, topics, tags, hidden: rand(5) === 0 });
    }
    const topicRes = tax.collectTopicCounts(items);
    const dupItems = items.map(it => ({ ...it, topics: [...it.topics, ...it.topics], tags: [...it.tags, ...it.tags] }));
    assert.deepEqual(tax.collectTopicCounts(dupItems), topicRes);
    assert.deepEqual(tax.collectTagCounts(dupItems), tax.collectTagCounts(items));
    const slugs = topicRes.map(r => r.slug);
    assert.deepEqual(slugs, [...slugs].sort());
  }
});

test("oracle: catalog UX wires clickable topic/tag/mechanic chips (all mechanics), list & directory filters, deep links, and accessible CSS", () => {
  // Directory selects exist for topic and tag alongside genre without breaking genre-filter order.
  assert.ok(indexHtml.includes('id="directory-topic"'), "#directory-topic missing in index.html");
  assert.ok(indexHtml.includes('id="directory-tag"'), "#directory-tag missing in index.html");

  // Detail page renders clickable topic, tag, and ALL mechanic chips (no .slice(0,3) truncation!).
  assert.equal(storeSrc.includes("(x.mechanics ?? []).slice(0,3)"), false, "mechanics must no longer be truncated to 3");
  assert.ok(storeSrc.includes('button(taxonomyDisplayLabel(t), () => filterByTopic(t), "", "meta-chip topic-chip")'));
  assert.ok(storeSrc.includes('button(taxonomyDisplayLabel(m), () => filterByMechanic(m), "", "meta-chip mechanic-chip")'));
  assert.ok(storeSrc.includes('button("#" + t, () => filterByTag(t), "", "meta-chip tag-chip")'));
  assert.ok(storeSrc.includes("chip.dataset.topic = t"));
  assert.ok(storeSrc.includes("chip.dataset.tag = t"));
  assert.ok(storeSrc.includes("chip.dataset.mechanic = m"));

  // List & directory filters + deep-link sync.
  assert.ok(storeSrc.includes("matchesTopicFilter(x, activeTopic)"));
  assert.ok(storeSrc.includes("matchesTagFilter(x, activeTag)"));
  assert.ok(storeSrc.includes("matchesMechanicFilter(x, activeMechanic)"));
  assert.ok(storeSrc.includes("matchesTopicFilter(x, topic)"));
  assert.ok(storeSrc.includes("matchesTagFilter(x, tag)"));
  assert.ok(storeSrc.includes("parseTopicParam(location.search)"));
  assert.ok(storeSrc.includes("parseTagParam(location.search)"));
  assert.ok(storeSrc.includes('url.searchParams.set("topic",topic)'));
  assert.ok(storeSrc.includes('url.searchParams.set("tag",tag)'));
  assert.ok(storeSrc.includes("active-taxonomy-pills"));

  // CSS rules for chips, filter bar, active pills, focus-visible, and forced-colors.
  for (const selector of [
    ".topic-chip",
    ".tag-chip",
    ".mechanic-chip",
    ".taxonomy-bar",
    ".active-filter-pill",
    "#directory-topic",
    "#directory-tag",
    ".topic-chip:focus-visible",
    ".tag-chip:focus-visible",
    ".mechanic-chip:focus-visible",
    '.topic-chip[aria-pressed="true"]',
    '.tag-chip[aria-pressed="true"]',
    '.mechanic-chip[aria-pressed="true"]',
  ]) {
    assert.ok(storeCss.includes(selector), `Missing CSS selector ${selector} in store.css`);
  }
});
