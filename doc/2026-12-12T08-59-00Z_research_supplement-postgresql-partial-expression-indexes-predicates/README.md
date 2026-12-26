# Track H Supplement (H67-H69): PostgreSQL Partial & Expression Indexes -- Predicates, Uniqueness & Costs

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines, Query Execution & Persistence) -- `H67`, `H68`, `H69`
- **Created**: 2026-12-12T08:59:00Z

## 1. Scope & Motivation

Full-table B-tree indexes waste disk, shared buffers, and write I/O when
queries only care about a small active subset of rows (e.g., `status = 'pending'`,
`deleted_at IS NULL`) or filter on normalized expressions (`lower(email)`).
PostgreSQL partial indexes (`CREATE INDEX ... WHERE <predicate>`) and
expression indexes (`CREATE INDEX ... ((expr))`) shrink index footprint and
enforce conditional or case-insensitive uniqueness directly in the database --
provided queries and write patterns respect planner matching and maintenance
costs.

## 2. Partial vs. Expression Index Mechanics (`H67`)

| Index Type                        | DDL Pattern                                                                 | Core Capabilities & Rules                                                                                                                                   |
| --------------------------------- | --------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Partial Index**                 | `CREATE INDEX idx ON jobs (created_at) WHERE status = 'pending';`           | Stores entries only for rows matching `WHERE`; skips index updates for non-matching rows; enables HOT updates when predicate/indexed columns stay unchanged |
| **Unique Partial Index**          | `CREATE UNIQUE INDEX idx ON users (email) WHERE deleted_at IS NULL;`        | Enforces uniqueness only among active rows while allowing multiple soft-deleted historical rows with the same key                                           |
| **Expression Index**              | `CREATE INDEX idx ON users (lower(email));`                                 | Stores precomputed scalar expression values; avoids recomputation during index scans; supports `UNIQUE` for case-insensitive or canonicalized invariants    |
| **Combined Partial + Expression** | `CREATE UNIQUE INDEX idx ON users (lower(email)) WHERE deleted_at IS NULL;` | Combines canonical uniqueness with soft-delete scoping in a single compact B-tree                                                                           |

Primary references:

- PostgreSQL Documentation -- Partial Indexes: https://www.postgresql.org/docs/current/indexes-partial.html
- PostgreSQL Documentation -- Indexes on Expressions: https://www.postgresql.org/docs/current/indexes-expressional.html

## 3. Planner Matching, Write Amplification & Maintenance Pitfalls (`H68`)

- **Planner Predicate Proof Requirement**: PostgreSQL only selects a partial
  index when the query's `WHERE` clause mathematically implies the index
  predicate. Parameterized queries (`WHERE status = $1`) cannot prove
  `status = 'pending'` at generic-plan time unless the literal predicate is
  explicitly included in the query.
- **Expression Syntax & `IMMUTABLE` Requirement**: Parentheses are required
  around general expressions (`((a || ' ' || b))`), though optional around a
  bare function call (`(lower(col1))`). Functions used in expression indexes
  must be marked `IMMUTABLE`, and queries must repeat the exact matching
  expression to trigger index use.
- **Write Overhead on Expression Indexes**: Expression values are recomputed on
  every `INSERT` and every non-HOT `UPDATE`; avoid indexing expensive JSON/text
  transformations on write-heavy tables unless read selectivity justifies the
  CPU cost.

## 4. Schema & Indexing Guidelines for ID (`H69`)

1. **Use Partial Indexes for Skewed Queue/State & Soft-Delete Workloads**:
   Index only active/pending states (`WHERE status IN ('queued', 'running')` or
   `WHERE deleted_at IS NULL`) to keep hot working-set indexes in RAM.
2. **Enforce Case-Insensitive & Active-Row Invariants with Unique Partial
   Expression Indexes**: Prefer `CREATE UNIQUE INDEX ... (lower(email)) WHERE deleted_at IS NULL`
   over application-level check-then-insert races.
3. **Verify Planner Usage with `EXPLAIN (ANALYZE, BUFFERS)` & Run `ANALYZE`**:
   Confirm PostgreSQL collects expression statistics and proves the partial
   predicate under prepared/parameterized queries.
   | Index Type | DDL Pattern | Core Capabilities & Rules |
   | --- | --- | --- |
   | **Partial Index** | `CREATE INDEX idx ON jobs (created_at) WHERE status = 'pending';` | Stores entries only for rows matching `WHERE`; skips index updates for non-matching rows; enables HOT updates when predicate/indexed columns stay unchanged |
   | **Unique Partial Index** | `CREATE UNIQUE INDEX idx ON users (email) WHERE deleted_at IS NULL;` | Enforces uniqueness only among active rows while allowing multiple soft-deleted historical rows with the same key |
   | **Expression Index** | `CREATE INDEX idx ON users (lower(email));` | Stores precomputed scalar expression values; avoids recomputation during index scans; supports `UNIQUE` for case-insensitive or canonicalized invariants |
   | **Combined Partial + Expression** | `CREATE UNIQUE INDEX idx ON users (lower(email)) WHERE deleted_at IS NULL;` | Combines canonical uniqueness with soft-delete scoping in a single compact B-tree |
