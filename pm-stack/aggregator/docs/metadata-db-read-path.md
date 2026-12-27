# PM Metadata database — read path

Issue #9074; design: `doc/2026-11-12T22-50-00Z_design_pm-board-hierarchy-genealogy/note.md`
§§13/15, schema doctrine: `doc/2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/note.md`.

## What the store is

A SQLite database whose `pm_metadata_items` / `pm_metadata_links`
tables (DDL: `PM_METADATA_STORE_DDL` in `src/metadata-store.ts`) hold,
for every ingested issue/PR:

- the **complete Metadata JSON** from the item's body block, verbatim
  (`metadata_json`), plus any unknown or wrong-typed fields preserved
  separately (`extras_json`);
- the item's exact artifact identity (`artifact_id`), repo, number,
  kind, source URL, and the Metadata **schema version** (`pm_meta`);
- extracted, indexed fields for filtering: direct parent
  (repo + number), session id, lane, host, queue id, and one derived
  row per link (target, relation, status).

Rows are **rebuildable projections of GitHub bodies**. GitHub remains
the system of record for the items; this DB is the system of record
for Metadata *queries* only.

## How consumers read it (the documented read path)

Open the database **read-only** and use the query surface in
`src/metadata-store.ts`:

- `queryPmMetadata(db, filter)` — list/filter by direct parent
  (repo + number together), session, lane, host, queue id, link
  status, and link relation. Filters combine with AND; results are
  ordered by (repo, item number, artifact id). This is the read path
  the collector uses for genealogy inputs and the dashboard can serve
  from.
- `getPmMetadata(db, artifactId)` — one row by exact artifact
  identity, with its extracted projection reconstructed.

Operator/CLI form, same surface:

```sh
bun run scripts/metadata-query.ts --db <path-to.sqlite> \
  [--parent owner/repo#123] [--session ID] [--lane NAME] \
  [--host NAME] [--queue ID] [--link-status STATUS] \
  [--link-relation RELATION] [--json]
```

## Divergence: body wins

`diffPmMetadata(db, record)` compares a freshly body-parsed record
against its stored row and reports every divergent aspect (content,
extras, each extracted field, links), or a `presence` divergence when
the row is missing. A divergence is a healing target, never silently
overwritten in the wrong direction: the heal is to rebuild the row
from the body via `upsertPmMetadata(db, record)`, after which the
diff returns null.

## Who writes rows

Only ingestion paths write, always by parsing a body block with
`parsePmMetadata` and upserting the result:

- the `fleet gh` create path (§13, issue #9073) inserts at create
  time;
- dual ingestion (§16, issue #9076) — webhook listener + interval
  sweeper — inserts/refreshes rows for items created outside fleet
  and heals divergences reported by `diffPmMetadata`.

Consumers never write rows directly.
