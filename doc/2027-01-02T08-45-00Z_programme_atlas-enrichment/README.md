# Atlas constant ingestion + after-the-fact enrichment programme (#37138)

Drew order 2027-01-02 02:45 CST: batch Atlas enrichment in general,
use his credits, constantly run enrichment after the fact, ensure all
new data is constantly loaded into Atlas. Drew is on Google AI Ultra
($200/mo) = $100/mo GCP credits.

## Verified starting state (2027-01-02 audit)

- Hosted corpus static at 2026-12-29 (531,522 chunks reconciled
  2026-12-28; last proven delta 2026-12-27). Laptop cycle gated off
  after monolith retirement; shards-native replacement #35226 open.
- No hosted ingestion schedule exists. December adapter legs
  (GitHub objects/comments, queue, PM, ID, Slack, CI) are library
  code with no scheduled promotion into hosted shards. Only the
  separate ask-ledger AI Search corpus loads on a schedule.
- Canon is laptop `~/atlas/`; cycle scripts are laptop-only
  (migration #5670 open). Session-store freshness needs #35226 or a
  laptop-to-hosted delta upload; hosted legs cannot fix that alone.
- Missing cross-cutting piece for hosted legs: a hosted
  shard-landing writer (chunks + vectors + manifest + content /
  keyword rows appended to a Turso shard, idempotent by
  content_hash anti-join).

## Slice 1 landed with this record

Hosted enrichment loop, no Google sign-in needed:

- `.github/workflows/atlas-enrichment.yml` — every 6 h + dispatch,
  Actions OIDC Secrets Door grant (`turso.atlas-rw-token`,
  `cloudflare.api-token-ai-inference`), counts-only output.
- `scripts/atlas/enrichment/enrich.py` — census + bounded batch;
  only `shareable`/`personal` chunks ever go to Workers AI
  Clef-flash; `local-only`/`secret-bearing`/unknown never hosted;
  records stamped (task, version, schema hash, model) and written
  back into the same shard; ledger per attempt; hard caps
  (8,000 neurons/run, $0 overage) stop cleanly and resume next run.
- Schedule registry row added same pass.

## Next slices

1. Hosted shard-landing writer; GitHub estate leg first
   (issues/PRs/comments), then repo docs, queue/PM, CI history.
2. Shards-native session cycle (#35226) for OpenCode/Codex freshness.
3. Enrichment widening: all shards, local dedup clusters, embed
   verify, pilot agreement vs session_labels before full backfill.
4. GCP credits once Drew claims them (AI Studio / Developer
   Program; $5 Gemini prepay deposit is Drew's decision): Vertex
   Ranking pilot + Gemini batch enrichment under spend cap =
   credit (+deposit if approved), auto-reload off, no PAYG top-ups.
