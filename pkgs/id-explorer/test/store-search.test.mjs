import assert from "node:assert/strict";
import { existsSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import test from "node:test";
import {
  buildHaystack,
  buildIndex,
  createSearchCombobox,
  damerauLevenshtein,
  findPrefixTerms,
  fuse,
  isIdShortcut,
  search,
  suggest,
} from "../store/search.mjs";

const PKG_DIR = resolve(import.meta.dirname, "..");

const SAMPLE_LISTINGS = [
  {
    id: "driftline",
    namespace: "id",
    name: "driftline",
    title: "Driftline",
    description: "Cooperative real-time river slalom racing with touch and gamepad controls.",
    category: "Games",
    primaryGenre: "racing",
    genres: ["racing", "arcade"],
    tags: ["co-op", "river", "slalom"],
    topics: ["sports"],
    hosts: ["web", "android"],
    mechanics: ["steering", "time-trial"],
    playStyle: "real-time",
    era: "modern",
    platforms: ["Web"],
    required: ["Canvas"],
    optional: [],
    qualityScore: 95,
    opens: 420,
    playHours: 38.5,
    replays: 19,
    users: 120,
    downloads: 60,
    active: 4,
    peak: 18,
  },
  {
    id: "drift-salvage",
    namespace: "id",
    name: "drift-salvage",
    title: "Drift Salvage",
    description: "Pilot a tugboat through orbital debris and haul derelict ship cores.",
    category: "Games",
    primaryGenre: "arcade",
    genres: ["arcade", "action"],
    tags: ["space", "tugboat"],
    topics: ["sci-fi"],
    hosts: ["web"],
    mechanics: ["physics", "grappling"],
    platforms: ["Web"],
    required: ["WebAssembly"],
    optional: [],
    qualityScore: 84,
    opens: 180,
    users: 45,
    downloads: 12,
  },
  {
    id: "rune-caverns",
    namespace: "id",
    name: "rune-caverns",
    title: "Rune Caverns",
    description: "Turn-based dungeon crawler with procedural vaults and death-ghosts stalking the halls.",
    category: "Games",
    primaryGenre: "roguelike",
    genres: ["roguelike", "rpg", "dungeon-crawler"],
    tags: ["dungeon", "procedural", "retro"],
    topics: ["fantasy"],
    hosts: ["web", "cli"],
    mechanics: ["grid-movement", "permadeath"],
    hasProgression: true,
    hasReplayOverlay: true,
    platforms: ["Web"],
    required: ["WebAssembly"],
    optional: [],
    qualityScore: 90,
    opens: 310,
    users: 90,
  },
  {
    id: "recipe-scaler",
    namespace: "id",
    name: "recipe-scaler",
    title: "Recipe Scaler",
    description: "Scale baking ingredients by servings, pan area, or baker percentages.",
    category: "Tools",
    primaryGenre: "calculator",
    genres: ["calculator", "everyday-tool"],
    tags: ["baking", "kitchen"],
    topics: ["cooking", "home-diy"],
    hosts: ["web", "wasm"],
    platforms: ["Web"],
    required: ["WebAssembly"],
    optional: ["Local storage"],
    qualityScore: 82,
  },
  {
    id: "budget-ledger",
    namespace: "id",
    name: "budget-ledger",
    title: "Budget Ledger",
    description: "Track monthly cashflow, recurring bills, and savings buckets offline.",
    category: "Tools",
    primaryGenre: "utility",
    genres: ["utility", "productivity"],
    tags: ["budget", "offline"],
    topics: ["finance"],
    platforms: ["Web"],
    required: ["WebAssembly"],
    optional: [],
    qualityScore: 80,
  },
  {
    id: "irc",
    namespace: "id",
    name: "irc",
    title: "Chat",
    description: "Join public channels and talk with other Launchpad visitors.",
    category: "Social",
    primaryGenre: "social",
    genres: ["social", "collaboration"],
    tags: ["chat", "channels"],
    platforms: ["Web"],
    required: [],
    optional: [],
    qualityScore: 88,
  },
  {
    id: "secret-draft",
    namespace: "u-abc",
    name: "secret-draft",
    title: "Hidden Draft App",
    description: "Hidden release should not pollute public facet counts.",
    category: "Tools",
    primaryGenre: "roguelike",
    genres: ["roguelike"],
    tags: ["secret-tag"],
    topics: ["cooking"],
    hidden: true,
    platforms: ["Web"],
    required: [],
    optional: [],
  },
];

test("oracle: buildIndex works standalone with only listings and tolerates missing M1/M2 fields", () => {
  const minimal = [
    { id: "alpha", title: "Alpha Note", description: "Simple note pad" },
    { id: "beta", title: "Beta Calc", description: "Simple math calculator" },
  ];
  const idx = buildIndex(minimal);
  assert.equal(idx.count, 2);
  assert.ok(Array.isArray(idx.sortedTerms) && idx.sortedTerms.length > 0);

  const hits = search(idx, "math");
  assert.equal(hits.length, 1);
  assert.equal(hits[0].id, "beta");
  assert.equal(hits[0].listing.title, "Beta Calc");
  assert.ok(hits[0].score > 0);
});

test("oracle: BM25 field weights rank title and slug matches above body mentions", () => {
  const listings = [
    {
      id: "body-mention",
      title: "General Helper",
      description: "Contains the word compass once in the body description.",
    },
    {
      id: "title-match",
      title: "Compass Navigator",
      description: "Find magnetic north on hikes.",
    },
  ];
  const idx = buildIndex(listings);
  const hits = search(idx, "compass");
  assert.equal(hits.length, 2);
  assert.equal(hits[0].id, "title-match");
  assert.ok(hits[0].score > hits[1].score);
});

test("oracle: exact title, id, and alias matches are pinned to rank #1", () => {
  const listings = [
    {
      id: "chat-guide",
      title: "Chat Guide for Chat Rooms and Chat Channels",
      description: "Chat chat chat chat everything about chat.",
      tags: ["chat"],
    },
    {
      id: "irc",
      title: "Chat",
      description: "Talk in rooms.",
    },
  ];
  const idx = buildIndex(listings, {
    aliases: new Map([["irc", ["relay-chat"]]]),
  });

  const byTitle = search(idx, "Chat");
  assert.equal(byTitle[0].id, "irc", "exact title match must pin to #1");

  const byId = search(idx, "irc");
  assert.equal(byId[0].id, "irc", "exact id match must pin to #1");

  const byAlias = search(idx, "relay-chat");
  assert.equal(byAlias[0].id, "irc", "exact alias match must pin to #1");
});

test("oracle: last-token prefix expansion via binary search matches partial words", () => {
  const idx = buildIndex(SAMPLE_LISTINGS);
  const expanded = findPrefixTerms(idx.sortedTerms, "drif", 20);
  assert.ok(expanded.includes("driftline"));
  assert.ok(expanded.includes("drift"));

  const hits = search(idx, "drif");
  const ids = hits.map((h) => h.id);
  assert.deepEqual(new Set(ids.slice(0, 2)), new Set(["driftline", "drift-salvage"]));

  const narrowPrefix = search(idx, "driftl");
  assert.equal(narrowPrefix[0].id, "driftline", "narrow prefix 'driftl' must rank driftline #1");

  const multiWord = search(idx, "river slal");
  assert.equal(multiWord[0].id, "driftline");
});

test("oracle: bounded Damerau-Levenshtein typo tolerance matches small typos and rejects garbage", () => {
  assert.equal(damerauLevenshtein("driftline", "driftlien", 1), 1);
  assert.equal(damerauLevenshtein("driftline", "drftline", 1), 1);
  assert.equal(damerauLevenshtein("driftline", "drftlien", 2), 2);
  assert.ok(damerauLevenshtein("driftline", "completely", 2) > 2);

  const idx = buildIndex(SAMPLE_LISTINGS);
  const transposed = search(idx, "driftlien");
  assert.equal(transposed[0]?.id, "driftline", "adjacent transposition should match driftline");

  const deleted = search(idx, "roguelke");
  assert.equal(deleted[0]?.id, "rune-caverns", "1-char typo should match roguelike app");

  const twoEditLong = search(idx, "ingredents");
  assert.equal(twoEditLong[0]?.id, "recipe-scaler", "long token <=2 edit should match ingredients");

  const garbage = search(idx, "xqzwvkp999");
  assert.deepEqual(garbage, []);
});

test("oracle: substring-AND recall safety net preserves legacy matches() recall without loss", () => {
  const idx = buildIndex(SAMPLE_LISTINGS, {
    keywords: new Map([["irc", "instant messenger relay"]]),
  });

  // "ghost" appears inside "death-ghosts" (hyphenated token "ghosts") and "host" inside "ghosts":
  // Even for mid-word substrings like "lalom" (inside "slalom") or "ake" (inside "baking"),
  // legacy substring-AND matched them, so the safety net must include them after BM25 hits.
  const midWord = search(idx, "lalom");
  assert.ok(midWord.some((h) => h.id === "driftline"), "mid-word substring must not be lost");

  const keywordHit = search(idx, "messenger");
  assert.equal(keywordHit[0]?.id, "irc", "context keywords must be indexed");

  // Multi-word substring recall
  const multi = search(idx, "baking pan");
  assert.equal(multi[0]?.id, "recipe-scaler");
});

test("oracle: M1 fields (tags, topics, hosts, category) and M2 popularity tie-breakers work cleanly", () => {
  const idx = buildIndex(SAMPLE_LISTINGS);
  assert.equal(search(idx, "cooking", { filter: (x) => !x.hidden })[0]?.id, "recipe-scaler");
  assert.equal(search(idx, "finance", { filter: (x) => !x.hidden })[0]?.id, "budget-ledger");
  assert.equal(search(idx, "cli", { filter: (x) => !x.hidden })[0]?.id, "rune-caverns");

  // Two otherwise identical listings tie-broken by M2 opens/users
  const tieListings = [
    { id: "tie-low", title: "Widget Tool", description: "Widget utility", qualityScore: 50, opens: 5, users: 2 },
    { id: "tie-high", title: "Widget Tool", description: "Widget utility", qualityScore: 50, opens: 500, users: 80 },
  ];
  const tieIdx = buildIndex(tieListings);
  const hits = search(tieIdx, "widget");
  assert.equal(hits[0].id, "tie-high", "higher M2 popularity must win tie-break");
});

test("oracle: suggest() returns apps and genre/tag/topic/category/mode filters with exact visible counts", () => {
  const modeNames = new Map([["replay", "Replay checked"], ["local", "Local play or work"]]);
  const idx = buildIndex(SAMPLE_LISTINGS, {
    modeNames,
    sessionRows: (x) => (x.id === "driftline" ? [{ title: "Solo", tags: ["local", "replay"] }] : []),
  });

  const s1 = suggest(idx, "rogue", { appLimit: 5, filterLimit: 5 });
  assert.equal(s1.apps[0]?.id, "rune-caverns");
  const rogueGenre = s1.filters.find((f) => f.kind === "genre" && f.value === "roguelike");
  assert.ok(rogueGenre, "expected roguelike genre filter suggestion");
  assert.equal(rogueGenre.count, 1, "hidden listings must not increment visible facet count");

  const sTopic = suggest(idx, "cook");
  assert.ok(sTopic.filters.some((f) => f.kind === "topic" && f.value === "cooking" && f.count === 1));

  const sCat = suggest(idx, "gam");
  assert.ok(sCat.filters.some((f) => f.kind === "category" && f.value === "Games" && f.count === 3));

  const sMode = suggest(idx, "replay");
  assert.ok(sMode.filters.some((f) => f.kind === "mode" && f.value === "replay" && f.count === 1));

  // Empty and id: queries yield empty suggestions
  assert.deepEqual(suggest(idx, ""), { apps: [], filters: [] });
  assert.deepEqual(suggest(idx, "id:app:driftline"), { apps: [], filters: [] });
  assert.equal(isIdShortcut("id:app:driftline"), true);
  assert.equal(isIdShortcut("ID:user:123"), true);
  assert.equal(isIdShortcut("driftline"), false);
});

test("oracle: fuse() implements Reciprocal Rank Fusion (k=60), preserves exact pins, and handles empty semantic", () => {
  const idx = buildIndex(SAMPLE_LISTINGS);
  const local = [
    { id: "a", score: 10, listing: { id: "a", title: "A" } },
    { id: "b", score: 8, listing: { id: "b", title: "B" } },
    { id: "c", score: 5, listing: { id: "c", title: "C" } },
  ];
  const semantic = [
    { id: "c", score: 0.95 },
    { id: "b", score: 0.88 },
    { id: "d", score: 0.80, listing: { id: "d", title: "D" } },
  ];

  const fused = fuse(local, semantic, 60);
  // Exact RRF scores:
  // b: 1/62 + 1/62 = 2/62 = 0.032258...
  // c: 1/63 + 1/61 = 0.032266... -> c beats b slightly (61*63 = 3843 < 62*62 = 3844)!
  // a: 1/61 = 0.016393...
  // d: 1/63 = 0.015873...
  assert.deepEqual(fused.map((x) => x.id), ["c", "b", "a", "d"]);
  assert.ok(Math.abs(fused[0].score - (1 / 63 + 1 / 61)) < 1e-12);
  assert.ok(Math.abs(fused[1].score - (1 / 62 + 1 / 62)) < 1e-12);
  assert.equal(fused[0].listing.title, "C");
  assert.equal(fused[3].listing.title, "D");

  // Empty semantic preserves local order cleanly
  const localOnly = fuse(local, [], 60);
  assert.deepEqual(localOnly.map((x) => x.id), ["a", "b", "c"]);
  assert.deepEqual(fuse(local, null, 60).map((x) => x.id), ["a", "b", "c"]);

  // Exact pin stays rank #1 even when semantic favors another item
  const pinnedLocal = [
    { id: "driftline", score: 1005, exactPin: 3, listing: SAMPLE_LISTINGS[0] },
    { id: "drift-salvage", score: 5, exactPin: 0, listing: SAMPLE_LISTINGS[1] },
  ];
  const semOther = [
    { id: "drift-salvage", score: 0.99 },
    { id: "rune-caverns", score: 0.91 },
  ];
  const fusedPinned = fuse(pinnedLocal, semOther, 60, idx);
  assert.equal(fusedPinned[0].id, "driftline", "exact title/id pin must stay at rank #1 after RRF");
  assert.equal(fusedPinned.find((x) => x.id === "rune-caverns")?.listing?.title, "Rune Caverns");
});

test("pbt: search() invariants hold across 150 randomized queries (no duplicates, hidden excluded by default, honors filter/limit/includeHidden, zero substring recall loss)", () => {
  const idx = buildIndex(SAMPLE_LISTINGS);
  const adminIdx = buildIndex(SAMPLE_LISTINGS, { includeHidden: true });
  let seed = 0x13579bdf;
  const next = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed;
  };
  const vocab = [
    "drift", "drif", "river", "space", "rogue", "bake", "baking", "cook",
    "budget", "chat", "ghost", "slalom", "web", "tools", "games", "xyzzy",
    "constructor", "__proto__", "toString", "driftlien", "dungeon", "finance",
    "secret", "hidden", "draft",
  ];
  for (let i = 0; i < 150; i++) {
    const wordCount = 1 + (next() % 3);
    const words = [];
    for (let w = 0; w < wordCount; w++) words.push(vocab[next() % vocab.length]);
    const q = words.join(" ");
    const limit = next() % 2 === 0 ? 1 + (next() % 5) : undefined;
    const filter = next() % 3 === 0 ? (x) => x.category !== "Social" : undefined;

    // 1. Default public search on public index never leaks hidden listings
    const hits = search(idx, q, { limit, filter });
    const ids = hits.map((h) => h.id);
    assert.equal(new Set(ids).size, ids.length, `duplicate ids for query ${JSON.stringify(q)}`);
    assert.ok(hits.every((h) => !h.listing?.hidden), `hidden listing leaked for ${JSON.stringify(q)}`);
    if (limit !== undefined) {
      assert.ok(hits.length <= limit, `exceeded limit ${limit} for ${JSON.stringify(q)}`);
    }
    if (filter) {
      assert.ok(hits.every((h) => filter(h.listing)), `filter violated for ${JSON.stringify(q)}`);
    }
    // Check zero recall loss vs legacy substring-AND for visible listings when unlimited
    if (limit === undefined) {
      const qWords = q.toLowerCase().split(/\s+/);
      for (const item of SAMPLE_LISTINGS) {
        if (item.hidden) continue;
        if (filter && !filter(item)) continue;
        const hay = buildHaystack(item);
        if (qWords.every((w) => hay.includes(w))) {
          assert.ok(ids.includes(item.id), `recall loss: ${item.id} missed for ${JSON.stringify(q)}`);
        }
      }
    }

    // 2. Admin index still excludes hidden listings unless includeHidden: true is passed
    const adminDefaultHits = search(adminIdx, q, { limit, filter });
    assert.ok(
      adminDefaultHits.every((h) => !h.listing?.hidden),
      `admin index leaked hidden listing without includeHidden for ${JSON.stringify(q)}`,
    );

    const adminOptInHits = search(adminIdx, q, { limit, filter, includeHidden: true });
    const adminIds = adminOptInHits.map((h) => h.id);
    assert.equal(new Set(adminIds).size, adminIds.length, `duplicate admin ids for ${JSON.stringify(q)}`);
    if (limit === undefined) {
      const qWords = q.toLowerCase().split(/\s+/);
      for (const item of SAMPLE_LISTINGS) {
        if (filter && !filter(item)) continue;
        const hay = buildHaystack(item);
        if (qWords.every((w) => hay.includes(w))) {
          assert.ok(
            adminIds.includes(item.id),
            `admin includeHidden recall loss: ${item.id} missed for ${JSON.stringify(q)}`,
          );
        }
      }
    }
  }
});

