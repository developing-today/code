// Hot-list unit + end-to-end tests (#34352). The unit tests pin
// the admission rule (3 sightings), the normalization-shared key,
// and LFU eviction at capacity. The end-to-end test proves the
// point of the tier: once a query is hot, a COLD Durable Object
// for it (a different k — a different DO key) is filled from the
// Worker's own memory and the service's embed door is never
// called, while the search itself still runs.

import { SELF } from "cloudflare:test";
import { fetchMock } from "./fetch-mock";
import { beforeAll, describe, expect, it } from "vitest";
import { EMBED_DIMS, EMBED_MODEL } from "../src/space";
import {
  HOT_LIST_ADMIT_AFTER,
  HOT_LIST_CAPACITY,
  hotEmbedding,
  noteEmbeddingOutcome,
  resetHotList,
} from "../src/embed_hot_list";

const GATE = { Authorization: "Bearer test-gate" };

const counts = { embed: 0, search: 0 };

beforeAll(() => {
  fetchMock.activate();
  fetchMock.disableNetConnect();
  const origin = fetchMock.get("https://service.test");
  origin
    .intercept({ path: "/v1/embed", method: "POST" })
    .reply(() => {
      counts.embed++;
      const vector = new Array(EMBED_DIMS).fill(0);
      vector[0] = 1.0;
      return {
        statusCode: 200,
        data: JSON.stringify({ model: EMBED_MODEL, dims: EMBED_DIMS, vector }),
        responseOptions: { headers: { "Content-Type": "application/json" } },
      };
    })
    .persist();
  origin
    .intercept({ path: "/v1/search", method: "POST" })
    .reply(() => {
      counts.search++;
      return {
        statusCode: 200,
        data: JSON.stringify({
          status: "complete",
          effective_ceiling: "personal",
          total_results: 1,
          job_id: "job-test",
          next_cursor: null,
          envelope: {},
          results: [{ chunk_id: 42, text: "the claim protocol", score: 0.5 }],
        }),
        responseOptions: { headers: { "Content-Type": "application/json" } },
      };
    })
    .persist();
});

const vec = (head: number) => {
  const v = new Array(EMBED_DIMS).fill(0);
  v[0] = head;
  return v;
};

describe("worker hot list (#34352)", () => {
  it("admits only after the sighting threshold, keyed by normalized query", async () => {
    resetHotList();
    // Whitespace variants of one query share a key (the key is
    // the normalized text); case variants do NOT — the embedder
    // is case-sensitive, so case must re-key.
    for (let i = 0; i < HOT_LIST_ADMIT_AFTER - 1; i++) {
      await noteEmbeddingOutcome("  hot   query ", "service", vec(1));
      expect(await hotEmbedding("hot query")).toBeUndefined();
    }
    await noteEmbeddingOutcome("hot query", "stored", vec(1));
    expect(await hotEmbedding("hot    query")).toEqual(vec(1));
    expect(await hotEmbedding("Hot Query")).toBeUndefined();
  });

  it("ignores malformed vectors and never counts hot-list fills as sightings", async () => {
    resetHotList();
    await noteEmbeddingOutcome("q", "service", [1, 2, 3]);
    await noteEmbeddingOutcome("q", "service", undefined);
    for (let i = 0; i < HOT_LIST_ADMIT_AFTER + 2; i++) {
      await noteEmbeddingOutcome("q", "hot-list", vec(2));
    }
    expect(await hotEmbedding("q")).toBeUndefined();
  });

  it("evicts least-frequently-used entries at capacity", async () => {
    resetHotList();
    for (let n = 0; n < HOT_LIST_CAPACITY; n++) {
      for (let i = 0; i < HOT_LIST_ADMIT_AFTER; i++) {
        await noteEmbeddingOutcome(`filler ${n}`, "service", vec(1));
      }
    }
    // Bump one entry well above the rest, then overflow by one.
    for (let i = 0; i < 5; i++) await noteEmbeddingOutcome("filler 0", "stored", vec(1));
    expect(await hotEmbedding("filler 0")).toEqual(vec(1));
    for (let i = 0; i < HOT_LIST_ADMIT_AFTER; i++) {
      await noteEmbeddingOutcome("newcomer", "service", vec(3));
    }
    expect(await hotEmbedding("newcomer")).toEqual(vec(3));
    expect(await hotEmbedding("filler 0")).toEqual(vec(1));
  });

  it("a hot query fills a cold DO without an embed call", async () => {
    resetHotList();
    const search = (body: unknown) =>
      SELF.fetch("https://worker.test/v1/search", {
        method: "POST",
        headers: { "Content-Type": "application/json", ...GATE },
        body: JSON.stringify(body),
      });

    // Three sightings of the same normalized query: one miss
    // (embed + search through the service) and two DO hits. The
    // third sighting admits the embedding to the hot list.
    const e0 = counts.embed;
    const s0 = counts.search;
    for (let i = 0; i < HOT_LIST_ADMIT_AFTER; i++) {
      const resp = await search({ query: "hot list e2e" });
      expect(resp.status).toBe(200);
      const text = await resp.text();
      expect(text).not.toContain("embed_source");
      expect(text).not.toContain("fill_embedding");
    }
    expect(counts.embed).toBe(e0 + 1);
    expect(counts.search).toBe(s0 + 1);

    // A different k is a different DO — cold. The hot list fills
    // it: the search runs, the embed door does not.
    const resp = await search({ query: "hot list e2e", k: 11 });
    expect(resp.status).toBe(200);
    expect(counts.search).toBe(s0 + 2);
    expect(counts.embed).toBe(e0 + 1);

    const inspect = await SELF.fetch(
      "https://worker.test/v1/cache/inspect?query=hot%20list%20e2e&k=11",
      { headers: GATE },
    );
    expect(inspect.status).toBe(200);
    const meta = (await inspect.json()) as Record<string, unknown>;
    expect(meta.has_embedding).toBe(true);
    expect(meta.embedding_valid).toBe(true);
    expect(meta.embedding_dims).toBe(EMBED_DIMS);
  });
});
