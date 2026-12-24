# Research Supplement: PostgreSQL 18 Temporal Constraints (`WITHOUT OVERLAPS` and `PERIOD`)

- **Track / Cells**: Track H (`H343`-`H345`)
- **Batch**: `21513-b261`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

PostgreSQL 18 introduces native SQL temporal integrity constraints via two clauses: **`WITHOUT OVERLAPS`** on `PRIMARY KEY` and `UNIQUE` constraints, and **`PERIOD`** on `FOREIGN KEY` constraints. Built directly over PostgreSQL range types (`daterange`, `tsrange`, `tstzrange`, `int4range`, `numrange`) and GiST indexes, these constraints allow the database engine itself to enforce non-overlapping validity timelines and range-containment referential integrity without custom triggers or application-level locking.

## 2. Syntax and Index Mechanics

1. **Temporal `PRIMARY KEY` and `UNIQUE` (`WITHOUT OVERLAPS`)**:
   - Example: `PRIMARY KEY (emp_id, valid_period WITHOUT OVERLAPS)` or `UNIQUE (dept_name, budget_period WITHOUT OVERLAPS)`.
   - Ensures that for any identical combination of scalar key columns, the associated range column values never overlap (`&&`). Half-open intervals `[start, end)` allow adjacent historical rows without overlap.
   - Because traditional B-tree indexes cannot index range overlap alongside scalar equality, PostgreSQL backs temporal keys with a **GiST** index and requires the `btree_gist` extension when combining scalar types (such as `int`, `uuid`, or `text`) with a range column.
2. **Temporal `FOREIGN KEY` (`PERIOD`)**:
   - Example: `FOREIGN KEY (emp_id, PERIOD assignment_period) REFERENCES employees (emp_id, PERIOD valid_period)`.
   - Instead of scalar equality on the temporal column, PostgreSQL enforces **range containment**: every child row's period must be covered by the referenced parent row(s) for that key, rejecting inserts or updates that fall into gaps or extend past parent validity boundaries.

## 3. Operational Gotchas and Design Boundaries

- **`NO ACTION`-Only Referential Actions**: In PostgreSQL 18, temporal foreign keys support **only `NO ACTION`** for `ON DELETE` and `ON UPDATE`. Specifying `CASCADE`, `RESTRICT`, `SET NULL`, or `SET DEFAULT` is rejected; schema designs migrating from standard foreign keys must terminate validity periods (closing the upper bound) rather than cascading deletes.
- **GiST Index Characteristics**: Temporal constraints create GiST indexes rather than B-tree indexes; evaluate write amplification and point-lookup vs. containment (`@>`) query plans accordingly.
- **When to Skip Temporal Keys**: If an application only tracks an append-only audit log or a single mutable current state without time-bounded child relationships, standard foreign keys plus timestamps remain simpler and cheaper.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216175500_research_supplement-postgresql18-temporal-constraints-without-overlaps-period/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- Neon PostgreSQL 18 Documentation: Temporal Constraints with `WITHOUT OVERLAPS` (`https://neon.com/postgresql/18/temporal-constraints`)
- Aiven Engineering Blog: "Exploring how PostgreSQL 18 conquered time with temporal constraints" (`https://aiven.io/blog/exploring-how-postgresql-18-conquered-time-with-temporal-constraints`)
- Rabinarayan Patra, "PostgreSQL 18 Temporal Foreign Keys with Spring Boot JPA" (`https://www.rabinarayanpatra.com/blogs/postgresql-18-temporal-foreign-keys-spring-boot`)
