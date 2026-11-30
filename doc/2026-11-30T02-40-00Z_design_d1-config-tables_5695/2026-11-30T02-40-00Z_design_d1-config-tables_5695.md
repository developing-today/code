# Design — tiny config/KV tables from Supabase to D1 (#5695)

- **Issue:** [#5695](https://github.com/developing-today/code/issues/5695) — design: move tiny config/KV tables (sources registries, public.muse_notes) from Supabase to D1
- **Date:** 2026-11-30 (lane 2007-L, charlie ADVANCE programmes+author run)
- **Kind:** dated design record. This record is the design-issue deliverable for #5695; no data moves under it.
- **Sources:** §9 of `doc/2026-11-04T21-27-34Z_design_atlas_scaler_revision/` (PR #5667, addendum PR #5689); the #5695 issue body (table inventory and row counts from the 2026-11-04 placement audit); the §9.4 Q2 decision recorded on #5695 on 2026-11-30T01:31Z.

## 1. The gate, answered

§9.4 Q2 asked whether 54 KV/config rows justify D1 at all, versus folding the `sources` registries into the Turso staging tier with their domains. The answer recorded on #5695 (2026-11-30T01:31Z, under Drew's standing decision posture): **yes — proceed with the move to D1.** When the gate was written, D1 would have been a third data platform; it no longer is — fleet-queue, fleet-platform, fleet-conductor and notes-submissions all run on D1 today, so this move consolidates onto a platform the fleet already operates and retires Supabase surface. The row count was never the real cost; the platform count was, and it has already been paid.

## 2. What moves

From Supabase (`muse-dev2`) to one D1 database — 8 tables, 54 live rows at audit time (2026-11-04):

| Postgres original     | Rows | D1 table              |
| --------------------- | ---- | --------------------- |
| `ainventory.sources`  | 42   | `sources_ainventory`  |
| `automation.sources`  | 2    | `sources_automation`  |
| `engineering.sources` | 2    | `sources_engineering` |
| `finance.sources`     | 1    | `sources_finance`     |
| `home.sources`        | 1    | `sources_home`        |
| `research.sources`    | 1    | `sources_research`    |
| `ideas.sources`       | 3    | `sources_ideas`       |
| `public.muse_notes`   | 2    | `muse_notes`          |

D1 (SQLite) has no schemas, so the per-domain registry tables carry their domain in the table name (`sources_<domain>`), one table per Postgres original — the shape the #5695 sketch specifies ("one D1 database with per-domain registry tables + a notes table"). A single unified `sources` table with a `domain` column was considered and rejected for this move: it would merge seven independent registries whose columns are only known to be similar, not identical, and it would invent a cross-domain key space the originals do not have. Per-domain tables keep the copy a mechanical 1:1 mirror and keep each domain's flip independent.

**Database:** one new D1 database for fleet config, named `fleet-config`. It holds only these 8 tables; it is not a general-purpose store, and new tables join it only by the §9.1 placement rule (tiny, read-mostly, edge-shaped config/KV state).

## 3. The D1 shape

Columns mirror the Postgres originals 1:1 — same names, same primary key, same nullability — with types mapped by this table and no other:

| Postgres type                             | D1 (SQLite) type | Rule                                                                      |
| ----------------------------------------- | ---------------- | ------------------------------------------------------------------------- |
| `text`, `varchar`, `char`, `uuid`         | `TEXT`           | UUIDs stay canonical text form.                                           |
| `integer`, `smallint`, `bigint`, `serial` | `INTEGER`        |                                                                           |
| `double precision`, `real`, `numeric`     | `REAL`           | Config values only; no money semantics ride on these tables.              |
| `boolean`                                 | `INTEGER`        | 0 / 1, with a `CHECK (col IN (0,1))` on the column.                       |
| `timestamptz`, `timestamp`, `date`        | `TEXT`           | ISO-8601 UTC, the exact text the export produces; no silent reformatting. |
| `jsonb`, `json`                           | `TEXT`           | Canonical JSON text; consumers parse as before.                           |
| `bytea`                                   | `BLOB`           |                                                                           |

The load slice's first step is the column inventory (`information_schema.columns` for the 8 originals, recorded on the provisioning issue). **Any column whose Postgres type is not in this mapping table stops the move for an amendment to this record** — the mapping is the contract, and it is deliberately closed so a novel type is a design event, not an improvisation. Indexes on the originals are recreated where they serve the read path (primary key + any index the ingest run-start read uses); Postgres-only index types do not carry over.

No columns are added or dropped, with one exception: no exception. Provenance (which Postgres table a row came from) is fully carried by the D1 table name.

## 4. The one foreign key: `ideas.ideas` → `ideas.sources`

`ideas.sources` carries the set's only FK: an inbound foreign key from `ideas.ideas`. `ideas.ideas` is itself placed → Turso (§9.2, sheet-domain curated rows), so after both moves the referencing and referenced tables live in different stores and **no database can enforce the constraint**. The design:

- The FK is **not** recreated in D1 (D1 cannot reference a Turso table, and a same-database FK to a table that is leaving would be fiction).
- Referential integrity becomes an **application-level invariant**, owned by the ingest path that writes `ideas.ideas`: a write validates that its source reference resolves in `sources_ideas` (D1 read) before it lands.
- The invariant gets evidence, not just intent: the copy slice runs the reference check (every referencing value in `ideas.ideas` resolves to a copied `sources_ideas` row) and records the result; the dual-read slice re-runs it after the flip.
- If `ideas.ideas` and the registries ever co-locate again, the constraint is re-established as a database FK in that move's design — recorded here so the drop is a decision with a return path, not an oversight.

## 5. Read path

The `sources` rows are read by the ingest pipelines at run start (§9.2: "Moves only together with its domain's ingest pipeline" — the flips in follow-on 3 are per-domain for exactly this reason).

- **Primary path:** the ingest job reads its domain's registry over the **D1 HTTP API** at run start and caches it in-process for the run. 54 rows total make a full-table read per run trivially cheap; there is no per-row query pattern and no cache invalidation problem — config changes take effect on the next run, which matches how the registries are consumed today.
- **Worker binding path:** a Worker that fronts a registry read (if an edge consumer appears) binds the `fleet-config` database directly. No such consumer is known today; this path is specified so the first one does not invent a second read route.
- **Credentials by name only:** the D1 API token is a scoped Cloudflare token held in the fleet's secret stores under its existing name; it is never written into this record, the repo, or an issue.
- `muse_notes` has no evidenced code consumer (possibly ad-hoc/manual reads). Its flip is therefore a recorded note to the manual reader path in follow-on 3, not a code change, unless the consumer check there finds a reader.

## 6. Edit path

Config edits are rare and deliberate. In v1 they are made with `wrangler d1 execute` (or the Cloudflare dashboard) by Drew or an agent holding the D1 write credential, and **every edit is logged on the follow-on issue that owns the then-current phase** (timestamp, table, key, before/after). No admin UI, no write API, and no dual-write: during the rollback window, D1 is the only write side and the Postgres copies are read-only, so the edit log is the complete replay source if a rollback is needed. An edit path with more machinery is filed as its own issue if edit volume ever justifies it — 54 rows do not.

## 7. Cutover (executed by the follow-ons, specified here)

1. **Provision** (follow-on 1, [#17049](https://github.com/developing-today/code/issues/17049)): create `fleet-config`, land the §3 schema as migrations, verify by schema read-back against the column inventory.
2. **Copy + verify** (follow-on 2, [#17050](https://github.com/developing-today/code/issues/17050)): attended, in one sitting. Per table: re-count live rows on the Postgres side (drift from the audit counts is recorded, not absorbed), export, transform by the §3 mapping only, load, then verify — row counts equal, and a canonical checksum (rows ordered by primary key, canonical JSON, hash recorded on the issue) equal on both sides. Run the §4 reference check for `ideas`.
3. **Dual-read** (follow-on 3, [#17051](https://github.com/developing-today/code/issues/17051)): for one full ingest cycle per domain, the pipeline reads both stores and logs any diff. Zero unexplained diffs is the flip condition for that domain; domains flip independently.
4. **Flip:** the domain's read path switches to §5's D1 path. The Postgres copy goes read-only at flip.
5. **Rollback window:** 7 days from each domain's flip, Postgres copies intact and read-only.
6. **Retire:** at window end, after replaying any window edits per §6 (normally none — D1 was the only write side), the Postgres copies are dropped with the domain migrations, and the retirement is recorded on follow-on 3.

No step in this design moves data by itself: steps 2–6 are the follow-ons' work, each with its own acceptance evidence.

## 8. Rollback

- **Before a domain's flip:** nothing to roll back — readers still read Postgres; D1 is a verified copy nobody consumes.
- **During the rollback window:** flip the domain's read path back to Postgres. The Postgres copy was read-only and untouched, so it is exactly the pre-move state; any D1-side edits made during the window are replayed onto it from the §6 edit log first.
- **After retirement:** restore from D1 — the direction reverses (export D1, load Postgres by the inverse type mapping) — which is why retirement waits for the full window: it is the point where rollback stops being a flag flip.

## 9. Acceptance mapping (#5695)

- §9.4 Q2 answered and recorded — done on the issue, 2026-11-30T01:31Z; §1 of this record.
- D1 shape for the 8 tables specified, including the `ideas.sources` FK handling — §2–§4.
- Cutover and rollback specified; no data moves under this design issue — §7–§8.
- Follow-on implementation issues filed and linked — #17049 (provision + schema), #17050 (copy + verify), #17051 (dual-read, flip, retire).

## Change log

- 2026-11-30 — record created (lane 2007-L) from §9 of the Scaler revision design, the #5695 inventory, and the 2026-11-30 Q2 decision.
