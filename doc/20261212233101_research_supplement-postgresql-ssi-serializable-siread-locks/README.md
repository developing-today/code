# Track H Supplement (H106-H108): PostgreSQL Serializable Snapshot Isolation (SSI), SIREAD Locks & SQLSTATE 40001

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines, SQL & Transactions) -- `H106`, `H107`, `H108`
- **Created**: 2026-12-12T23:31:00Z

## 1. Scope & Motivation

PostgreSQL implements `ISOLATION LEVEL SERIALIZABLE` via Serializable Snapshot
Isolation (SSI) rather than strict two-phase locking. Readers still do not block
writers and writers do not block readers; instead, PostgreSQL tracks
read-write (`rw`) antidependencies using `SIREAD` predicate locks and aborts a
transaction with `SQLSTATE 40001` (`serialization_failure`) when a dangerous
structure could violate serializability.

## 2. `SIREAD` Predicate Lock Granularity & Promotion (`H106`)

`SIREAD` locks are non-blocking tracking markers stored in shared memory at
three granularities: **tuple**, **page**, and **relation** (full table).

| Parameter                        | Default | Role in SSI False-Positive Control                                                                                                                             |
| -------------------------------- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `max_pred_locks_per_transaction` | `64`    | Sizes the shared predicate lock table (`max_pred_locks_per_transaction * (max_connections + max_prepared_transactions)`)                                       |
| `max_pred_locks_per_relation`    | `-2`    | Threshold before promoting page/tuple `SIREAD` locks on one relation to a relation-level lock (negative value `-N` means `max_pred_locks_per_transaction / N`) |
| `max_pred_locks_per_page`        | `2`     | Threshold before promoting tuple `SIREAD` locks on a single heap page to a page-level lock                                                                     |

- **Sequential Scan Trap**: A sequential scan ALWAYS acquires a relation-level
  `SIREAD` lock from the start, regardless of `WHERE` filters, sharply
  increasing false-positive `40001` aborts on hot tables. Encouraging index
  scans (and keeping `SIREAD` promotion thresholds high enough to avoid
  coarsening) reduces spurious conflicts.
- **Post-Commit Retention**: `SIREAD` locks are frequently retained **past
  transaction commit** until all overlapping read-write transactions finish.

## 3. Dangerous Structures & `DEFERRABLE` Read-Only Optimization (`H107`)

- **Conflict Detection**: SSI monitors pairs of consecutive `rw-antidependency`
  edges (where `T1` reads data later modified by `T2`, and `T2` reads data later
  modified by `T3`) rather than building a full serialization graph. Because
  this is a conservative over-approximation, SSI can emit false positives but
  never allows a serialization anomaly among `SERIALIZABLE` transactions.
- **First-Committer Bias**: PostgreSQL avoids aborting a transaction until at
  least one conflicting transaction in the dangerous structure has committed, so
  an immediate retry cannot fail against the exact same committed set.
- **`SERIALIZABLE READ ONLY DEFERRABLE`**: A `READ ONLY` transaction can often
  prove at startup that no conflicts are possible and skip `SIREAD` locks. When
  `DEFERRABLE` is explicitly requested, startup blocks until a safe snapshot is
  guaranteed -- the only case where `SERIALIZABLE` blocks while `REPEATABLE
READ` does not -- making it ideal for long-running analytical dumps.

## 4. Application Retry & Operational Hygiene (`H108`)

- **Mandatory Generalized Retry Loop**: Any application using `SERIALIZABLE`
  MUST implement an idempotent transaction retry loop keyed on `SQLSTATE 40001`
  (and `40P01` for deadlocks) with bounded jittered backoff.
- **Uniform Isolation Requirement**: SSI guarantees apply only among
  transactions running at `SERIALIZABLE`; mixing `READ COMMITTED` writers on the
  same invariants bypasses predicate-lock tracking.
- **Server Restart Tuning**: `max_pred_locks_per_transaction` and
  `max_pred_locks_per_relation` require a PostgreSQL server restart (`postmaster`
  context) when adjusted.

## 5. Primary References

- PostgreSQL Documentation -- 13.2. Transaction Isolation:
  https://www.postgresql.org/docs/current/transaction-iso.html
- PostgreSQL Documentation -- 19.12. Lock Management (`max_pred_locks_*`):
  https://www.postgresql.org/docs/current/runtime-config-locks.html
- PostgreSQL Wiki -- Serializable Snapshot Isolation (SSI):
  https://wiki.postgresql.org/wiki/Serializable
