# #6581 Wave 4 RETIRE archive crosswalk

Date: 2026-12-05. Scope: reconcile the 49 tables classified RETIRE in the
November 4 placement audit with the November 17 recovery archive. This is a
read-only evidence record. It does not authorize a source recreation, replay,
drop, schedule change, or application cutover.

## Evidence window and checksums

The placement baseline is the audit's §9.2 snapshot, dated 2026-11-04. The
archive is the complete `muse-dev2` recovery from 2026-11-17. The archive
receipt reports 130 tables and 623,584 records, with these whole-artifact
SHA-256 values:

| Artifact                   | SHA-256                                                            |
| -------------------------- | ------------------------------------------------------------------ |
| Original compressed backup | `e1ce4339a316f6402de27f8e0373558216afe52bbd570b81e52be155ebfd2634` |
| Verified SQLite archive    | `7473d9b37dc4361b720afdca19e792ce9ed04368a667ffad925ff279b5f1f632` |

The coverage matrix marks each of the 49 corresponding table entries
`archive_exact: true`. Its verification note says the local decoded COPY
value hashes were independently reproduced and all 130 cloud archive table
counts were verified. The checked-in matrix exposes archive counts and
status, but not a separate hash per table; this crosswalk therefore uses the
whole-archive checksums above and makes no per-table checksum claim.

## Crosswalk

The original audit grouped these rows as eight `agent` mirror-history / empty
shell tables (2,440 live rows estimated at audit time) and 41 Supabase
platform tables (253 live rows at audit time). The archive matrix gives the
following snapshot-specific coverage:

| Original RETIRE group       | Archive table                            | Archive rows | Archive disposition                                                                   |
| --------------------------- | ---------------------------------------- | -----------: | ------------------------------------------------------------------------------------- |
| Mirror history              | `agent.mirror_history_agent_agents`      |          941 | Restored and verified in `fleet-mirror` as `agent_mirror_history_agent_agents`.       |
| Mirror history              | `agent.mirror_history_goals_goals`       |          299 | Restored and verified in `fleet-mirror` as `agent_mirror_history_goals_goals`.        |
| Mirror history              | `agent.mirror_history_goals_updates`     |            1 | Restored and verified in `fleet-mirror` as `agent_mirror_history_goals_updates`.      |
| Mirror history              | `agent.mirror_history_scheduler_jobs`    |        2,354 | Restored and verified in `fleet-mirror` as `agent_mirror_history_scheduler_jobs`.     |
| Mirror history              | `agent.mirror_history_agent_sessions`    |            0 | Archive only; no backup records and no application-functionality replacement claimed. |
| Empty mirror shell          | `agent.mirror_agent_sessions`            |            0 | Archive only; no backup records and no application-functionality replacement claimed. |
| Empty mirror shell          | `agent.mirror_scheduler_job_definitions` |            0 | Archive only; no backup records and no application-functionality replacement claimed. |
| Empty mirror shell          | `agent.mirror_tool_stats_daily`          |            0 | Archive only; no backup records and no application-functionality replacement claimed. |
| Provider migration metadata | `auth.schema_migrations`                 |           84 | Archive only as Supabase-specific system state.                                       |
| Provider migration metadata | `storage.migrations`                     |           80 | Archive only as Supabase-specific system state.                                       |
| Provider migration metadata | `realtime.schema_migrations`             |           91 | Archive only as Supabase-specific system state.                                       |

The remaining **38** platform-schema tables are archive-exact with zero
records and status `archive-only-empty`:

- `auth` (26): `auth.audit_log_entries`, `auth.custom_oauth_providers`,
  `auth.flow_state`, `auth.identities`, `auth.instances`,
  `auth.mfa_amr_claims`, `auth.mfa_challenges`, `auth.mfa_factors`,
  `auth.mfa_recovery_code_sets`, `auth.mfa_recovery_codes`,
  `auth.oauth_authorizations`, `auth.oauth_client_states`,
  `auth.oauth_clients`, `auth.oauth_consents`, `auth.one_time_tokens`,
  `auth.refresh_tokens`, `auth.saml_providers`, `auth.saml_relay_states`,
  `auth.scim_tokens`, `auth.scim_users`, `auth.sessions`,
  `auth.sso_domains`, `auth.sso_providers`, `auth.users`,
  `auth.webauthn_challenges`, `auth.webauthn_credentials`.
- `storage` (9): `storage.bucket_lifecycle_states`, `storage.buckets`,
  `storage.buckets_analytics`, `storage.buckets_vectors`,
  `storage.lifecycle_abandoned_artifacts`, `storage.objects`,
  `storage.s3_multipart_uploads`, `storage.s3_multipart_uploads_parts`,
  `storage.vector_indexes`.
- `realtime` (2): `realtime.messages`, `realtime.subscription`.
- `vault` (1): `vault.secrets`.

Totals from the archive matrix for these original RETIRE groups: 49 tables;
42 archive-only empty tables; 4 historical mirror tables restored and
verified with 3,595 rows; 3 provider migration tables retained in the archive
with 255 rows. The audit's 2,440 + 253 = 2,693 live-row figure is its earlier
November 4 estimate. The 3,595 + 255 = 3,850 archive-row figure is from the
November 17 backup. These are different snapshot windows, and the audit
does not provide a per-table baseline for a same-window delta; do not infer
row growth, loss, or parity from subtracting the totals.

## No-replay boundary and remaining evidence

The RETIRE crosswalk is separate from the eight queue/control tables in the
recovery matrix. Those eight tables had 538 source keys absent from current
operational queue destinations. Their records remain in the archive and
were deliberately **not replayed**: stale tasks, lanes, workers, ledger
rows, checkpoints, events, snapshots, and watermarks must not reactivate.
That receipt establishes key coverage only, not full source/current value
parity.

This crosswalk proves archive accounting for the original Wave 4 RETIRE
classification. It does not prove a current periodic backup, isolated restore
of these artifacts, or application availability. It does not satisfy
#6581's successor coverage and retention criteria by itself.

## Sources and verification oracle

- [Placement audit §9.2](2026-11-04T21-27-34Z_design_atlas_scaler_revision/2026-11-04T21-27-34Z_design_atlas_scaler_revision.md#L624-L631) — original table groups and November 4 counts.
- [Recovery coverage matrix](2026-11-18_turso-recovery-coverage.json) — per-table archive counts, `archive_exact`, and dispositions.
- [Final recovery receipt](2026-11-18_turso-recovery-final-receipt.md) — artifact checksums, archive totals, exact COPY-value verification, and queue no-replay boundary.
- [Mirror-history recovery receipt](2026-11-18_turso-mirror-history-recovery.md) — four operational targets and exact restored counts.

Oracle: every original RETIRE table is present in the recovery matrix with
`archive_exact: true`; per-table counts and statuses agree with this
crosswalk; the four restored mirror counts sum to 3,595; provider migration
counts sum to 255; and the 38 listed provider tables plus four mirror tables
have zero archive rows. No production or database operation was run for this
record.
