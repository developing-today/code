# Audit — multi-tenant PostgreSQL: FORCE ROW LEVEL SECURITY, NOBYPASSRLS roles, SET LOCAL pooling hygiene

- Issue: developing-today/code#24669
- Lane: 0022-K (delta PRESS, 2026-12-13) · Date (UTC): 2026-12-13T07:02:22Z
- Method: full-text inspection of the complete migration corpus on `main` —
  `pkgs/fleet/migrations/*.sql` (34 files), `pm-stack/shared-schema/migrations/*.up.sql`
  (13 files), `pm-stack/external-comms/migration-0001-agent-external-comms.sql` —
  plus the role/grant wiring (`0005_grants.sql`), the pm-stack READMEs, and
  repo-wide code searches for `CREATE POLICY`, `FORCE ROW LEVEL SECURITY`,
  `BYPASSRLS`, `set_config`, `SET LOCAL`, `search_path`. Oracle: the acceptance
  criteria of #24669, applied criterion by criterion below.

## Headline numbers

| Measure                                       | Count                                                                                                                    |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Schema-qualified tables created by the corpus | 66                                                                                                                       |
| `ENABLE ROW LEVEL SECURITY` statements        | 64 (63 distinct tables; `public.orch_items` is enabled twice — once at creation, once after the 20261130 rebuild rename) |
| Tables with RLS enabled                       | 63 / 66                                                                                                                  |
| `FORCE ROW LEVEL SECURITY` statements         | **0**                                                                                                                    |
| `CREATE POLICY` statements                    | **0**                                                                                                                    |
| `CREATE ROLE` / `CREATE USER` statements      | **0**                                                                                                                    |

## Criterion 1 — per-table RLS / FORCE / policies

FORCE is **off (absent) on every table** and **no table has any policy**;
the FORCE and policies columns are therefore uniform. Tables relying on the
implicit default-deny policy: all 63 RLS-enabled tables (named by this table).

