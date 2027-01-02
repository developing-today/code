# Atlas tagging-loop scheduling lane (#37138)

Standing order: 8 lanes constantly enriching Atlas, $0/free routes,
no GCP/Gemini. This lane wires the hosted schedule for topic/tag
stamps. Programme: #37138.

## What landed

- `scripts/atlas/enrichment/tagging.py` — batch-first tagging loop
  over `atlas-core-internal-content` chunks. Commands: `census`,
  `submit`, `retrieve`, `run` (retrieve pending → submit capped
  batch → retrieve → spot-check), `spot-check`.
- `.github/workflows/atlas-tagging.yml` — hosted schedule
  `27 */6 * * *` + dispatch, census before/after, counts only.
- Secrets-door OIDC grant for `atlas-tagging.yml`
  (`turso.atlas-core-internal-content-token`,
  `cloudflare.api-token-web-search`, `cloudflare.ai-router-token-enrichment`
  when vaulted) + fleet schedule registry row, same PR.

## Design decisions (measured 2027-01-02)

- **Sensitivity:** only `shareable`/`personal` chunks ever go
  hosted; `local-only`/`secret-bearing`/`sensitive`/unknown are
  refused in SQL and re-checked in Python, including on retrieve.
  The secret store is never opened.
- **Batch submit/retrieve, cross-session:** `submit` persists a
  manifest (`enrichment_batches`/`enrichment_batch_items`, hashes +
  sensitivity only, never text) before any provider call. With an
  AI-router token it posts `/batch/submit` (ai:batch; /decision
  pooling behind it, Gemini disabled in that pool) and records the
  router job id; `retrieve` in a later session fetches
  `/batch/<id>/retrieve` (verified end-to-end on synthetic probes
  2027-01-02 with `cloudflare.ai-router-token-enrichment`: submit →
  retrieve → workers-ai/clef-flash stamps; retrieve retries a
  truncated body against the stored job). Without a router token,
  the direct transport computes Workers AI Clef-flash via the
  `cf` CLI at retrieve time. Either way a crashed/timed-out run's batch is
  drained by the next run; pending items anti-join leasing.
- **Idempotency:** stamps keyed by (content_hash, task, task_version,
  schema_hash); schema_hash covers prompt version (`tagging-v1`) +
  questions + intended model (`@cf/cloudflare/clef-flash`), so a
  prompt/model change re-tags under a new stamp. Actual
  provider/model are recorded per stamp.
- **Caps:** `--max-jobs`, `--max-neurons-per-run` (reserved before
  leasing with a safety factor), `--max-usd-per-run 0` (free
  allocation only; list estimate still reported),
  `--max-pending-batches` backpressure. Hosted run: 200 jobs /
  1,000 neurons / $0 every 6 h.
- **Question shape:** each 41-choice tag question costs ~670 input
  tokens of Clef schema overhead, dwarfing average chunk text
  (~150 tokens). Two tag questions (primary + secondary-or-none,
  empty criteria descriptions) with the topic derived from the
  primary tag via the shared taxonomy mapping measured cheaper and
  more accurate than a separate topic question (probe: topic
  question answered work-engineering for a rust/CI chunk; derived
  topic = fleet-repos). Text capped at 3,000 chars.

## Bounded real batch (2027-01-02, direct transport, $0)

Submit in one process, retrieve in later processes (the retrieve
was interrupted mid-batch by a service restart at 31 applied /
68 pending and resumed cleanly — cross-session recovery observed,
not just designed):

- scanned 540,699 chunks; eligible 533,758 (`personal`);
  refused-sensitive 6,941 (`local-only`, never sent);
- submitted 100, tagged 98, failed 2 (re-lease up to 3 attempts);
- remaining eligible 533,660; pending batches/items 0;
- input tokens 228,297 (avg 2,330/chunk) ≈ 789 neurons at
  3,455/1M — inside the 10,000/day free allocation, $0 billed;
  list-price equivalent $0.0087 at $0.038/1M. Reserved estimate
  was 896 neurons (cap bound before billing, as designed).
- An earlier 60-item probe batch under a superseded question shape
  tagged 18 before parallel `cf` temp files exhausted the sandbox
  tmpfs (ENOSPC); direct transport now passes the body inline.
  Those 18 stamps sit under the old schema hash and re-tag under
  the current one.

## Quality spot-check

Sample of 50 stamps: 100% valid topic/tag vocabulary, avg 1.12
tags/chunk, 0 empty, 36% low topic confidence (<0.20; mean primary
probability 0.303). Manual read of 6 sampled stamps against chunk
heads: roughly half clearly defensible, the rest plausible-but-wrong
on fragmentary chunks (e.g. shopping for model-pricing text).
Clef-flash chunk tagging is a weak-but-cheap signal: confidence is
stamped on every record and downstream consumers should threshold
it. Every hosted run prints a counts-only spot-check sample so
quality drift is visible in the schedule log.

## Remaining / honest limits

- At ~800 neurons per 100 chunks and a 1,000-neuron/run cap every
  6 h, the hosted loop tags ~500 chunks/day against 533,660
  remaining — full backfill is years at free-allocation pace alone.
  The lever is the AI-router pool's other free legs (OpenCode Zen,
  Groq): the hosted workflow already fetches
  `cloudflare.ai-router-token-enrichment` and uses router transport
  when present, so pool widening is a router-side change, not a
  tagging-loop change. Raising caps beyond free
  Neurons is a spend decision, not taken here.
- Router batch results expire after 7 days; retrieve marks expired
  manifests failed so chunks re-lease instead of pending forever.
- Chunk-level stamps only; session-level tagging remains the
  deterministic lane's surface (`atlas_tag_enrich.py`, 109,402
  sessions stamped 2027-01-02).
