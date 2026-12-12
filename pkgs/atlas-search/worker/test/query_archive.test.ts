/**
 * The query archive (#9099 §4, slice G3): the `query-archive`
 * retention class (migration 0006, no time window, starts in dry-run)
 * and the served-answer writer — daily cold-tier file lines plus one
 * index row per query in the envelope table, for every answered
 * search.
 */
import { env } from "cloudflare:test";
import { fetchMock } from "./fetch-mock";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import worker, { type Env } from "../src/index";
import {
  MemoryArchiveSink,
  archiveFileName,
  buildArchivedAnswer,
  canonicalJson,
  queryArchiveObjectId,
  readArchivedAnswer,
  recordArchivedAnswer,
  servedEntries,
  type AnsweredQuery,
} from "../src/query_archive";
import { DEFAULT_CLASSES, RetainedObjectStore, checkClass } from "../src/retained_object";
import { EMBED_DIMS, EMBED_MODEL } from "../src/space";
import baseSql from "../migrations/0003_retained_objects.sql?raw";
import retirementSql from "../migrations/0004_retained_objects_retirement.sql?raw";
import modesSql from "../migrations/0005_retention_modes_and_reports.sql?raw";
import archiveSql from "../migrations/0006_query_archive_class.sql?raw";

const schemaSql = [baseSql, retirementSql, modesSql, archiveSql].join(";\n");

const db = (env as unknown as { HOT_CACHE: D1Database }).HOT_CACHE;
const store = new RetainedObjectStore(db);
const GATE = { Authorization: "Bearer test-gate" };

