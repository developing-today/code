# Data stores: the Turso estate

## Inventory on 2026-12-24

A read-only `turso db list` returned **46 databases**. This inventory counts names. A database can remain available for rollback after application traffic moves to D1.

| Group                    | Databases | Coverage                                                                                                                                          |
| ------------------------ | --------: | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Atlas                    |        33 | The table below maps each database to the Atlas book.                                                                                             |
| Fleet                    |         4 | `fleet-platform` and `fleet-mirror` are described here. The table below points to the Fleet chapters for `fleet-queue` and `fleet-dispatch-jobs`. |
| Other application stores |         3 | `muse-meta`, `bedside-and-away` and `great-star-lord` are described here.                                                                         |
| Recovery copies          |         6 | The following table identifies the source of each copy.                                                                                           |

The 2026-11-23 census listed 50 databases. Ten names from that list are absent in December, and six backup names have appeared. The [migration record](https://github.com/developing-today/code/blob/c3c4418a856c801c77f64d586466cfcd57f8702c/doc/2026-12-23_cloudflare-14866/migration.md) confirms that `notes-submissions` and `voice-line-ledger` moved to D1. The eight frozen staging and recovery databases listed later are also absent. The name comparison alone cannot establish the disposition of their contents.

## Recovery copies

| Turso database                  | Source                                                              |
| ------------------------------- | ------------------------------------------------------------------- |
| `d1-backup-fleet-queue-backup`  | Weekly export of the D1 queue backup, separate from the live queue. |
| `laptop-backup-fleet-metadata`  | Fleet metadata.                                                     |
| `laptop-backup-pm-projector`    | PM projector state.                                                 |
| `laptop-backup-ready-for-agent` | Ready for Agent state.                                              |
| `laptop-backup-t3code-statev2`  | T3Code application state.                                           |
| `laptop-backup-user-prompts`    | Prompt history.                                                     |

See the [queue backup runbook](https://github.com/developing-today/code/blob/main/infra/fleet-queue-backup/README.md) and [laptop backup schedules](https://github.com/developing-today/code/blob/main/infra/laptop-db-backup/README.md) for how these copies are made. Check the last successful export and restore evidence before relying on a copy.

## Reading the original survey

The entries below retain the 2026-11-23 survey’s table names, sizes and workload measurements. The December migration record identifies the Turso copies of `fleet-platform`, `fleet-queue` and `fleet-dispatch-jobs` as historical or rollback stores, with a documented exception for the fetcher. The D1 databases of the same names serve migrated paths. The Turso `fleet-mirror` still requires a separate parity check.

## `fleet-platform`

- **What it is** — The November survey attributed 87% of the estate’s writes to the PM and dashboard store, including quota, ingest, alerts and decision events (#13844).
- **Shape:** Named table families in code (`pm-stack/aggregator/src/alerts.ts`, `pm-stack/shared-schema/migrations/20261129_0003_agg_alerts.up.sql`): the alerts ledger tables (`incidents`, `incident_events`, `notification_sends`, stored as `agg_alerts_incidents`, `agg_alerts_incident_events`, and `agg_alerts_notification_sends`) behind the alert throat, and `decision_set_events` for decision-set activity; push endpoints and preferences moved out of `alerts.push_subscriptions` into the unified push registry (`pm-stack/aggregator/src/push-registry.ts`, #14084 S1).
- **Behaviour** — The November aggregator accessed this store over the Turso HTTP API. By December 23, the migration record placed the aggregator, ledger and `ci_events` paths on D1 through the gateway. A libSQL-compatible client alone does not identify the backing store.
- **Failure shapes:** None recorded in the survey.

## `fleet-mirror`

- **What it is:** The lagging second copy of the `agent_mirror` dataset, 175 MB.
- **Behaviour:** A mirror, not a primary: it trails `fleet-platform`'s mirror dataset. The quota-check helper reads it with its own per-database token, fetched by name.
- **Failure shapes** — The survey recorded no failure cases. The historical frozen copy was `fleet-mirror-recovery-stage-20261118`.

## `muse-meta`

- **What it is:** The coordination store.
- **Shape:** Tables named in the ledger: `coord_events`, `coord_tasks`, `coord_workers`, `meta_notes`, and `mail_messages`.
- **Behaviour:** The store the fleet's coordination records live in: events, tasks, worker records, notes, and mail messages in one database.
- **Failure shapes:** None recorded in the survey.

## `notes-submissions` (moved to D1)

- **What it is:** The notes submissions product store.
- **Shape:** Under 250 rows at audit time.
- **Behaviour:** A small product store; the audit records its size and its product role and nothing further.
- **Failure shapes:** None recorded in the survey.

## `bedside-and-away`

- **What it is:** A small product store.
- **Shape:** Under 15 rows at audit time.
- **Behaviour:** The audit records its size only; no writer or reader is named for it in the survey record.
- **Failure shapes:** None recorded in the survey.

## `voice-line-ledger` (moved to D1)

- **What it is:** The voice-line Worker's ledger.
- **Shape:** 4 rows at audit time.
- **Behaviour** — The `voice-line` Worker now reaches the D1 ledger through VoiceLineGateway. See [The workers](workers.md).
- **Failure shapes:** None recorded in the survey.

## `great-star-lord`

- **What it is:** A third-party application's database (Charm/Wish), held in the same Turso estate.
- **Behaviour:** Standing keep-by-name, zero usage. Per the audit it STAYS on Turso: it is not a migration candidate and no PM component reads or writes it.
- **Note** — The November survey used `great-star-lord` for both a database and its Turso group. Only the database counts toward the inventory.

## The frozen eight (historical, excluded from the December count)

- **What they are:** Eight frozen staging and recovery copies from 2026-11-17 and 2026-11-18, named in the audit and confirmed name-for-name in the live list:
  - `fleet-supabase-recovery-20261117` — the frozen 2026-11-17 Supabase recovery copy, 422 MB.
  - `fleet-supabase-runtime-stage-20261118` — frozen 2026-11-18 staging copy.
  - `fleet-supabase-runtime-legacy-stage-20261118` — frozen 2026-11-18 staging copy.
  - `fleet-supabase-runtime-tx-stage-20261118` — frozen 2026-11-18 staging copy.
  - `fleet-platform-reconcile-stage-20261118` — frozen 2026-11-18 staging copy.
  - `fleet-platform-batched-stage-20261118` — frozen 2026-11-18 staging copy.
  - `fleet-platform-short-tx-stage-20261118` — frozen 2026-11-18 staging copy.
  - `fleet-mirror-recovery-stage-20261118` — frozen 2026-11-18 staging copy.
- **Behaviour** — The survey identified these as point-in-time copies and recorded no active writers or readers.
- **Disposition** — The audit recommended export and retirement. None of the eight appeared in the 2026-12-24 list.
- **Failure shapes:** None recorded in the survey.

## The other 35

| Database                                  | Covering book and chapter (per the ledger)                                                                                                                                                                                                                                                                                                                                                                                      |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `atlas`                                   | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. The Atlas monolith: sessions, messages, chunks, native vector and FTS5 store, 7.28 GB. Published at [https://developing-today.github.io/code/atlas/](https://developing-today.github.io/code/atlas/)                                                                                                                                              |
| `atlas-ask-ledger`                        | Atlas book — `reference/data-stores.md`. Ask exports, queries, usage counters (20 rows).                                                                                                                                                                                                                                                                                                                                        |
| `atlas-core-internal-content`             | Atlas book — `reference/data-stores.md`. The shards' content store: session and message text, no vectors.                                                                                                                                                                                                                                                                                                                       |
| `atlas-core-secret-content`               | Atlas book — `concepts/sensitivity.md`, `reference/data-stores.md`. Secret-tier shard.                                                                                                                                                                                                                                                                                                                                          |
| `atlas-core-secret-main-01`               | Atlas book — `concepts/sensitivity.md`, `reference/data-stores.md`. Secret-tier shard.                                                                                                                                                                                                                                                                                                                                          |
| `atlas-core-internal-agent-tooling-01`    | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-agent-tooling-02`    | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-agent-tooling-03`    | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-agent-tooling-04`    | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-cloudflare-01`       | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-fleet-repos-01`      | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-fleet-repos-02`      | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-fleet-repos-03`      | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-home-lab-01`         | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-home-lab-02`         | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-infra-nix-01`        | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-infra-nix-02`        | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-media-01`            | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-misc-01`             | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-models-and-plans-01` | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-models-and-plans-02` | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-people-pets-01`      | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-personal-admin-01`   | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-personal-admin-02`   | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-personal-admin-03`   | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-personal-admin-04`   | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-security-01`         | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-work-engineering-01` | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-work-engineering-02` | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-work-engineering-03` | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-work-engineering-04` | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-work-engineering-05` | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `atlas-core-internal-work-engineering-06` | Atlas book — `reference/data-stores.md`, `concepts/corpus-and-provenance.md`. Content shard.                                                                                                                                                                                                                                                                                                                                    |
| `fleet-queue`                             | Fleet book — `concepts/queue.md`, `library/queue-client.md`, `tutorials/run-the-brokers.md`. The queue broker core: tasks, events, leases, placement, actions-exec tables. Published at [https://developing-today.github.io/code/fleet/](https://developing-today.github.io/code/fleet/)                                                                                                                                        |
| `fleet-dispatch-jobs`                     | Fleet book — `concepts/dispatch-jobs-store.md` (The dispatch-test jobs store: fleet-dispatch-jobs), landed in this programme (lane FLEET-SIDELINE-2, PR #13978). This database was the fleet book's one gap in the ledger; the fleet book is its home, not this book's. The dispatch jobs store (`jobs`, 6 rows). Published at [https://developing-today.github.io/code/fleet/](https://developing-today.github.io/code/fleet/) |

## Not Turso: the D1 stores

The following three D1 databases appeared alongside the November inventory. They are outside both Turso counts.

- `decision-events` — the decision-events Worker's sibling D1 database; its schema is the Worker's `schema.sql`. See [The workers](workers.md).
- `labops-db` — the lab-ops-hub Worker's D1 database, alongside its R2 bucket `labops-files`.
- `atlas-hot-cache` — the Atlas search Worker's D1 hot cache (#9134), in front of the Turso corpus; covered by the Atlas book.

Sources: PM-CENSUS coverage ledger Table B and gap summary; the settled estate list (live `turso db list`, laptop, 2026-11-23, lane TURSO-SETTLE); the #13844 Turso audit (PR #13845); PM-SURVEY survey file `apps.md` (§23, §25), census date 2026-11-23.
