# Research Supplement: PostgreSQL System View pg_sequences

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b423` / Track H / `H559-H561`
- Primary Source: https://www.postgresql.org/docs/current/view-pg-sequences.html

## Overview

The PostgreSQL system view `pg_sequences` exposes metadata and current state
for every sequence object in the current database. It joins catalog metadata
(`pg_class`, `pg_namespace`, `pg_authid`, `pg_sequence`) with runtime sequence
state so administrative queries can inspect sequence bounds, increment steps,
caching, and disk-persisted progress without calling `pg_sequence_last_value`
manually per relation.

## Key Columns

- `schemaname` (`name`, references `pg_namespace.nspname`): schema containing
  the sequence.
- `sequencename` (`name`, references `pg_class.relname`): sequence name.
- `sequenceowner` (`name`, references `pg_authid.rolname`): owner role name.
- `data_type` (`regtype`, references `pg_type.oid`): integer type of the
  sequence (`smallint`, `integer`, or `bigint`).
- `start_value`, `min_value`, `max_value`, `increment_by`, `cache_size`
  (`int8`): configured bounds, step size, and session cache size.
- `cycle` (`bool`): whether the sequence wraps around upon reaching its bound.
- `last_value` (`int8`): last sequence value written to disk. When caching is
  enabled (`cache_size > 1`), `last_value` can exceed the last value handed out
  to a session.

## Nullability Semantics for `last_value`

PostgreSQL defines three distinct conditions under which `last_value` reads as
`NULL`:

1. The sequence has never been read from (`is_called = false`).
2. The current user lacks `USAGE` or `SELECT` privilege on the sequence.
3. The sequence is `UNLOGGED` and the query runs on a standby server.

## Spec-Gen Takeaways

- Distinguish `NULL` causes in monitoring and exhaustion-alert specs: a `NULL`
  `last_value` may indicate insufficient privileges or an unlogged standby
  rather than an unused sequence.
- Account for `cache_size > 1` when comparing `last_value` against application
  identifiers so head-room calculations never assume `last_value` equals the
  highest committed row ID.
