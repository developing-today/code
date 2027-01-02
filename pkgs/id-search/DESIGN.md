# ID Search System — design (Drew 2027-01-02)

## Venues (default: all)

ID search (identity/apps/users), ID Atlas search (content), ID graph search
(associations), binary-local graph, additional graphs, peer graphs.
Launchpad web/APK defaults all venues; personalization: activity, history,
friends, leaderboards.

## Worker minimal classify + queue

On ingest/request, Worker does cheap deterministic classify only: datetime
parts (year/month/day/hour/minute/day-of-week, UTC + requestor-local),
type/kind, sensitivity guess. Heavy work auto-queues as held Colab/etc batch
(manual release gate preserved). Artifact store is content-addressed and
independent of queue: files never move because a job queued; queue holds
references (hash/pointer), artifacts immutable.

## Requestor context (attach all, primary by pref)

1. Launchpad profile tz/location (explicit)
2. Browser tz/locale (Intl)
3. IP geo: country/state/city/tz (Cloudflare cf properties)
   All attached with source tags; primary = highest available pref. Cached
   responses record subsequent requestor metadata (counts, regions, apps) for
   metrics/leaderboards without re-running search; privacy: aggregate, no raw IP
   stored.

## Graph + Atlas association

Graph DB queryable directly (neighbors, paths, typed edges). Every ID graph
search stored + embedded with results (trace sink, secret bucket rules).
Atlas holds most graph content as summarized files (notebooks: id + title +
official short description + link summary + details) so vector search sees
associations; graph venue remains authoritative for exact traversal.
Ubiquitous-term dampening: IDF-style — license attached everywhere is weak
unless query topic is license; player/activity context boosts that user/app.

## Local index (Launchpad)

Service worker background index across tabs: catalog + history + nearest
neighbors + users/leaderboards downloaded, instant per-keypress answers.
Pause (~300ms) or Enter -> server endpoint: Luna preprocess (graph+atlas),
venue fan-out, aggregate RRF, Luna rerank top-N. Minimize requests first
(one aggregated endpoint), split Workers only if CPU-bound measured.

## Binary

fleet/id binary searches own graph + additional + peers; `search <dir>`
indexes+embeds a directory on command.

## Stable stack (2027-01-02, #37553)

Results never reload or jump under the user. The client keeps a larger
background list with per-item provenance (which venue/signal pulled it
in); the visible window sits at the bottom of the viewport. A streaming
batch (e.g. Atlas arriving at result ~40-50) reranks upward without a
reload: seen items keep their slot (frozen) and are duplicated at their
new position (`duplicate_of`) so a promoted seen ID is findable either
place; unseen items animate up/down; the majority-visible anchor is
scroll-compensated (`anchor_offset_adjust`) so only downward scrolling is
needed; previously-seen items drop below the visible window but never
vanish. Client mirror: `launchpad/web/stable-stack.js`; same semantics in
`ux.StableStack` and the ai-router stream events.

## Cache + personalization layers (2027-01-02, #37553)

A query's global result is cached once and shared by everyone; the
personalization layer is distinct, applied on top, cached per user and
reused for that user — personal data never lives inside the global entry.
Activity is public by default (clicks, views, interactions, playtime,
scores, replays, searches, app opens); private activity still
personalizes its owner but is excluded from the shared global weights.
Global usage feeds aggregated weight/defaults that influence ranking
before the user's own layer. Pipeline: preprocess(global rules) +
preprocess(user additions) → global rerank (sees both) → personalized
rerank (final). Previous searches, their results, clicks and history add
slight decayed post-process boosts after the global rerank.

## Streaming search (2027-01-02, #37553)

Streaming is the default client path: SSE events `start`, `preprocess`,
`venue` (one per venue as it completes, with status/hits + that venue's
results), `global` (fused + global-usage weights + optional Luna global
rerank), `personal` (personal layer), `final` (full payload). A partial
venue failure is reported in-band in its `venue` event and never kills
the stream; `stream:false` keeps the JSON response compatible.

## Graph + embed integration (2027-01-02, #37553)
Node table is join point; embedding content-addressed (embed once per hash,
shared by identical content); edges cheap typed associations. Graph DB
standalone local (zero Atlas/network dependency, SQLite/libSQL rows),
peer queries via bounded envelope {qvec,seed_ids,clearance,budget,seen_ids}
merged RRF, clearance pre-filter every hop. Hybrid: vector seed -> graph
expand + graph seed -> embed rerank, RRF k=10, ubiquitous degree dampening.
Atlas optional adapter export/import. Cost: local scan/DiskANN, network
only peer fan-out bounded. Core: id_search/graph_embed.py.
