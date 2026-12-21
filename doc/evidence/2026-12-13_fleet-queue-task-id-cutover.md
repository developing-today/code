# Fleet queue task ID reconciliation — 2026-12-13

This read-only slice reconciles task identities in the D1 queue against the
retained Turso comparison database. The full table-count report and aggregate
identity result are in [`2026-12-13_fleet-queue-d1-turso-key-snapshot.json`](2026-12-13_fleet-queue-d1-turso-key-snapshot.json).

## Evidence

- The fleet queue cutover PR [#14840](https://github.com/developing-today/code/pull/14840)
  merged at `2026-11-26T13:29:38Z` (`e79730eb9373`). Its body records that the
  broker had already been using D1 since `13:23Z`; `delta_to_d1.py` performed
  the copy catch-up and verified D1 row counts against the Turso source.
- At `2026-12-13T06:29:28.682784Z`, the read-only snapshot counted 25,650 D1
  tasks and 21,183 Turso tasks. Comparing every `tasks.id` yielded 21,183 IDs
  in both stores, 4,467 D1-only IDs, and zero Turso-only IDs. The count delta
  is exactly the ID-set delta; no task body or other task column was read.
- A separate read-only `created_at` projection immediately afterward found
  4,467 D1 tasks created after the broker's `13:23Z` D1 route start and none
  in Turso. Of those, one was created during the `13:23Z` to `13:29:38Z`
  cutover window and 4,466 at or after the merge timestamp. This accounts for
  the task identity delta as post-switch D1 writes, including one write in
  the recorded transition window.

The key-set oracle is `D1-only = D1 count - common IDs` and
`Turso-only = Turso count - common IDs`; the focused tests exercise that set
arithmetic and reject duplicate or malformed IDs. The operator report now
executes only `SELECT id FROM tasks ORDER BY id` for this added comparison and
emits aggregate counts, not IDs.

## Limit

This explains the task **identity** delta, not row-content parity. The other
table deltas in the same snapshot remain count-only, including `events`,
`checkpoints`, leases, placement state, and the D1-only tables. They need
their own evidence before the cutover parity criterion can be checked. No
production rows, schema, routes, or services were changed.