test("oracle: offline & starter packaging parity includes store/search.mjs and bm25.mjs with bumped SW cache", () => {
  const buildSh = readFileSync(join(PKG_DIR, "build-starter.sh"), "utf8");
  assert.match(buildSh, /cp store\/\{[^}]*search\.mjs[^}]*\}/, "build-starter.sh must copy store/search.mjs");
  assert.match(buildSh, /cp -r services "\$dest\/services"/, "build-starter.sh must copy services/ (bm25.mjs)");

  const swJs = readFileSync(join(PKG_DIR, "store/sw.js"), "utf8");
  const verMatch = swJs.match(/const SHELL_CACHE = "id-launchpad-shell-v(\d+)";/);
  assert.ok(verMatch && Number(verMatch[1]) >= 11, "store/sw.js SHELL_CACHE must be bumped to >= v11");
  assert.ok(swJs.includes('"/try/store/search.mjs"'), "PRECACHE_URLS must include /try/store/search.mjs");
  assert.ok(
    swJs.includes('"/try/services/atlas-notes/bm25.mjs"'),
    "PRECACHE_URLS must include /try/services/atlas-notes/bm25.mjs",
  );

  for (const rel of ["store/search.mjs", "services/atlas-notes/bm25.mjs"]) {
    const p = join(PKG_DIR, rel);
    assert.ok(existsSync(p) && statSync(p).size > 0, `missing or empty asset: ${rel}`);
  }
});

