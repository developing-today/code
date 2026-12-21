# PM-stack shared schema — per-service migration plan (slice 2)

Tracks [#1744](https://github.com/developing-today/code/issues/1744),
acceptance checkbox 2. Planning only: no store or service is migrated
here. Slice 1 ([inventory + schema map](SHARED-SCHEMA-MAP.md), PR #4692)
is the evidence base — every "current store" below is its row, and this
plan moves those rows, in order, without re-litigating the one-database /
namespaced-table decision or the #3142 storage choice.

## Constraints the plan inherits

- **#3142 (open) supersedes #1744's one-local-libSQL default** for new
  state: start new PM state in Supabase `muse-dev2`; keep Kaneo, Grist,
  and Pad databases separate unless a supported shared-database mode is
  proven. Moves below therefore land shared entities in Supabase
  (`muse-dev2`) table groups, not in a new local libSQL file, except
  where the service already runs on libSQL (projector).
- **Each product layer owns its source of truth; the projector is glue,
  not a source of truth** (see map's "How to read the map"). Migration
  moves the _storage location_, never the ownership.
- **Every move is independently shippable and reversible**: each move
  ships behind a read-fallback (dual-read or export-replay) and names its
  rollback before it lands. No flag-day cutovers.

## Preconditions (not moves — must land before Move 1)

- **P0 — `pmp_links` backup legs (complete, PR #5315).** The dashboard
  archive now stages and verifies the `pmp_links`-only SQL export on the
  local, R2, and Drive legs; see the map's "Registry backup legs" section.
  This remains a hard prerequisite for any move touching the link
  registry, but it is no longer outstanding work.
- **P1 — Target schema vetted (partial, this slice).** The first action
  group now has a column contract and reversible, locally tested DDL for
  `public.agg_actions` and action outcomes in `public.shared_events`
  ([contract](shared-schema/README.md)). This specifies the target but
  does not apply it to `muse-dev2`. The roadmap-annotations group now
  has its contract too (`migrations/20261129_0001_roadmap_annotations`:
  `agg_roadmap_annotations` + `agg_roadmap_annotation_aliases`, same
  pattern), and the views group followed the same way
  (`migrations/20261129_0002_agg_views`: `agg_views`), and the alerts
  group followed the same way (`migrations/20261129_0003_agg_alerts`:
  `agg_alerts_incidents` + `agg_alerts_incident_events` +
  `agg_alerts_notification_sends`; the push-subscription registry stays
  out of the shared schema — it holds Web Push key material). The
  projector's shared side followed the same way
  (`migrations/20261129_0004_shared_items_links`: `shared_items` +
  `shared_links`), and that slice records the projector `pmp_*`
  location decision: shared entity tables land in the shared PM
  database alongside `shared_comments` / `shared_events`, while the
  projector's operational `pmp_*` tables stay in the projector's own
  libSQL database (Move 2 step 4) with no shared contract. The quota
  cache followed the same way (`migrations/20261129_0005_agg_quota_current`:
  `agg_quota_current_entries` + `agg_quota_current_windows`, Move 1
  step 3's first refreshable cache), and the coverage snapshot
  followed (`migrations/20261129_0006_agg_coverage`:
  `agg_coverage_reports` + `agg_coverage_repos`), the fleet
  feed followed the same way (`migrations/20261129_0007_agg_feed`:
  `agg_feed_snapshots`, Move 1 step 3's third refreshable cache —
  one row per published snapshot under its (generated_at, hash)
  identity, the document carried whole as the collector writes
  it), and the identity registry followed the same way
  (`migrations/20261129_0008_agg_identity_registry`:
  `agg_identity_sessions`, Move 1 step 2's durable store — one row
  per SessionRecord under its (source, id) identity). Every
  `agg_*` group in the map now carries a vetted P1 contract.

## Moves (ordered)

### Move 1 — Aggregator JSON stores → `agg_*` + shared entities

First because the aggregator's stores are the largest rebuildability
spread (map: comments/actions/annotations/views non-rebuildable;
feed/quota/heartbeat caches refreshable) and every other service reads
aggregator output. Per store, in this order inside the move:

1. Append-only / audit stores (`actions.json` → `agg_` actions +
   `shared_events` outcomes; the #6103 contract is the first schema-only
   prerequisite, not a data move or writer cutover. `usage-snapshot-outbox.jsonl`
   is drained then moved to `shared_events`/`agg_` ingestion).
2. User-authored durable stores (`comments.json` → `shared_comments`;
   `roadmap-annotations.json` → `agg_`; `views.json` → `agg_`;
   `alerts.*` incl. `incident_events` → `agg_` + `shared_events`).
3. Refreshable caches last (`fleet-feed.json`, `quota-current.json`,
   heartbeats, snapshots, `aa-last-good.json`), each cut over by
   pointing the writer at the table and keeping the file as a
   last-known-good fallback until the move is declared stable.

Rollback per store: writer points back at the file; files are retained
until the move's stability window closes. Reversibility is per store,
so Move 1 itself ships as a sequence of small PRs.

For saved views (`views.json` → `agg_views`, issue #1744 slice 2),
`PM_AGG_STORE_BACKEND=file` remains the default and rollback target. Before
flipping a deployment to `turso`, pause the aggregator, run
`bun run scripts/backfill-views-to-turso.ts --views PATH` as a dry-run, then
apply only after reviewing the validated source; require its fresh readback
to verify every imported row. The runtime then reads and mutates only
`agg_views`, with no file dual-write or outage fallback. Before rollback,
export the current remote rows and restore `views.json` while the aggregator
is paused with `bun run scripts/export-views-from-turso.ts --output PATH`
for the default dry-run, then
`bun run scripts/export-views-from-turso.ts --output PATH --apply --replace`
to write and verify the current rows, then switch to `file`. The pre-cutover
file is stale after remote mutations and is not a rollback copy.

For the alerts ledger (`alerts.*` → `agg_alerts_*`, issue #1744 slice 3),
`PM_AGG_ALERTS_BACKEND=legacy` keeps the current source selected and
`shared` selects the three `public.agg_alerts_*` tables. This selector is
independent of `PM_AGG_STORE_BACKEND`: an earlier saved-view or comments
cutover must not switch an alert ledger before its own copy is verified.
The push-subscription registry and its key material remain separate.

Cutover: pause the aggregator, export the legacy incidents/events/sends to a
mode-0600 envelope with `bun scripts/export-alerts-from-legacy.ts --output
PATH --apply`, run `backfill-alerts-to-turso.ts --alerts PATH` as a dry-run,
then apply only after reviewing the report. Require its fresh readback to
verify every row before setting `PM_AGG_ALERTS_BACKEND=shared`. This slice
ships the path and tools; it does not copy data or switch production.

Rollback after shared writes: pause the aggregator, export `agg_alerts_*`
with `bun scripts/export-alerts-from-turso.ts --output PATH --apply`, then
run `backfill-alerts-from-turso.ts --alerts PATH` as a dry-run. After
confirming the export is the rollback source, apply with `--apply --replace`
to clear legacy child tables before incidents, reimport all rows, and verify
a fresh readback. Select `legacy` only after the restore reports verified.
If restore fails, keep `shared` selected and retry from the retained export.

For the actions slice, `actions.json` and `events.json` remain the read
fallback and source of truth until a separate Move 1 execution slice
verifies DB reads. If the DB path is unavailable or parity fails, keep
serving the files and route writers back there. Before a later down
migration, export/replay any canonical DB rows needed by the file store;
the #6103 down migration refuses to drop non-empty tables. This slice
does not itself copy rows, switch readers/writers, or check #1744
acceptance criterion 3.

### Move 2 — Projector DB → shared groups, `pmp_links` as canonical `shared_links` source

Second because the projector is disposable _except_ `pmp_links`, and
Move 1 must be stable first (aggregator reads projector views for link
joins). Steps:

1. P0 (backup legs) verified present — hard gate, no exception.
2. `pmp_items` / `pmp_comments` projections dual-write to
   `shared_items` / `shared_comments`; views `pmp_v_links_items` /
   `pmp_v_subject_activity` recreated over the shared tables.
3. `pmp_links` promoted to the canonical `shared_links` source with the
   same `(subject, ref, relation)` contract; projector keeps a
   `pmp_`-namespaced read replica while consumers cut over.
4. Operational tables (`pmp_deliveries`, `pmp_delivery_errors`,
   `pmp_sync_state`, `pmp_push_events`) stay `pmp_`-namespaced;
   `pmp_push_events` maps to `shared_events` only if cross-service
   retention is wanted (deferred design choice, recorded in the map).

Rollback: `DATABASE_URL` points back at the file DB; dual-write order
means the file is never behind.

### Moves 3+ — Native service stores (each its own slice, #3142-gated)

Kaneo (Postgres), Grist (document volume), Pad (SQLite), ready-for-agent
(SQLite) keep their native databases and restore paths unless a
supported shared-database mode is proven (#3142). Each service gets its
own migration slice that projects cross-service records to
`shared_items` / `shared_events` while the native store remains source
of truth. No slice in this family starts before Moves 1–2 are declared
stable. Ready-for-agent additionally needs a schema audit first (map:
DB filename/schema/restore path not evidenced in checked-in code).

## Coordination with sibling issues

- #1738 (roadmap file integration) and #1739 (event log) design against
  the target groups named here, not against per-service files.
- #1288 (Grist live-apply) and #1734 (change-lag surfacing) consume the
  post-Move-1 subscription/polling behavior; Move 1's per-store PRs
  note which consumer each store unblocks.

## Follow-up slices (criterion 3 and beyond)

- **Backup-leg slice** (P0): `pmp_links` export on all three archive
  legs, verified.
- **Move-1 execution slices**: one per store group above. The roadmap-
  annotations runtime adapter now follows `PM_AGG_STORE_BACKEND` and
  uses `agg_roadmap_annotations` plus `agg_roadmap_annotation_aliases`
  in Turso mode. The explicit dry-run-first importer remains the copy
  step; this code path does not claim a live copy, deployment, or stable
  Move-1 window.
- **Rollback for a Turso-backed store**: `file` remains an explicit
  backend, not an automatic fallback. After remote writes, restore a
  verified remote snapshot into the configured file before selecting
  `file`; otherwise the retained pre-cutover JSON can be stale. Never
  dual-write just to keep a rollback file current.
- **Move-2 execution slice**: gated on P0 + Move-1 stability.
- **Moves-3+ slices**: one per native service, #3142-gated.
- **Criterion-3 slice**: after all moves, verify no private
  items/links/comments copies, one backup target, cross-service
  visibility without restarts — then check criterion 3.

## Verification for this slice

- [x] Map's projector.db / `pmp_` inventory re-verified against
      `projector/schema.sql`, `projector/src/store.ts`, and
      `projector/README.md` at this branch's base (tables, views,
      `file:data/projector.db` default, backup-gap statement all current;
      line citations drifted by a few lines, substance unchanged — map left
      untouched to keep this slice planning-only).
- [ ] Plan-doc lint/links check per repo tooling + CI on the slice PR.
