# Research Supplement: PostgreSQL 19 `pg_publication_sequences` System View (H547-H549)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track H (`H547-H549`)
- **Primary Sources**:
  - [PostgreSQL 19 Documentation: 53.1. System Views Overview](https://www.postgresql.org/docs/current/views-overview.html)
  - [PostgreSQL 19 Documentation: E.1. Release 19](https://www.postgresql.org/docs/current/release-19.html)

## Overview

PostgreSQL 19 introduces logical replication of sequence values alongside the read-only system view `pg_publication_sequences` (Chapter 53.19, documented alongside `pg_publication_tables` in Table 53.1). The view exposes publications and information about their associated sequences, closing a long-standing operational gap where logical replication subscribers had to synchronize sequence high-water marks out of band prior to failover or cutover.

## Operational Context in PostgreSQL 19 Logical Replication

1. **Sequence Publication Introspection**:
   - `pg_publication_sequences` provides a read-only catalog projection mapping publications to their associated sequences, mirroring how `pg_publication_tables` exposes published tables.
   - Operators and migration tooling can audit which sequences are covered by a publication before performing subscriber promotion, eliminating silent primary-key collisions after cutover.
2. **Companion Logical Replication Enhancements in Release 19**:
   - Logical replication can now be enabled without a server restart when `wal_level` is set to `replica`.
   - Standbys gain read-your-writes consistency via the new `WAIT` command.
   - `pg_stat_subscription_stats` adds the `update_deleted` column (requiring `retain_dead_tuples` on the subscriber) to report updates ignored due to concurrent deletes, improving conflict observability alongside sequence sync.

## Relevance to `developing-today/code`

- **Monotonic Counter Replication (`pkgs/id`)**: Auditing published monotonic counters/sequences through a dedicated read-only view mirrors the need to inspect replicated sequence watermarks before promoting a secondary replica or sync peer.
- **Zero-Downtime Cutover Verification**: Checking sequence membership declaratively before failover reduces manual runbook drift and prevents post-failover ID collisions.

## References

- PostgreSQL 19 Documentation, "53.1. Overview" (`pg_publication_sequences`): https://www.postgresql.org/docs/current/views-overview.html
- PostgreSQL 19 Documentation, "E.1. Release 19": https://www.postgresql.org/docs/current/release-19.html
