# G7 measurements: real trace, answer and query-embed sizes, query volume and repeat rate

Slice G7 of the Atlas query-as-data design
(`doc/2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md`,
workstream G of #8983, issue #18613). This report replaces §4.4's
estimates with measurements; the design's growth table is amended
from these numbers in the same change, with the old estimates kept
for comparison.

Measured 2026-12-03 by lane 1811-B-R (xaltha) on the laptop
(amd-6), read-only, over the production trace sink.

## Method

- **Source:** every file in the laptop's trace sink,
  `~/.local/state/atlas-search/traces/atlas-traces-*.jsonl` —
  11 daily files, 2026-11-14 to 2026-11-29 (no files for
  2026-11-18..21 or 2026-11-28), **2,640 trace records** in
  total, 7,891,905 bytes on disk. Records are
  `atlas-query-trace/v1` in the shape current before the §2
  additions (G1) reached the running service: no `provenance`
  block, no `versions` envelope on these records.
- **Raw trace size:** the byte length of each record's JSONL
  line.
- **Served-answer size:** the §4.1 archived-answer shape
  reconstructed per record — the head (the record minus
  `results`) plus the served list (entries whose
  `stages.final.served` is set, as `{rank, chunk_id,
embed_content_hash, embedding_model, fused_score,
final_score}`) — serialised as compact JSON; the zstd figure
  is `zstd -q -c` per answer.
- **Query-embed size:** no query-embed store exists yet (G2,
  #18608, is in flight), so the `atlas-query-embed/v1` record
  (§3) was sized from its schema with the production model
  (`Snowflake/snowflake-arctic-embed-m-v2.0`, 768 dims f32 —
  the service's `vec_snowflake_m_v2_768_f32` table): 3,072 raw
  vector bytes, base64 in the record as §3 specifies.
- **Volume and repeat rate:** records per daily file;
  distinct `query_text_hash` values over all records.

## Numbers

### Sizes (bytes per record)

| Record                           |  Mean | Median |   p90 | Min |    Max |
| -------------------------------- | ----: | -----: | ----: | --: | -----: |
| Raw trace (JSONL line)           | 2,989 |  1,595 | 3,456 | 630 | 93,550 |
| Served answer (§4.1 shape, JSON) |   958 |    937 | 1,285 | 638 |  3,128 |
| Served answer, zstd              |   506 |    511 |   538 | 425 |    742 |
| Query embed (§3 record, JSON)    | 4,421 |      — |     — |   — |      — |
| Query embed, zstd                | 3,305 |      — |     — |   — |      — |

The query-embed zstd figure is for a random vector: base64 of
random f32 data compresses only by its alphabet redundancy, so
an embed costs ≈3.3 KB on disk, not the ≈0.75 KB class the
answer archive costs. The raw-trace max (93,550) is one record
with an unusually large pool; the median raw trace is 1.6 KB,
far under §4.4's 60–100 KB estimate, because real pools are
far smaller than the 200-entrant worst case the estimate
assumed.

### Volume and repeats

- **Queries per day** (days with a trace file): 457, 311, 158,
  176, 85, 465, 154, 5, 193, 242, 394 — **mean 240/day**,
  median 193/day, over the 11 active days in the window.
- **Distinct queries:** 29 distinct `query_text_hash` values in
  2,640 records — a **98.9% repeat rate**. The stream is
  dominated by a few repeated queries: the top hash accounts
  for 1,419 records (54%), the top three for 2,333 (88%). 691
  records (26%) carry no `query_embedding_model` (FTS-only or
  non-vector calls).
- Reading: at this shape the §4.4 "all distinct" upper bound
  for query embeds overstates the real cost by ~90×: embeds are
  written once per distinct (query, model), so a year at the
  measured volume and repeat rate costs ≈29 distinct embeds
  per 16 days, i.e. single-digit MB per year, not 110 MB+.

### Caveats

- The window is 11 active days of a young service; volume will
  grow as more surfaces search. The table in amended §4.4
  therefore keeps the three volume columns and re-derives them
  from the measured per-record sizes and the measured repeat
  rate, rather than asserting 240/day forever.
- Served-answer sizes will grow when the §2 additions
  (provenance, `versions`) reach the running service's records:
  the design's ≈2.5 KB head estimate is the allowance for that
  growth, and the amended table says so.
- Two trace lines in the sink did not parse as single JSON
  records and were excluded from the per-record sizes (they are
  counted in the on-disk total). They do not move any figure by
  more than a byte at these counts.

## What this settles

§4.4's storage conclusion stands, strengthened: keeping
archived answers forever is cheap (measured ≈0.5 KB each under
zstd, ≈7× under the estimate), and query embeds — the largest
new cost in the estimate — are two orders of magnitude cheaper
at the measured repeat rate. The raw trace layer remains the
expensive layer, as the design already held.
