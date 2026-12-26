# Research Supplement: PostgreSQL `SAVEPOINT` -- Partial Rollback & Shadowing Semantics

- **Batch**: `21513-b173` (`code-producer-seat`)
- **Track / Cells**: Track H (`H226`-`H228`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: `SAVEPOINT`](https://www.postgresql.org/docs/current/sql-savepoint.html), detailing how `SAVEPOINT`, `ROLLBACK TO SAVEPOINT`, and `RELEASE SAVEPOINT` manage partial rollbacks inside explicit transaction blocks, and highlighting PostgreSQL's stack-based name-shadowing behavior where it diverges from the SQL standard.

## 2. Transaction-Block Scope, `ROLLBACK TO` & `RELEASE` (`H226`)

- **Explicit transaction requirement**: `SAVEPOINT savepoint_name` can only be established inside an active transaction block (`BEGIN` ... `COMMIT`), and multiple savepoints may be defined within the same transaction.
- **Undoing vs committing sub-steps**:
  - `ROLLBACK TO SAVEPOINT <name>` undoes all commands executed after `<name>` was established, restoring the transaction to that mark while keeping the enclosing transaction open (and keeping `<name>` itself defined so it can be rolled back to again or released).
  - `RELEASE SAVEPOINT <name>` destroys the savepoint while **keeping** the effects of commands executed after it was established, folding them into the enclosing transaction state.

## 3. Name-Shadowing Divergence from SQL Standard (`H227`)

- **PostgreSQL preserves shadowed savepoints**: The SQL standard specifies that establishing a new savepoint with an already-used name automatically destroys the older savepoint of that name.
- **Stack semantics in PostgreSQL**: PostgreSQL instead **retains** the older identically-named savepoint on an internal stack while making it temporarily inaccessible. Any subsequent `ROLLBACK TO SAVEPOINT` or `RELEASE SAVEPOINT` targets only the _most recently_ defined savepoint with that name. Once the newer savepoint is destroyed via `RELEASE SAVEPOINT`, the older savepoint with the same name becomes accessible again.

## 4. Operational Guardrails & Subtransaction Discipline (`H228`)

- **Release unneeded savepoints promptly**: Because each savepoint opens an internal subtransaction, long-lived transactions that establish savepoints in tight loops without releasing or batching them can accumulate subtransaction overhead.
- **Avoid reusing savepoint names across nested helper layers**: Relying on PostgreSQL's name-shadowing stack makes SQL code non-portable to standard-compliant databases and makes partial-rollback control flow harder to audit; generate unique per-scope savepoint identifiers instead.

## 5. Actionable Engineering Takeaways

1. **Always pair `SAVEPOINT` with explicit `RELEASE SAVEPOINT` on the happy path**: Keeps subtransaction nesting shallow and intent unmistakable.
2. **Use unique savepoint names in nested ORMs or helper functions**: Avoids accidental reliance on PostgreSQL's non-standard name-shadowing stack.
3. **Never emit `SAVEPOINT` per row in large bulk-import loops**: Batch work or use `INSERT ... ON CONFLICT` instead of creating thousands of subtransactions inside one transaction.

## 6. References

- [PostgreSQL Documentation: `SAVEPOINT`](https://www.postgresql.org/docs/current/sql-savepoint.html)
- **Stack semantics in PostgreSQL**: PostgreSQL instead **retains** the older identically-named savepoint on an internal stack while making it temporarily inaccessible. Any subsequent `ROLLBACK TO SAVEPOINT` or `RELEASE SAVEPOINT` targets only the _most recently_ defined savepoint with that name. Once the newer savepoint is destroyed via `RELEASE SAVEPOINT`, the older savepoint with the same name becomes accessible again.