test("oracle: sortedTerms is strictly lexicographically sorted for numeric + alphanumeric tokens and matches linear prefix filter", () => {
  const numericListings = [
    { id: "n2", title: "2 Player Chess", description: "Play with 2 players" },
    { id: "n8", title: "8 Bit Synth", description: "Classic 8 voice synth" },
    { id: "n9", title: "9 Lives", description: "Cat platformer with 9 stages" },
    { id: "n10", title: "10 Seconds", description: "Beat the 10 second timer" },
    { id: "n100", title: "100 Doors", description: "Open 100 puzzle rooms" },
    { id: "n10x10", title: "10x10 Grid", description: "Block puzzle on a 10x10 board" },
    { id: "n2002", title: "2002 Arcade", description: "Retro 2002 high score run" },
    { id: "n2048", title: "2048 Merge", description: "Slide tiles to reach 2048" },
  ];
  const idx = buildIndex(numericListings);
  for (let i = 1; i < idx.sortedTerms.length; i++) {
    assert.ok(
      idx.sortedTerms[i - 1] < idx.sortedTerms[i],
      `lex inversion at ${i}: ${idx.sortedTerms[i - 1]} >= ${idx.sortedTerms[i]}`,
    );
  }
  for (const prefix of ["1", "2", "10", "20", "100", "200"]) {
    const expected = idx.sortedTerms.filter((t) => t.startsWith(prefix) && t !== prefix);
    const actual = findPrefixTerms(idx.sortedTerms, prefix, 100);
    assert.deepEqual(actual, expected, `findPrefixTerms mismatch for prefix ${JSON.stringify(prefix)}`);
  }
  assert.ok(findPrefixTerms(idx.sortedTerms, "10", 20).includes("100"));
  assert.ok(findPrefixTerms(idx.sortedTerms, "10", 20).includes("10x10"));
  assert.deepEqual(findPrefixTerms(idx.sortedTerms, "20", 20), ["2002", "2048"]);

  // Also verify zero lex inversions and prefix parity on the real packaged catalog.
  const packaged = JSON.parse(readFileSync(join(PKG_DIR, "src/packaged.json"), "utf8"));
  const realIdx = buildIndex(packaged);
  for (let i = 1; i < realIdx.sortedTerms.length; i++) {
    assert.ok(
      realIdx.sortedTerms[i - 1] < realIdx.sortedTerms[i],
      `real catalog lex inversion at ${i}: ${realIdx.sortedTerms[i - 1]} >= ${realIdx.sortedTerms[i]}`,
    );
  }
  for (const prefix of ["10", "20", "2", "1", "3"]) {
    const expected = realIdx.sortedTerms.filter((t) => t.startsWith(prefix) && t !== prefix).slice(0, 20);
    assert.deepEqual(findPrefixTerms(realIdx.sortedTerms, prefix, 20), expected);
  }
});