| Table                                   | Defining migration                                 | RLS             | FORCE | Policies                     |
| --------------------------------------- | -------------------------------------------------- | --------------- | ----- | ---------------------------- |
| `agent.checkpoints`                     | 0001_agent.sql                                     | ENABLED         | no    | none (implicit default-deny) |
| `agent.events`                          | 0001_agent.sql                                     | ENABLED         | no    | none (implicit default-deny) |
| `agent.external_comms`                  | external-comms-0001.sql                            | ENABLED         | no    | none (implicit default-deny) |
| `agent.lanes`                           | 0020_lane_identity.sql                             | **NOT ENABLED** | no    | none (implicit default-deny) |
| `agent.leases`                          | 0001_agent.sql                                     | ENABLED         | no    | none (implicit default-deny) |
| `agent.repo_snapshots`                  | 0009_repo_snapshots.sql                            | ENABLED         | no    | none (implicit default-deny) |
| `agent.repo_task_lane_ledger`           | 0000_bootstrap_clean_room.sql                      | **NOT ENABLED** | no    | none (implicit default-deny) |
| `agent.tasks`                           | 0001_agent.sql                                     | ENABLED         | no    | none (implicit default-deny) |
| `agent.token_expirations`               | 0023_token_expirations.sql                         | ENABLED         | no    | none (implicit default-deny) |
| `agent.watermarks`                      | 0009_repo_snapshots.sql                            | ENABLED         | no    | none (implicit default-deny) |
| `agent.workers`                         | 0000_bootstrap_clean_room.sql                      | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.benchmark_results`          | 0004_ainventory.sql                                | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.findings`                   | 0026_ainventory_interpretation.sql                 | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.ingest_batches`             | 0013_aa_event_log.sql                              | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.interpretation_runs`        | 0026_ainventory_interpretation.sql                 | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.measurement_events`         | 0013_aa_event_log.sql                              | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.models`                     | 0004_ainventory.sql                                | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.notes`                      | 0013_aa_event_log.sql                              | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.price_events`               | 0013_aa_event_log.sql                              | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.provider_policies`          | 0013_aa_event_log.sql                              | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.sheet_rows`                 | 0004_ainventory.sql                                | ENABLED         | no    | none (implicit default-deny) |
| `ainventory.sources`                    | 0004_ainventory.sql                                | ENABLED         | no    | none (implicit default-deny) |
| `automation.events`                     | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `automation.ingest_batches`             | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `automation.sheet_rows`                 | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `automation.sources`                    | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `ci.events`                             | 0002_ci.sql                                        | ENABLED         | no    | none (implicit default-deny) |
| `engineering.events`                    | 0016_engineering_events.sql                        | ENABLED         | no    | none (implicit default-deny) |
| `engineering.ingest_batches`            | 0016_engineering_events.sql                        | ENABLED         | no    | none (implicit default-deny) |
| `engineering.records`                   | 0011_engineering.sql                               | ENABLED         | no    | none (implicit default-deny) |
| `engineering.sheet_rows`                | 0011_engineering.sql                               | ENABLED         | no    | none (implicit default-deny) |
| `engineering.sources`                   | 0011_engineering.sql                               | ENABLED         | no    | none (implicit default-deny) |
| `finance.events`                        | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `finance.ingest_batches`                | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `finance.sheet_rows`                    | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `finance.sources`                       | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `ideas.ideas`                           | 0003_ideas.sql                                     | ENABLED         | no    | none (implicit default-deny) |
| `ideas.sources`                         | 0003_ideas.sql                                     | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_actions`                    | 20261105_0001_action_event_store.up.sql            | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_activity_gaps`              | 20261116_0001_aggregator_remote_stores.up.sql      | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_activity_ingestion`         | 20261116_0001_aggregator_remote_stores.up.sql      | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_alerts_incident_events`     | 20261129_0003_agg_alerts.up.sql                    | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_alerts_incidents`           | 20261129_0003_agg_alerts.up.sql                    | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_alerts_notification_sends`  | 20261129_0003_agg_alerts.up.sql                    | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_coverage_reports`           | 20261129_0006_agg_coverage.up.sql                  | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_coverage_repos`             | 20261129_0006_agg_coverage.up.sql                  | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_feed_snapshots`             | 20261129_0007_agg_feed.up.sql                      | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_identity_sessions`          | 20261129_0008_agg_identity_registry.up.sql         | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_quota_current_entries`      | 20261129_0005_agg_quota_current.up.sql             | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_quota_current_windows`      | 20261129_0005_agg_quota_current.up.sql             | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_roadmap_annotation_aliases` | 20261129_0001_roadmap_annotations.up.sql           | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_roadmap_annotations`        | 20261129_0001_roadmap_annotations.up.sql           | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_store_documents`            | 20261116_0001_aggregator_remote_stores.up.sql      | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_usage_snapshots`            | 20261116_0001_aggregator_remote_stores.up.sql      | ENABLED         | no    | none (implicit default-deny) |
| `public.agg_views`                      | 20261129_0002_agg_views.up.sql                     | ENABLED         | no    | none (implicit default-deny) |
| `public.orch_items`                     | 20261111_0001_orchestration_state.up.sql           | ENABLED         | no    | none (implicit default-deny) |
| `public.orch_items_new`                 | 20261130_0001_orchestration_tier_needs_user.up.sql | **NOT ENABLED** | no    | none (implicit default-deny) |
| `public.orch_runs`                      | 20261111_0001_orchestration_state.up.sql           | ENABLED         | no    | none (implicit default-deny) |
| `public.shared_comments`                | 20261122_0001_shared_comments.up.sql               | ENABLED         | no    | none (implicit default-deny) |
| `public.shared_events`                  | 20261105_0001_action_event_store.up.sql            | ENABLED         | no    | none (implicit default-deny) |
| `public.shared_items`                   | 20261129_0004_shared_items_links.up.sql            | ENABLED         | no    | none (implicit default-deny) |
| `public.shared_links`                   | 20261129_0004_shared_items_links.up.sql            | ENABLED         | no    | none (implicit default-deny) |
| `research.events`                       | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `research.ingest_batches`               | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `research.sheet_rows`                   | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |
| `research.sources`                      | 0017_workbook_final_captures.sql                   | ENABLED         | no    | none (implicit default-deny) |

