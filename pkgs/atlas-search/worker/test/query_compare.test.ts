/**
 * G6 (§4.3) cross-time comparison: a fixture series with one corpus
 * change and one embedder change attributes each diff to the right
 * `versions` field, and the report is a pure function of the archive.
 */
import { describe, expect, it } from "vitest";
import { MemoryArchiveSink, servedSetHash, type ArchivedAnswer, type ServedEntry } from "../src/query_archive";
import {
  compareArchive,
  compareSeries,
  rankDiff,
  readSeriesFromSink,
  seriesKeyOf,
  versionsDiff,
} from "../src/query_compare";

function servedList(chunkIds: Array<string | number>): ServedEntry[] {
  return chunkIds.map((chunk_id, i) => ({
    rank: i + 1,
    chunk_id,
    embed_content_hash: null,
    embedding_model: null,
    fused_score: null,
    final_score: null,
  }));
}

const BASE_VERSIONS = {
  search_build: "atlas-worker 1.0.0+aaa",
  worker: "wk-1",
  embedder: "bge-m3@rev1",
  corpus_watermark: "w1",
  registry_digest: "r1",
};

async function execution(
  queryId: string,
  ts: string,
  chunkIds: Array<string | number>,
  versions: Record<string, string | null>,
): Promise<ArchivedAnswer> {
  const served = servedList(chunkIds);
  return {
    schema: "atlas-query-archive/v1",
    query_id: queryId,
    ts,
    query_text_hash: "qth-1",
    parameters_hash: "ph-1",
    served_set_hash: await servedSetHash(served),
    versions,
    versions_digest: "vd",
    parameters: { k: 3 },
    served,
  };
}

describe("series diff (§4.3)", () => {
  it("attributes a corpus change and an embedder change to the right versions fields", async () => {
    const a = await execution("q-1", "2026-12-01T00:00:00.000Z", [1, 2, 3], { ...BASE_VERSIONS });
    const b = await execution("q-2", "2026-12-02T00:00:00.000Z", [1, 3, 4], {
      ...BASE_VERSIONS,
      corpus_watermark: "w2",
    });
    const c = await execution("q-3", "2026-12-03T00:00:00.000Z", [3, 1, 4], {
      ...BASE_VERSIONS,
      corpus_watermark: "w2",
      embedder: "bge-m3@rev2",
    });

    const report = compareSeries([a, b, c]);
    expect(report.series).toEqual({ query_text_hash: "qth-1", parameters_hash: "ph-1" });
    expect(report.executions).toBe(3);
    expect(report.changes).toHaveLength(2);

    const [corpusChange, embedderChange] = report.changes;
    expect(corpusChange).toMatchObject({ from_query_id: "q-1", to_query_id: "q-2" });
    expect(corpusChange!.versions_changed).toEqual([{ field: "corpus_watermark", from: "w1", to: "w2" }]);
    expect(corpusChange!.rank_diff).toEqual({
      entered: [{ chunk_id: 4, rank: 3 }],
      left: [{ chunk_id: 2, rank: 2 }],
      moved: [{ chunk_id: 3, from_rank: 3, to_rank: 2 }],
    });

    expect(embedderChange).toMatchObject({ from_query_id: "q-2", to_query_id: "q-3" });
    expect(embedderChange!.versions_changed).toEqual([{ field: "embedder", from: "bge-m3@rev1", to: "bge-m3@rev2" }]);
    expect(embedderChange!.rank_diff.moved).toEqual([
      { chunk_id: 3, from_rank: 2, to_rank: 1 },
      { chunk_id: 1, from_rank: 1, to_rank: 2 },
    ]);
  });

  it("is deterministic: input order and reruns do not change the report", async () => {
    const a = await execution("q-1", "2026-12-01T00:00:00.000Z", [1, 2, 3], { ...BASE_VERSIONS });
    const b = await execution("q-2", "2026-12-02T00:00:00.000Z", [1, 3, 4], {
      ...BASE_VERSIONS,
      corpus_watermark: "w2",
    });
    const first = compareSeries([a, b]);
    expect(compareSeries([b, a])).toEqual(first);
    expect(compareSeries([a, b])).toEqual(first);
  });

  it("reports no change when the served set is unchanged, even across reruns of the query", async () => {
    const a = await execution("q-1", "2026-12-01T00:00:00.000Z", [1, 2, 3], { ...BASE_VERSIONS });
    const rerun = await execution("q-2", "2026-12-02T00:00:00.000Z", [1, 2, 3], { ...BASE_VERSIONS });
    const report = compareSeries([a, rerun]);
    expect(report.executions).toBe(2);
    expect(report.changes).toEqual([]);
  });

  it("groups an archive into series and reads a series back through a sink", async () => {
    const a = await execution("q-1", "2026-12-01T00:00:00.000Z", [1, 2, 3], { ...BASE_VERSIONS });
    const b = await execution("q-2", "2026-12-02T00:00:00.000Z", [1, 3, 4], {
      ...BASE_VERSIONS,
      corpus_watermark: "w2",
    });
    const other: ArchivedAnswer = {
      ...(await execution("q-9", "2026-12-02T00:00:00.000Z", [8], { ...BASE_VERSIONS })),
      query_text_hash: "qth-2",
    };
    const reports = compareArchive([other, b, a]);
    expect(reports.map((r) => r.series.query_text_hash)).toEqual(["qth-1", "qth-2"]);
    expect(reports[0]!.changes).toHaveLength(1);
    expect(reports[1]!.changes).toEqual([]);

    const sink = new MemoryArchiveSink();
    await sink.append("atlas-query-archive-2026-12-01.jsonl.zst", `${JSON.stringify(a)}\n`);
    await sink.append("atlas-query-archive-2026-12-02.jsonl.zst", `${JSON.stringify(other)}\n${JSON.stringify(b)}\n`);
    const loaded = await readSeriesFromSink(
      sink,
      [
        "atlas-query-archive-2026-12-01.jsonl.zst",
        "atlas-query-archive-2026-12-02.jsonl.zst",
        "atlas-query-archive-2026-12-03.jsonl.zst",
      ],
      seriesKeyOf(a),
    );
    expect(loaded.map((x) => x.query_id)).toEqual(["q-1", "q-2"]);
    expect(compareSeries(loaded).changes).toHaveLength(1);
  });

  it("rankDiff and versionsDiff read missing fields as null and keep stable order", () => {
    expect(rankDiff(servedList(["a", "b"]), servedList(["b", "a"]))).toEqual({
      entered: [],
      left: [],
      moved: [
        { chunk_id: "b", from_rank: 2, to_rank: 1 },
        { chunk_id: "a", from_rank: 1, to_rank: 2 },
      ],
    });
    expect(versionsDiff({ embedder: "m1" }, { corpus_watermark: "w1", embedder: "m1" })).toEqual([
      { field: "corpus_watermark", from: null, to: "w1" },
    ]);
    expect(versionsDiff({ ...BASE_VERSIONS }, { ...BASE_VERSIONS })).toEqual([]);
  });
});