test("oracle: fuse() deduplicates repeated IDs in semanticRanked so each ID contributes at most once", () => {
  const local = [
    { id: "a", score: 10, listing: { id: "a", title: "A" } },
    { id: "b", score: 8, listing: { id: "b", title: "B" } },
  ];
  const semanticWithDupes = [
    { id: "b", score: 0.99 },
    { id: "b", score: 0.95 },
    { id: "b", score: 0.90 },
    { id: "a", score: 0.85 },
  ];
  const fused = fuse(local, semanticWithDupes, 60);
  assert.equal(fused.length, 2);
  const hitB = fused.find((h) => h.id === "b");
  const expectedB = 1 / (60 + 2) + 1 / (60 + 1);
  assert.ok(
    Math.abs(hitB.score - expectedB) < 1e-12,
    `duplicate semantic IDs inflated score: expected ${expectedB}, got ${hitB.score}`,
  );
  const hitA = fused.find((h) => h.id === "a");
  const expectedA = 1 / (60 + 1) + 1 / (60 + 4);
  assert.ok(Math.abs(hitA.score - expectedA) < 1e-12);
});

test("oracle: 10KB worst-case unmatched query completes quickly without main-thread fuzzy stall", () => {
  const packaged = JSON.parse(readFileSync(join(PKG_DIR, "src/packaged.json"), "utf8"));
  const idx = buildIndex(packaged);
  const tokens = [];
  for (let i = 0; i < 1200; i++) {
    tokens.push("axqz" + i.toString(36).padStart(4, "0"));
  }
  const hugeQuery = tokens.join(" ");
  assert.ok(hugeQuery.length >= 10000);

  const start = performance.now();
  const hits = search(idx, hugeQuery);
  const elapsedMs = performance.now() - start;
  assert.ok(Array.isArray(hits));
  assert.ok(elapsedMs < 150, `expected < 150ms for 10KB query, took ${elapsedMs.toFixed(2)}ms`);
});

test("oracle: suggest() handles non-finite limits symmetrically and buildHaystack() includes id without name", () => {
  const listings = [
    { id: "death-ghosts", title: "Spectral Manor", description: "Haunted mansion puzzle", genres: ["puzzle"] },
    { id: "alpha-1", title: "Visible One", description: "Visible app", genres: ["visible-genre"] },
    { id: "alpha-2", title: "Visible Two", description: "Visible app", genres: ["visible-genre"] },
  ];
  const idx = buildIndex(listings);

  // Mid-word ID substring works even when .name is omitted
  assert.ok(buildHaystack(listings[0]).includes("death-ghosts"));
  const midIdHits = search(idx, "eath");
  assert.equal(midIdHits.length, 1);
  assert.equal(midIdHits[0].id, "death-ghosts");

  // Non-finite limit (NaN / Infinity) falls back cleanly to default 6 for both apps and filters
  const nanSuggest = suggest(idx, "visible", { limit: Number.NaN });
  assert.equal(nanSuggest.apps.length, 2);
  assert.equal(nanSuggest.filters.length, 1);
  const infSuggest = suggest(idx, "visible", { limit: Number.POSITIVE_INFINITY });
  assert.equal(infSuggest.apps.length, 2);
  assert.equal(infSuggest.filters.length, 1);
});

test("oracle: hidden and private listings are excluded by default across buildIndex, search, suggest, and BM25 vocabulary", () => {
  const visible = [
    {
      id: "public-quartz",
      title: "Public Quartz Miner",
      description: "Mine crystalline quartz veins with a compass.",
      category: "Games",
      genres: ["mining"],
      tags: ["quartz"],
      topics: ["geology"],
    },
    {
      id: "public-basalt",
      title: "Basalt Quarry",
      description: "Stack basalt blocks.",
      category: "Games",
      genres: ["puzzle"],
      tags: ["blocks"],
    },
  ];
  const hiddenVariants = [
    {
      id: "hidden-bool",
      title: "Secret Quartz Bool",
      description: "Hidden boolean quartz vault with xylophonia.",
      category: "SecretCat",
      genres: ["mining"],
      tags: ["quartz", "secret-tag-bool"],
      topics: ["geology"],
      hidden: true,
    },
    {
      id: "hidden-int",
      title: "Secret Quartz Int",
      description: "SQLite integer hidden=1 quartz entry.",
      category: "SecretCat",
      genres: ["mining"],
      tags: ["quartz", "secret-tag-int"],
      hidden: 1,
    },
    {
      id: "private-flag",
      title: "Private Quartz Flag",
      description: "Private flag quartz draft.",
      category: "SecretCat",
      genres: ["mining"],
      tags: ["quartz", "secret-tag-priv"],
      private: true,
    },
    {
      id: "private-visibility",
      title: "Private Visibility Quartz",
      description: "Uppercase PRIVATE visibility quartz draft.",
      category: "SecretCat",
      genres: ["mining"],
      tags: ["quartz", "secret-tag-vis"],
      visibility: " PRIVATE ",
    },
  ];

  const cleanIdx = buildIndex(visible);
  const mixedIdx = buildIndex([...visible, ...hiddenVariants]);

  assert.equal(mixedIdx.count, visible.length);
  assert.equal(mixedIdx.bm25.docCount, visible.length);
  assert.deepEqual(mixedIdx.sortedTerms, cleanIdx.sortedTerms, "hidden terms must not leak into sortedTerms");
  assert.equal(mixedIdx.byId.has("hidden-bool"), false);
  assert.equal(mixedIdx.byId.has("hidden-int"), false);
  assert.equal(mixedIdx.byId.has("private-flag"), false);
  assert.equal(mixedIdx.byId.has("private-visibility"), false);

  // Search scores and results are byte-for-byte identical whether hidden items were passed in or not
  const cleanHits = search(cleanIdx, "quartz");
  const mixedHits = search(mixedIdx, "quartz");
  assert.deepEqual(
    mixedHits.map((h) => ({ id: h.id, score: h.score })),
    cleanHits.map((h) => ({ id: h.id, score: h.score })),
  );
  assert.deepEqual(search(mixedIdx, "xylophonia"), []);

  // suggest() excludes hidden items from both apps and filters
  const sug = suggest(mixedIdx, "quartz", { limit: 10 });
  assert.deepEqual(sug.apps.map((a) => a.id), ["public-quartz"]);
  assert.deepEqual(
    sug.filters.filter((f) => f.kind === "tag" && f.value === "quartz").map((f) => f.count),
    [1],
  );
  assert.deepEqual(suggest(mixedIdx, "secret-tag", { limit: 10 }), { apps: [], filters: [] });

  // Hidden-only terms must not suppress typo tolerance or starve MAX_PREFIX_EXPANSIONS (20)
  const interferenceListings = [
    { id: "vis-compass", title: "Compass App", description: "Navigate with a compass." },
    { id: "hid-typo-trap", title: "Compasx Trap", description: "compasx exact typo trap", hidden: true },
    ...Array.from({ length: 25 }, (_, i) => ({
      id: `hid-quasar-${i}`,
      title: `Quasar${String(i).padStart(2, "0")}`,
      description: `Hidden quasar${String(i).padStart(2, "0")} entry`,
      hidden: true,
    })),
    { id: "vis-quasar", title: "Quasarzz Beacon", description: "Visible quasarzz beacon." },
  ];
  const noInterferenceIdx = buildIndex(interferenceListings);
  assert.deepEqual(search(noInterferenceIdx, "compasx").map((h) => h.id), ["vis-compass"]);
  assert.deepEqual(search(noInterferenceIdx, "quas").map((h) => h.id), ["vis-quasar"]);
});

