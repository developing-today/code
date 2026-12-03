# Atlas query-as-data — design (#9099)

## 2026-12-02T22:57:34Z design: query records, query embeds, the result archive and versioning

- **Issue:** developing-today/code#9099, workstream G of the Atlas program (#8983), elaborated from proto design §G (`doc/2026-11-12T23-59-00Z_design_atlas_v1_proto/note.md`) for the design mill (#9091).
- **Status:** design for implementation. The slices in §9 are filed as their own issues. Nothing here changes a running service.
- **Builds on, does not replace:** the #6027 statistics and feedback design (`doc/2026-11-10T20-41-01Z_design_atlas_retrieval_stats_feedback.md`) and its built follow-ons: #8245 query trace capture (`atlas-query-trace/v1`), #8246 trace ingestion and retention, #7647 per-candidate embedding-model provenance. It also builds on the #9140 retained-objects design (`doc/2026-11-24T15-00-00Z_design_atlas_recommendations_history_retention/`).
- **Leaves alone:** the Metadata doctrine (#9095, §C) is consumed as-is. Serving and cache semantics belong to §A (#9092). Classification belongs to §D (#9096). Backup belongs to §B (#9093). Storage placement economics belong to §F (#9098) and #9084.

## 0. Current state (verified on `main`, 2026-12-02)

- **Trace record.** `pkgs/atlas-search/crates/atlas-core/src/trace.rs` writes one `atlas-query-trace/v1` record per executed search, before the response is released. A sink failure fails the search. The record head has these fields:
  - `query_id` (UUIDv7), `retry_of`, `ts`, `duration_ms`, `surface`, `requester`;
  - `query_text_hash` (always) and `query_text` (only when the surface's retention class allows it);
  - `parameters`, which holds `pool`, `top_k`, `mode`, `expand`, `group_by_session`, the full `query_parameters` (the versioned #5774 contract), `vector_backend`, `weights`, `multipliers` and `filters` (including `max_sensitivity`);
  - `query_embedding_model`, `embedding_models` and `embedding_model_breach`;
  - `results`, one entry per pool entrant, with per-stage ranks and scores;
  - `pool_counts`.

  Each result's `source_file_id`, `embed_id`, `embed_content_hash`, `embed_state` and `provenance_mark` are emitted as null, because the content-versioning columns have not landed.

- **What the record lacks for §G:**
  - the §D disclosure context the search ran under (`DisclosureContext` exists in `disclosure.rs`, but the trace keeps only the sensitivity ceiling);
  - the hash or version of the search build, of the embedder files, and of the corpus watermark;
  - any schema version other than its own;
  - the query vector itself.
- **Trace retention.** `trace_ingest.rs` registers trace files in the "statistics and reports" source class. Raw traces are kept 180 days hot, then moved to the cold tier with an `atlas-trace-compaction/v1` aggregate. Traces that feedback references stay raw. Ingestion produces searchable `TraceDocument`s (text and hashes), not embeds: **no query is stored as an embed today.**
- **Retained objects.** Worker D1 migrations `0003`–`0005` (`pkgs/atlas-search/worker/migrations/`) create the #9140 envelope tables and four retention classes: `hot-short` 24 h, `recommendation` 30 d, `search-history` 90 d, `snapshot-audit` 365 d. A class may lengthen its window, never shorten it. There is no delete mode, and every class starts in `dry-run`, disabled. The search-history writer (#9140 slice 3) is not built.
- **Result cache.** The hosted Worker caches results in one Durable Object per query key with no TTL (#6805, #8312). §A owns turning that into a bounded cache (#10166, #10154). A cache is not an archive.
- **Versioning.**
  - The atlas Worker reports a `VERSION` var stamped with the deployed commit (`worker/src/version.ts`), or `unknown`. Three other Workers in the repo already bind `CF_VERSION_METADATA`; the atlas Worker does not.
  - D1 schemas are numbered migration files.
  - Turso staging schemas are suffixed files (`pkgs/atlas-search/schema/*_v1.sql`).
  - No registry records which deploy or schema answered a given query.
- **Defaults that size the record** (`atlas-proto/query-parameters-v1.json`): `k` 10, `pool` 100, `shard_top_k` 100, `global_top_k` 100.

## 1. Goals

1. G-1. Every executed query is data: its record names every input that shaped the answer, so the answer can be reproduced or explained later.
2. G-2. Every query becomes an embed in Atlas, attached to its results, so similar past queries and their answers are searchable.
3. G-3. The served answer to every query is archived, so the same query can be compared across corpus, embedder and planner changes.
4. G-4. Every Worker deploy and every Turso/D1 schema version is recorded, and an answer can cite the versions that produced it.

Non-goals:

- No change to ranking, the cache, classification rules, or backup schedules.
- No new user-facing surface.
- No query text kept anywhere a retention class does not allow it (#9140 NG5 stands).

## 2. Query record: additions to `atlas-query-trace/v1`

The additions are additive, optional keys under §C's doctrine: old records stay valid, readers that do not know a key ignore it, and `record_included` keys on `schema` alone. A record is never rewritten. The schema value stays `atlas-query-trace/v1`. A `v2` is reserved for a change that redefines an existing field, which nothing here does.

| Key                  | Shape                                                                      | Meaning                                                                                                                                                                                                       |
| -------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `disclosure_context` | `fleet-internal` \| `hosted-per-user` \| `public-surface` \| `local-owner` | The §D context the search ran under, as `DisclosureContext::name()` spells it.                                                                                                                                |
| `parameters_hash`    | hex SHA-256                                                                | Hash of the canonical JSON of `parameters` (sorted keys, no whitespace). With `query_text_hash` it is the **series key**: two executions with the same pair are the "same query" compared across time (§4.3). |
| `provenance`         | object (§5)                                                                | Hash and version of every tool involved.                                                                                                                                                                      |
| `query_embed`        | `{ "embed_id", "model", "dims", "stored": bool }` or null                  | The query's own embed (§3). Null when the search ran no vector branch and the async path (§3.2) has not filled it yet. Filling it later is a separate `atlas-query-embed/v1` record, never an edit.           |
| `served_set_hash`    | hex SHA-256                                                                | Hash over the ordered served list `(rank, chunk_id, embed_content_hash or chunk_id when null)`. Two answers are identical exactly when the hashes match.                                                      |
| `archive`            | `{ "class": "query-archive", "written": bool }`                            | Which archive class the served answer went to (§4).                                                                                                                                                           |

The response envelope gains `versions` (§6.3) next to `query_id`, so a caller can cite versions without fetching the record.

## 3. Query embeds

### 3.1 Synchronous path (vector or hybrid searches)

The vector branch already computes the query vector with the `query:` prompt. The search writes it once, keyed by `(query_text_hash, query_embedding_model)`, to a query-embed store in the "statistics and reports" source class. The store is the trace sink's directory, as `atlas-query-embeds-YYYY-MM-DD.jsonl`.

Each record is `atlas-query-embed/v1`:

```
{ schema, embed_id, query_text_hash, model, dims, vector (base64 f32 LE), first_query_id, classification }
```

Repeat queries reuse the `embed_id`, and the trace carries it in `query_embed.embed_id`. The write sits behind the same fail-closed sink as the trace, and is part of the same "trace written before response" invariant (#6027 invariant 2).

The embed attaches to its results through the trace: `query_id → results[]` already carries every candidate's chunk identity, so no second link table is needed. Search over past queries is a vector search over the query-embed store. Its hits lead to `query_id`s, and those lead to answers.

### 3.2 Asynchronous path (FTS-only searches)

FTS-only searches have no vector. The ingestion sweep (§E, #9097) embeds them later with the same model and prompt, and writes the same `atlas-query-embed/v1` record with `first_query_id` set. Ingest never waits for vectorization, as Part C of the ID/Atlas summit already requires.

### 3.3 Classification and text retention

A query embed carries the same disclosure as its query text. A vector can be partly inverted, so it is not a safe stand-in for withheld text. The rules:

- The embed's classification is the classification of the query text under §D. The floor is `personal`, because a query is something a person typed. A query run under `local-owner` is classified at its ceiling.
- When the surface's retention class does not allow the query text (`retain_query_text = false`), **no vector is stored either**. The record keeps `query_embed.stored = false`, and the series key still works through `query_text_hash`.
- Query embeds are searched only under the disclosure rules of §D. They never reach `public-surface`.

## 4. Result archive

### 4.1 What is archived

There are two layers, kept apart because their sizes differ by an order of magnitude.

1. **Served answer, the archive proper.** Per `query_id`:
   - the head of the trace record (with the §2 additions);
   - the served list of `k` entries, each with rank, `chunk_id`, `embed_content_hash`, `embedding_model`, fused score and final score.

   This is what the cross-time comparison reads.

2. **Full pool detail.** All pool entrants with every stage score, which is the existing raw trace. It stays under #6027 §4 as built: 180 days hot, then cold with a compaction aggregate. The archive does not change this layer.

### 4.2 Where it lives

- **Archive index:** a new #9140 retention class, `query-archive`, in the existing envelope tables, with `family = search_history`. The row's `payload` holds the index fields only: `query_id`, `query_text_hash`, `parameters_hash`, `served_set_hash`, `ts` and the `versions` digest (§6.3), about 300 bytes. `inputs_ref` points at the archived answer.
- **Archived answers:** daily zstd JSONL files in the cold tier (`atlas-query-archive-YYYY-MM-DD.jsonl.zst`), inside §B's backup mesh as their own source. Answers stay out of Turso: at the volumes in §4.4 the archive would compete for the monolith's storage wall, and nothing queries the full answer except comparisons.
- **The class rule:** `query-archive` has no time window. Its default is "keep, with compaction" (§4.5) until Drew settles the starred question in proto §K. Adding the class value is a new D1 migration (`0006`), additive under the existing CHECK pattern. It starts in `dry-run` like every class.
- Query text appears in an archived answer only when the surface's class allows it. Otherwise only the hash appears (#9140 Q1 default).

### 4.3 Cross-time comparison

The series key is `(query_text_hash, parameters_hash)`. A comparison report takes a series and two time points (or "every change"), and lists:

- the `served_set_hash` changes;
- for each change, the rank diff (entered, left, moved);
- which `versions` fields changed between the two answers: corpus watermark, embedder, search build or schema.

That lets a reader say _why_ an answer changed: the corpus moved, the embedder moved, or the build moved. The report is derived from the archive, never a second counting path (#6027 invariant 5). A rerun of an old query is a new execution with its own `query_id` and the same series key; it does not replay the old answer.

### 4.4 Growth math

These are estimates from the record shape at default parameters. Slice G7 replaces them with measured sizes from real trace files. The query volume is unknown today. G7 counts it from the trace files, and the table shows three volumes so the decision does not wait on that count.

Per-query sizes, before compression:

- Archived answer: head with provenance (about 2.5 KB) plus 10 served entries (about 250 B each), so **about 5 KB**. JSON of this shape usually compresses 5–10× under zstd, so about 0.5–1 KB on disk.
- Query embed: 768 × 4 B = **3 KB**, once per distinct `(query text, model)`. Repeats cost nothing.
- Archive index row: **about 0.3 KB**.
- Raw trace (existing layer, for scale): up to about 200 pool entrants × about 500 B, so **about 60–100 KB**.

| Queries per day | Archived answers per year (zstd, about 0.75 KB each) | Query embeds per year (upper bound, all distinct) | Index rows per year (D1) | Raw traces per year, uncompressed (existing, 180 d hot) |
| --------------- | ---------------------------------------------------- | ------------------------------------------------- | ------------------------ | ------------------------------------------------------- |
| 100             | about 27 MB                                          | about 110 MB                                      | about 11 MB              | about 3 GB                                              |
| 1,000           | about 270 MB                                         | about 1.1 GB                                      | about 110 MB             | about 30 GB                                             |
| 10,000          | about 2.7 GB                                         | about 11 GB                                       | about 1.1 GB             | about 300 GB                                            |

Reading the table:

- Keeping archived answers forever is cheap at every volume: under 3 GB a year compressed, even at 10,000 queries a day.
- Query embeds are the largest new cost. Their bound assumes no repeats. Real query streams repeat heavily, which G7 will measure.
- The raw trace layer, not the archive, is what makes "keep everything forever" expensive. That is why this design keeps #6027's 180-day hot window for it and archives only the served answer.
- Cloudflare's 10 GB per-database D1 limit is far above the index rows below 10,000 queries a day. Past that, the index moves with the #9106 Part C placement decision.

#### 4.4.1 Measured sizes (G7, 2026-12-03)

Measured by slice G7 (#18613) over the laptop's production trace sink: 11 daily files, 2026-11-14 to 2026-11-29, 2,640 records. Full method and numbers: `doc/2026-12-03T00-47-48Z_report_atlas_query_as_data_g7_measurements/note.md`. The estimates above are kept for comparison; the measured values supersede them.

Per-query sizes, measured:

- Archived answer (§4.1 shape reconstructed from the traces): mean **958 B** JSON, mean **506 B** under zstd — against the ≈5 KB / 0.5–1 KB estimate. These records predate the §2 additions reaching the running service; the ≈2.5 KB head estimate remains the allowance for provenance growth.
- Query embed (§3 record, production model at 768 dims): **4,421 B** JSON, **≈3,305 B** under zstd (a random vector compresses only by its base64 alphabet redundancy) — the vector itself is 3,072 B, as estimated, but it does not compress like answer JSON.
- Raw trace: mean **2,989 B**, median 1,595 B — far under the 60–100 KB estimate, because real pools are far smaller than the 200-entrant worst case.
- Archive index row: not yet measurable (the class is G3's); the ≈0.3 KB estimate stands.

Volume and repeats, measured: **240 queries/day** mean over the 11 active days; **29 distinct queries in 2,640 records — a 98.9% repeat rate** (the top query alone is 54% of the stream). Repeats cost nothing for embeds, so the all-distinct bound overstates embed cost by ~90× at the measured rate.

| Queries per day | Archived answers per year (zstd, measured 506 B each) | Query embeds per year (measured 1.1% distinct, 3.3 KB each) | Index rows per year (D1, estimate) | Raw traces per year, uncompressed (measured mean 2,989 B) |
| --------------- | ----------------------------------------------------- | ------------------------------------------------------------ | ---------------------------------- | ---------------------------------------------------------- |
| 100             | about 18 MB                                           | about 1.3 MB                                                 | about 11 MB                        | about 109 MB                                               |
| 1,000           | about 185 MB                                          | about 13 MB                                                  | about 110 MB                       | about 1.1 GB                                               |
| 10,000          | about 1.85 GB                                         | about 133 MB                                                 | about 1.1 GB                       | about 10.9 GB                                              |

Reading the measured table: the §4.4 conclusion stands, strengthened — archived answers forever is cheaper than estimated at every volume, query embeds are two orders of magnitude under their all-distinct bound at the measured repeat rate, and the raw trace layer is still the expensive layer, though ~30× cheaper than the worst-case estimate.

### 4.5 "Forever" versus "forever with compaction" (proto §K, starred)

**Recommendation: forever with compaction.**

- Archived answers are kept forever.
- Consecutive executions in one series whose `served_set_hash` and `versions` digest are both unchanged are compacted to the first and last execution plus a count. They are identical answers, so no comparison is lost.
- Nothing is deleted outright. Compaction runs through the #6041 rule engine's dry-run, then the `live-cold` modes, like every other class.

This decision is Drew's, as the proto design records. Until he settles it, the class runs in dry-run, so nothing is compacted or retired.

## 5. Tool provenance

`provenance` in the query record (§2) has one entry per tool. Each entry is `{ "version": string|null, "hash": hex|null, "source": string }`. `source` says where the value was read, so a null is explainable rather than silent.

| Tool                            | Version string                                                                                                                | Hash                                                                           | Read from                                   |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | ------------------------------------------- |
| `search_build` (CLI or service) | crate version plus git commit, stamped at build (G1 adds the stamp where a build lacks it)                                    | SHA-256 of the running executable, computed once at start                      | build stamp; `/proc/self/exe` on the laptop |
| `worker`                        | Cloudflare version id and tag from `CF_VERSION_METADATA`, plus the stamped commit in `VERSION`                                | null; the version id identifies the upload                                     | Worker bindings (new binding, §6.1)         |
| `embedder`                      | model name plus the pinned revision                                                                                           | SHA-256 of the ONNX model file and tokenizer, computed at model load           | model directory                             |
| `corpus`                        | the corpus watermark (§A's monotonic watermark once it lands; until then the newest promote time seen in the shard manifests) | SHA-256 over the sorted `(shard_id, manifest digest)` list of shards consulted | `atlas_manifest` rows                       |
| `query_parameters`              | `parameters_version` from the contract (1 today)                                                                              | SHA-256 of `query-parameters-v1.json` as compiled in                           | build                                       |
| `metadata_schema`               | the §C schema version the corpus rows carry                                                                                   | null                                                                           | row metadata                                |
| `store_schemas`                 | the schema registry digest (§6.2)                                                                                             | that digest                                                                    | registry                                    |

Hashes are computed once per process, never per query, so the trace write cost does not grow. A tool whose value cannot be read records `null` with its `source`. The record is still written, because missing provenance is information and not a reason to fail a search.

## 6. Deploy and schema versioning

### 6.1 Worker deploys

- The atlas Worker gains the `version_metadata` binding, as `conductor-hosted`, `dispatch-hosted` and `d1-gateway` already have it. `GET /version` then reports the Cloudflare version id and tag beside the stamped commit.
- No workflow in this repo deploys the atlas Worker today. G4 adds a recording step wherever that deploy runs, following the pattern `pm-service-deploy` already uses to record the active version before promotion (CF-5c, #14969). The step appends one row per upload to `atlas_versions` (§6.2): Worker name, version id, commit, uploaded and promoted times, and rollback-of when it is a rollback.
- **Every** deploy is recorded: uploads that were never promoted, promotions, and rollbacks.

### 6.2 Schema version registry

**Where it lives:** an `atlas_versions` table in the atlas Worker's D1 database, beside the retained-objects tables. It is append-only:

```
(kind TEXT CHECK (kind IN ('worker','d1-schema','turso-schema','query-parameters','trace-schema')),
 name TEXT, version TEXT, digest TEXT, applied_at_ms INTEGER, source TEXT)
```

The laptop-side Turso stores cannot write to D1 directly. Their rows come from the same deploy or migration job that applies their schema.

**What is recorded for each store:**

- **D1:** one row per applied migration file, with the file's SHA-256.
- **Turso:** one row per `*_vN.sql` applied, with the file's SHA-256.

The **registry digest** is SHA-256 over the sorted current `(kind, name, version, digest)` rows. That single value is what a query record carries in `provenance.store_schemas`.

**Migration discipline:** for stored metadata, §C's additive rule holds: a migration may add tables, columns or CHECK values, and never narrows them. A breaking change goes to #9095's parking lot like any other.

### 6.3 How an answer cites its versions

Every search response envelope carries `versions`:

```
{ search_build, worker?, embedder, corpus_watermark, registry_digest }
```

It is the short form of `provenance`. The `query_id` in the same envelope leads to the full record and the archived answer. Citing an answer means citing its `query_id`; the versions come with it.

## 7. Fit with the other workstreams

- **§A (#9092):** the archive is downstream of serving. It never serves results and never extends cache lifetimes. The corpus watermark that §A pushes to the cache control plane is the same value recorded in `provenance.corpus`.
- **§B (#9093):** query-archive files and query-embed files are new sources in the mesh, at the same class as traces. §B's roster gains two rows when G3 and G2 land.
- **§C (#9095):** every addition here is additive. No existing field changes meaning.
- **§D (#9096):** §3.3 applies §D to query embeds. The archive inherits the classification of its query and its served chunks: the stricter of the two.
- **§F (#9098) and #9084:** the archive's placement (cold tier, outside Turso) follows from §4.4's sizes, not from a reference-versus-copy choice. Nothing here settles #9084.

## 8. Open questions (each with a default)

1. ★ "Forever" or "forever with compaction" for archived answers. **Default:** forever with compaction (§4.5), in dry-run until settled. **Decider:** Drew (proto §K).
2. Should FTS-only queries get embeds at all? **Default:** yes, through the async path (§3.2). Nothing is lost if the sweep lags. **Decider:** the §E owner.
3. Should provenance hash the executable on every start, or trust the build stamp? **Default:** hash on start, since it costs once per process and is the only check that catches a swapped binary. **Decider:** the §A owner.
4. Should the registry sit in D1 or in the laptop store? **Default:** D1, beside the retained-objects tables (#9140 Q4's same-store rule). It moves with the #9106 Part C placement decision. **Decider:** the storage owner under #9082.

## 9. Implementation slices

Each slice is sized for one lane session, and each is filed as an issue under #9099. They are cross-linked to #8245, #8246, #7647 and #9140, not duplicating them.

1. **G1, trace additions:** `disclosure_context`, `parameters_hash`, `served_set_hash` and the `provenance` block (§2, §5) in `trace.rs`, plus the `versions` envelope field. Acceptance: old records still parse, new records carry every key, and `parameters_hash` is stable across key order.
2. **G2, query-embed store:** the synchronous path, `atlas-query-embed/v1`, the dedupe key, and the §3.3 text-retention gate. Depends on G1. Acceptance: no vector is written when text retention is off; a repeat query reuses its `embed_id`.
3. **G3, query-archive class and writer:** migration `0006` adds `query-archive`; the daily zstd answer files; the index rows. Depends on G1 and #9140 slice 1 (built). Acceptance: the class starts in dry-run, and an answer round-trips from its index row.
4. **G4, Worker version metadata and deploy rows:** the `version_metadata` binding on the atlas Worker, `/version` reporting the id, and the deploy step writing `atlas_versions`. Acceptance: one row per upload, promotion and rollback.
5. **G5, schema version registry:** the `atlas_versions` table, D1 and Turso rows, and the registry digest. Depends on G4's table. Acceptance: the digest changes exactly when a migration is applied.
6. **G6, cross-time comparison report:** series diff over the archive (§4.3). Depends on G3. Acceptance: a fixture series with one corpus change and one embedder change attributes each diff to the right `versions` field.
7. **G7, growth measurement:** measure real trace, answer and embed sizes and the query volume and repeat rate from the laptop's trace files, then replace §4.4's estimates by amendment. It can run first. Acceptance: a dated report under `doc/`, plus the amended table.
8. **G8, async query embeds:** the §E sweep fills `query_embed` for FTS-only queries. Depends on G2 and the §E sweep (#9097).

## 10. Verification

- Unit: every §2 key is round-tripped and optional for readers; old v1 fixtures still parse; `parameters_hash` is canonical.
- Fixture: one series across three synthetic corpus versions produces the expected `served_set_hash` changes, and G6 attributes them correctly.
- Remote CI only (house rule): no local cargo, nix build or test runs.
- Read-back: every issue number and path cited here resolves on `main` when this merges.

## 2026-12-02T23:10:00Z correction: the search-history writer is built

§0 says the #9140 search-history writer (slice 3) is not built. That was wrong. `pkgs/atlas-search/worker/src/search_history.ts` is on `main` and is called from the Worker's search route.

- It appends one `search_history` version per answered search to the caller's named `session` object.
- Its payload holds the query (only where the class allows the text), `k`, the cache outcome and the served `chunk:<id>` refs.
- It is off unless the Worker has the `RETAINED` D1 binding and the `search-history` class is enabled.
- It is best effort: it never changes or fails an answer.

What this changes in the design:

- **G3 builds on it.** It is not a second writer beside it. The `query-archive` writer reuses `RetainedObjectStore` and the same draft shape. It adds the §4.1 fields that `search_history` lacks (`query_id`, `served_set_hash`, `embed_content_hash` per served entry, and the `versions` digest), and it writes for every answered search, not only for searches that name a session. Sessions stay a search-history concept.
- **The best-effort rule differs.** `search_history` is best effort. The archive index row (§4.2) is best effort too, so it never fails an answer. The query record and query embed (§2, §3) stay fail-closed, as the trace already is, so an answer with a missing archive row can still be found through its trace.
- The §4.2 placement (index row in the envelope table, answers in cold-tier files) is unchanged.
