# Research Supplement: PostgreSQL `test_decoding` -- Logical WAL Decoding Output Plugin

- Track / Cells: Track H (H451-H453)
- Batch: 21513-b342 (`code-producer-seat`)
- Refs: #21513, #18437, #20785
- Primary Source: [PostgreSQL Documentation: F.47. test_decoding](https://www.postgresql.org/docs/current/test-decoding.html)

## Module Purpose

`test_decoding` is PostgreSQL's bundled SQL-based example and test module for WAL logical decoding output plugins. It is intentionally minimal -- intended not for production CDC pipelines directly, but as a reference implementation and starting template for authoring custom logical decoding output plugins and exercising PostgreSQL's logical replication slot APIs.

## Logical Replication Slot Mechanics

- **Slot creation and lifecycle**: Logical replication slots track the WAL LSN needed by a consumer so the server retains required WAL segments until acknowledged. Slots can be permanent or temporary (`temporarySlot`).
- **Snapshot initialization modes**: During logical slot creation, PostgreSQL produces a consistent snapshot with three initialization behaviors:
  - `Export` (default): exports the snapshot for use in other sessions (cannot be executed inside an active transaction).
  - `Use`: uses the snapshot for the current transaction (must be the first command inside a transaction block).
  - `NoExport`: uses the snapshot for logical decoding without exporting it.
- **Two-phase transaction decoding**: When two-phase decoding is enabled on the slot (default `false`), prepared transactions (`PREPARE TRANSACTION`, `COMMIT PREPARED`, `ROLLBACK PREPARED`) are decoded and transmitted at `PREPARE TRANSACTION` time rather than deferred until final commit.
- **Streaming start point**: Clients can start streaming decoded WAL entries from an explicit WAL LSN or from the slot's consistent point, passing plugin-specific options to `test_decoding`.

## Producer Audit Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Static verification checks: strict ASCII, zero forbidden tokens, clean `git apply --check` against base `67f57470c4d896d4135a1c4694d2119c6b4fb811`.