test("oracle: admin includeHidden opt-in, all-hidden catalog, and post-index hidden mutation safety", () => {
  const mixed = [
    { id: "vis-1", title: "Visible Obsidian", description: "Public obsidian app", genres: ["puzzle"], tags: ["obsidian"] },
    { id: "hid-1", title: "Hidden Obsidian", description: "Hidden obsidian release", genres: ["puzzle"], tags: ["obsidian"], hidden: true },
    { id: "priv-1", title: "Private Obsidian", description: "Private obsidian release", genres: ["puzzle"], tags: ["obsidian"], visibility: "PRIVATE" },
  ];

  // Admin index opt-in allows admin search/suggest apps when explicitly requested,
  // while default search/suggest still exclude hidden/private items and facets stay public-only.
  const adminIdx = buildIndex(mixed, { includeHidden: true });
  assert.equal(adminIdx.count, 3);
  assert.deepEqual(search(adminIdx, "obsidian").map((h) => h.id), ["vis-1"]);
  assert.deepEqual(suggest(adminIdx, "obsidian").apps.map((h) => h.id), ["vis-1"]);

  const adminHits = search(adminIdx, "obsidian", { includeHidden: true });
  assert.deepEqual(new Set(adminHits.map((h) => h.id)), new Set(["vis-1", "hid-1", "priv-1"]));
  const adminSug = suggest(adminIdx, "obsidian", { includeHidden: true, limit: 10 });
  assert.deepEqual(new Set(adminSug.apps.map((h) => h.id)), new Set(["vis-1", "hid-1", "priv-1"]));
  const obsidianTag = adminSug.filters.find((f) => f.kind === "tag" && f.value === "obsidian");
  assert.equal(obsidianTag?.count, 1, "facet counts must never include hidden/private listings even on admin index");

  // All-hidden catalog returns clean empty index, search, and suggest
  const allHiddenIdx = buildIndex([
    { id: "only-hidden", title: "Ghost App", description: "Only hidden", hidden: true },
    { id: "only-private", title: "Private App", description: "Only private", private: true },
  ]);
  assert.equal(allHiddenIdx.count, 0);
  assert.equal(allHiddenIdx.bm25.docCount, 0);
  assert.deepEqual(allHiddenIdx.sortedTerms, []);
  assert.deepEqual(search(allHiddenIdx, "ghost"), []);
  assert.deepEqual(suggest(allHiddenIdx, "ghost"), { apps: [], filters: [] });

  // Post-index mutation listing.hidden = true is caught by search() and suggest()
  const mutable = [
    { id: "live-1", title: "Amber Lantern", description: "Glowing amber lantern." },
    { id: "live-2", title: "Amber Compass", description: "Glowing amber compass." },
  ];
  const liveIdx = buildIndex(mutable);
  assert.equal(search(liveIdx, "amber").length, 2);
  mutable[0].hidden = true;
  assert.deepEqual(search(liveIdx, "amber").map((h) => h.id), ["live-2"]);
  assert.deepEqual(search(liveIdx, "lantern"), []);
  assert.deepEqual(search(liveIdx, "amber lantern"), []);
  assert.deepEqual(suggest(liveIdx, "amber").apps.map((h) => h.id), ["live-2"]);
});

test("oracle (#32083): multi-term search requires conjunctive token coverage so single-token hits do not leak across taxonomy boundaries", () => {
  const taxonomyListings = [
    {
      id: "roc-world",
      title: "Roc World",
      description: "ID/Roc app platform for world apps.",
      kind: "platform",
      category: "Platforms",
      runtimeKind: "id-roc-platform",
    },
    {
      id: "chip-8",
      title: "CHIP-8",
      description: "Step through instructions and examine the registers of ID's Roc CHIP-8 virtual machine.",
      kind: "cartridge-machine",
      category: "Cartridge machines",
      runtimeKind: "cartridge-machine",
      compatibilityTier: "cartridge-runtime",
    },
    {
      id: "wasm-4",
      title: "WASM-4",
      description: "Fantasy console cartridge demonstration.",
      kind: "cartridge-machine",
      category: "Cartridge machines",
      runtimeKind: "cartridge-machine",
      compatibilityTier: "fixture-preview",
    },
    {
      id: "chip8",
      title: "CHIP-8 VM",
      description: "Trace a tiny virtual machine as it draws a sprite on a 64 by 32 display.",
      kind: "app",
      category: "Games",
    },
    {
      id: "flock-roc",
      title: "Flock Roc",
      description: "Fixture preview written in Roc.",
      kind: "fixture-subset",
      category: "Examples & Fixtures",
      runtimeKind: "fixture-subset",
    },
  ];
  const idx = buildIndex(taxonomyListings);

  // "roc platform" must NOT leak chip-8 or flock-roc (which only match "roc").
  const rocPlatformIds = search(idx, "roc platform").map((h) => h.id);
  assert.deepEqual(rocPlatformIds, ["roc-world"]);

  // "cartridge-machine" and "cartridge machine" must NOT leak chip8 (which only matches "machine").
  assert.deepEqual(search(idx, "cartridge-machine").map((h) => h.id).sort(), ["chip-8", "wasm-4"]);
  assert.deepEqual(search(idx, "cartridge machine").map((h) => h.id).sort(), ["chip-8", "wasm-4"]);

  // "fixture-subset" must NOT leak wasm-4 (which only matches "fixture" via compatibilityTier "fixture-preview").
  assert.deepEqual(search(idx, "fixture-subset").map((h) => h.id), ["flock-roc"]);

  // Multi-word typo + last-token prefix still succeeds when all query tokens match.
  const sampleIdx = buildIndex(SAMPLE_LISTINGS);
  assert.equal(search(sampleIdx, "rivr slal")[0]?.id, "driftline");
  // Non-last-token short substring ("ro") + exact token ("platform") still preserved via substring-AND safety net
  // AND preserves title exactPin=1 and BM25 score ahead of body/tag-only matches (kills S4a).
  assert.deepEqual(search(idx, "ro platform").map((h) => h.id), ["roc-world"]);
  const rankingIdx = buildIndex([
    { id: "a-body", title: "General Utility", description: "Contains ro and platform in body only." },
    { id: "m-tags", title: "Alpha Helper", description: "Mentions ro here.", tags: ["platform"] },
    { id: "z-title", title: "Roc Platform", description: "ID/Roc app platform." },
  ]);
  const roPlatformHits = search(rankingIdx, "ro platform");
  assert.equal(roPlatformHits.length, 3);
  assert.equal(roPlatformHits[0].id, "z-title", "title-matching 'Roc Platform' must rank #1 over body/tag matches");
  assert.equal(roPlatformHits[0].exactPin, 1, "substring-AND title match must retain exactPin === 1");
  assert.ok(roPlatformHits[0].score > 1, `expected preserved BM25+title score > 1, got ${roPlatformHits[0].score}`);
  assert.ok(roPlatformHits[0].score > roPlatformHits[1].score);
});

