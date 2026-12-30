# Public graph activity in Launchpad and Explorer

## Activity and recent apps

Open [Activity](https://id-launchpad.developing-today.workers.dev/try/store/#activity)
in Launchpad, Everyday or Connections. Filter by forum, chat, link discussions,
collections or a room. Pick a room chip to narrow the feed. On Launchpad, a
subject chip finds posts about that object or address. **My public activity**
requires a signed-in publisher and shows only public events. Open a card to
read the actual thread or inspect a collection. A link such as
[the checkers room](https://id-launchpad.developing-today.workers.dev/try/store/#activity/room/checkers)
opens a room history. Private groups and unposted work never enter this feed.

Expand **Recent apps** to opt in on this browser profile. The host keeps the
last 12 distinct eligible bundled app paths and timestamps on this origin.
It discards room names, saved state, deep links and extra parameters.
Clear removes entries. Turning recording off removes entries and disables it.
Explicit peer or private destinations disable the public fallback.

Clients can discover filters at `/.well-known/id-graph` (which advertises
`feeds: ["recent", "forum", "chat", "links", "connections", "room", "target"]`
and `feedPage: { max: 50, cursors: ["before", "after"], signedIn: ["mine"] }`). Use
`GET /try/graph/api?feed=recent&limit=10` (default `limit` is 10, max 50). The
response contains `items` and `next`. Use a non-null `next` with `before` for
older events or keep using `after` for an ascending poll. Both bounds are
exclusive; never send both. When `GRAPH_SHARDS` is configured, cross-shard
feeds (`recent`, `target`, `mine`) paginate with an opaque `cursor` parameter
(`gs1.<base64url>`, at most 2,048 characters, encoding `{ v: 1, dir, watermarks }`)
which cannot be combined with `before` or `after`. A sparse query may produce
an empty page with a continuation. Each `GRAPH_HISTORY` request visits at most
four database windows. For an app room, use `feed=room&room=checkers`.
Launchpad also accepts `feed=target&target=id%3Aapp%2Fcheckers` and
authenticated `feed=mine` (HTTP 401 when signed out). Explorer forwards only
validated, anonymous feed filters, never an Access identity, account selector,
cookie, target URL or destination override.

### My activity on a specific object

On Launchpad, sign in and request
`GET /try/graph/api?feed=mine&target=id%3Aapp%2Fcheckers&limit=25`.
Omit the target for all your public activity. The authenticated session
chooses the publisher. The filter uses the same normalized target as a
discussion. It matches the recorded public event, including replies that
inherited its target. An incidental reference or quote alone does not match.
The server never fetches the supplied address. Account identifiers and
tenant selectors are rejected. Explorer does not forward this filter.

Keep using the same target and direction until `next` is null, even when
a page has no items. In each public database window this query considers
up to 256 of your events plus one lookahead key. It may return a scan
boundary instead of the last displayed event. Reuse `next` exactly.
Up to four windows are visited, and only matched cards are hydrated.
The standard limit of 50 applies. Authenticated reads receive no CORS grant.

This route requires the existing event_actor index and the normal public
graph schema, including any configured mirrors. It performs no migration
or index rebuild. Missing prerequisites return a storage error. No
additional bindings or storage grants are required.

## Large public histories

Before switching a large existing primary to this version, schedule index
creation on that public database during a maintenance window. The Worker
also initializes missing indexes on first use. The incremental indexes are

```sql
CREATE INDEX IF NOT EXISTS event_actor ON events(actor,seq);
CREATE INDEX IF NOT EXISTS symmetric_outgoing ON objects(src,seq) WHERE src IS NOT NULL AND symmetric=1;
CREATE INDEX IF NOT EXISTS symmetric_incoming ON objects(dst,seq) WHERE dst IS NOT NULL AND symmetric=1;
```

The default is one writable GRAPH binding. To offload public history reads,
take a consistent **public GRAPH only** SQLite backup. Run the exporter on a
remote runner after installing the Worker dependencies. The output is
sensitive public history. Keep it under the same access and retention rules.

```sh
node history-snapshot.mjs GRAPH.sqlite 1 1000000 public-01.sql
node history-snapshot.mjs GRAPH.sqlite 1000001 2000000 public-02.sql
```

Each inclusive range must exist without gaps. Import each file into a
separate fresh D1 database. Verify the seal, row counts, endpoints and
sampled page equality with the backup before binding. Keep mirrors immutable.
The export includes previews and public metadata only. It omits source
bytes, unrelated objects, credentials and private state. Bind databases on
the **Launchpad** Worker, for example as `GRAPH_LOG_01` and `GRAPH_LOG_02`.
Set the optional `GRAPH_HISTORY` variable to a JSON **string** containing

```json
[
  { "binding": "GRAPH_LOG_01", "through": 1000000, "format": "preview-v1" },
  { "binding": "GRAPH_LOG_02", "through": 2000000, "format": "preview-v1" }
]
```

The first range begins at 1. Subsequent ranges begin immediately after the
previous cutoff. Up to 128 windows are accepted. Omit `format` only for
pre-indexed full GRAPH mirrors. The reader checks the primary high-water
mark, seal for compact exports and endpoint events before serving a mirror.
A missing binding or failed check returns an error. Removing the variable
routes all reads back to GRAPH. By default keep the primary intact and
append-only. `GRAPH_HISTORY` offloads feed reads; it does not partition live
writes or replace a backup. No mirrors are provisioned by default.

To partition live writes and reads across multiple D1 databases, configure the
optional `GRAPH_SHARDS` variable (JSON string or object with up to 128 shards;
bindings must be `GRAPH` or match `GRAPH_SHARD_[A-Z0-9_]{1,32}`, with per-shard
`state` in `"active"`, `"frozen"`, or `"sealed"`, optional `id` of 1–64 chars,
`epoch`, `preindexed`, and optional explicit `rooms` map falling back to
`fnv1a32(room) % shards.length`). Writes to a `"frozen"` or `"sealed"` shard
fail closed with HTTP 503 (`Graph shard is frozen for migration`), and an
`expectedEpoch` mismatch returns HTTP 409 (`Graph shard epoch mismatch`).
Single-room feeds (`room`, `forum`, `chat`, `links`, `connections`) without a
composite `cursor` route directly to the owning shard (continuing to use
`GRAPH_HISTORY` when routed to `GRAPH`), while cross-shard feeds merge pages
via `federatedFeed` using `gs1.` watermarks.

To give a sealed range back to the primary's 10 GB budget, write its anchor
and prune statements from the same backup:

```sh
node history-snapshot.mjs GRAPH.sqlite 1 1000000 public-01.sql \
  --emit-anchor-sql anchor-01.sql --prune-sealed
```

Apply `anchor-01.sql` to the primary only after `GRAPH_LOG_01` is bound and
verified, and only while its backup is kept. It records the range's boundary
events in `archived_windows`, so the reader still checks the mirror once the
rows are gone, then deletes the range's `events` and `post_context` rows. The
deletes run only while that exact anchor stands. Without `--prune-sealed` the
file records the anchor alone. A pruned event no longer blocks a later repeat
of the same room, ID and actor, and its posts are served only by the mirror,
so removing `GRAPH_HISTORY` after a prune drops that range from the feeds.

Run `node test/measure-feeds.mjs --rows 100000000 --shard-size 1000000` on
a remote Node 24 runner to reproduce the [SQL measurement](https://github.com/dezren39/fleet/actions/runs/49050139005).
It builds and releases 100 SQLite files sequentially using the Worker event
indexes, compact IDs and sparse previews. Eight query plans and ordered
pages are checked in each range. The 25-item warm queries including a
lookahead measured 0.120–0.175 ms p95 across filters and directions. The
test excludes network time, live D1, authentication, payloads and concurrent
load. Size windows against measured real records and deployment quotas.

## Implementation surface

- **`history-snapshot.mjs`**: Exports `anchorSql(db, first, last, { prune = false } = {})`, `snapshot(db, first, last, write)`, and `parseArgs(argv)`. The CLI enforces `Usage: node history-snapshot.mjs GRAPH.sqlite FIRST LAST OUTPUT.sql [--emit-anchor-sql ANCHOR.sql [--prune-sealed]]`, validates positive integer sequence bounds (`/^[1-9][0-9]*$/`, throwing `"Expected a positive, inclusive sequence range"` otherwise), rejects `--prune-sealed` without `--emit-anchor-sql` (`"--prune-sealed needs --emit-anchor-sql"`), throws `"Incomplete event range"` or `"Gap in event sequence"` if any event is missing, and unlinks `OUTPUT.sql` if export fails.
- **`test/measure-feeds.mjs`**: Accepts `--rows` (default `"100000"`, positive integer), `--shard-size` (default `"25000"`, positive integer), and `--shards` (default `"0"`, non-negative integer for explicit shard count), reporting `"Usage error: ..."` on invalid arguments.
