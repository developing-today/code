import assert from "node:assert/strict";
import test from "node:test";
import {
  fetchActivityRecent,
  fetchAtlasSearch,
  fetchGraphQuery,
  fetchHintsSuggest,
  readLocalCachedGraph,
} from "../player/graph-client.mjs";
import { APP_GRAPH_PREFIXES, STORAGE_PREFIX } from "../player/graph-sync.mjs";
import { graphResponse } from "../src/graph.mjs";

function makeMemoryStorage(entries = []) {
  const map = new Map(entries);
  return {
    get length() { return map.size; },
    key: (i) => [...map.keys()][i] ?? null,
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => map.set(k, String(v)),
    removeItem: (k) => map.delete(k),
  };
}

test("APP_GRAPH_PREFIXES exposes canonical vault key and read-only obsidian alias", () => {
  assert.equal(APP_GRAPH_PREFIXES.vault, "id.vault/v1:");
  assert.equal(APP_GRAPH_PREFIXES.obsidian, "id.obsidian/v1:");
});

test("readLocalCachedGraph parses id.app-graph-sync/v1: snapshots including vault and obsidian prefixes", () => {
  const storage = makeMemoryStorage([
    [
      `${STORAGE_PREFIX}vault`,
      JSON.stringify({
        snapshot: [
          'id.vault/v1:note:arch\ttitle\t"Architecture Note"',
          'id.vault/v1:note:arch\tlinks_to\t"id.issue-board/v1:issue:ID-42"',
          'id.obsidian/v1:note:legacy\ttitle\t"Legacy Note"',
        ].join("\n"),
      }),
    ],
  ]);
  const { nodes, edges } = readLocalCachedGraph(storage);
  assert.equal(nodes.length, 2);
  assert.equal(nodes[0].ref, "note:arch");
  assert.equal(nodes[0].label, "Architecture Note");
  assert.equal(nodes[1].ref, "note:legacy");
  assert.equal(edges.length, 1);
  assert.equal(edges[0].predicate, "links_to");
});

test("graph-client uses host endpoint when available and falls back cleanly to localStorage cache offline", async () => {
  const calls = [];
  const hostFetch = async (url) => {
    calls.push(url);
    if (url.includes("op=hints")) {
      return { ok: true, json: async () => ({ ok: true, op: "hints", hints: [{ ref: "issue:ID-7", label: "Fix FieldC", source: "board", detail: "issue-board" }] }) };
    }
    if (url.includes("op=query")) {
      return { ok: true, json: async () => ({ ok: true, op: "query", nodes: [{ id: "n1", ref: "note:1", label: "Spec", app: "vault" }], edges: [] }) };
    }
    if (url.includes("op=activity")) {
      return { ok: true, json: async () => ({ ok: true, op: "activity", entries: [{ ts_ms: 100, app: "vault", ref_id: "note:1", summary: "Saved" }] }) };
    }
    if (url.includes("op=atlas")) {
      return { ok: true, json: async () => ({ ok: true, op: "atlas", available: false, hits: [] }) };
    }
    return { ok: false };
  };

  const hints = await fetchHintsSuggest({ q: "field" }, { fetchImpl: hostFetch });
  assert.equal(hints.offline, false);
  assert.equal(hints.hints[0].ref, "issue:ID-7");

  const query = await fetchGraphQuery({ q: "spec" }, { fetchImpl: hostFetch });
  assert.equal(query.offline, false);
  assert.equal(query.nodes[0].label, "Spec");

  const activity = await fetchActivityRecent({ limit: 5 }, { fetchImpl: hostFetch });
  assert.equal(activity.offline, false);
  assert.equal(activity.entries[0].summary, "Saved");

  const atlas = await fetchAtlasSearch({ q: "spec" }, { fetchImpl: hostFetch });
  assert.equal(atlas.available, false);
  assert.deepEqual(atlas.hits, []);
  assert.equal(calls.length, 4);

  // Offline fallback
  const storage = makeMemoryStorage([
    [`${STORAGE_PREFIX}vault`, 'id.vault/v1:note:offline\ttitle\t"Offline Note"'],
  ]);
  const offlineFetch = async () => { throw new Error("network down"); };
  const appRecords = { issues: [{ id: "ID-9", title: "Offline Issue" }] };

  const oh = await fetchHintsSuggest({ q: "offline" }, { fetchImpl: offlineFetch, storage, appRecords });
  assert.equal(oh.offline, true);
  assert.equal(oh.source, "cache");
  assert.ok(oh.hints.some((h) => h.ref === "note:offline"));
  assert.ok(oh.hints.some((h) => h.ref === "issue:ID-9"));

  const oq = await fetchGraphQuery({ q: "offline" }, { fetchImpl: offlineFetch, storage, appRecords });
  assert.equal(oq.offline, true);
  assert.ok(oq.nodes.length >= 2);

  const oa = await fetchActivityRecent({ limit: 5 }, { fetchImpl: offlineFetch, storage });
  assert.equal(oa.offline, true);
  assert.equal(oa.entries[0].ref_id, "note:offline");

  const oatlas = await fetchAtlasSearch({ q: "offline" }, { fetchImpl: offlineFetch });
  assert.equal(oatlas.available, false);
  assert.deepEqual(oatlas.hits, []);
});

