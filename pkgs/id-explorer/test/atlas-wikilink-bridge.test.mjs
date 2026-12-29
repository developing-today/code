// Oracle tests for Atlas/Launchpad BM25 search and [[ wikilink bridge (#28661).
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  BM25_SCHEMA,
  DEFAULT_B,
  DEFAULT_K1,
  createBm25Index,
  searchBm25,
  tokenize,
} from "../services/atlas-notes/bm25.mjs";
import {
  escapeHtml,
  parseWikilinks,
  renderWikilinksHTML,
  resolveWikilink,
} from "../services/atlas-notes/wikilinks.mjs";

const PKG_DIR = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const GENERATOR_PATH = join(PKG_DIR, "scripts", "build-atlas-bm25-index.mjs");

function runGenerator(args) {
  return execFileSync(process.execPath, [GENERATOR_PATH, ...args], {
    cwd: PKG_DIR,
    encoding: "utf8",
  });
}

function runGeneratorFail(args) {
  try {
    execFileSync(process.execPath, [GENERATOR_PATH, ...args], {
      cwd: PKG_DIR,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
    assert.fail(`Expected non-zero exit for args: ${args.join(" ")}`);
  } catch (err) {
    return err;
  }
}

test("oracle: wikilink resolver handles all 4 syntaxes, aliases, and offline fallback deterministically", () => {
  const bare = resolveWikilink("sokoban");
  assert.equal(bare.kind, "slug");
  assert.equal(bare.slug, "sokoban");
  assert.equal(bare.url, "/try/store/?id=sokoban");
  assert.equal(bare.playerUrl, "/try/player/?app=sokoban");
  assert.equal(bare.offlinePath, "doc/roc-arcade-program/games/sokoban.md");
  assert.equal(bare.href, "/try/store/?id=sokoban");
  assert.equal(bare.fallbackHref, "doc/roc-arcade-program/games/sokoban.md");
  assert.equal(bare.label, "sokoban");

  const bareOffline = resolveWikilink("sokoban|Sokoban Doc", { offline: true });
  assert.equal(bareOffline.href, "doc/roc-arcade-program/games/sokoban.md");
  assert.equal(bareOffline.fallbackHref, "/try/store/?id=sokoban");
  assert.equal(bareOffline.alias, "Sokoban Doc");
  assert.equal(bareOffline.label, "Sokoban Doc");

  const game = resolveWikilink("game:comet-rally|Play Comet Rally");
  assert.equal(game.kind, "game");
  assert.equal(game.slug, "comet-rally");
  assert.equal(game.url, "/try/player/?app=comet-rally");
  assert.equal(game.storeUrl, "/try/store/?id=comet-rally");
  assert.equal(game.offlinePath, "doc/roc-arcade-program/games/comet-rally.md");
  assert.equal(game.href, "/try/player/?app=comet-rally");
  assert.equal(game.fallbackHref, "doc/roc-arcade-program/games/comet-rally.md");
  assert.equal(game.label, "Play Comet Rally");

  const research = resolveWikilink("research:protocols-standards/id-graph-v1");
  assert.equal(research.kind, "research");
  assert.equal(research.category, "protocols-standards");
  assert.equal(research.slug, "id-graph-v1");
  assert.equal(research.url, "/try/store/?id=id-graph-v1");
  assert.equal(
    research.offlinePath,
    "doc/living/research-catalog/protocols-standards/id-graph-v1.md",
  );
  assert.equal(research.label, "protocols-standards/id-graph-v1");

  const researchOffline = resolveWikilink(
    "research:protocols-standards/id-graph-v1|Graph Spec",
    { offline: true, repoBase: "https://example.org/repo" },
  );
  assert.equal(
    researchOffline.href,
    "https://example.org/repo/doc/living/research-catalog/protocols-standards/id-graph-v1.md",
  );
  assert.equal(researchOffline.fallbackHref, "/try/store/?id=id-graph-v1");
  assert.equal(researchOffline.label, "Graph Spec");

  const obj = resolveWikilink("id:deadbeef01234567|Graph Node");
  assert.equal(obj.kind, "id");
  assert.equal(obj.hash, "deadbeef01234567");
  assert.equal(obj.url, "/try/graph/?id=deadbeef01234567");
  assert.equal(obj.offlinePath, null);
  assert.equal(obj.href, "/try/graph/?id=deadbeef01234567");
  assert.equal(obj.fallbackHref, null);
  assert.equal(obj.label, "Graph Node");
});

test("oracle: wikilink parser preserves markdown links, inline code spans, and fenced code blocks", () => {
  const sample = [
    "Compare [[sokoban]] and [[game:pool|8-Ball]] with [[research:protocols-standards/id-graph-v1|Graph]] and [[id:abcdef1234]].",
    "Keep [standard](https://example.com) and [see [[ignored-in-md]]](https://example.com/a(b)) and [[not-a-wikilink]](https://example.org).",
    "Inline `[[ignored-inline]]` and `` `[[ignored-double]]` `` stay literal.",
    "```md",
    "[[ignored-fence-1]]",
    "[[game:ignored-fence-2]]",
    "```",
    "~~~text",
    "[[research:cat/ignored-tilde]]",
    "~~~",
    "Escaped \\[[ignored-escaped]] stays literal, while [[driftline]] parses.",
  ].join("\n");

  const links = parseWikilinks(sample);
  assert.deepEqual(
    links.map(l => [l.target, l.kind, l.label, l.href]),
    [
      ["sokoban", "slug", "sokoban", "/try/store/?id=sokoban"],
      ["game:pool", "game", "8-Ball", "/try/player/?app=pool"],
      [
        "research:protocols-standards/id-graph-v1",
        "research",
        "Graph",
        "/try/store/?id=id-graph-v1",
      ],
      ["id:abcdef1234", "id", "id:abcdef1234", "/try/graph/?id=abcdef1234"],
      ["driftline", "slug", "driftline", "/try/store/?id=driftline"],
    ],
  );

  // Offsets must slice back to exact raw token text.
  for (const link of links) {
    assert.equal(sample.slice(link.start, link.end), link.raw);
  }

  // Standard markdown links and code spans remain intact in HTML output.
  const html = renderWikilinksHTML(sample);
  assert.ok(html.includes("[standard](https://example.com)"));
  assert.ok(html.includes("[see [[ignored-in-md]]](https://example.com/a(b))"));
  assert.ok(html.includes("[[not-a-wikilink]](https://example.org)"));
  assert.ok(html.includes("`[[ignored-inline]]`"));
  assert.ok(html.includes("[[ignored-fence-1]]"));
  assert.ok(html.includes("[[research:cat/ignored-tilde]]"));
  assert.ok(html.includes('href="/try/player/?app=pool"'));
  assert.ok(html.includes('data-fallback-href="doc/roc-arcade-program/games/pool.md"'));
});

test("oracle: wikilink resolver and HTML renderer reject traversal, control chars, unsafe schemes, and XSS", () => {
  const rejected = [
    "",
    "   ",
    "..",
    "../secret",
    "game:../secret",
    "game:a..b",
    "game:foo/bar",
    "game:foo%2fbar",
    "research:../etc/passwd",
    "research:only-one-segment",
    "research:a/b/c",
    "research:a/b..c",
    "id:../abc",
    "id:ab",
    "javascript:alert(1)",
    "data:text/html,<script>alert(1)</script>",
    "vbscript:msgbox(1)",
    "file:///etc/passwd",
    "https://evil.example/x",
    "//evil.example/x",
    "foo\\bar",
    "foo\x00bar",
    "foo\nbar",
    "foo|bar|baz",
  ];
  for (const bad of rejected) {
    assert.equal(resolveWikilink(bad), null, `Expected rejection for: ${JSON.stringify(bad)}`);
  }

  // Unsafe repoBase must also be rejected.
  assert.equal(resolveWikilink("sokoban", { repoBase: "javascript:alert(1)" }), null);
  assert.equal(resolveWikilink("sokoban", { repoBase: "../escape" }), null);
  assert.equal(resolveWikilink("sokoban", { repoBase: "//evil.example" }), null);

  // Full HTML entity escaping on prose, aliases, and rejected tokens.
  const xss =
    '<script>alert(1)</script> "quote" \'apos\' & [[sokoban|<img src=x onerror="alert(2)">]] [[javascript:alert(3)]]';
  const html = renderWikilinksHTML(xss);
  assert.ok(!html.includes("<script>"), "raw <script> must be escaped");
  assert.ok(!html.includes("<img "), "raw <img> in alias must be escaped");
  assert.ok(!html.includes('href="javascript:'), "javascript: href must never be emitted");
  assert.ok(html.includes(escapeHtml('<script>alert(1)</script>')));
  assert.ok(html.includes(escapeHtml('<img src=x onerror="alert(2)">')));
  assert.ok(html.includes("&quot;quote&quot;"));
  assert.ok(html.includes("&#39;apos&#39;"));
  assert.ok(html.includes("&amp;"));
});

test("oracle: BM25 scoring matches hand-computed IDF, weighted TF, and length normalization", () => {
  // Hand-computed corpus (N = 3, k1 = 1.2, b = 0.75, weights = title:3, tags:2, slug:2, body:1):
  //   d1: title="apple" (1*3=3), body="apple pie" (2*1=2) -> dl=5, tf("apple")=4, tf("pie")=1
  //   d2: tags=["apple"] (1*2=2), body="tart" (1*1=1) -> dl=3, tf("apple")=2, tf("tart")=1
  //   d3: slug="banana" (1*2=2), body="yellow fruit" (2*1=2) -> dl=4, tf("apple")=0
  // avgdl = (5 + 3 + 4) / 3 = 4
  // df("apple") = 2
  // idf("apple") = ln(1 + (3 - 2 + 0.5) / (2 + 0.5)) = ln(1 + 1.5 / 2.5) = ln(1.6)
  // norm(d1) = 1 - 0.75 + 0.75 * (5 / 4) = 1.1875
  // score(d1) = ln(1.6) * (4 * 2.2) / (4 + 1.2 * 1.1875)
  // norm(d2) = 1 - 0.75 + 0.75 * (3 / 4) = 0.8125
  // score(d2) = ln(1.6) * (2 * 2.2) / (2 + 1.2 * 0.8125)
  const docs = [
    { id: "d1", kind: "game", title: "apple", tags: [], slug: "", body: "apple pie" },
    { id: "d2", kind: "research", title: "", tags: ["apple"], slug: "", body: "tart" },
    { id: "d3", kind: "game", title: "", tags: [], slug: "banana", body: "yellow fruit" },
  ];
  const index = createBm25Index(docs, { k1: DEFAULT_K1, b: DEFAULT_B });
  assert.equal(index.schema, BM25_SCHEMA);
  assert.equal(index.docCount, 3);
  assert.equal(index.avgdl, 4);

  // Round-trip through JSON to verify pure JSON serializability.
  const reloaded = JSON.parse(JSON.stringify(index));
  const hits = searchBm25(reloaded, "Apple");

  const expectedIdf = Math.log(1 + (3 - 2 + 0.5) / (2 + 0.5));
  const expectedD1 = expectedIdf * ((4 * 2.2) / (4 + 1.2 * 1.1875));
  const expectedD2 = expectedIdf * ((2 * 2.2) / (2 + 1.2 * 0.8125));

  assert.equal(hits.length, 2);
  assert.equal(hits[0].id, "d1");
  assert.equal(hits[1].id, "d2");
  assert.ok(Math.abs(hits[0].score - expectedD1) < 1e-12, `d1: ${hits[0].score} vs ${expectedD1}`);
  assert.ok(Math.abs(hits[1].score - expectedD2) < 1e-12, `d2: ${hits[1].score} vs ${expectedD2}`);

  // Field weighting precedence: equal length docs where term is in title > tags/slug > body.
  const weightDocs = [
    { id: "body-only", kind: "note", title: "x", tags: [], slug: "y", body: "quartz" },
    { id: "tag-only", kind: "note", title: "x", tags: ["quartz"], slug: "y", body: "z" },
    { id: "slug-only", kind: "note", title: "x", tags: [], slug: "quartz", body: "z" },
    { id: "title-only", kind: "note", title: "quartz", tags: [], slug: "y", body: "z" },
  ];
  const weightHits = searchBm25(createBm25Index(weightDocs), "quartz");
  assert.equal(weightHits[0].id, "title-only");
  assert.ok(weightHits[1].score > weightHits[3].score);
  assert.equal(weightHits[3].id, "body-only");

  // kind filter and limit.
  const filtered = searchBm25(reloaded, "apple", { kind: "research" });
  assert.deepEqual(filtered.map(h => h.id), ["d2"]);
  const limited = searchBm25(reloaded, "apple", { limit: 1 });
  assert.deepEqual(limited.map(h => h.id), ["d1"]);

  // Unicode NFC/NFD equivalence.
  assert.deepEqual(tokenize("CAFÉ"), ["café"]);
  assert.deepEqual(tokenize("cafe\u0301"), ["café"]);

  // Empty corpus / unknown terms never return NaN or throw.
  assert.deepEqual(searchBm25(createBm25Index([]), "anything"), []);
  assert.deepEqual(searchBm25(reloaded, "nonexistent"), []);
});

test("oracle: build-atlas-bm25-index.mjs enforces strict CLI contract and scans real repo docs", () => {
  // Help exits 0 with usage.
  const helpOut = runGenerator(["--help"]);
  assert.match(helpOut, /Usage:/);

  // Unknown flag, missing intent, positional arg, duplicate flag, bad limit -> exit 2.
  for (const badArgs of [
    [],
    ["--unknown"],
    ["positional.json"],
    ["--dry-run", "--dry-run"],
    ["--dry-run", "--limit", "0"],
    ["--dry-run", "--limit", "abc"],
    ["--out"],
  ]) {
    const err = runGeneratorFail(badArgs);
    assert.equal(err.status, 2, `Expected exit 2 for ${JSON.stringify(badArgs)}, got ${err.status}`);
  }

  // Real repo --dry-run must be deterministic across two invocations.
  const dry1 = runGenerator(["--dry-run"]);
  const dry2 = runGenerator(["--dry-run"]);
  assert.equal(dry1, dry2, "dry-run output must be deterministic");
  const summary = JSON.parse(dry1);
  assert.equal(summary.schema, BM25_SCHEMA);
  assert.equal(summary.dryRun, true);
  assert.ok(summary.gameCount >= 15, `expected games, got ${summary.gameCount}`);
  assert.ok(summary.researchCount >= 20, `expected research docs, got ${summary.researchCount}`);
  assert.equal(summary.docCount, summary.gameCount + summary.researchCount);

  // --limit caps docCount accurately.
  const limited = JSON.parse(runGenerator(["--dry-run", "--limit", "5"]));
  assert.equal(limited.docCount, 5);

  // --out emits valid BM25 JSON searchable for real repo entries.
  const dir = mkdtempSync(join(tmpdir(), "atlas-bm25-"));
  try {
    const outFile = join(dir, "index.json");
    const writeSummary = JSON.parse(runGenerator(["--out", outFile]));
    assert.equal(writeSummary.dryRun, false);
    assert.equal(writeSummary.docCount, summary.docCount);

    const index = JSON.parse(readFileSync(outFile, "utf8"));
    assert.equal(index.schema, BM25_SCHEMA);
    const gameHits = searchBm25(index, "sokoban", { kind: "game", limit: 3 });
    assert.equal(gameHits[0].id, "game:sokoban");
    assert.equal(gameHits[0].doc.path, "doc/roc-arcade-program/games/sokoban.md");
    assert.equal(gameHits[0].doc.url, "/try/player/?app=sokoban");

    const researchHits = searchBm25(index, "local property graph for id atlas", { kind: "research", limit: 3 });
    assert.equal(researchHits[0].id, "research:software-tools/spanner-graph-vs-local-property-graph-for-id-and-atlas");
    assert.equal(
      researchHits[0].doc.path,
      "doc/living/research-catalog/software-tools/spanner-graph-vs-local-property-graph-for-id-and-atlas.md",
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
