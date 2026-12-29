# Research Supplement: PostgreSQL `pg_surgery` -- Last-Resort Heap Tuple Recovery

- **Batch**: `21513-b189` (`code-producer-seat`)
- **Track / Cells**: Track H (`H247`-`H249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the official PostgreSQL documentation for [Appendix F: `pg_surgery`](https://www.postgresql.org/docs/current/pgsurgery.html), the [PostgreSQL 16.15 Release Notes](https://www.postgresql.org/docs/16/release-16-15.html), [PostgreSQL Bug #19607 (`heap_force_common` TID array truncation)](https://www.postgresql.org/message-id/19607-2f256a66481c514b%40postgresql.org), and the [Pigsty `pg_surgery` usage reference](https://pigsty.io/ext/e/pg_surgery/), covering last-resort surgical repair of corrupted heap tuples.

## 2. `heap_force_kill` vs `heap_force_freeze` (`H247`)

- **`heap_force_kill(regclass, tid[]) returns void`**: Marks "used" line pointers as "dead" directly without examining the underlying tuple contents. Intended for forcibly removing inaccessible tuples (for example, rows that trigger `ERROR: could not access status of transaction ...` on `SELECT`) when the damaged rows can be discarded.
- **`heap_force_freeze(regclass, tid[]) returns void`**: Forces specified tuple `ctid` entries to be marked frozen. Intended for unblocking `VACUUM` failures caused by corrupted visibility metadata such as `ERROR: found xmin ... from before relfrozenxid ...`, or rescuing tuples made invisible by damaged transaction status.

## 3. Structural Consistency Hazards (`H248`)

- **Unsafe by design**: The PostgreSQL manual explicitly warns that `pg_surgery` functions can corrupt (or further corrupt) a database if misused. Because they mutate heap line pointers or freeze flags directly without updating secondary structures, they can:
  - Desynchronize a table from its own indexes.
  - Introduce `UNIQUE` or `FOREIGN KEY` constraint violations.
  - Expose malformed tuples whose subsequent reads crash the database server.
- **Post-surgery remediation**: After removing or freezing offending `ctid`s, operators must `REINDEX` affected tables, validate constraints, and ideally extract salvageable data via `pg_dump` into a clean cluster rather than trusting the damaged cluster long-term.

## 4. Operational Bounds & Release Hardening (`H249`)

- **TID array bounds & integer truncation**: As documented in [PostgreSQL 16.15](https://www.postgresql.org/docs/16/release-16-15.html) and [Bug #19607](https://www.postgresql.org/message-id/19607-2f256a66481c514b%40postgresql.org), historical versions of `contrib/pg_surgery` suffered from an array overrun and an `OffsetNumber` truncation infinite loop in `heap_force_common` when passed huge TID arrays.
- **Batching & privilege discipline**: Keep `pg_surgery` uninstalled in routine production databases; install it only during an active incident, keep `tid[]` batches small, and run inside an explicit backup/snapshot recovery workflow.

## 5. Actionable Engineering Takeaways

1. **Take a physical filesystem copy before running `pg_surgery`**: Because surgical edits bypass WAL-safe logical invariants and can worsen corruption, always preserve an untouched copy of `$PGDATA` first.
2. **Use `heap_force_kill` only for unreadable rows you can discard, and `heap_force_freeze` only to unblock `VACUUM`/extraction**: Follow immediately with `REINDEX` and logical dump/restore (`pg_dump`).
3. **Keep PostgreSQL patched and restrict `pg_surgery` to superuser incident sessions**: Ensures TID array bounds fixes are present and prevents accidental or malicious invocation.

## 6. References

- [PostgreSQL Documentation: Appendix F `pg_surgery`](https://www.postgresql.org/docs/current/pgsurgery.html)
- [PostgreSQL 16.15 Release Notes (`contrib/pg_surgery` array overrun fix)](https://www.postgresql.org/docs/16/release-16-15.html)
- [PostgreSQL Mailing List: BUG #19607 (`pg_surgery` `heap_force_common` loop)](https://www.postgresql.org/message-id/19607-2f256a66481c514b%40postgresql.org)
- [Pigsty Extension Reference: `pg_surgery`](https://pigsty.io/ext/e/pg_surgery/)
