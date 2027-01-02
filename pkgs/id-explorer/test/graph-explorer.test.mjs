import test from "node:test";
import assert from "node:assert/strict";

import {
  parseSubjectRef,
  parseGraphTriples,
  filterGraph,
  selectNodeNeighborhood,
  computeGraphLayout,
} from "../player/graph-explorer.mjs";

import {
  extractBracketQuery,
  rankAutoHints,
  applyHintInsertion,
  nextSelectionIndex,
} from "../player/auto-hints.mjs";

test("parseSubjectRef canonicalizes renamed and legacy prefixes", () => {
  assert.deepEqual(parseSubjectRef("id.issue-board/v1:issue:ID-42"), {
    ref: "issue:ID-42",
    app: "issue-board",
    kind: "issue",
    id: "ID-42",
  });
  assert.deepEqual(parseSubjectRef("id.jira/v1:issue:ID-7"), {
    ref: "issue:ID-7",
    app: "issue-board",
    kind: "issue",
    id: "ID-7",
  });
  assert.deepEqual(parseSubjectRef("id.vault/v1:note:arch"), {
    ref: "note:arch",
    app: "vault",
    kind: "note",
    id: "arch",
  });
  assert.deepEqual(parseSubjectRef("id.workspace-pages/v1:page:roadmap"), {
    ref: "page:roadmap",
    app: "workspace-pages",
    kind: "page",
    id: "roadmap",
  });
});

test("parseGraphTriples builds cross-app nodes and edges and supports filtering", () => {
  const triples = [
    'id.vault/v1:note:arch\ttitle\t"Architecture Zettel"',
    'id.vault/v1:note:arch\tlinks_to\t"issue:ID-42"',
    'id.vault/v1:note:arch\tlinks_to\t"page:roadmap"',
    'id.issue-board/v1:issue:ID-42\ttitle\t"Graph Explorer UI"',
    'id.workspace-pages/v1:page:roadmap\ttitle\t"Q4 Roadmap"',
  ].join("\n");

  const graph = parseGraphTriples(triples);
  assert.equal(graph.nodes.length, 3);
  assert.equal(graph.edges.length, 2);

  const hood = selectNodeNeighborhood(graph, "note:arch");
  assert.equal(hood.outgoing.length, 2);
  assert.equal(hood.incoming.length, 0);

  const onlyIssues = filterGraph(graph, { kind: "issue" });
  assert.equal(onlyIssues.nodes.length, 1);
  assert.equal(onlyIssues.nodes[0].id, "issue:ID-42");
  assert.equal(onlyIssues.edges.length, 0);

  const layout = computeGraphLayout(graph.nodes, 640, 360);
  assert.equal(layout.size, 3);
});

test("extractBracketQuery detects open [[... triggers and ignores closed ones", () => {
  assert.deepEqual(extractBracketQuery("See [[issue:ID", 14), {
    start: 4,
    end: 14,
    prefix: "issue:ID",
    kind: "issue",
  });
  assert.equal(extractBracketQuery("Done [[issue:ID-42]] next", 25), null);
  assert.equal(extractBracketQuery("Plain text", 10), null);
  assert.deepEqual(extractBracketQuery("Link [[", 7), {
    start: 5,
    end: 7,
    prefix: "",
    kind: "any",
  });
});

test("rankAutoHints orders sources cache < activity < atlas < graph < board and deduplicates", () => {
  const candidates = [
    { ref: "issue:ID-42", label: "Graph UI", source: "board" },
    { ref: "issue:ID-42", label: "Graph UI", source: "cache" },
    { ref: "page:roadmap", label: "Roadmap", source: "activity", detail: "laptop" },
    { ref: "note:atlas-1", label: "Atlas note", source: "atlas", detail: "hit" },
    { ref: "note:local", label: "Local note", source: "graph" },
  ];
  const ranked = rankAutoHints(candidates, "", { limit: 8 });
  assert.deepEqual(
    ranked.map((r) => [r.ref, r.source]),
    [
      ["issue:ID-42", "cache"],
      ["page:roadmap", "activity"],
      ["note:atlas-1", "atlas"],
      ["note:local", "graph"],
    ],
  );
  assert.deepEqual(rankAutoHints([], "missing"), []);
});

test("applyHintInsertion and nextSelectionIndex handle insertion and wraparound", () => {
  const res = applyHintInsertion("See [[iss here", 4, 9, "issue:ID-42");
  assert.equal(res.value, "See [[issue:ID-42]] here");
  assert.equal(res.cursorPos, 19);

  assert.equal(nextSelectionIndex(0, -1, 3), 2);
  assert.equal(nextSelectionIndex(2, 1, 3), 0);
  assert.equal(nextSelectionIndex(-1, 1, 0), -1);
});

test("regression: filterGraph, selectNodeNeighborhood, and computeGraphLayout tolerate null entries and missing labels", () => {
  const filtered = filterGraph(
    { nodes: [null, undefined, { id: "a" }, { id: "b", label: "Beta", kind: "note" }], edges: [null, { from: "a", to: "b" }] },
    { query: "a" },
  );
  assert.equal(filtered.nodes.length, 2);
  assert.equal(filtered.edges.length, 1);

  const nb = selectNodeNeighborhood({ nodes: [null, { id: "a" }], edges: [null, { from: "a", to: "b" }] }, "a");
  assert.equal(nb.node.id, "a");
  assert.equal(nb.outgoing.length, 1);

  assert.equal(computeGraphLayout(null).size, 0);
  assert.equal(computeGraphLayout([null, { id: "only" }]).size, 1);
});
