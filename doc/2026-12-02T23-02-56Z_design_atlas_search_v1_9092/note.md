# Atlas search v1 — design (#9092)

## 2026-12-02T23:02:56Z design: flag disposition, serving shape, benchmark protocol and cache semantics

- **Issue:** developing-today/code#9092, workstream A of the Atlas program (#8983), elaborated from proto design §A (`doc/2026-11-12T23-59-00Z_design_atlas_v1_proto/note.md`) for the design mill (#9091).
- **Status:** design for implementation.
  - It covers #9092's acceptance items 1, 3 and 4: the design, the cache semantics and the per-flag disposition.
  - Item 2 (benchmark results) is produced by running the protocol in §4. The design specifies that protocol and does not claim any result.
  - The slices in §8 are filed as their own issues.
- **Builds on:**
  - Part C of the ID/Atlas summit (`doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md`), which defers every search, shard and recall decision to #9092 and keeps storage benchmarks with #9133;
  - the D1 tenant hot cache (#9134, built as #13100–#13107);
  - the second-embedder research matrix (#10157, merged in #16124);
  - query-as-data (#9099, `doc/2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md`).
- **Leaves alone:**
  - #9083 tenancy and policy epochs, which are consumed as an interface;
  - §C's Metadata doctrine;
  - §D's classification rules;
  - #9084.

## 0. Current state (verified on `main`, 2026-12-02)

- **Search core.** `atlas-core` runs one-stage hybrid search: FTS5/BM25 and Snowflake arctic-embed-m-v2.0 cosine, reciprocal-rank fusion with `rrf_k` 10, and optional Jaccard rescoring (`jaccard_depth`, #5733, closed and implemented). All query-time controls are the versioned `SearchParametersV1` contract (`atlas-proto/query-parameters-v1.json`, `parameters_version` 1).
- **The "dead contract" is no longer silent.** `SearchParametersV1::validate` (`atlas-proto/src/lib.rs`) **rejects** non-default values with an error. That covers `planner_enabled`, `spell_enabled`, `query_class_hint` and `variant` other than `raw` (since PR #13898). None of them is a silent no-op any more. All of them are still representable and still appear in the contract.
- **Shard fan-out exists in two opt-in places:**
  - the CLI's `--shards` flag (marked EXPERIMENTAL, vector branch only, #5755);
  - the service's `shards` setting (`fleet serve search`, serve-mode fan-out, #6666 slice 1).

  The repo does not show whether the live service config sets `shards`. The Worker holds no Turso credentials and no shard list (`worker/src/service.ts`). The hosted path is: Worker, then the per-query Durable Object, then the laptop service through Cloudflare Tunnel and Access.

- **Caches:**
  - **Worker `QueryCache` DO** (`worker/src/cache_do.ts`): one DO per normalized `(query, ceiling, context, embedding space, depth)` key, kept indefinitely. Its header says that was "by Drew's order" for v1. There is no read bypass on the search path; the only eviction is the gated `POST /v1/cache/purge` route (#8312).
  - **Service result cache** (#5668 slice 2): `no_cache` bypasses the read and refreshes the entry; `wait` blocks for the full result.
  - **D1 tenant hot cache** (#9134; `hot_cache.ts`, `freshness.ts`, `admission.ts`, `invalidation.ts`, `read_path.ts`, `measurement.ts`): built, and gated off by `HOT_CACHE_ENABLED = "false"`. It already has per-class freshness bounds keyed on a **tenant watermark**.
  - The open contracts #10154 (cache epoch and hot-result contract) and #10166 (bounded tenant-safe Worker cache) both list #9092's **watermark publisher and public cache flags** as a hard dependency. This design supplies those.
- **Second embedder:**
  - #10157's research matrix covers five models (the current Snowflake model plus BGE-M3, Voyage, OpenAI text-embedding-3 and Workers AI) for cost, self-hostability and mixed-corpus support. It ran no recall and picked no winner, and the decision is recorded as undecided.
  - The Worker's `space.ts` pins one space.
- **Eval sets:** `pkgs/atlas-search/eval/fixtures/golden-311.json` (the 311-query v3 golden set), `heldout-nearexact-54.json` and `session-cooccurrence.json`. The harness scores supplied rankings offline (`eval3.py`) and does not run retrieval itself.
- **Platform limits used below** (from proto §0): Workers Paid allow 1,000 subrequests per invocation; Durable Objects backed by SQLite hold up to 10 GB per object. The corpus is 29 topic shards (`atlas-core-internal-*`) over the same 107,639 chunks as the 7.3 GB monolith (counts from the 2026-10-31 publish, not recounted).

## 1. Goals and non-goals

Goals:

1. A-1. Every flag the contract advertises either works or is not advertised (§2).
2. A-2. One serving shape, chosen by measurement, and fan-out as the default once it wins (§3, §4).
3. A-3. Cache semantics stated exactly at every surface, with the watermark that #10154 and #10166 wait for (§5).
4. A-4. Mixed embedders in one corpus with no flag-day re-embed, and a second embedder chosen only on recall evidence (§6).

Non-goals:

- No change to classification or disclosure rules (§D). The cache key already pins ceiling and context (#12622), and that stays.
- No tenancy or authorization design (#9083).
- No storage-placement decision across D1, R2, redb and Turso (#9133, #9106 Part C). §4 measures search latency only.

## 2. Contract flag disposition

The rule is that a flag is **advertised** when CLI `--help`, the service protocol docs or the Worker docs list it as something a caller can set. Rejection with an error is honest, but advertising a flag that always errors is still a defect. Removing a field from `SearchParametersV1` is a breaking change under §C, so it goes to #9095's parking lot. v1 stops advertising such flags instead of deleting them.

| Flag                                 | Today                                       | v1 disposition                                                                                                                                                                                                                                       |
| ------------------------------------ | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `planner_enabled`                    | rejected when true                          | **Implement through #5773** (query-understanding front-end), gated by the eval protocol of §4.4: adopted only if recall@10 on `golden-311` is equal or better. Until then it is hidden from `--help` and the docs, and the field stays rejected.     |
| `spell_enabled`                      | rejected when true                          | Same as `planner_enabled`: #5773 owns it, behind the same gate.                                                                                                                                                                                      |
| `variant` (`rewritten`, `both`)      | rejected unless `raw`                       | Depends on the planner, since a rewrite needs one. It is hidden and rejected until #5773 lands, then implemented with it.                                                                                                                            |
| `query_class_hint`                   | rejected when set                           | **Retire.** No consumer exists, and #5773's planner infers the class itself. It is hidden now, and removal of the field is parked under #9095 for the next breaking set.                                                                             |
| `jaccard_depth`, `jaccard_threshold` | implemented (#5733)                         | Keep, as is.                                                                                                                                                                                                                                         |
| `no_cache`                           | service: bypass the read, refresh the entry | Keep, and make it first-class on every surface (§5.3), including the Worker, which lacks it today.                                                                                                                                                   |
| `wait`, `hydrate`, `raw`, `raw_mode` | implemented                                 | Keep.                                                                                                                                                                                                                                                |
| `--shards` (CLI)                     | experimental, opt-in                        | **Graduate or replace by the §4 result.** If fan-out wins, the service default becomes fan-out and the CLI flag becomes an override that is no longer marked experimental. If it loses, the flag stays opt-in and is documented as a benchmark tool. |

A test is added: every flag in `--help` and in the protocol docs is accepted with a non-default value by `validate`. This makes "advertised implies works" a check rather than a promise.

## 3. Serving shape

The hosted path stays **Worker → DO → service**. The fan-out across shards happens inside the service, not inside the Worker. The reasons:

- The Worker deliberately holds no Turso credentials. Moving the fan-out into the Worker means giving it tenant-scoped read tokens, which is #9083's decision and not this workstream's.
- The single pinned embedder runs in the service, so a Worker-side fan-out would still call the service for the query vector.
- 29 shards are far below the 1,000-subrequest ceiling either way. The question is latency, not limits.

Durable Object roles in v1:

- **Cache** (exists): the per-query DO, changed to the §5 semantics.
- **Coordination** (exists implicitly): concurrent misses for one key serialize on the DO, so the fan-out runs once.
- **Hot shard:** not adopted in v1. A DO is capped at 10 GB, and no measurement yet shows a shard hot enough to be worth pinning. §4's arm 4 measures it.

A Worker-side fan-out is still benchmarked (§4, arm 3), so that #9083 has a number when it decides on tokens.

## 4. Benchmark protocol (specified before any run)

#9133 owns the storage harness, which measures operations without recall. This protocol owns search latency at fixed recall. It may reuse #9133's `WorkloadSpec` fields for hardware, region and repetitions.

### 4.1 Fixed inputs

- **Corpus snapshot:** the shard set as published, identified by the SHA-256 over sorted `(shard_id, atlas_manifest digest)`. This is the same digest §G records as `provenance.corpus`. Every run names it. A run against a different digest is a different experiment.
- **Query set:** `golden-311.json` for recall. `heldout-nearexact-54.json` is the held-out check, and nothing is tuned on it.
- **Parameters:** the `query-parameters-v1.json` defaults (`k` 10, `pool` 100, `rrf_k` 10). The run records the full parameter vector, as §G's trace already does.
- **Embedder:** the pinned Snowflake revision. Query vectors are computed once per query and reused across arms, so the arms measure retrieval and not embedding.

### 4.2 Arms

1. **Monolith:** service, one Turso database. This is the baseline.
2. **Service fan-out over Turso:** shard counts of 29 (the current topic shards), plus re-partitions into 8, 16 and 64 shards by size (the same chunks, split evenly by bytes).
3. **Worker fan-out over Turso:** the same shard counts, using read-only tokens in a benchmark-only Worker. This arm runs only with a cost cap and approved credentials (Part C's rule for cloud tests), and never in production.
4. **Hot-shard DO:** the most-hit shard copied into a SQLite-backed DO, with the rest fanned out. This arm runs only if arm 2 wins.
5. **D1:** the same partitions in D1. D1 is SQLite without libSQL's vector index, so this arm must state its vector method (brute-force cosine in SQL, or Vectorize) as part of the arm's name. Arms using different methods are not comparable and are reported apart.

### 4.3 Measurements

For each arm and shard count, over 5 repetitions of the full query set, warm and cold reported separately:

- p50, p95 and p99 end-to-end latency at the caller;
- per-shard latency;
- recall@10 and nDCG@10 against `golden-311`;
- held-out recall@10;
- the error count.

### 4.4 Oracle and decision rule

**A configuration is eligible only if its recall@10 on `golden-311` is equal to or better than the monolith's, and its held-out recall@10 is no worse.**

- Among eligible configurations, the winner has the lowest p95. Ties go to fewer shards.
- The fan-out width curve is the p95 against shard count for the winning backend. Width stops increasing at the first point where p95 does not improve by more than the run-to-run spread.
- If no configuration beats the monolith, the monolith stays the default and §2's `--shards` disposition follows.

### 4.5 Output

A dated report under `doc/` with:

- the latency and recall table per arm and shard count;
- the corpus digest and the parameter vector;
- the chosen configuration.

The report is linked on #9092. It completes acceptance item 2.

## 5. Cache semantics (exact)

### 5.1 The corpus watermark

- **What it is:** a monotonic integer, `corpus_watermark`, that increases by one each time a promote lands new or changed chunks in any shard the serving path reads.
- **Who publishes it:** the promote step (staging tier promote gate, §E/#9097). This design defines it; §E's sweep is its only writer.
- **Where it lives:** in a `corpus_watermark` row that the service reads at start and on every refresh of its shard set. The service pushes it to the Worker on each response, as `versions.corpus_watermark` (the §G envelope field). The Worker keeps the highest value it has seen in a single coordinating DO.
- **Monotonicity:** a lower value than the stored one is ignored and logged.

The D1 hot cache's tenant watermark (#9134) is the same value, read per tenant. It is not a second counter.

### 5.2 Rules

Each cached entry records the watermark at fill.

1. An entry whose watermark equals the current watermark is **fresh** and serves.
2. An entry whose watermark is older is **stale**. It may still serve while `now − watermark_advanced_at ≤ staleness_window`, with `stale: true` in the response. After the window it does not serve: the request runs and refreshes the entry.
3. **Default `staleness_window`: 10 minutes.** This is proto §K's "bounded in minutes". It is a configuration value, recorded in each answer's `versions`. §4's run measures the promote cadence, so the value can be tuned from evidence by amendment.
4. If the watermark is unknown (the coordinating DO is empty or unreachable), the entry is treated as stale beyond the window. The cache **fails closed**, so the request runs uncached. This matches #10154's fail-closed rule for policy epochs, which #9083 supplies. Both checks must pass for an entry to serve.

### 5.3 Flags at every surface

There are two flags. The names are the contract fields, so every surface spells them the same way.

| Field (contract) | CLI          | Service protocol | Worker (`POST /v1/search` body and MCP tool argument) | Behaviour                                                                                                                                                                              |
| ---------------- | ------------ | ---------------- | ----------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `realtime`       | `--realtime` | `realtime: true` | `realtime: true`                                      | **New**, additive field in `SearchParametersV1`. Serve only a fresh entry. A stale entry is not served even inside the window: the request runs and refreshes the entry.               |
| `no_cache`       | `--no-cache` | `no_cache: true` | `no_cache: true`                                      | **Exists in the CLI and service, missing in the Worker.** Do not read any cache. The request runs, and the result refreshes the entry (the service's current refresh semantics, kept). |

- Both flags are part of the cache key's exclusions: they change _whether_ the cache is used, never _what_ a correct answer is. So they never fragment the key space.
- A caller that wants no cache write at all uses no flag. Writes are harmless under §5.2, and the archive (§G) records the answer regardless.

### 5.4 Bounding the Worker cache

The indefinite DO cache is replaced by #10166's bounded cache, with the §5.2 rules as its freshness test. The purge route stays as an operator tool. "Retained indefinitely" no longer applies: the proto design's "cache until the corpus changes" supersedes it. The answers themselves are kept by §G's archive, not by the cache.

## 6. Second embedder and mixed embedders

1. **Mixed corpus first.** Every stored vector already records its model through the shard manifest's `embedding_model` (#7647). The query path embeds the query **once per model present** in the shards it reads, and fuses per-model branches by rank (RRF), never by raw score. Scores from different spaces are not comparable (Part C's rule, kept).
2. **Evaluate on recall.** #10157's matrix narrows the candidates on cost and self-hostability. A candidate is then run through §4.4's oracle as a vector branch on the same snapshot.
3. **Adopt by addition.** A winning model is added for new and re-ingested items only. Old vectors stay in their space until the item is re-ingested for its own reasons. There is no flag-day re-embed.

The choice of model is Drew's when two candidates both pass the oracle, because cost and vendor are his call. The default is the cheaper self-hostable one.

## 7. Open questions (each with a default)

1. The staleness window value. **Default:** 10 minutes, tuned from §4's promote-cadence measurement. **Decider:** this workstream, by amendment.
2. Worker-side fan-out tokens. **Default:** no; the fan-out stays in the service. **Decider:** #9083.
3. Which second embedder, when two pass. **Default:** the cheaper self-hostable one. **Decider:** Drew.
4. Whether the 29 topic shards should be re-partitioned by size. **Default:** decided by §4.4. **Decider:** the oracle.

## 8. Implementation slices

Each slice is filed under #9092 and cross-linked, not duplicating #5773, #9133, #10154, #10166 or #6666.

1. **A1, advertised-flag audit:** hide `planner_enabled`, `spell_enabled`, `variant` and `query_class_hint` from `--help` and the docs; add the "advertised implies accepted" test (§2).
2. **A2, `realtime` field:** add the field to `SearchParametersV1` (additive) and honour it in the CLI and service (§5.3).
3. **A3, Worker cache flags:** `no_cache` and `realtime` on `POST /v1/search` and the MCP tool, wired into the DO check-and-fill (§5.3).
4. **A4, corpus watermark publisher:** the promote step increments `corpus_watermark`; the service reads it and returns it in `versions`; the Worker keeps the highest value in one coordinating DO (§5.1). This unblocks #10154 and #10166.
5. **A5, staleness rule in the DO cache:** fresh, stale-within-window and fail-closed (§5.2), with a model test (event loss, an unknown watermark, a window edge).
6. **A6, benchmark run, arms 1, 2 and 5:** run §4's protocol and publish the report. This completes acceptance item 2. It depends on #9133's harness for workload specs.
7. **A7, benchmark arms 3 and 4:** Worker fan-out and hot-shard DO, only with a cost cap and approved credentials.
8. **A8, mixed-model query path:** embed once per model present and fuse per model by rank (§6.1), behind a test corpus with two spaces.

## 9. Verification

- §2: the flag audit test fails on any advertised flag that `validate` rejects.
- §5: a model test over event sequences (advance, lost event, unknown watermark, window edge, both flags) gives the exact serve or run decision for each step.
- §4: the report names its corpus digest and parameter vector, and its tables recompute from the raw samples it ships.
- Remote CI only (house rule).

## 2026-12-02T23:12:00Z correction: `no_cache` is in the service's cache key

§5.3 says both flags are excluded from the cache key, and #18628 says `realtime` is excluded "as `no_cache` is". That was wrong about the service. `SearchParametersV1::canonical_key_material` (`atlas-proto/src/lib.rs`) renders `no_cache`, and the proto tests require it ("no_cache must be in the key"). That follows #5668 §3.2: every field that could change the response is key material. So a `no_cache` request in the service refreshes the entry for its own key, not the plain request's entry.

What this changes:

- **§5.3's "never fragments the key space" holds for the Worker only. The service keeps `no_cache` in its key.** Changing that would reverse a #5668 decision, which this design does not do. The §5.3 claim that `no_cache` "refreshes the entry" holds for the Worker (A3), where the flag is new and is excluded from the Durable Object key.
- **`realtime` is excluded from the key.** It will be the one exception to "every field is key material", because it never changes a correct answer. A2 adds the field, leaves it out of `canonical_key_material`, and says so in that function's comment.
- **In the service, `realtime` is the default behaviour.** Result-cache entries are bound to the current snapshot id, so an entry for an older corpus is never read. A2 adds the field, the CLI flag and the service field, and a test that a `realtime` request after a snapshot change runs rather than serves. The staleness window, and so the difference `realtime` makes, lives in the Worker (A3, A4).