beforeAll(async () => {
  const statements = schemaSql
    .split("\n")
    .filter((line) => !line.trim().startsWith("--"))
    .join("\n")
    .split(";")
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
  for (const stmt of statements) await db.prepare(stmt).run();

  fetchMock.activate();
  fetchMock.disableNetConnect();
  const origin = fetchMock.get("https://service.test");
  origin
    .intercept({ path: "/v1/embed", method: "POST" })
    .reply(() => {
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
    .reply(() => ({
      statusCode: 200,
      data: JSON.stringify({
        status: "complete",
        effective_ceiling: "personal",
        total_results: 2,
        job_id: "job-archive",
        next_cursor: null,
        envelope: {},
        results: [
          { chunk_id: 42, text: "the claim protocol", score: 0.5 },
          { chunk_id: 7, text: "the lane brief", score: 0.25 },
        ],
      }),
      responseOptions: { headers: { "Content-Type": "application/json" } },
    }))
    .persist();
});

beforeEach(async () => {
  await db.prepare("DELETE FROM atlas_retained_objects").run();
  await db.prepare("DELETE FROM atlas_retention_classes").run();
  await store.seedDefaults();
});

const answered: AnsweredQuery = {
  queryId: "q-test-1",
  query: "who owns atlas",
  parameters: { k: 5, ceiling: "personal" },
  versions: { worker: "unknown", embedder: EMBED_MODEL, corpus_watermark: null },
  result: {
    results: [
      { chunk_id: 42, score: 0.5, embed_content_hash: "abc123" },
      { chunk_id: 7, score: 0.25 },
      { text: "no id" },
      null,
    ],
  },
};

async function enable(allowsQueryText = false): Promise<void> {
  await store.setClass({ ...DEFAULT_CLASSES["query-archive"], enabled: true, allowsQueryText });
}

describe("query-archive class", () => {
  it("is a default class with no time window, disabled, starting in dry-run", async () => {
    expect(DEFAULT_CLASSES["query-archive"]).toMatchObject({
      windowMs: 0,
      keepNewest: 1,
      allowsQueryText: false,
      enabled: false,
    });
    const row = await db
      .prepare("SELECT mode FROM atlas_retention_classes WHERE class = 'query-archive'")
      .first<{ mode: string }>();
    expect(row?.mode).toBe("dry-run");
  });

  it("refuses a finite window: no window is the default and may not narrow", () => {
    expect(() => checkClass({ ...DEFAULT_CLASSES["query-archive"], windowMs: 1000 })).toThrowError(/no time window/);
    expect(() => checkClass(DEFAULT_CLASSES["query-archive"])).not.toThrow();
  });

  it("never retires by age, even in live-cold", async () => {
    await enable();
    const sink = new MemoryArchiveSink();
    await recordArchivedAnswer(db, sink, answered, () => Date.parse("2026-11-26T03:30:00Z"));
    await db.prepare("UPDATE atlas_retention_classes SET mode = 'live-cold' WHERE class = 'query-archive'").run();
    const old = new RetainedObjectStore(db, () => Date.parse("2036-11-26T03:30:00Z"));
    expect(await old.retireExpired(queryArchiveObjectId("q-test-1"))).toEqual([]);
    expect(await old.live(queryArchiveObjectId("q-test-1"))).toHaveLength(1);
  });
});

describe("served-answer writer", () => {
  it("extracts served entries and hashes canonically", async () => {
    expect(servedEntries(answered.result)).toEqual([
      {
        rank: 1,
        chunk_id: 42,
        embed_content_hash: "abc123",
        embedding_model: null,
        fused_score: null,
        final_score: 0.5,
      },
      { rank: 2, chunk_id: 7, embed_content_hash: null, embedding_model: null, fused_score: null, final_score: 0.25 },
    ]);
    expect(canonicalJson({ b: 1, a: { d: 2, c: 3 } })).toBe('{"a":{"c":3,"d":2},"b":1}');
    const a = await buildArchivedAnswer(answered, new Date("2026-11-26T03:30:00Z"), false);
    const b = await buildArchivedAnswer(
      { ...answered, parameters: { ceiling: "personal", k: 5 } },
      new Date("2026-11-26T03:30:00Z"),
      false,
    );
    // The series key (§4.3) is stable across parameter key order.
    expect(b.draft.payload.parameters_hash).toBe(a.draft.payload.parameters_hash);
    expect(b.answer.served_set_hash).toBe(a.answer.served_set_hash);
    expect(a.fileName).toBe("atlas-query-archive-2026-11-26.jsonl.zst");
    expect(archiveFileName("2026-11-26T03:30:00.000Z")).toBe(a.fileName);
  });

  it("writes nothing without a binding, a sink, or while the class is disabled", async () => {
    const sink = new MemoryArchiveSink();
    expect(await recordArchivedAnswer(undefined, sink, answered)).toEqual({ archived: false });
    expect(await recordArchivedAnswer(db, undefined, answered)).toEqual({ archived: false });
    expect(await recordArchivedAnswer(db, sink, answered)).toEqual({ archived: false });
    expect(sink.files.size).toBe(0);
    expect(await store.history(queryArchiveObjectId("q-test-1"))).toEqual([]);
  });

  it("archives the answer and round-trips it from its index row", async () => {
    await enable();
    const sink = new MemoryArchiveSink();
    const outcome = await recordArchivedAnswer(db, sink, answered, () => Date.parse("2026-11-26T03:30:00Z"));
    expect(outcome).toEqual({ archived: true, version: 1, fileName: "atlas-query-archive-2026-11-26.jsonl.zst" });

    const row = await store.current(queryArchiveObjectId("q-test-1"));
    expect(row).toMatchObject({ family: "search_history", class: "query-archive" });
    expect(row?.inputsRef).toBe("archive-file:atlas-query-archive-2026-11-26.jsonl.zst#q-test-1");
    expect(row?.payload).toMatchObject({ query_id: "q-test-1", ts: "2026-11-26T03:30:00.000Z" });
    // Index fields only: no query text, no served entries in the row.
    expect(row?.payload).not.toHaveProperty("query");
    expect(row?.payload).not.toHaveProperty("served");

    const roundTripped = await readArchivedAnswer(db, sink, "q-test-1");
    expect(roundTripped?.query_id).toBe("q-test-1");
    expect(roundTripped?.served.map((e) => e.chunk_id)).toEqual([42, 7]);
    expect(roundTripped?.versions).toEqual(answered.versions);
    // The class does not allow query text: the answer carries hashes only.
    expect(roundTripped).not.toHaveProperty("query");
  });

  it("keeps the query text in the archived answer only when the class allows it", async () => {
    await enable(true);
    const sink = new MemoryArchiveSink();
    await recordArchivedAnswer(db, sink, answered, () => Date.parse("2026-11-26T03:30:00Z"));
    const roundTripped = await readArchivedAnswer(db, sink, "q-test-1");
    expect(roundTripped?.query).toBe("who owns atlas");
  });

  it("archives an answered search from the route, with no session named", async () => {
    await enable();
    const sink = new MemoryArchiveSink();
    const workerEnv = { ...(env as unknown as Env), RETAINED: db, ARCHIVE_SINK: sink } as Env;
    const resp = await worker.fetch(
      new Request("https://worker.test/v1/search", {
        method: "POST",
        headers: { "Content-Type": "application/json", ...GATE },
        body: JSON.stringify({ query: "archive route query", k: 3 }),
      }),
      workerEnv,
    );
    expect(resp.status).toBe(200);
    const { results } = await db
      .prepare("SELECT payload FROM atlas_retained_objects WHERE class = 'query-archive'")
      .all<{ payload: string }>();
    expect(results).toHaveLength(1);
    const payload = JSON.parse(results[0]!.payload) as { query_id: string };
    const roundTripped = await readArchivedAnswer(db, sink, payload.query_id);
    expect(roundTripped?.served.map((e) => e.chunk_id)).toEqual([42, 7]);
    expect(roundTripped?.parameters).toMatchObject({ k: 3 });
  });
});
