# Research Supplement: PostgreSQL System View pg_policies

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b425` / Track H / `H562-H564`
- Primary Source: https://www.postgresql.org/docs/current/view-pg-policies.html

## Overview

The PostgreSQL system view `pg_policies` provides human-readable access to
every row-level security (RLS) policy defined in the current database. It
projects `pg_policy` alongside `pg_class` and `pg_namespace` and decompiles
internal expression trees into SQL text so auditors and schema tools can
inspect active RLS rules without decoding raw catalog node trees.

## Key Columns

- `schemaname` (`name`, references `pg_namespace.nspname`): schema containing
  the protected table.
- `tablename` (`name`, references `pg_class.relname`): table the policy is
  attached to.
- `policyname` (`name`): name of the RLS policy.
- `permissive` (`text`): whether the policy is `PERMISSIVE` (combined with
  `OR`) or `RESTRICTIVE` (combined with `AND`).
- `roles` (`name[]`): array of roles to which the policy applies.
- `cmd` (`text`): SQL command scope (`ALL`, `SELECT`, `INSERT`, `UPDATE`, or
  `DELETE`).
- `qual` (`text`): decompiled expression added to security barrier
  qualifications (`USING`) for queries reading or targeting existing rows.
- `with_check` (`text`): decompiled expression added to `WITH CHECK`
  qualifications for queries attempting to insert or update rows.

## Spec-Gen Takeaways

- Model `PERMISSIVE` vs. `RESTRICTIVE` policy composition explicitly in RLS
  specification tests: a row is visible/writable only when at least one
  applicable `PERMISSIVE` policy passes AND every applicable `RESTRICTIVE`
  policy passes.
- Audit both `qual` and `with_check` independently for `UPDATE` and `ALL`
  policies so read-visibility predicates are not confused with write-check
  predicates.