test("oracle (DEFECT-1): repeated matching words and 5,000-word distinct punctuation floods stay bounded under <150ms", () => {
  const packaged = JSON.parse(readFileSync(join(PKG_DIR, "src/packaged.json"), "utf8"));
  const catalogWithWasm = packaged.map((entry) => ({
    ...entry,
    required: Array.isArray(entry.required) && entry.required.length ? entry.required : ["WebAssembly"],
  }));
  const idx = buildIndex(catalogWithWasm);

  const distinctPunct = Array.from({ length: 5000 }, (_, i) =>
    i.toString(2).padStart(13, "0").replace(/0/g, "!").replace(/1/g, "?"),
  );
  assert.equal(new Set(distinctPunct).size, 5000);

  const baselineId = search(idx, "id");
  const baselineWasm = search(idx, "webassembly");
  assert.ok(baselineId.length > 0);
  assert.equal(baselineWasm.length, catalogWithWasm.length);

  const stressCases = [
    ["10KB repeated 'id '", "id ".repeat(3400), baselineId.map((h) => h.id)],
    ["10KB repeated 'roc '", "roc ".repeat(2550), search(idx, "roc").map((h) => h.id)],
    ["10KB repeated 'a '", "a ".repeat(5000), search(idx, "a").map((h) => h.id)],
    ["90KB repeated regex metachars", "((a+)+)$ ".repeat(10000), null],
    ["webassembly + 5000 distinct punctuation words", "webassembly " + distinctPunct.join(" "), null],
    ["5000 distinct punctuation words + webassembly", distinctPunct.join(" ") + " webassembly", null],
  ];

  for (const [label, query, expectedIds] of stressCases) {
    const t0 = performance.now();
    const hits = search(idx, query);
    const elapsedMs = performance.now() - t0;
    assert.ok(elapsedMs < 150, `${label}: expected < 150ms, took ${elapsedMs.toFixed(2)}ms`);
    if (expectedIds) {
      assert.deepEqual(
        hits.map((h) => h.id),
        expectedIds,
        `${label}: deduplicated query must preserve exact ranking and result set`,
      );
    }
  }

  // Verify punctuation flood preserves matchedField regardless of whether punctuation precedes or follows token.
  const titleFloodIdx = buildIndex([
    { id: "wasm-title", title: "WebAssembly Workbench", description: "Build tools." },
    { id: "wasm-body", title: "General Tool", description: "Runs on webassembly." },
  ]);
  const forwardHits = search(titleFloodIdx, "webassembly " + distinctPunct.join(" "));
  const reverseHits = search(titleFloodIdx, distinctPunct.join(" ") + " webassembly");
  assert.equal(forwardHits[0]?.id, "wasm-title");
  assert.equal(forwardHits[0]?.matchedField, "title");
  assert.equal(reverseHits[0]?.id, "wasm-title");
  assert.equal(reverseHits[0]?.matchedField, "title");

  // Kills S-D1b: MAX_SUBSTRING_WORDS (64) caps Step 5 substring-AND fallback on real packaged.json haystacks.
  const longestEntry = idx.entries.reduce((a, b) => (b.haystack.length > a.haystack.length ? b : a));
  const distinctSubs = [];
  const seenSubs = new Set();
  for (const len of [2, 3]) {
    for (let i = 0; i <= longestEntry.haystack.length - len && distinctSubs.length < 65; i += 1) {
      const sub = longestEntry.haystack.slice(i, i + len);
      if (
        /^[a-z]{2,3}$/.test(sub) &&
        !seenSubs.has(sub) &&
        !Object.prototype.hasOwnProperty.call(idx.bm25.postings, sub)
      ) {
        seenSubs.add(sub);
        distinctSubs.push(sub);
      }
    }
  }
  assert.equal(distinctSubs.length, 65, "expected 65 distinct non-token substrings from real packaged.json haystack");
  const hits64 = search(idx, distinctSubs.slice(0, 64).join(" "));
  assert.ok(
    hits64.some((h) => h.id === longestEntry.id),
    `exact boundary 64 distinct matching substrings must match '${longestEntry.id}'`,
  );
  const hits65 = search(idx, distinctSubs.join(" "));
  assert.equal(
    hits65.length,
    0,
    "65 (> MAX_SUBSTRING_WORDS=64) distinct matching substrings must not trigger unbounded substring-AND fallback",
  );

  // Synthetic 200-listing / 500-distinct-shared-substring catalog stays <150ms with 0 hits (kills S-D1b DoS regression).
  const sharedSubs = Array.from({ length: 500 }, (_, i) => "q" + i.toString(36).padStart(2, "0"));
  assert.equal(new Set(sharedSubs).size, 500);
  const sharedBlob = sharedSubs.join("");
  const synthIdx = buildIndex(
    Array.from({ length: 200 }, (_, i) => ({
      id: `synth-${i}`,
      title: `Synthetic Listing ${i}`,
      description: sharedBlob,
    })),
  );
  const synthT0 = performance.now();
  const synthHits = search(synthIdx, sharedSubs.join(" "));
  const synthElapsedMs = performance.now() - synthT0;
  assert.equal(synthHits.length, 0, "500 shared substrings (> MAX_SUBSTRING_WORDS) must return 0 hits");
  assert.ok(synthElapsedMs < 150, `200-listing / 500-substring query expected < 150ms, took ${synthElapsedMs.toFixed(2)}ms`);
});

