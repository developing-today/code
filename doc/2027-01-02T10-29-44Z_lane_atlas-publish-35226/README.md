# Atlas publish critical path, lane 1 (#35226 / #37138)

Audit (2027-01-02, live): #35226 open, corpus static at 2026-12-29
(531,522 chunks); hosted enrichment slice merged (#37143, 6-hourly);
no hosted ingestion schedule existed; the missing cross-cutting
piece was the hosted shard-landing writer.

## Landed in this slice

- `scripts/atlas/ingestion/publish.py` — the shard-landing writer.
  One chunk lands under one globally allocated id (atomic counter in
  the content store, seeded above every store's MAX(id)) into the
  scan shard (`atlas-core-internal-fleet-repos-03`: chunks +
  occurrences + manifest expected_chunks refreshed from live count),
  the content store (`atlas-core-internal-content`: sessions /
  messages / chunks / labels, so hits hydrate) and the keyword
  store (`atlas-core-internal-keyword`: same rows + chunks_fts, so
  the delta is keyword-searchable through the fan-out immediately).
  Idempotent by content_hash anti-join against the shard; per-source
  watermark in the shard advances only after a successful land;
  secret-like records skipped whole; sensitivity `personal`
  (private-repo estate). Column sets are introspected per store,
  never assumed.
- GitHub estate leg first: issues/PRs + issue comments of
  developing-today/code updated since the watermark (default
  2026-12-29, the freeze date), bounded 200 records/run,
  oldest-updated first so the watermark never jumps unlanded work.
- `.github/workflows/atlas-ingestion.yml` — hourly + dispatch;
  Turso token per run over Actions OIDC (new secrets-door grant,
  name `turso.atlas-rw-token` only); GitHub reads on the Actions
  token; counts-only output; schedule-registry row same pass.
- Tests (`test_publish.py`, named oracles): chunk partition,
  FTS5-searchable + hydratable + manifest-equals-live-count after
  land, second land zero, ids above prior max and never reused,
  secret-like skip, dry-run writes nothing.

## Spend

$0. Free routes only (Actions + Turso writes + GitHub REST). No
GCP/Gemini wiring or spend, per Drew's standing order for this lane.

## Known gaps / next

- Vectors: the mandated space is Snowflake
  `snowflake-arctic-embed-m-v2.0` 768-d; Workers AI does not carry
  that model and a foreign-model vector must not be mixed in, so
  chunks land `vec_pending` in `ingest_ledger` for the embed lane
  to backfill (writer already accepts supplied vectors and records
  `vec_done`). Keyword branch serves the delta until then.
- Session-store freshness (OpenCode/Codex canon on the laptop)
  still needs the shards-native session cycle proper (#35226
  remainder) or a laptop-to-hosted delta upload; hosted legs cannot
  fix that alone.
- Deletions/tombstones and further legs (repo docs, queue/PM, CI
  history) are follow-on slices on this writer.