Exceptions — created but never RLS-enabled (gap filed as #24835):

- `agent.lanes` (0020_lane_identity.sql)
- `agent.repo_task_lane_ledger` (0000_bootstrap_clean_room.sql)

(`public.orch_items_new` in 20261130_0001 is a rebuild staging table: the same
migration renames it to `public.orch_items` and re-applies
`ENABLE ROW LEVEL SECURITY`; it is not a standing table.)

Tenancy model found: there are **no tenant-id columns** anywhere in the corpus.
Isolation is by schema (agent / ci / ideas / ainventory, plus per-domain
replicas of the ainventory table set under research / finance / engineering /
automation in 0013_aa_event_log.sql and siblings) and, in pm-stack, by
Supabase role. The Turso/libSQL backend has no RLS (pm-stack/shared-schema
README states this explicitly); this audit covers the PostgreSQL DDL only.

## Criterion 2 — application connection roles

No role is created by the corpus. The roles in force are the Supabase platform
roles wired by `pkgs/fleet/migrations/0005_grants.sql`: `anon`,
`authenticated`, `service_role` (grants over schemas agent/ci/ideas/ainventory;
later migrations extend the same pattern). Connection paths found:

| Path                                                                                    | Role                    | Bypasses RLS?                                                                      | Fix                                                         |
| --------------------------------------------------------------------------------------- | ----------------------- | ---------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| pm-stack aggregator (Supabase client, `supabase_service_role_key` — pm-stack/README.md) | `service_role`          | **Yes** (BYPASSRLS by platform design; 0005 calls it the "RLS-bypassing admin")    | #24838                                                      |
| PostgREST API reads (`anon` / `authenticated` grants, 0005_grants.sql)                  | `anon`, `authenticated` | No — RLS applies; with zero policies they see nothing (0005 documents this intent) | none for reads; policies required before any grant widening |
| Migration/DDL runner                                                                    | table owner             | **Yes** — owner bypasses RLS on every table because FORCE is absent everywhere     | #24834                                                      |
| Any non-owner NOBYPASSRLS application role                                              | —                       | **Does not exist**                                                                 | #24838                                                      |

## Criterion 3 — RESTRICTIVE guardrails paired with PERMISSIVE policies

There are **zero policies of either kind** in the corpus. No table pairs a
RESTRICTIVE guardrail with a PERMISSIVE policy, and no table has an explicit
PERMISSIVE policy: all 63 RLS-enabled tables rely on the implicit default-deny
for non-owner, non-BYPASSRLS roles. This is coherent with the current
service_role-only write model, but it means RLS today is a read fence for
anon/authenticated, not a tenant-isolation mechanism. Gap: #24838 (policies
land with the NOBYPASSRLS role work).

## Criterion 4 — connection pooling / SET LOCAL hygiene

Documented code inspection, per path:

- No `SET LOCAL`, no `set_config(...)` tenant-context call exists in the
  PostgreSQL surfaces: repo-wide search finds `set_config` only in
  `pkgs/id` (SQLite/gallery code, unrelated), and `SET LOCAL` hits in Rust are
  identifier noise, not SQL. There is no per-tenant session GUC to leak across
  pooled checkouts, because tenancy is schema/role-level (criterion 1), not
  row-level.
- Supabase/PostgREST pooling sets the request role per transaction
  (`request.jwt.claims` pattern is platform-managed); the corpus itself issues
  no session-level `SET` of tenant context in any migration or pm-stack script.
- Residual risk, recorded not filed: if row-level tenant columns are ever
  introduced, criterion 4 must be re-audited and tenant context must be set
  with `SET LOCAL` / `set_config(..., true)` inside the transaction. The
  policies gap (#24838) is the place to enforce that.

## Criterion 5 — gaps filed

| Gap                                                                                                   | Issue  |
| ----------------------------------------------------------------------------------------------------- | ------ |
| FORCE ROW LEVEL SECURITY absent on all 63 RLS-enabled tables                                          | #24834 |
| `agent.lanes`, `agent.repo_task_lane_ledger` never RLS-enabled                                        | #24835 |
| No NOBYPASSRLS application role; service_role (BYPASSRLS) is the only application path; zero policies | #24838 |

No gap is fixed in the audit PR itself: each fix changes live access
semantics and needs its own migration + verification, which is exactly what
the three filed issues scope.

## Verdict

The corpus posture is uniform and intentional-looking — RLS enabled as a
default-deny fence for the PostgREST roles, all real access via the
BYPASSRLS service_role — but it does **not** meet the #24669 bar: no FORCE,
no policies, no NOBYPASSRLS application role, and two tables with no RLS at
all. The three gap issues above carry the fixes.
