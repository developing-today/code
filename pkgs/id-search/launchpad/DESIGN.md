# Launchpad — design notes

Goal: type-ahead that feels instant offline, gets authoritative on pause/Enter,
and a notebook pipeline turning graph queries into Atlas-ingestible files.

## Architecture

```
 keypress ──► Web Worker: LocalIndex.search() ──► render (provenance=local)
 pause 400ms / Enter ──► ServerEscalator ──► GET /api/search ──► merge (server wins)
                                              └─► upsert hits into local index
 background: Service Worker precaches shell; catalog delta stale-while-revalidate,
             Background/Periodic Sync where granted, online/visibility fallback
 APK: same web/ core in Capacitor/TWA shell (see apk/README.md)
```

## Local background index

- **Where:** Web Worker owns the index (`web/index-worker.js`); main thread only
  renders top-N. Service worker (`web/sw.js`) owns caching/sync, never ranking.
  Fallback: main-thread index if Workers unavailable (old WebViews).
- **Structure:** inverted index token→postings + sorted term array (binary-search
  prefix ranges) + trigram index for typo tolerance (consulted only when prefix
  hits are thin, <20 — fuzzy over common terms is the expensive path).
  AND semantics across query tokens; exact term > prefix > fuzzy.
- **Persistence (prod):** IndexedDB stores docs + cursor; index rebuilt in worker
  on boot from IDB (or serialized postings for >100k docs). History stays
  on-device only, capped + decayed, never uploaded as part of catalog sync.
- **Sync:** `GET /api/catalog/delta?cursor=` with ETag; upserts/removes applied
  incrementally (`add`/`remove`), no full rebuild. Server hits also upserted,
  so a server answer makes the next keypress smarter.
- **Budget:** per-keypress synchronous in worker, target <16 ms. Measured on
  this throttled sandbox (synthetic, ~1/15 of docs matching each token):
  ~9 ms/query at 20k docs, ~70 ms at 50k — so 50k needs the next optimization
  before shipping: integer doc ids + typed-array postings, candidate cap by
  precomputed static score (popularity-ordered postings, early top-k exit),
  and/or sharding by source. Common-term queries are the worst case.

## Ranking (explainable, identical JS/Python)

Sources blended, not tabbed: `catalog 1.0 · history 1.6 · neighbors 0.9 ·
users 0.8 · leaderboards 0.7` (history wins ties: it's _your_ intent).
`score = (text + titlePrefixBoost .5 + .3·log-popularity + .4·recency(30d decay)

- .6·is-neighbour-of-seed + .4/√leaderboard-rank) × sourceWeight`.
Every result carries `parts{}` so UI/debug can show _why_. MMR-lite diversity:
  max 5 per source in first pass, then fill — one source can't flood page 1.
  Nearest-neighbours: seed ids = current context (open entity / recent history);
  prod source = graph adjacency or embedding ANN shipped as neighbour lists in
  the catalog delta. Tune weights offline against click logs; keep JS/Python
  parity via shared sample vectors in tests.

## Pause / Enter server query

Local answers every keypress; server fires only after 400 ms pause or Enter
(`ServerEscalator` in `search-core.js`): superseded requests aborted
(AbortController), stale responses dropped by sequence number, errors degrade
to local-only with a status note (never blank results). Merge: server wins per
id, score never lowered, provenance badge `local`/`server` shown. Server
endpoint contract: `GET /api/search?q=` → `{results:[doc+score]}`;
`GET /api/catalog/delta` → `{cursor, docs, removes?}` (stub: `python/launchpad/server.py`).

## APK

See `apk/README.md`: Capacitor (or TWA if purely hosted) wrapping `web/`
unchanged; SQLite FTS5 replaces IndexedDB, WorkManager replaces Background
Sync, app shortcuts/deep links open Launchpad pre-focused. `search-core.js`
is the shared brain — no ranking fork.

## Notebooks → Atlas

`notebooks/graph_query_to_atlas.ipynb` (executed; headless runner included):
graph query → records `{id, title, official_desc, link_summary, details,
provenance{query,sha256}}` → `out/atlas/{atlas.jsonl, <id>.md, manifest.json}`.
Rules: official desc verbatim, never rewritten; link summary derived
deterministically (typed in/out counts, top neighbours by weight); output
byte-deterministic so Atlas diffs/skips by hash; generated prose, if ever
added, goes in a separate labelled field. Standing queries = parameterized
notebook copies run on schedule/CI after graph changes.

## Risks / next steps

- Privacy: history/users in a shared index — keep history local-only, users
  limited to public directory fields.
- Index size on low-end Android: cap catalog slice by popularity/region.
- Ranking quality needs real click data; weights here are priors, not truth.
- Auth: server query + delta carry the user's token; SW must not cache
  `/api/search` responses (already network-only in `sw.js`).
