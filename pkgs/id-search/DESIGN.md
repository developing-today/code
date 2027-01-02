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