test("src/graph.mjs graphResponse handles ?op=atlas, hints, query, activity and rejects unknown op", async () => {
  const atlasRes = await graphResponse(new Request("https://example.test/try/graph/api?op=atlas&q=hello"), {});
  assert.equal(atlasRes.status, 200);
  const atlasJson = await atlasRes.json();
  assert.equal(atlasJson.op, "atlas");
  assert.equal(atlasJson.available, false);
  assert.deepEqual(atlasJson.hits, []);

  const hintsRes = await graphResponse(new Request("https://example.test/try/graph/api?op=hints&q=test"), {});
  assert.equal(hintsRes.status, 200);
  const hintsJson = await hintsRes.json();
  assert.equal(hintsJson.op, "hints");
  assert.ok(Array.isArray(hintsJson.hints));

  const queryRes = await graphResponse(new Request("https://example.test/try/graph/api?op=query&q=test"), {});
  assert.equal(queryRes.status, 200);
  const queryJson = await queryRes.json();
  assert.equal(queryJson.op, "query");
  assert.ok(Array.isArray(queryJson.nodes));

  const actRes = await graphResponse(new Request("https://example.test/try/graph/api?op=activity&limit=4"), {});
  assert.equal(actRes.status, 200);
  const actJson = await actRes.json();
  assert.equal(actJson.op, "activity");
  assert.ok(Array.isArray(actJson.entries));

  const badRes = await graphResponse(new Request("https://example.test/try/graph/api?op=bogus"), {});
  assert.equal(badRes.status, 400);
});

test("src/graph.mjs ?op=atlas proxies live Atlas door for signed-in users and falls back to graph-index", async () => {
  const actor = { id: "u-alice", guest: false };
  const liveEnv = {
    ATLAS_DOOR_TOKEN: "test-token-1234567890",
    PM_SEARCH_DOOR_SVC: {
      async fetch() {
        return Response.json({
          launchpadUser: "u-alice",
          groups: [
            {
              source: "atlas-live",
              status: "ok",
              results: [
                { title: "Architecture Spec", snippet: "BLAKE3 transclusion", url: "https://example.test/spec", score: 0.92 },
              ],
            },
          ],
        });
      },
    },
  };
  const liveRes = await graphResponse(
    new Request("https://example.test/try/graph/api?op=atlas&q=blake3&limit=5"),
    liveEnv,
    actor,
  );
  assert.equal(liveRes.status, 200);
  const liveJson = await liveRes.json();
  assert.equal(liveJson.available, true);
  assert.equal(liveJson.source, "atlas-live");
  assert.equal(liveJson.hits.length, 1);
  assert.equal(liveJson.hits[0].title, "Architecture Spec");

  // Unauthenticated with door configured + GRAPH mounted falls back to graph-index with auth flag.
  const graphOnlyEnv = {
    ...liveEnv,
    GRAPH: {
      prepare() {
        return {
          bind() {
            return {
              async all() {
                return { results: [{ room: "design", title: "Design Room", summary: "Atlas fallback" }] };
              },
            };
          },
        };
      },
    },
  };
  const fbRes = await graphResponse(
    new Request("https://example.test/try/graph/api?op=atlas&q=design"),
    graphOnlyEnv,
    null,
  );
  assert.equal(fbRes.status, 200);
  const fbJson = await fbRes.json();
  assert.equal(fbJson.available, true);
  assert.equal(fbJson.source, "graph-index");
  assert.equal(fbJson.atlasDoorAuthRequired, true);
  assert.ok(Array.isArray(fbJson.hits));

  // Neither door nor GRAPH available -> explicit unavailable degradation.
  const unavailRes = await graphResponse(
    new Request("https://example.test/try/graph/api?op=atlas&q=anything"),
    {},
    null,
  );
  assert.equal(unavailRes.status, 200);
  const unavailJson = await unavailRes.json();
  assert.equal(unavailJson.available, false);
  assert.equal(unavailJson.reason, "atlas_backend_unavailable");
  assert.deepEqual(unavailJson.hits, []);
});

