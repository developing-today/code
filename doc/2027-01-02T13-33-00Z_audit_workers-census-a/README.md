# Metric census A — Workers requests + CPU (2027-01-02)

Account: Cloudflare LLC (Workers Paid). Measured via GraphQL
`workersInvocationsAdaptive` (sum cpuTimeUs), token by name
`cloudflare.api-token-day-to-day`, ~13:33Z and ~13:57Z.
Coordination: round-2 = PR #37356 (d1-gateway/github-ci, open);
census B #37360, C #37359, D #37355 merged same hour — files avoided.

## Pace

- 24h: 1.662M req/day, 2.88M CPU-ms/day.
- Last hour 13:33Z: 70.3k req (1.69M/day pace), 176k CPU-ms
  (4.23M/day pace). 13:57Z: 1.58M/day req, 4.47M/day CPU-ms.
  CPU pace rising while requests flat: mix shift into d1-gateway.

## Requests ranked (1h / 24h share)

1. d1-gateway 54% / 58% — client polling; broker idle backoff
   (#37271) merged, broker deploy pending; scan-poll cache live
   11:49Z; round-2 #37356 adds more scan-poll caching. Remaining
   lever is client-side: batch/coalesce pipeline calls, longer
   idle backoff, push instead of poll. Do not cache claim picks.
2. nix-cache 24% / 20% (bursty: 13.2k/10min during CI
   substitution) — **activated this lane** (below).
3. id-launchpad 6% / 12% (bursts 2.5k/10min) — investigate
   burst source before touching; DO wall time is census D.
4. decision-events 4.8% / 0.7% — census D landed WS ping
   auto-response #37355; re-measure after deploy.
5. github-ci 4.1% / 3.7%, fleet-hosted 3.5% / 1.9% — round-2 /
   census C territory, deploys verified 13:51Z / 13:48Z.
6. Everything else <1% each; cron is not a driver (max 288/day).

## CPU ranked (1h share, cpu/req, p99)

1. d1-gateway 78–80%, 3.41–3.65ms/req, p99 121–153ms. New
   version (11:49Z) 3.43ms/req vs 1.59ms prior version — read
   cache trades D1 rows for Worker CPU (structuredClone +
   JSON.stringify of large cached results, e.g. whole-table
   agg_usage_snapshots until aggregator deploy lands). Fix
   order: deploy aggregator (#37273, kills that shape), then
   cap cached-result size / skip clone on produce path in
   read-cache.js (coordinate with #37356, same file).
2. github-ci 6.8%, 3.62ms/req, 8.9 subrequests/req — memoize
   schema DDL (#37356), batch mirror writes.
3. fleet-hosted 4.1%, 2.11ms/req — census C in-isolate cache.
4. id-launchpad 3.4%, 1.10ms/req.
5. drive-door 1.4% but 7.0ms/req, p99 98ms, 4.4 sub/req —
   highest cpu/req at volume; profile before changing.
6. nix-cache 1.0%, 0.55ms/req — cheap; requests are its metric.

## Applied this lane: nix-cache activation

Merged edge/negative caching (nix-cache#37/#38) was not live:
production still 2026-10-07 version, `nix-cache-production`
environment had no credentials. Done:

- Populated environment variable CLOUDFLARE_ACCOUNT_ID and
  secret CLOUDFLARE_API_TOKEN (value piped from vault by name
  `cloudflare.api-token-day-to-day`, never printed).
- Upload run 53305806665 failed guard: EXPECTED_HOST named old
  subdomain developing-today-llc-domains-0; live is
  developing-today. Fixed nix-cache#39 (merged).
- Upload 53306432939 failed guard: queue consumer API field is
  `script`, script matched `script_name`. Fixed nix-cache#40
  (merged).
- Upload 53306881018 success; activate 53307034649 success;
  deployment created 13:59Z; verified
  `Cache-Control: public, s-maxage=86400` on /nix-cache-info
  (custom domain + workers.dev).
- Zone cache rule for nix-cache.developing.today GET
  .narinfo//nar//nix-cache-info already existed (created
  13:41Z by another lane, override_origin, 200→86400s,
  404→60s) — now effective with cacheable origin headers.
  cf-cache-status not visible through the seat proxy; verify
  hit ratio from zone analytics (GraphQL returned 429 at
  14:02Z, stopped).

Expected: most of nix-cache 337k req/day + 208k CPU-ms/day
(24h) served at edge / Cache API instead of KV+D1+R2 origin
work; request-count saving depends on zone-cache hit ratio
for the custom-domain share (workers.dev share still invokes
the Worker, but hits its Cache API).

## Proposed, not applied (ranked savings/effort)

1. Deploy aggregator (#37273) + queue-broker backoff (#37271):
   removes agg whole-table poll through d1-gateway (CPU p99
   driver) and reprioritize-sync poll. Biggest CPU lever;
   deploy routes owned by those lanes.
2. d1-gateway read-cache: size-cap cached results, avoid
   structuredClone on produce/coalesced path. After #37356.
3. Client polling batching for d1-gateway callers (pipeline
   already batches statements; batch across pollers / raise
   idle intervals where freshness allows).
4. drive-door CPU profile (7ms/req, p99 98ms).
5. id-launchpad burst source identification (2.5k/10min).
6. HEAD in nix-cache zone cache rule + move substituter
   clients to custom domain so zone cache applies.
7. github-ci subrequest batching beyond #37356 (8.9/req).

No correctness/latency/security regressions introduced: only
deploy-guard text/field fixes + credential population +
activation of already-merged, already-reviewed caching.
