# Research Supplement: PostgreSQL `pg_amcheck` -- Heap and B-Tree Corruption Checking

- **Track / Cells**: Track H (`H427`-`H429`)
- **Batch**: `21513-b324`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [PostgreSQL Documentation: pg_amcheck](https://www.postgresql.org/docs/current/app-pgamcheck.html)

## 1. Purpose and Execution Model

`pg_amcheck` is PostgreSQL's command-line driver for executing the `amcheck` extension's corruption-checking functions against one or more databases. It supports selecting target databases, schemas, tables, and B-tree indexes via pattern-matching options (or `--all` across all databases in a cluster). If neither `--all` nor any option specifying a database pattern is supplied, `pg_amcheck` does not check any database.

## 2. Table Checking and Visibility-Map Skipping (`--skip`)

For heap (table) corruption checks, `pg_amcheck` supports the `--skip=<option>` flag to trade thoroughness against I/O cost on large, mostly-static relations:

- `--skip=all-frozen`: Table corruption checks skip pages marked as all-frozen in the visibility map.
- `--skip=all-visible`: Table corruption checks skip pages marked as all-visible in the visibility map.

## 3. B-Tree Index Verification Depth and Lock Impact

`pg_amcheck` can run progressively deeper B-tree structural verification flags, with important concurrency consequences:

- **Default B-tree checks**: Run lightweight structural invariants without taking heavy table-blocking locks.
- **`--parent-check` and `--rootdescend`**: Enable deeper parent-child and root-descent structural verification on B-tree indexes. The PostgreSQL documentation explicitly cautions that the extra checks performed when `--parent-check` or `--rootdescend` is specified require **relatively strong relation-level locks**, which can block concurrent writes or DDL on production tables.
- **`--heapallindexed`**: Verifies that all heap tuples that should be indexed are actually present in the B-tree index.

## 4. Operational Guidelines

1. **Schedule Heavy Index Checks Carefully**: Run `--parent-check` and `--rootdescend` on a physical standby or during low-write maintenance windows due to stronger relation-level locking.
2. **Explicit Target Selection**: Always pass `--all` or explicit database/schema/relation patterns in automated jobs so `pg_amcheck` does not exit as a no-op.
3. **Incremental Coverage**: Use `--skip=all-frozen` for routine periodic scans and full unskipped runs for post-incident or pre-upgrade integrity audits.
