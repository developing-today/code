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

## Tests

```sh
python3 -m pytest -q        # or: PYTHONPATH=src python3 -m unittest discover -s tests
```