test("oracle (DEFECT-2): unrelated or hidden last-token prefix matches must not suppress multi-token typo tolerance", () => {
  const listings = [
    {
      id: "flock-roc",
      title: "Flock Roc",
      description: "Fixture subset preview written in Roc.",
      kind: "fixture-subset",
      runtimeKind: "fixture-subset",
    },
    {
      id: "roc-egui",
      title: "Roc Egui",
      description: "Fixture subset preview for egui.",
      kind: "fixture-subset",
      runtimeKind: "fixture-subset",
    },
    {
      id: "wasm-4",
      title: "WASM-4",
      description: "Fantasy console cartridge machine preview.",
      kind: "cartridge-machine",
      runtimeKind: "cartridge-machine",
      compatibilityTier: "fixture-preview",
    },
    {
      id: "pinball-table",
      title: "Pinball Table",
      description: "Arcade pinball physics with high-precision substeps.",
      kind: "app",
    },
    {
      id: "hidden-fixture-substeps",
      title: "Hidden Fixture Substeps",
      description: "Hidden fixture listing with physics substeps.",
      kind: "app",
      hidden: true,
    },
  ];
  const idx = buildIndex(listings);

  // Visible unrelated doc ("pinball-table" with "substeps", without "fixture") must not block "subste" -> "subset".
  assert.deepEqual(
    search(idx, "fixture subste", { filter: (x) => !x.hidden }).map((h) => h.id).sort(),
    ["flock-roc", "roc-egui"],
    "expected visible fixture-subset listings despite unrelated 'substeps' and hidden 'fixture'+'substeps'",
  );

  // Even without hidden-fixture-substeps present, unrelated visible 'substeps' alone must not drop "fixture subste".
  const visibleOnlyIdx = buildIndex(listings.filter((x) => !x.hidden));
  assert.deepEqual(
    search(visibleOnlyIdx, "fixture subste").map((h) => h.id).sort(),
    ["flock-roc", "roc-egui"],
  );

  // Multi-token first-word typo + last-word valid prefix continues to match cleanly without leaks.
  assert.deepEqual(
    search(idx, "fixtrue sub", { filter: (x) => !x.hidden }).map((h) => h.id).sort(),
    ["flock-roc", "roc-egui"],
  );
  assert.deepEqual(search(idx, "cartrdge mach").map((h) => h.id), ["wasm-4"]);
  assert.deepEqual(search(idx, "cartridge mach").map((h) => h.id), ["wasm-4"]);
  assert.equal(search(buildIndex(SAMPLE_LISTINGS), "rivr slal")[0]?.id, "driftline");
});

test("oracle (UX-T3-1 / #32083): combobox dropdown renders resolvedCategory honesty and omits duplicate category/genre labels", () => {
  const listings = [
    {
      id: "chip-8",
      title: "CHIP-8",
      description: "CHIP-8 cartridge machine profile.",
      kind: "cartridge-machine",
      category: "Tool",
      primaryGenre: "programming",
      runtimeKind: "cartridge-machine",
    },
    {
      id: "wasm-4",
      title: "WASM-4",
      description: "WASM-4 cartridge machine preview.",
      kind: "cartridge-machine",
      category: "Tool",
      primaryGenre: "arcade",
      runtimeKind: "cartridge-machine",
    },
    {
      id: "flock-roc",
      title: "Flock Roc",
      description: "Simulation fixture preview written in Roc.",
      kind: "fixture-subset",
      category: "Simulation",
      primaryGenre: "simulation",
      runtimeKind: "fixture-subset",
    },
    {
      id: "roc-world",
      title: "Roc World",
      description: "ID/Roc app execution platform.",
      kind: "platform",
      category: "Tool",
      primaryGenre: "platform",
      runtimeKind: "id-roc-platform",
    },
    {
      id: "joust-flap",
      title: "Joust Flap",
      description: "Arcade platformer game.",
      kind: "app",
      category: "Games",
      primaryGenre: "platform",
    },
  ];
  const resolveCategory = (x) =>
    x.kind === "cartridge-machine"
      ? "Cartridge machines"
      : x.kind === "fixture-subset"
        ? "Examples & Fixtures"
        : x.kind === "platform"
          ? "Platforms"
          : x.category;

  const idx = buildIndex(listings, { category: resolveCategory });

  // Hits from search() and fuse() preserve resolvedCategory.
  const chipHit = search(idx, "chip-8")[0];
  assert.equal(chipHit.resolvedCategory, "Cartridge machines");
  const fusedHits = fuse([], [{ id: "wasm-4", score: 0.9 }], 60, idx);
  assert.equal(fusedHits[0].resolvedCategory, "Cartridge machines");

  // Minimal deterministic DOM mock for exercising createSearchCombobox.renderDropdown().
  const makeNode = (tag, doc) => {
    const attrs = new Map();
    const listeners = new Map();
    const node = {
      tagName: tag.toUpperCase(),
      ownerDocument: doc,
      id: "",
      value: "",
      hidden: false,
      textContent: "",
      className: "",
      dataset: {},
      children: [],
      parentNode: null,
      setAttribute(k, v) {
        attrs.set(k, String(v));
        if (k === "id") node.id = String(v);
      },
      getAttribute(k) {
        return attrs.has(k) ? attrs.get(k) : null;
      },
      append(...kids) {
        for (const k of kids) {
          if (!k) continue;
          k.parentNode = node;
          node.children.push(k);
        }
      },
      replaceChildren(...kids) {
        node.children = [];
        node.append(...kids);
      },
      contains(target) {
        return target === node || node.children.some((c) => c.contains?.(target));
      },
      closest() {
        return null;
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, []);
        listeners.get(type).push(fn);
      },
      removeEventListener() {},
      dispatch(type) {
        for (const fn of listeners.get(type) ?? []) {
          fn({ type, target: node, isComposing: false, preventDefault() {}, stopPropagation() {} });
        }
      },
    };
    return node;
  };
  const doc = {
    activeElement: null,
    createElement(tag) {
      return makeNode(tag, doc);
    },
    addEventListener() {},
    removeEventListener() {},
  };
  const findAllByClass = (root, cls, out = []) => {
    if (String(root.className || "").split(/\s+/).includes(cls)) out.push(root);
    for (const child of root.children ?? []) findAllByClass(child, cls, out);
    return out;
  };

  const input = makeNode("input", doc);
  const listbox = makeNode("div", doc);
  const combo = createSearchCombobox({
    input,
    listbox,
    getSuggestions: (q) => suggest(idx, q, { appLimit: 6, filterLimit: 4 }),
    onSelectApp() {},
    onSelectFilter() {},
  });

  const expectedMetaByQuery = [
    ["chip-8", "CHIP-8", "Cartridge machines · Programming"],
    ["wasm-4", "WASM-4", "Cartridge machines · Arcade"],
    ["flock-roc", "Flock Roc", "Examples & Fixtures · Simulation"],
    ["roc-world", "Roc World", "Platforms"],
    ["joust-flap", "Joust Flap", "Games · Platform"],
  ];

  for (const [query, expectedTitle, expectedMeta] of expectedMetaByQuery) {
    input.value = query;
    input.dispatch("input");
    const appOpts = findAllByClass(listbox, "search-option-app");
    const match = appOpts.find(
      (opt) => findAllByClass(opt, "search-option-title")[0]?.textContent === expectedTitle,
    );
    assert.ok(match, `expected combobox option for ${expectedTitle}`);
    const meta = findAllByClass(match, "search-option-meta")[0]?.textContent;
    assert.equal(
      meta,
      expectedMeta,
      `combobox meta for ${query} must render ${JSON.stringify(expectedMeta)}, got ${JSON.stringify(meta)}`,
    );
  }
  combo.destroy();
});

