# id-search

Core ID search module (Python, stdlib only).

- `worker` — minimal worker; `classify()` extracts datetime parts
  (year/month/day/hour/minute/day-of-week) plus a type
  (`datetime|date|time|weekday|url|id|number|text|empty`).
- `queue` — Colab batch queue: items auto-queue, batches seal to **held**,
  and release is **manual only** (`release(id, manual=True)`).
- `artifacts` — content-addressed (sha256) artifact store, independent of
  the queue; identical content dedupes, artifacts survive queue clears.
- `requestor` — context attaches **all** sources (profile, browser, IP geo);
  primary tz/location by preference: profile > browser tz > IP geo
  (country/tz/state/city). Plus TTL-cached metadata and metrics/leaderboard
  counters (`RequestorCache`).
- `aggregate` — multi-venue aggregation over ID, Atlas, graph, and
  own/additional/peer graphs: dedupe by id, Reciprocal Rank Fusion, and
  ubiquitous-term dampening (a term in every hit, e.g. "license", counts
  ~nothing next to a discriminative topic/player term).
- `luna` — Luna preprocess/rerank hooks, **opt-in** (`enabled=True`);
  supplying a hook alone never runs it.
- `trace` — search trace emitted to a stored sink (JSONL and/or artifact)
  and an embedded sink (trace + query embedding inside the result payload).
- `dirsearch` — directory token search + embedding, with command helpers
  (`build_search_command` / `build_embed_command`) and a CLI:
  `python -m id_search.dirsearch search|embed <dir> ...`
- `search` — orchestrator tying venues, Luna, requestor, cache, and sinks.
- `ux` — `StableStack`: background result list + scroll-stable streaming
  merge. Seen items keep their slot (frozen), promoted seen items duplicate
  upward (`duplicate_of`), unseen items move with a FLIP animation plan,
  the majority-visible anchor is scroll-compensated, and results never
  reload or jump; provenance (venue/signal) is kept per item.
- `personalize` — global cache shared by everyone vs a distinct per-user
  personalization layer cached per user (never inside the global entry).
  Public-default activity feeds global weights; private activity only
  personalizes its owner. Pipeline: global preprocess + user additions →
  global rerank (sees both) → personalized rerank (final).
- `streaming` — SSE framing + `stream_search`: streaming is the default;
  stages (local → global → personal → final) arrive as they complete and
  a failing stage errors in-band without killing the stream.

## Tests

```sh
python3 -m pytest -q        # or: PYTHONPATH=src python3 -m unittest discover -s tests
```

- `docview` — Launchpad doc viewer model: permalinks `main/<sha>/` +
  dynamic `main/`, GitHub/diff hops, render/code markdown, dir-at-ref +
  README + book link, relative links in-Launchpad, external source links,
  vendored/roc app links, Atlas public filter (#37583).
- `licenses` — composable license expressions, scoped overrides/nuances,
  sidebar render (bullets AND, commas OR), findings from
  headers/readmes/license files.
- `classify_store` — content-addressed classification/summary store:
  dedup identical content, reuse/stale plan, no-lost-update merge,
  classifier outbox + validation pass, R2/Drive storage plan.
- Launchpad UI: `launchpad/web/docview.js` wired in `app.js`/`index.html`
  (`/doc/<repo>/<ref>/<path>` route, license sidebar).