test("oracle (F2-A/B/C / #32083): hostile primaryGenre inputs, fuse() function lookup & spoofing trust boundary, and symmetric plural dedup", () => {
  const nullProto = Object.create(null);
  const sym = Symbol("genre");
  const listings = [
    {
      id: "h-nullproto",
      title: "NullProto App",
      description: "Null prototype genre test.",
      kind: "app",
      category: "Games",
      primaryGenre: nullProto,
      genres: [nullProto, "   ", "arcade"],
    },
    {
      id: "h-symbol",
      title: "Symbol App",
      description: "Symbol genre test.",
      kind: "app",
      category: "Games",
      primaryGenre: sym,
      genres: [sym, "puzzle"],
    },
    {
      id: "h-ws",
      title: "Whitespace App",
      description: "Whitespace primaryGenre falls back to genres.",
      kind: "app",
      category: "Games",
      primaryGenre: "   ",
      genres: ["  ", "racing"],
    },
    {
      id: "h-obj",
      title: "Object App",
      description: "Object primaryGenre ignored.",
      kind: "app",
      category: "Games",
      primaryGenre: { bad: true },
      genres: [{ nope: 1 }],
    },
    {
      id: "chip-8",
      title: "CHIP-8",
      description: "CHIP-8 cartridge machine profile.",
      kind: "cartridge-machine",
      category: "Tool",
      primaryGenre: "programming",
    },
    {
      id: "dedup-util",
      title: "Util Dedup",
      description: "Utilities plural dedup.",
      kind: "app",
      category: "Utilities",
      primaryGenre: "utility",
    },
    {
      id: "dedup-box",
      title: "Box Dedup",
      description: "Boxes es plural dedup.",
      kind: "app",
      category: "Boxes",
      primaryGenre: "box",
    },
    {
      id: "dedup-rev-plat",
      title: "Rev Platform Dedup",
      description: "Singular category with plural genre.",
      kind: "app",
      category: "Platform",
      primaryGenre: "platforms",
    },
    {
      id: "dedup-chess",
      title: "Chess NoFalseDedup",
      description: "Words ending in -ss must not falsely dedup.",
      kind: "app",
      category: "Chess",
      primaryGenre: "ches",
    },
  ];

  const resolveCategory = (x) => (x.kind === "cartridge-machine" ? "Cartridge machines" : x.category);
  const idx = buildIndex(listings, { category: resolveCategory });

  // 1. fuse() supports function lookup, ignores whitespace shadowing, refuses semantic spoofing,
  //    and ignores non-string byId resolvedCategory values.
  const fnLookupHits = fuse(
    [],
    [{ id: "chip-8", score: 0.8 }],
    60,
    (id) => (id === "chip-8" ? { id: "chip-8", title: "CHIP-8", resolvedCategory: "Cartridge machines" } : null),
  );
  assert.equal(fnLookupHits[0]?.resolvedCategory, "Cartridge machines");

  const wsLocalHits = fuse(
    [{ id: "chip-8", resolvedCategory: "   " }],
    [],
    60,
    idx,
  );
  assert.equal(
    wsLocalHits[0]?.resolvedCategory,
    "Cartridge machines",
    "whitespace-only local resolvedCategory must not shadow authoritative lookup",
  );

  const spoofedSemanticOnly = fuse(
    [],
    [{ id: "chip-8", score: 0.99, resolvedCategory: "Platforms" }],
    60,
    idx,
  );
  assert.equal(
    spoofedSemanticOnly[0]?.resolvedCategory,
    "Cartridge machines",
    "semantic hit must NEVER spoof 'Platforms' over authoritative lookup resolvedCategory",
  );

  const spoofedOverLocal = fuse(
    [{ id: "chip-8", resolvedCategory: "   " }],
    [{ id: "chip-8", score: 0.99, resolvedCategory: "Platforms" }],
    60,
    idx,
  );
  assert.equal(
    spoofedOverLocal[0]?.resolvedCategory,
    "Cartridge machines",
    "semantic hit must NEVER spoof 'Platforms' over authoritative local/lookup entry",
  );

  const nonStringById = {
    byId: new Map([["chip-8", { id: "chip-8", listing: listings[4], resolvedCategory: 12345 }]]),
  };
  const nonStrHits = fuse([], [{ id: "chip-8", score: 0.5 }], 60, nonStringById);
  assert.equal(nonStrHits[0]?.resolvedCategory, undefined);

  // 2. Combobox rendering handles hostile inputs without throwing and applies symmetric plural dedup.
  const makeNode = (tag, doc) => {
    const attrs = new Map();
    const listeners = new Map();
    const node = {
      tagName: tag.toUpperCase(),
      ownerDocument: doc,
      id: "",
      value: "",
      hidden: false,
      textContent: "",
      className: "",
      dataset: {},
      children: [],
      parentNode: null,
      setAttribute(k, v) {
        attrs.set(k, String(v));
        if (k === "id") node.id = String(v);
      },
      getAttribute(k) {
        return attrs.has(k) ? attrs.get(k) : null;
      },
      append(...kids) {
        for (const k of kids) {
          if (!k) continue;
          k.parentNode = node;
          node.children.push(k);
        }
      },
      replaceChildren(...kids) {
        node.children = [];
        node.append(...kids);
      },
      contains(target) {
        return target === node || node.children.some((c) => c.contains?.(target));
      },
      closest() {
        return null;
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, []);
        listeners.get(type).push(fn);
      },
      removeEventListener() {},
      dispatch(type) {
        for (const fn of listeners.get(type) ?? []) {
          fn({ type, target: node, isComposing: false, preventDefault() {}, stopPropagation() {} });
        }
      },
    };
    return node;
  };
  const doc = {
    activeElement: null,
    createElement(tag) {
      return makeNode(tag, doc);
    },
    addEventListener() {},
    removeEventListener() {},
  };
  const findAllByClass = (root, cls, out = []) => {
    if (String(root.className || "").split(/\s+/).includes(cls)) out.push(root);
    for (const child of root.children ?? []) findAllByClass(child, cls, out);
    return out;
  };

  const input = makeNode("input", doc);
  const listbox = makeNode("div", doc);
  const combo = createSearchCombobox({
    input,
    listbox,
    getSuggestions: (q) => suggest(idx, q, { appLimit: 6, filterLimit: 4 }),
    onSelectApp() {},
    onSelectFilter() {},
  });

  const cases = [
    ["h-nullproto", "NullProto App", "Games · Arcade"],
    ["h-symbol", "Symbol App", "Games · Puzzle"],
    ["h-ws", "Whitespace App", "Games · Racing"],
    ["h-obj", "Object App", "Games"],
    ["dedup-util", "Util Dedup", "Utilities"],
    ["dedup-box", "Box Dedup", "Boxes"],
    ["dedup-rev-plat", "Rev Platform Dedup", "Platform"],
    ["dedup-chess", "Chess NoFalseDedup", "Chess · Ches"],
  ];

  for (const [query, expectedTitle, expectedMeta] of cases) {
    input.value = query;
    input.dispatch("input");
    const appOpts = findAllByClass(listbox, "search-option-app");
    const match = appOpts.find(
      (opt) => findAllByClass(opt, "search-option-title")[0]?.textContent === expectedTitle,
    );
    assert.ok(match, `expected combobox option for ${expectedTitle}`);
    const meta = findAllByClass(match, "search-option-meta")[0]?.textContent;
    assert.equal(
      meta,
      expectedMeta,
      `combobox meta for ${query} must render ${JSON.stringify(expectedMeta)}, got ${JSON.stringify(meta)}`,
    );
  }
  combo.destroy();
});
